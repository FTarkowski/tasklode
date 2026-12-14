use std::path::Path;

use axum::{
    Json,
    extract::{Extension, Query, rejection::JsonRejection},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use tasklode_core::{Preferences, WriteError, load_users};

use crate::{App, git, written};

#[derive(Deserialize)]
pub(super) struct Browser {
    browser: Option<String>,
    user: Option<String>,
}

#[derive(Serialize)]
struct Identity {
    user: Option<String>,
    source: Option<&'static str>,
}

fn identity(root: &Path, browser: Option<&str>) -> Identity {
    let (users, _) = load_users(root);
    let git_user = git::email(root).and_then(|email| {
        let mut matches = users.iter().filter(|user| {
            user.email
                .as_deref()
                .is_some_and(|value| value.eq_ignore_ascii_case(&email))
        });
        let first = matches.next()?;
        matches.next().is_none().then(|| first.id.clone())
    });
    if let Some(user) = git_user {
        return Identity {
            user: Some(user),
            source: Some("git"),
        };
    }
    let user = users
        .iter()
        .find(|user| Some(user.id.as_str()) == browser)
        .map(|user| user.id.clone());
    let source = user.as_ref().map(|_| "browser");
    Identity { user, source }
}

fn member(root: &Path, browser: &Browser) -> Result<String, WriteError> {
    let id = identity(root, browser.browser.as_deref())
        .user
        .ok_or_else(|| WriteError::NotFound("no current member".into()))?;
    if browser
        .user
        .as_ref()
        .is_some_and(|expected| expected != &id)
    {
        return Err(WriteError::Refused(
            "current member changed; reload settings".into(),
        ));
    }
    Ok(id)
}

pub(super) async fn me(Extension(app): Extension<App>, Query(browser): Query<Browser>) -> Response {
    blocking(move || Json(identity(&app.root, browser.browser.as_deref())).into_response()).await
}

pub(super) async fn preferences(
    Extension(app): Extension<App>,
    Query(browser): Query<Browser>,
) -> Response {
    blocking(move || {
        let result = member(&app.root, &browser).and_then(|id| Preferences::load(&app.root, &id));
        written(result.map(Json), StatusCode::OK)
    })
    .await
}

pub(super) async fn save(
    Extension(app): Extension<App>,
    Query(browser): Query<Browser>,
    body: Result<Json<Preferences>, JsonRejection>,
) -> Response {
    let Json(patch) = match body {
        Ok(body) => body,
        Err(error @ JsonRejection::JsonDataError(_)) => {
            return (StatusCode::BAD_REQUEST, error.body_text()).into_response();
        }
        Err(error) => return error.into_response(),
    };
    let guard = app.writer.clone().lock_owned().await;
    blocking(move || {
        let _guard = guard;
        let result = member(&app.root, &browser).and_then(|id| patch.save(&app.root, &id));
        written(result.map(Json), StatusCode::OK)
    })
    .await
}

async fn blocking(run: impl FnOnce() -> Response + Send + 'static) -> Response {
    tokio::task::spawn_blocking(run)
        .await
        .unwrap_or_else(|error| {
            (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response()
        })
}
