use axum::Json;
use axum::extract::{Extension, Path, Query};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use tasklode_core::{
    Config, NewUser, UserImportSelection, UserPatch, WriteError, add_user, import_users,
    list_users, plan_user_import, update_user,
};

use crate::{App, written};

pub(super) async fn list(Extension(app): Extension<App>) -> Response {
    let _guard = app.writer.lock().await;
    written(list_users(&app.root).map(Json), StatusCode::OK)
}

pub(super) async fn add(Extension(app): Extension<App>, Json(new): Json<NewUser>) -> Response {
    let _guard = app.writer.lock().await;
    written(add_user(&app.root, &new), StatusCode::CREATED)
}

pub(super) async fn import_plan(Extension(app): Extension<App>) -> Result<Response, Response> {
    let result = tokio::task::spawn_blocking(move || plan_user_import(&app.root))
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response())?;
    Ok(written(result.map(Json), StatusCode::OK))
}

pub(super) async fn import(
    Extension(app): Extension<App>,
    Json(selected): Json<Vec<UserImportSelection>>,
) -> Result<Response, Response> {
    let guard = app.writer.lock_owned().await;
    let result = tokio::task::spawn_blocking(move || {
        let _guard = guard;
        import_users(&app.root, selected)
    })
    .await
    .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response())?;
    Ok(written(result.map(|_| ()), StatusCode::NO_CONTENT))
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
    Extension(app): Extension<App>,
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
    Extension(app): Extension<App>,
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
    async fn resolves_me_from_git_before_the_browser_selection() {
        use std::{io::ErrorKind, process::Command};

        match Command::new("git").arg("--version").output() {
            Err(error) if error.kind() == ErrorKind::NotFound => {
                eprintln!("Skipping identity integration test: Git is not installed.");
                return;
            }
            result => assert!(result.unwrap().status.success()),
        }
        let root = Repo(
            std::env::temp_dir().join(format!("tasklode-server-identity-{}", std::process::id())),
        );
        fs::create_dir_all(root.0.join(".tasklode")).unwrap();
        fs::write(
            root.0.join(".tasklode/config.yml"),
            "statuses: [todo]\nboards: [{id: main, path: notes}]\n",
        )
        .unwrap();
        fs::write(root.0.join(".tasklode/users.yml"),
            "users:\n  - id: '@git'\n    kind: human\n    email: 'Sample@example.invalid'\n  - id: '@fallback'\n    kind: agent\n").unwrap();
        let git = |args: &[&str]| {
            let output = Command::new("git")
                .current_dir(&root.0)
                .args(args)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
        };
        git(&["init"]);
        git(&["config", "--local", "user.email", "sample@example.invalid"]);
        let app = router(root.0.clone(), 4280, false);
        let resolve = |path| request(&app, Method::GET, path, None);

        let (status, body) = resolve("/api/me?browser=%40fallback").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            serde_json::from_str::<Value>(&body).unwrap(),
            json!({"user":"@git","source":"git"})
        );
        let (status, _) = request(
            &app,
            Method::PUT,
            "/api/me/preferences?user=%40fallback&browser=%40fallback",
            Some(json!({"mode":"dark"})),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert!(!root.0.join(".tasklode/preferences").exists());

        git(&[
            "config",
            "--local",
            "user.email",
            "unmatched@example.invalid",
        ]);
        for (path, expected) in [
            (
                "/api/me?browser=%40fallback",
                json!({"user":"@fallback","source":"browser"}),
            ),
            (
                "/api/me?browser=%40missing",
                json!({"user":null,"source":null}),
            ),
            ("/api/me", json!({"user":null,"source":null})),
        ] {
            let (status, body) = resolve(path).await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(serde_json::from_str::<Value>(&body).unwrap(), expected);
        }

        let endpoint = "/api/me/preferences?browser=%40fallback&user=%40fallback";
        for patch in [
            json!({"theme":"broken"}),
            json!({"mode":null}),
            json!({"language":"pl"}),
            json!({"reduce_motion":"false"}),
            json!({"show_avatars":"false"}),
            json!({"default_view":{"main":"invalid"}}),
            json!({"home_board":false}),
            json!({"home_board":"missing"}),
            json!({"column_widths":{"tags":55}}),
            json!({"column_widths":{"title":100.5}}),
            json!({"column_widths":{"unknown":100}}),
            json!({"table_sort":{"main":"-unknown"}}),
            json!({"table_sort":{"main":2}}),
            json!({"card_fields":["id","id"]}),
            json!({"card_fields":null}),
            json!({"table_column_order":["updated_by"]}),
            json!({"task_id_display":"wide"}),
            json!({"unexpected":1}),
        ] {
            assert_eq!(
                request(&app, Method::PUT, endpoint, Some(patch)).await.0,
                StatusCode::BAD_REQUEST
            );
        }
        assert!(!root.0.join(".tasklode/preferences").exists());
        let patch = Some(json!({
            "theme":"github", "mode":"dark", "hidden_columns":{"main":["todo"]},
            "home_board":"main",
            "column_widths":{"title":240},
            "table_sort":{"main":"-due","other":null},
            "card_fields":["updated_by","id"],
            "table_column_order":["due","title","id"],
            "task_id_display":"full",
            "show_avatars": true,
        }));
        assert_eq!(
            request(&app, Method::PUT, endpoint, patch.clone()).await.0,
            StatusCode::OK
        );
        let (status, body) = resolve(endpoint).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            serde_json::from_str::<Value>(&body).unwrap(),
            patch.clone().unwrap()
        );
        assert_eq!(
            fs::read_to_string(root.0.join(".tasklode/preferences/fallback.yml")).unwrap(),
            "theme: github\nmode: dark\ntask_id_display: full\nshow_avatars: true\nhome_board: main\nhidden_columns: {main: [todo]}\ncard_fields: [updated_by, id]\ntable_column_order: [due, title, id]\ncolumn_widths: {title: 240}\ntable_sort: {main: \"-due\", other: null}\n"
        );
        let read_only = router(root.0.clone(), 4280, true);
        assert_eq!(
            request(&read_only, Method::PUT, endpoint, patch).await.0,
            StatusCode::FORBIDDEN
        );
    }

    #[tokio::test]
    async fn api_validates_task_actors_and_preserves_task_bytes_when_attributing() {
        let root = Repo(
            std::env::temp_dir().join(format!("tasklode-server-actors-{}", std::process::id())),
        );
        fs::create_dir_all(root.0.join(".tasklode")).unwrap();
        fs::create_dir(root.0.join("tasks")).unwrap();
        fs::write(
            root.0.join(".tasklode/config.yml"),
            "statuses: [todo, done]\nboards: [{id: main, path: tasks}]\n",
        )
        .unwrap();
        fs::write(
            root.0.join(".tasklode/users.yml"),
            "users: [{id: '@sample', kind: agent}]\n",
        )
        .unwrap();
        let app = router(root.0.clone(), 4280, false);
        let board = "/api/boards/main";
        let task = "---\r\ntype: task\r\nid: TL-1\r\ntitle: Sample\r\ntask_status: todo\r\ncreated: 2026-01-01\r\nupdated: 2026-01-01T00:00:00Z\r\nupdated_by: '@previous'\r\ncustom: {a: b} # keep\r\n---\r\n\r\nBody text  ";
        let path = root.0.join("tasks/TL-1.md");
        fs::write(&path, task).unwrap();

        let (_, detail) = request(&app, Method::GET, &format!("{board}/tasks/TL-1"), None).await;
        let version = serde_json::from_str::<Value>(&detail).unwrap()["version"].clone();
        for (method, route, body) in [
            (
                Method::POST,
                "tasks",
                Some(json!({"title":"New","status":"todo"})),
            ),
            (
                Method::PATCH,
                "tasks/TL-1",
                Some(json!({"version":version,"fields":{"title":"Edited"}})),
            ),
            (
                Method::POST,
                "tasks/TL-1/notes",
                Some(json!({"version":version,"text":"First note"})),
            ),
            (
                Method::POST,
                "tasks/TL-1/copy",
                Some(json!({"status":"done"})),
            ),
            (Method::POST, "tasks/TL-1/archive", None),
            (Method::POST, "tasks/TL-1/restore", None),
            (Method::POST, "columns/todo/archive", None),
            (
                Method::POST,
                "move",
                Some(json!({"id":"TL-1","status":"done"})),
            ),
        ] {
            let url = format!("{board}/{route}?as=%40unregistered");
            assert_eq!(
                request(&app, method, &url, body).await.0,
                StatusCode::BAD_REQUEST,
                "{route}"
            );
        }
        assert_eq!(fs::read_to_string(&path).unwrap(), task);
        let (status, updated) = request(
            &app,
            Method::PATCH,
            &format!("{board}/tasks/TL-1?as=%40sample"),
            Some(json!({"version":version,"fields":{"title":"Edited"}})),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let updated: Value = serde_json::from_str(&updated).unwrap();
        assert_eq!(updated["updated_by"], "@sample");
        let text = fs::read_to_string(&path).unwrap();
        let expected = task
            .replace("title: Sample", "title: Edited")
            .replace("'@previous'", "\"@sample\"");
        let timestamp = text
            .lines()
            .find(|line| line.starts_with("updated: "))
            .unwrap();
        assert_eq!(
            text,
            expected.replace("updated: 2026-01-01T00:00:00Z", timestamp)
        );
        let (status, note) = request(
            &app,
            Method::POST,
            &format!("{board}/tasks/TL-1/notes?as=%40sample"),
            Some(json!({"version":updated["version"],"text":"First note"})),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let note: Value = serde_json::from_str(&note).unwrap();
        assert!(
            note["body"]
                .as_str()
                .unwrap()
                .contains("@sample: First note")
        );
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
            (Method::POST, "/api/users/import", Some(json!([]))),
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
