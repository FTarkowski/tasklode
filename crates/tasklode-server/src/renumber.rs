use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tasklode_core::{Config, Renumbered, board_fingerprint, repositories};
use tokio::sync::Mutex;

use crate::routing::Repositories;

pub(super) const INTERVAL: Duration = Duration::from_millis(500);
const DEADLINE_INTERVAL: Duration = Duration::from_secs(60);

#[derive(Default)]
pub(super) struct Repairs(Mutex<HashMap<PathBuf, Arc<Mutex<Scan>>>>);

#[derive(Default)]
struct Scan {
    fingerprint: String,
    latest: Option<(Instant, String)>,
    notice: Option<(Instant, Vec<Renumbered>)>,
    deadlines_checked_at: Option<Instant>,
    warnings: Vec<tasklode_core::LinkProblem>,
    warning_revision: u64,
}

impl Repairs {
    pub(super) async fn warnings(&self, root: &Path) -> Vec<tasklode_core::LinkProblem> {
        let state = self.0.lock().await.get(root).cloned();
        match state {
            Some(scan) => scan.lock().await.warnings.clone(),
            None => Vec::new(),
        }
    }

    pub(super) async fn scan(
        &self,
        root: &Path,
        writer: &Arc<Mutex<()>>,
        read_only: bool,
    ) -> Result<(String, Vec<Renumbered>), tokio::task::JoinError> {
        let state = self
            .0
            .lock()
            .await
            .entry(root.to_path_buf())
            .or_default()
            .clone();
        // Serialize only scans of this repository, including the first fingerprint.
        let mut scan = state.lock().await;
        if let Some((at, current)) = &scan.latest
            && at.elapsed() < INTERVAL
        {
            return Ok((current.clone(), scan.notices()));
        }
        let path = root.to_path_buf();
        let fingerprint = tokio::task::spawn_blocking(move || board_fingerprint(&path)).await?;
        if read_only {
            scan.latest = Some((Instant::now(), fingerprint.clone()));
            return Ok((fingerprint, Vec::new()));
        }
        let mut current = fingerprint.clone();
        let changed = scan.fingerprint != fingerprint;
        if changed {
            let guard = writer.clone().lock_owned().await;
            let path = root.to_path_buf();
            let (after, result) = tokio::task::spawn_blocking(move || {
                let _guard = guard;
                let result = Config::load(&path)
                    .ok()
                    .map(|config| config.renumber(&path, false));
                let after = result
                    .as_ref()
                    .is_some_and(|result| result.as_ref().is_ok_and(|changes| !changes.is_empty()))
                    .then(|| board_fingerprint(&path));
                (after, result)
            })
            .await?;
            let retry = matches!(result, Some(Err(tasklode_core::WriteError::Busy(_))));
            match result {
                Some(Ok(changes)) if !changes.is_empty() => {
                    scan.notice = Some((Instant::now(), changes));
                }
                Some(Err(error)) if !retry => {
                    eprintln!(
                        "{}: could not repair duplicate task IDs: {error}",
                        root.display()
                    );
                }
                _ => {}
            }
            // Keep the pre-scan value so a concurrent edit triggers another scan.
            if !retry {
                scan.fingerprint = fingerprint;
            }
            if let Some(after) = after {
                current = after;
            }
        }
        let check_deadlines = scan
            .deadlines_checked_at
            .is_none_or(|at| at.elapsed() >= DEADLINE_INTERVAL)
            || changed;
        if check_deadlines {
            let guard = writer.clone().lock_owned().await;
            let path = root.to_path_buf();
            let (after, warnings) = tokio::task::spawn_blocking(move || {
                let _guard = guard;
                let Ok(config) = Config::load(&path) else {
                    return (None, Vec::new());
                };
                let (moved, warnings) = config.run_scheduled_moves(&path);
                let archived = match config.auto_archive(&path) {
                    Ok(archived) => !archived.is_empty(),
                    Err(error) => {
                        eprintln!("{}: could not auto-archive tasks: {error}", path.display());
                        false
                    }
                };
                (
                    (moved || archived).then(|| board_fingerprint(&path)),
                    warnings,
                )
            })
            .await?;
            if scan.warnings != warnings {
                scan.warning_revision += 1;
                scan.warnings = warnings;
            }
            scan.deadlines_checked_at = Some(Instant::now());
            if let Some(after) = after {
                scan.fingerprint.clone_from(&after);
                current = after;
            }
        }
        // A refusal changes diagnostics without changing any file. Wake long polls too.
        if !scan.warnings.is_empty() {
            current.push_str(&format!("-{}", scan.warning_revision));
        }
        scan.latest = Some((Instant::now(), current.clone()));
        Ok((current, scan.notices()))
    }

    pub(super) async fn watch(&self, repos: &Repositories, writer: &Arc<Mutex<()>>) {
        loop {
            let roots = match repos {
                Repositories::Single(root) => vec![root.as_ref().clone()],
                Repositories::All(file) => repositories::load(file)
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|repo| repo.warning().is_none())
                    .map(|repo| repo.path)
                    .collect(),
            };
            for root in &roots {
                let _ = self.scan(root, writer, false).await;
            }
            self.0.lock().await.retain(|root, _| roots.contains(root));
            tokio::time::sleep(INTERVAL).await;
        }
    }
}

impl Scan {
    fn notices(&self) -> Vec<Renumbered> {
        self.notice
            .as_ref()
            .filter(|(at, _)| at.elapsed() < Duration::from_secs(10))
            .map_or_else(Vec::new, |(_, changes)| changes.clone())
    }
}
