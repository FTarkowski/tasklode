use std::io;
use std::path::PathBuf;

use serde_json::json;
use tasklode_core::{Config, WriteError, repositories};

use crate::output::{emit, single_line};
use crate::{boards, service};

pub fn run(root: Option<PathBuf>, json: bool) -> Result<(), WriteError> {
    let start = root
        .map(Ok)
        .unwrap_or_else(std::env::current_dir)
        .map_err(|error| WriteError::File(error.to_string()))?;
    let canonical = match start.canonicalize() {
        Ok(path) => Some(path),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(WriteError::File(format!("{}: {error}", start.display()))),
    };
    let root = canonical.as_deref().and_then(repositories::discover);
    let status =
        service::Status::read().map_err(|error| WriteError::File(format!("service: {error}")))?;
    let port = service::DEFAULT_PORT;
    let url = service::url(port);
    let version = env!("CARGO_PKG_VERSION");
    let board_url = root.and_then(|root| {
        status
            .repositories
            .iter()
            .find(|repo| repo.path == root)
            .map(service::repository_url)
            // shortcut: use the default serve URL, add discovery if custom serve ports are tracked.
            .or_else(|| (!status.running).then(|| url.clone()))
    });
    let config = root
        .map(Config::load)
        .transpose()
        .map_err(WriteError::File)?;
    let rows = root
        .zip(config.as_ref())
        .map(|(root, config)| boards::summaries(root, config));

    if json {
        let repositories: Vec<_> = status
            .repositories
            .iter()
            .map(|repo| {
                json!({
                    "slug": repo.slug,
                    "path": repo.path,
                    "url": service::repository_url(repo),
                    "warning": repo.warning(),
                })
            })
            .collect();
        return emit(json!({
            "version": version,
            "service": {
                "installed": status.installed,
                "running": status.running,
                "port": port,
                "url": url,
                "repositories": repositories,
            },
            "repository": root.zip(rows.as_deref()).map(|(root, rows)| json!({
                "root": root,
                "url": board_url,
                "boards": boards::summaries_json(rows),
            })),
        }));
    }

    emit(format!("Tasklode {version}"))?;
    let installed = if status.installed {
        "installed"
    } else {
        "not installed"
    };
    let running = if status.running {
        "running"
    } else {
        "not running"
    };
    emit(format!(
        "Service: {installed}, {running} on port {port} ({url})"
    ))?;
    if status.repositories.is_empty() {
        emit("No repositories registered.")?;
    }
    for repo in &status.repositories {
        let warning = repo
            .warning()
            .map(|message| format!(" ({message}. {})", service::REMOVE_REPOSITORY_HINT))
            .unwrap_or_default();
        emit(single_line(&format!(
            "  {}  {}{warning}",
            service::repository_url(repo),
            repo.path.display()
        )))?;
    }
    if let Some((root, rows)) = root.zip(rows.as_deref()) {
        emit(single_line(&format!("Repository: {}", root.display())))?;
        if let Some(board_url) = board_url {
            emit(format!("Board URL: {board_url}"))?;
        } else {
            emit("Board URL: run `tasklode serve` to see the address.")?;
        }
        boards::print_summaries(rows)?;
    } else {
        emit("Outside a Tasklode repository. Run `tasklode` to set up or `cd` into a repository.")?;
    }
    Ok(())
}
