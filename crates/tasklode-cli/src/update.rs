use std::cmp::Ordering;
use std::error::Error;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::output::emit;

const API: &str = "https://api.github.com/repos/FTarkowski/tasklode/releases";
const RELEASES: &str = "https://github.com/FTarkowski/tasklode/releases";
const CURRENT: &str = env!("CARGO_PKG_VERSION");
type Result<T> = std::result::Result<T, Box<dyn Error>>;

pub fn run(check: bool, version: Option<String>, no_restart: bool, json: bool) -> Result<()> {
    let (archive, member) = asset(env!("TASKLODE_TARGET"))
        .ok_or_else(|| format!("no release archive for target {}", env!("TASKLODE_TARGET")))?;
    let pin = version.or_else(|| {
        std::env::var("TASKLODE_VERSION")
            .ok()
            .filter(|v| !v.is_empty())
    });
    let tag = release_tag(pin.as_deref())?;
    let order =
        compare_versions(&tag, CURRENT).ok_or_else(|| format!("invalid release version: {tag}"))?;
    let change = order == Ordering::Greater
        || pin.is_some() && tag.strip_prefix('v').unwrap_or(&tag) != CURRENT;
    let updated = change && !check;
    let notes = format!("{RELEASES}/tag/{tag}");
    if updated {
        install(&tag, &archive, &member)?;
        if !no_restart && let Some(message) = crate::service::restart_after_update(&tag) {
            if json {
                eprintln!("{message}");
            } else {
                emit(message)?;
            }
        }
    }

    if json {
        emit(json!({
            "current": CURRENT, "release": tag, "update_available": change,
            "updated": updated, "release_notes": notes
        }))?;
    } else {
        if updated {
            emit(format!("Updated Tasklode: {CURRENT} -> {tag}"))?;
        } else if change {
            emit(format!("Tasklode release available: {CURRENT} -> {tag}"))?;
        } else {
            emit(format!(
                "Tasklode {CURRENT} is up to date (selected release: {tag})"
            ))?;
        }
        emit(format!("Release notes: {notes}"))?;
    }
    Ok(())
}

fn release_tag(pin: Option<&str>) -> Result<String> {
    let url = match pin {
        Some(tag) if parse_version(tag).is_some() => format!("{API}/tags/{tag}"),
        Some(tag) => return Err(format!("invalid release tag: {tag}").into()),
        None => API.to_owned(),
    };
    let output = curl(&url)
        .args(["--header", "Accept: application/vnd.github+json"])
        .output()
        .map_err(|e| format!("could not run curl: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "could not get release information: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )
        .into());
    }
    let response: Value = serde_json::from_slice(&output.stdout)?;
    let release = if let Some(tag) = pin {
        (response["draft"].as_bool() == Some(false) && response["tag_name"].as_str() == Some(tag))
            .then_some(&response)
    } else {
        response.as_array().and_then(|releases| {
            releases
                .iter()
                .find(|release| release["draft"].as_bool() == Some(false))
        })
    };
    release
        .and_then(|release| release["tag_name"].as_str())
        .map(str::to_owned)
        .ok_or_else(|| "no published Tasklode release found".into())
}

fn asset(target: &str) -> Option<(String, String)> {
    let (extension, executable) = match target {
        "x86_64-unknown-linux-gnu" | "x86_64-apple-darwin" | "aarch64-apple-darwin" => {
            ("tar.gz", "tasklode")
        }
        "x86_64-pc-windows-msvc" => ("zip", "tasklode.exe"),
        _ => return None,
    };
    let folder = format!("tasklode-{target}");
    Some((
        format!("{folder}.{extension}"),
        format!("{folder}/{executable}"),
    ))
}

fn parse_version(tag: &str) -> Option<([u64; 3], Option<&str>)> {
    let version = tag.strip_prefix('v').unwrap_or(tag);
    let valid_ids = |ids: &str, prerelease: bool| {
        ids.split('.').all(|id| {
            !id.is_empty()
                && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                && !(prerelease && id.len() > 1 && id.starts_with('0') && numeric(id))
        })
    };
    let version = match version.split_once('+') {
        Some((version, build)) if valid_ids(build, false) => version,
        Some(_) => return None,
        None => version,
    };
    let (core, pre) = match version.split_once('-') {
        Some((core, pre)) if valid_ids(pre, true) => (core, Some(pre)),
        Some(_) => return None,
        None => (version, None),
    };
    let mut parts = core.split('.');
    let mut numbers = [0; 3];
    for number in &mut numbers {
        let part = parts.next()?;
        if !numeric(part) || part.len() > 1 && part.starts_with('0') {
            return None;
        }
        *number = part.parse().ok()?;
    }
    parts.next().is_none().then_some((numbers, pre))
}

fn numeric(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

fn compare_versions(left: &str, right: &str) -> Option<Ordering> {
    let (left, left_pre) = parse_version(left)?;
    let (right, right_pre) = parse_version(right)?;
    Some(left.cmp(&right).then_with(|| {
        match (left_pre, right_pre) {
            (Some(left), Some(right)) => left
                .split('.')
                .map(prerelease_id)
                .cmp(right.split('.').map(prerelease_id)),
            _ => right_pre.is_some().cmp(&left_pre.is_some()),
        }
    }))
}

fn prerelease_id(id: &str) -> (bool, usize, &str) {
    if numeric(id) {
        (false, id.len(), id)
    } else {
        (true, 0, id)
    }
}

fn system_command(name: &str) -> Command {
    #[cfg(windows)]
    {
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
        Command::new(
            PathBuf::from(root)
                .join("System32")
                .join(format!("{name}.exe")),
        )
    }
    #[cfg(not(windows))]
    Command::new(name)
}

fn curl(url: &str) -> Command {
    let mut command = system_command("curl");
    command.args([
        "-q",
        "--fail",
        "--silent",
        "--show-error",
        "--location",
        "--globoff",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--connect-timeout",
        "15",
        "--max-time",
        "180",
        "--user-agent",
        "tasklode",
        url,
    ]);
    command
}

fn download(url: &str, path: &Path) -> Result<()> {
    let output = curl(url)
        .stdout(Stdio::from(File::create(path)?))
        .output()
        .map_err(|e| format!("could not run curl: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "could not download {url}: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )
        .into());
    }
    Ok(())
}

fn verify(archive: &Path, name: &str, checksums: &str) -> Result<()> {
    let mut matches = checksums.lines().filter_map(|line| {
        let mut fields = line.split_ascii_whitespace();
        let hash = fields.next()?;
        let file = fields.next()?;
        (file.strip_prefix('*').unwrap_or(file) == name && fields.next().is_none()).then_some(hash)
    });
    let expected = matches
        .next()
        .ok_or_else(|| format!("SHA256SUMS has no entry for {name}"))?;
    if matches.next().is_some()
        || expected.len() != 64
        || !expected.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(format!("invalid SHA256SUMS entry for {name}").into());
    }

    let mut hash = Sha256::new();
    let mut file = File::open(archive)?;
    let mut buffer = [0; 64 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hash.update(&buffer[..read]);
    }
    let actual = hash
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    if !expected.eq_ignore_ascii_case(&actual) {
        return Err(format!("SHA-256 mismatch for {name}").into());
    }
    Ok(())
}

fn install(tag: &str, archive: &str, member: &str) -> Result<()> {
    let exe = fs::canonicalize(std::env::current_exe()?)?;
    let parent = exe
        .parent()
        .ok_or("could not locate the executable folder")?;
    let temp = Staging::new(parent)?;
    let archive_path = temp.0.join(archive);
    let checksums = temp.0.join("SHA256SUMS");
    let base = format!("{RELEASES}/download/{tag}");
    download(&format!("{base}/{archive}"), &archive_path)?;
    download(&format!("{base}/SHA256SUMS"), &checksums)?;
    verify(&archive_path, archive, &fs::read_to_string(checksums)?)?;

    let staged = temp.0.join("tasklode.new");
    extract(&archive_path, member, &staged)?;
    replace(&staged, &exe)?;
    Ok(())
}

fn extract(archive: &Path, member: &str, staged: &Path) -> Result<()> {
    let flags = if cfg!(windows) { "-xOf" } else { "-xOzf" };
    let file = File::create(staged)?;
    // Stream only the executable out of the archive.
    let output = system_command("tar")
        .args([flags, "-", member])
        .stdin(Stdio::from(File::open(archive)?))
        .stdout(Stdio::from(file.try_clone()?))
        .output()
        .map_err(|e| format!("could not run tar: {e}"))?;
    if !output.status.success() || file.metadata()?.len() == 0 {
        return Err(format!(
            "could not extract {member}: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )
        .into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(fs::Permissions::from_mode(0o755))?;
    }
    file.sync_all()?;
    Ok(())
}

fn replace(staged: &Path, exe: &Path) -> Result<()> {
    let rename = |from: &Path, to: &Path| {
        fs::rename(from, to).map_err(|e| {
            format!(
                "could not rename {} to {}: {e}",
                from.display(),
                to.display()
            )
        })
    };
    #[cfg(windows)]
    {
        // Windows keeps the previous executable mapped until its processes exit.
        let backup = exe.with_extension("exe.old");
        match fs::remove_file(&backup) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("could not remove {}: {e}", backup.display()).into()),
        }
        rename(exe, &backup)?;
        if let Err(e) = rename(staged, exe) {
            rename(&backup, exe).map_err(|rollback| format!("{e}; rollback failed: {rollback}"))?;
            return Err(e.into());
        }
    }
    #[cfg(not(windows))]
    rename(staged, exe)?;
    Ok(())
}

struct Staging(PathBuf);

impl Staging {
    fn new(parent: &Path) -> io::Result<Self> {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path = parent.join(format!(".tasklode-update-{}-{stamp}", std::process::id()));
        #[cfg(unix)]
        let result = {
            use std::os::unix::fs::DirBuilderExt;
            fs::DirBuilder::new().mode(0o700).create(&path)
        };
        #[cfg(not(unix))]
        let result = fs::create_dir(&path);
        result.map_err(|e| {
            io::Error::new(
                e.kind(),
                format!("could not create {}: {e}", path.display()),
            )
        })?;
        Ok(Self(path))
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_release_versions() {
        for (newer, older) in [
            ("v0.0.10", "0.0.9"),
            ("1.0.0", "1.0.0-rc.2"),
            ("1.0.0-rc.10", "1.0.0-rc.2"),
            ("1.0.0-rc", "1.0.0-2"),
            ("1.0.0-rc.1", "1.0.0-rc"),
        ] {
            assert_eq!(compare_versions(newer, older), Some(Ordering::Greater));
            assert_eq!(compare_versions(older, newer), Some(Ordering::Less));
        }
        assert_eq!(
            compare_versions("v0.0.4+release", "0.0.4"),
            Some(Ordering::Equal)
        );
        for invalid in ["1.0", "v1.0.0+", "1.0.0-01", "v1.0.0/other", "1.0.0?x"] {
            assert_eq!(compare_versions(invalid, CURRENT), None);
        }
    }

    #[test]
    fn selects_release_archive_and_member() {
        for target in [
            "x86_64-unknown-linux-gnu",
            "x86_64-apple-darwin",
            "aarch64-apple-darwin",
        ] {
            assert_eq!(
                asset(target),
                Some((
                    format!("tasklode-{target}.tar.gz"),
                    format!("tasklode-{target}/tasklode")
                )),
            );
        }
        assert_eq!(
            asset("x86_64-pc-windows-msvc"),
            Some((
                "tasklode-x86_64-pc-windows-msvc.zip".into(),
                "tasklode-x86_64-pc-windows-msvc/tasklode.exe".into()
            )),
        );
        assert_eq!(asset("aarch64-unknown-linux-gnu"), None);
    }

    #[cfg(unix)]
    #[test]
    fn extracts_the_binary_from_a_compressed_archive() {
        let temp = Staging::new(&std::env::temp_dir()).unwrap();
        let folder = "tasklode-test-target";
        fs::create_dir(temp.0.join(folder)).unwrap();
        let member = format!("{folder}/tasklode");
        fs::write(temp.0.join(&member), b"binary bytes").unwrap();
        fs::write(temp.0.join(folder).join("README.md"), b"readme").unwrap();
        assert!(
            system_command("tar")
                .current_dir(&temp.0)
                .args(["-czf", "release.tar.gz", folder])
                .status()
                .unwrap()
                .success()
        );
        let staged = temp.0.join("staged");
        extract(&temp.0.join("release.tar.gz"), &member, &staged).unwrap();
        assert_eq!(fs::read(staged).unwrap(), b"binary bytes");
    }
}
