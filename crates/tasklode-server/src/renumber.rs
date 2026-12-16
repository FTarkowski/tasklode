use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tasklode_core::{Config, Renumbered, board_fingerprint, repositories};
use tokio::sync::Mutex;

use crate::routing::Repositories;

pub(super) const INTERVAL: Duration = Duration::from_millis(500);

#[derive(Default)]
pub(super) struct Repairs(Mutex<HashMap<PathBuf, Scan>>);

#[derive(Default)]
struct Scan {
    fingerprint: String,
    notice: Option<(Instant, Vec<Renumbered>)>,
}

impl Repairs {
    pub(super) async fn scan(
        &self,
        root: &Path,
        writer: &Arc<Mutex<()>>,
    ) -> Result<(String, Vec<Renumbered>), tokio::task::JoinError> {
        let path = root.to_path_buf();
        let fingerprint = tokio::task::spawn_blocking(move || board_fingerprint(&path)).await?;
        let mut scans = self.0.lock().await;
        let scan = scans.entry(root.to_path_buf()).or_default();
        let mut current = fingerprint.clone();
        if scan.fingerprint != fingerprint {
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
        let changes = scan
            .notice
            .as_ref()
            .filter(|(at, _)| at.elapsed() < Duration::from_secs(10))
            .map_or_else(Vec::new, |(_, changes)| changes.clone());
        Ok((current, changes))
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
                let _ = self.scan(root, writer).await;
            }
            self.0.lock().await.retain(|root, _| roots.contains(root));
            tokio::time::sleep(INTERVAL).await;
        }
    }
}
