use std::path::PathBuf;
use std::sync::Arc;

use axum::Json;
use axum::extract::{Request, State};
use axum::http::{HeaderName, Method, StatusCode, header, uri::Authority};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use tasklode_core::repositories::{self, valid_dns_label};
use tokio::sync::Mutex;

use crate::{App, Config, git};

pub enum Repositories {
    Single(Arc<PathBuf>),
    All(PathBuf),
}

#[derive(Clone)]
pub(super) struct Access {
    pub(super) repos: Arc<Repositories>,
    port: u16,
    read_only: bool,
    pub(super) writer: Arc<Mutex<()>>,
    pub(super) repairs: Arc<crate::renumber::Repairs>,
}

impl Access {
    pub(super) fn new(repos: Repositories, port: u16, read_only: bool) -> Self {
        Self {
            repos: Arc::new(repos),
            port,
            read_only,
            // shortcut: serialize writes across local repositories, use separate locks if writes contend.
            writer: Arc::default(),
            repairs: Arc::default(),
        }
    }
}

pub(super) async fn local_host_only(
    State(access): State<Access>,
    mut req: Request,
    next: Next,
) -> Response {
    let Some(host) =
        single_header(&req, header::HOST).and_then(|host| local_authority(host, access.port))
    else {
        return (StatusCode::FORBIDDEN, "unexpected Host header").into_response();
    };
    let reads = [Method::GET, Method::HEAD].contains(req.method());
    if !reads {
        let origin =
            single_header(&req, header::ORIGIN).and_then(|origin| origin.strip_prefix("http://"));
        // A different localhost subdomain is a different browser origin.
        if !origin.is_some_and(|origin| origin.eq_ignore_ascii_case(host.as_str())) {
            return (
                StatusCode::FORBIDDEN,
                "changes must come from the Tasklode page",
            )
                .into_response();
        }
        if access.read_only {
            return (
                StatusCode::FORBIDDEN,
                "the board is read-only (tasklode serve --read-only)",
            )
                .into_response();
        }
    }
    let path = req.uri().path();
    let catalog = path == "/api/repositories" && reads;
    let root = match access.repos.as_ref() {
        Repositories::Single(root) if !catalog => root.clone(),
        Repositories::Single(_) => return Json(serde_json::Value::Null).into_response(),
        Repositories::All(file) => {
            let hostname = host.host().to_ascii_lowercase();
            let pinned = hostname.strip_suffix(".tasklode.localhost");
            let api = path.starts_with("/api/");
            if !api && pinned.is_none() {
                return next.run(req).await;
            }
            if catalog && req.method() == Method::HEAD && pinned.is_none() {
                return ([("x-tasklode-service", "all")], ()).into_response();
            }
            // shortcut: read the small list per API request, cache it if it becomes large.
            let repos = match repositories::load(file) {
                Ok(repos) => repos,
                Err(e) => {
                    return (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response();
                }
            };
            if pinned.is_some_and(|slug| !repos.iter().any(|repo| repo.slug == slug)) {
                return (StatusCode::NOT_FOUND, "repository not found").into_response();
            }
            if catalog {
                if let Some(slug) = pinned {
                    if let Some(repo) = repos.iter().find(|repo| repo.slug == slug)
                        && let Some(warning) = repo.warning()
                    {
                        return Json(serde_json::json!({
                            "repos": [unavailable_repository(repo, warning)],
                            "pinned": slug,
                        }))
                        .into_response();
                    }
                    return Json(serde_json::json!({ "repos": [], "pinned": slug }))
                        .into_response();
                }
                return repository_list(repos).await;
            }
            if !api {
                return next.run(req).await;
            }
            let header = HeaderName::from_static("x-tasklode-repository");
            let selected = if req.headers().contains_key(&header) {
                let Some(slug) = single_header(&req, header) else {
                    return (StatusCode::BAD_REQUEST, "invalid repository selection")
                        .into_response();
                };
                if pinned.is_some_and(|pinned| pinned != slug) {
                    return (StatusCode::FORBIDDEN, "repository does not match Host")
                        .into_response();
                }
                Some(slug)
            } else {
                pinned
            };
            let repo = match selected {
                Some(slug) => repos.into_iter().find(|repo| repo.slug == slug),
                None if reads => repos.into_iter().find(|repo| repo.warning().is_none()),
                None => return (StatusCode::BAD_REQUEST, "select a repository").into_response(),
            };
            let Some(repo) = repo else {
                return (StatusCode::NOT_FOUND, "repository not found").into_response();
            };
            if let Some(warning) = repo.warning() {
                return (StatusCode::GONE, warning).into_response();
            }
            Arc::new(repo.path)
        }
    };
    req.extensions_mut().insert(App {
        root,
        read_only: access.read_only,
        writer: access.writer,
        repairs: access.repairs,
    });
    next.run(req).await
}

fn single_header(req: &Request, name: HeaderName) -> Option<&str> {
    let headers = req.headers().get_all(name);
    let mut values = headers.iter();
    let value = values.next()?.to_str().ok()?;
    values.next().is_none().then_some(value)
}

// Only loopback names and the port we are actually listening on are accepted.
fn local_authority(raw: &str, port: u16) -> Option<Authority> {
    let authority = raw.parse::<Authority>().ok()?;
    let advertised_port = if raw == authority.host() {
        80
    } else {
        authority.port_u16()?
    };
    if raw.contains('@') || advertised_port != port {
        return None;
    }
    let name = authority.host().to_ascii_lowercase();
    (name == "127.0.0.1"
        || name == "localhost"
        || (name.len() <= 253
            && name.ends_with(".localhost")
            && name.split('.').all(valid_dns_label)))
    .then_some(authority)
}

fn unavailable_repository(repo: &repositories::Repository, warning: &str) -> serde_json::Value {
    serde_json::json!({
        "slug": repo.slug, "name": repo.slug, "path": repo.path, "warning": warning
    })
}

async fn repository_list(repos: Vec<repositories::Repository>) -> Response {
    let named = tokio::task::spawn_blocking(move || {
        repos
            .into_iter()
            .map(|repo| {
                if let Some(warning) = repo.warning() {
                    return unavailable_repository(&repo, warning);
                }
                let config_name = Config::load(&repo.path).ok().and_then(|config| config.name);
                let name =
                    git::project_name(&repo.path, config_name).unwrap_or_else(|| repo.slug.clone());
                serde_json::json!({ "slug": repo.slug, "name": name })
            })
            .collect::<Vec<_>>()
    })
    .await;
    match named {
        Ok(repos) => Json(serde_json::json!({ "repos": repos, "pinned": null })).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}
