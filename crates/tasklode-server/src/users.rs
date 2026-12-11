use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::Deserialize;
use tasklode_core::{Config, NewUser, UserPatch, WriteError, add_user, list_users, update_user};

use crate::{App, written};

pub(super) async fn list(State(app): State<App>) -> Response {
    let _guard = app.writer.lock().await;
    written(list_users(&app.root).map(Json), StatusCode::OK)
}

pub(super) async fn add(State(app): State<App>, Json(new): Json<NewUser>) -> Response {
    let _guard = app.writer.lock().await;
    written(add_user(&app.root, &new), StatusCode::CREATED)
}

#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum Change {
    Rename(Rename),
    Edit(UserPatch),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Rename {
    id: String,
}

pub(super) async fn update(
    State(app): State<App>,
    Path(id): Path<String>,
    Json(change): Json<Change>,
) -> Response {
    let _guard = app.writer.lock().await;
    let result = match change {
        Change::Rename(next) => Config::load(&app.root)
            .map_err(WriteError::File)
            .and_then(|config| config.rename_user(&app.root, &id, &next.id)),
        Change::Edit(patch) => update_user(&app.root, &id, &patch),
    };
    written(result, StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub(super) struct Remove {
    #[serde(default)]
    clear: bool,
}

pub(super) async fn remove(
    State(app): State<App>,
    Path(id): Path<String>,
    Query(query): Query<Remove>,
) -> Response {
    let _guard = app.writer.lock().await;
    written(
        Config::load(&app.root)
            .map_err(WriteError::File)
            .and_then(|config| config.remove_user(&app.root, &id, query.clear)),
        StatusCode::NO_CONTENT,
    )
}

#[cfg(test)]
mod tests {
    use std::{fs, path::PathBuf};

    use axum::{
        Router,
        body::{Body, to_bytes},
        extract::Request,
        http::{Method, header},
    };
    use serde_json::{Value, json};
    use tower::ServiceExt;

    use super::*;
    use crate::router;

    struct Repo(PathBuf);

    impl Drop for Repo {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    async fn request(
        app: &Router,
        method: Method,
        path: &str,
        body: Option<Value>,
    ) -> (StatusCode, String) {
        let request = Request::builder()
            .method(method)
            .uri(path)
            .header(header::HOST, "127.0.0.1:4280")
            .header(header::ORIGIN, "http://127.0.0.1:4280")
            .header(header::CONTENT_TYPE, "application/json")
            .body(body.map_or_else(Body::empty, |json| Body::from(json.to_string())))
            .unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, String::from_utf8(bytes.to_vec()).unwrap())
    }

    #[tokio::test]
    async fn people_endpoints_update_assignments_and_honor_read_only() {
        let root = Repo(
            std::env::temp_dir().join(format!("tasklode-server-people-{}", std::process::id())),
        );
        fs::create_dir(&root.0).unwrap();
        fs::create_dir(root.0.join(".tasklode")).unwrap();
        fs::create_dir(root.0.join("tasks")).unwrap();
        fs::write(
            root.0.join(".tasklode/config.yml"),
            "statuses: [todo]\nboards: [{id: main, path: tasks}]\n",
        )
        .unwrap();
        let task = "---\ntype: task\nid: TL-1\ntitle: Sample\ntask_status: todo\nassignees: [\"@sample\"]\ncreated: 2026-01-01\narchived: true\n---\n\nKeep this.";
        let task_path = root.0.join("tasks/TL-1.md");
        fs::write(&task_path, task).unwrap();

        let app = router(root.0.clone(), 4280, false);
        let post = Some(json!({"id": "@sample", "kind": "human"}));
        assert_eq!(
            request(&app, Method::POST, "/api/users", post.clone())
                .await
                .0,
            StatusCode::CREATED
        );
        let (status, json) = request(&app, Method::GET, "/api/users", None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            serde_json::from_str::<Value>(&json).unwrap(),
            json!([{"id": "@sample", "kind": "human", "name": null, "task_count": 1}])
        );

        let read_only = router(root.0.clone(), 4280, true);
        let edit = Some(json!({"kind": "agent", "name": "Sample"}));
        assert_eq!(
            request(&read_only, Method::GET, "/api/users", None).await.0,
            StatusCode::OK
        );
        for (method, url, body) in [
            (Method::POST, "/api/users", post),
            (Method::PATCH, "/api/users/%40sample", edit.clone()),
            (Method::DELETE, "/api/users/%40sample?clear=true", None),
        ] {
            assert_eq!(
                request(&read_only, method, url, body).await.0,
                StatusCode::FORBIDDEN
            );
        }

        assert_eq!(
            request(&app, Method::PATCH, "/api/users/%40sample", edit)
                .await
                .0,
            StatusCode::NO_CONTENT
        );
        assert_eq!(
            request(
                &app,
                Method::PATCH,
                "/api/users/%40sample",
                Some(json!({"id": "@changed"}))
            )
            .await
            .0,
            StatusCode::NO_CONTENT
        );
        assert_eq!(
            fs::read_to_string(&task_path).unwrap(),
            task.replace("@sample", "@changed")
        );
        assert_eq!(
            request(&app, Method::DELETE, "/api/users/%40changed", None)
                .await
                .0,
            StatusCode::CONFLICT
        );
        assert_eq!(
            request(
                &app,
                Method::DELETE,
                "/api/users/%40changed?clear=true",
                None
            )
            .await
            .0,
            StatusCode::NO_CONTENT
        );
        assert_eq!(
            fs::read_to_string(task_path).unwrap(),
            task.replace("[\"@sample\"]", "[]")
        );
    }
}
