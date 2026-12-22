use std::env;
use std::ffi::OsStr;
use std::fs;
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use serde_json::json;
use tasklode_core::repositories;

use crate::output::{emit, single_line};

pub const DEFAULT_PORT: u16 = 4280;
pub const REMOVE_REPOSITORY_HINT: &str = "Remove it with `tasklode service remove PATH`.";

#[derive(clap::Subcommand)]
pub enum Service {
    /// Add a configured repository (default: discover from the current directory)
    Add { path: Option<PathBuf> },
    /// Remove a repository from the list (default: discover from the current directory)
    Remove { path: Option<PathBuf> },
    /// List configured repositories and their local addresses
    List,
    /// Register and start the current user's login service
    Install,
    /// Stop and unregister the current user's login service
    Uninstall,
    /// Report login registration, server availability, port and repositories
    Status,
}

pub fn url(port: u16) -> String {
    format!("http://tasklode.localhost:{port}/")
}

pub fn repository_url(repo: &repositories::Repository) -> String {
    format!("http://{}.tasklode.localhost:{DEFAULT_PORT}/", repo.slug)
}

pub struct Status {
    pub installed: bool,
    pub running: bool,
    pub repositories: Vec<repositories::Repository>,
}

impl Status {
    pub fn read() -> Result<Self, Box<dyn std::error::Error>> {
        Ok(Self {
            repositories: repositories::load(&repo_file()?)?,
            installed: platform::installed()?,
            running: is_serving(DEFAULT_PORT),
        })
    }
}

pub fn single_port(requested: Option<u16>) -> u16 {
    requested.unwrap_or_else(|| {
        if is_serving(DEFAULT_PORT) {
            0
        } else {
            DEFAULT_PORT
        }
    })
}

pub fn repo_file() -> io::Result<PathBuf> {
    Ok(config_dir()?.join("tasklode/repos.json"))
}

fn absolute_env(key: &str) -> Option<PathBuf> {
    env::var_os(key)
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
}

fn config_dir() -> io::Result<PathBuf> {
    #[cfg(target_os = "linux")]
    if let Some(dir) = absolute_env("XDG_CONFIG_HOME") {
        return Ok(dir);
    }
    #[cfg(windows)]
    return env_dir("APPDATA");
    #[cfg(target_os = "macos")]
    return Ok(env_dir("HOME")?.join("Library/Application Support"));
    #[cfg(not(any(windows, target_os = "macos")))]
    Ok(env_dir("HOME")?.join(".config"))
}

fn env_dir(key: &str) -> io::Result<PathBuf> {
    absolute_env(key)
        .ok_or_else(|| io::Error::other(format!("{key} must name an absolute directory")))
}

fn log_path() -> io::Result<PathBuf> {
    #[cfg(windows)]
    let dir = env_dir("LOCALAPPDATA")?.join("tasklode/Logs");
    #[cfg(target_os = "macos")]
    let dir = env_dir("HOME")?.join("Library/Logs/tasklode");
    #[cfg(not(any(windows, target_os = "macos")))]
    let dir = match absolute_env("XDG_STATE_HOME") {
        Some(dir) => dir,
        None => env_dir("HOME")?.join(".local/state"),
    }
    .join("tasklode");
    Ok(dir.join("service.log"))
}

pub fn run(
    action: Service,
    root: Option<PathBuf>,
    json: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    match action {
        Service::Add { path } => {
            let path = path.or(root).map(Ok).unwrap_or_else(env::current_dir)?;
            repositories::add(&repo_file()?, &path)?;
        }
        Service::Remove { path } => {
            let path = path.or(root).map(Ok).unwrap_or_else(env::current_dir)?;
            repositories::remove(&repo_file()?, &path)?;
        }
        Service::Install => {
            let current = root
                .map(Ok)
                .unwrap_or_else(env::current_dir)?
                .canonicalize()?;
            if let Some(repo) = repositories::discover(&current) {
                repositories::add(&repo_file()?, repo)?;
            } else {
                eprintln!(
                    "Warning: No repository was added. Run `cd your-repo && tasklode service install` or `tasklode service add PATH`."
                );
            }
            let log = log_path()?;
            fs::create_dir_all(log.parent().expect("log has a parent"))?;
            platform::install(&env::current_exe()?, &log)?;
            emit(format!("Login service installed. {}", url(DEFAULT_PORT)))?;
        }
        Service::Uninstall => {
            platform::uninstall()?;
            emit(
                "Login service removed. The repository list was kept. Run `tasklode service list` and `tasklode service remove PATH` for each entry to clear it.",
            )?;
        }
        Service::Status | Service::List => {
            let status = matches!(action, Service::Status);
            let repos = if status {
                let Status {
                    installed,
                    running,
                    repositories: repos,
                } = Status::read()?;
                let log = log_path()?;
                if json {
                    let warnings: Vec<_> = repos
                        .iter()
                        .filter_map(|repo| {
                            repo.warning()
                                .map(|message| json!({"slug": repo.slug, "message": message}))
                        })
                        .collect();
                    emit(
                        json!({ "installed": installed, "running": running, "port": DEFAULT_PORT,
                        "url": url(DEFAULT_PORT), "log": log, "repositories": repos, "warnings": warnings }),
                    )?;
                    return Ok(());
                }
                let autostart = if installed { "enabled" } else { "disabled" };
                let running = if running { "running" } else { "not running" };
                emit(format!(
                    "Tasklode {running} on port {DEFAULT_PORT} ({})",
                    url(DEFAULT_PORT)
                ))?;
                emit(format!("Start at login: {autostart}"))?;
                emit(single_line(&format!("Log: {}", log.display())))?;
                emit("Repositories:")?;
                repos
            } else {
                let repos = repositories::load(&repo_file()?)?;
                if json {
                    emit(json!(repos))?;
                    return Ok(());
                }
                repos
            };
            if repos.is_empty() {
                emit("No repositories registered.")?;
            }
            for repo in repos {
                emit(single_line(&format!(
                    "{}  {}",
                    repository_url(&repo),
                    repo.path.display()
                )))?;
                if status && let Some(warning) = repo.warning() {
                    emit(format!("  Warning: {warning}. {REMOVE_REPOSITORY_HINT}"))?;
                }
            }
        }
    }
    Ok(())
}

fn request(port: u16, method_path: &str) -> io::Result<String> {
    let timeout = Duration::from_millis(300);
    let mut stream =
        TcpStream::connect_timeout(&SocketAddr::from(([127, 0, 0, 1], port)), timeout)?;
    stream.set_read_timeout(Some(timeout))?;
    stream.set_write_timeout(Some(timeout))?;
    write!(
        stream,
        "{method_path} HTTP/1.1\r\nHost: tasklode.localhost:{port}\r\nConnection: close\r\n\r\n"
    )?;
    // Bound both time and size even if another local program owns this port.
    let deadline = Instant::now() + timeout;
    let mut response = Vec::new();
    let mut buffer = [0; 4096];
    while Instant::now() < deadline {
        let n = stream.read(&mut buffer)?;
        if n == 0 {
            return String::from_utf8(response).map_err(io::Error::other);
        }
        if response.len() + n > 16384 {
            break;
        }
        response.extend_from_slice(&buffer[..n]);
    }
    Err(io::Error::other("service response exceeded probe limits"))
}

fn is_serving(port: u16) -> bool {
    probe_service(port, request)
}

fn probe_service(port: u16, fetch: impl FnOnce(u16, &str) -> io::Result<String>) -> bool {
    fetch(port, "HEAD /api/repositories").is_ok_and(|response| {
        response.starts_with("HTTP/1.1 200 ")
            && response
                .lines()
                .take_while(|line| !line.is_empty())
                .any(|line| line.eq_ignore_ascii_case("x-tasklode-service: all"))
    })
}

fn about_matches(response: &str, version: &str) -> bool {
    let Some((headers, body)) = response.split_once("\r\n\r\n") else {
        return false;
    };
    headers.starts_with("HTTP/1.1 200 ")
        && serde_json::from_str::<serde_json::Value>(body)
            .is_ok_and(|about| about["version"] == version)
}

fn wait_for_version(version: &str, mut fetch: impl FnMut(u16, &str) -> io::Result<String>) -> bool {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if probe_service(DEFAULT_PORT, &mut fetch)
            && let Ok(response) = fetch(DEFAULT_PORT, "GET /api/about")
            && about_matches(&response, version)
        {
            return true;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    false
}

fn restart_hint(os: &str) -> &'static str {
    match os {
        "linux" => "systemctl --user restart tasklode.service",
        "macos" => "launchctl kickstart -k gui/$(id -u)/com.tasklode.service",
        "windows" => {
            r#"$task = "Tasklode-$([Security.Principal.WindowsIdentity]::GetCurrent().User.Value)"; schtasks.exe /End /TN $task; schtasks.exe /Run /TN $task"#
        }
        _ => "stop the old server, then run tasklode serve --all --no-open",
    }
}

pub fn restart_after_update(tag: &str) -> Option<String> {
    restart_message(
        tag,
        env::consts::OS,
        platform::restart_if_active(),
        |version| wait_for_version(version, request),
    )
}

fn restart_message(
    tag: &str,
    os: &str,
    restarted: io::Result<bool>,
    verify: impl FnOnce(&str) -> bool,
) -> Option<String> {
    let version = tag.strip_prefix('v').unwrap_or(tag);
    let reason = match restarted {
        Ok(false) => return None,
        Ok(true) if verify(version) => {
            return Some(format!("Restarted the Tasklode service: now {version}"));
        }
        Ok(true) => format!("Could not confirm Tasklode {version} at /api/about."),
        Err(error) => format!(
            "Could not check or restart the Tasklode service: {}",
            single_line(&error.to_string())
        ),
    };
    let shell = if os == "windows" {
        " in PowerShell"
    } else {
        ""
    };
    Some(format!(
        "{reason}\nRestart manually{shell}: {}",
        restart_hint(os)
    ))
}

fn write_definition(path: &Path, contents: impl AsRef<[u8]>) -> io::Result<()> {
    fs::create_dir_all(path.parent().expect("service definition has a parent"))?;
    fs::write(path, contents)
}

fn remove_definition(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

fn command(program: impl AsRef<OsStr>, args: &[&OsStr]) -> io::Result<()> {
    let output = Command::new(&program)
        .args(args)
        .output()
        .map_err(|error| {
            io::Error::other(format!("{}: {error}", program.as_ref().to_string_lossy()))
        })?;
    if output.status.success() {
        return Ok(());
    }
    Err(io::Error::other(format!(
        "{} {:?}: {}{}",
        program.as_ref().to_string_lossy(),
        args,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )))
}

fn path_text(path: &Path) -> io::Result<&str> {
    path.to_str()
        .filter(|text| !text.chars().any(char::is_control))
        .ok_or_else(|| io::Error::other(format!("unsupported service path: {}", path.display())))
}

#[cfg(any(test, target_os = "linux"))]
fn systemd_unit(exe: &Path, log: &Path, config: &Path) -> io::Result<String> {
    let quote = |value: &str| {
        value
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('%', "%%")
    };
    let exe = quote(path_text(exe)?);
    let config = quote(path_text(config)?);
    let log = path_text(log)?.replace('%', "%%");
    Ok(format!(
        "[Unit]\nDescription=Tasklode\n\n[Service]\nType=exec\n\
         ExecStart=:\"{exe}\" serve --all --no-open\nEnvironment=\"XDG_CONFIG_HOME={config}\"\n\
         StandardOutput=append:{log}\nStandardError=inherit\n\n[Install]\nWantedBy=default.target\n"
    ))
}

#[cfg(any(test, target_os = "macos", windows))]
fn xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(any(test, target_os = "macos"))]
const LABEL: &str = "com.tasklode.service";

#[cfg(any(test, target_os = "macos"))]
fn launch_agent(exe: &Path, log: &Path) -> io::Result<String> {
    let exe = xml(path_text(exe)?);
    let log = xml(path_text(log)?);
    Ok(format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n<dict>\n\
         <key>Label</key><string>{LABEL}</string>\n\
         <key>ProgramArguments</key><array><string>{exe}</string><string>serve</string><string>--all</string><string>--no-open</string></array>\n\
         <key>RunAtLoad</key><true/>\n\
         <key>StandardOutPath</key><string>{log}</string>\n\
         <key>StandardErrorPath</key><string>{log}</string>\n</dict>\n</plist>\n"
    ))
}

#[cfg(any(test, windows))]
fn scheduled_task(sid: &str, wscript: &Path, script: &Path) -> io::Result<String> {
    let sid = xml(sid);
    let wscript = xml(path_text(wscript)?);
    let script = xml(path_text(script)?);
    Ok(format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <Task version=\"1.2\" xmlns=\"http://schemas.microsoft.com/windows/2004/02/mit/task\">\n\
         <Triggers><LogonTrigger><UserId>{sid}</UserId></LogonTrigger></Triggers>\n\
         <Principals><Principal id=\"User\"><UserId>{sid}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>\n\
         <Settings><MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>\n\
         <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>\n\
         <ExecutionTimeLimit>PT0S</ExecutionTimeLimit></Settings>\n\
         <Actions Context=\"User\"><Exec><Command>{wscript}</Command><Arguments>//B //NoLogo &quot;{script}&quot;</Arguments></Exec></Actions>\n</Task>\n"
    ))
}

#[cfg(any(test, windows))]
fn windows_launcher(exe: &Path, log: &Path) -> io::Result<String> {
    let exe = path_text(exe)?.replace('"', "\"\"");
    let log = path_text(log)?.replace('"', "\"\"");
    Ok(format!(
        "Set shell = CreateObject(\"WScript.Shell\")\r\n\
         Set env = shell.Environment(\"Process\")\r\n\
         env(\"TASKLODE_SERVICE_EXE\") = \"{exe}\"\r\n\
         env(\"TASKLODE_SERVICE_LOG\") = \"{log}\"\r\n\
         WScript.Quit shell.Run(Chr(34) & \"%TASKLODE_SERVICE_EXE%\" & Chr(34) & \" serve --all --no-open\", 0, True)\r\n"
    ))
}

#[cfg(target_os = "linux")]
mod platform {
    use super::*;

    const UNIT: &str = "tasklode.service";

    fn definition() -> io::Result<PathBuf> {
        Ok(config_dir()?.join("systemd/user").join(UNIT))
    }

    pub(super) fn install(exe: &Path, log: &Path) -> io::Result<()> {
        let file = definition()?;
        write_definition(&file, systemd_unit(exe, log, &config_dir()?)?)?;
        command(
            "systemctl",
            &["--user".as_ref(), "enable".as_ref(), file.as_os_str()],
        )?;
        command(
            "systemctl",
            &["--user".as_ref(), "restart".as_ref(), UNIT.as_ref()],
        )
    }

    pub(super) fn uninstall() -> io::Result<()> {
        let file = definition()?;
        if !file.try_exists()? {
            return Ok(());
        }
        command(
            "systemctl",
            &[
                "--user".as_ref(),
                "disable".as_ref(),
                "--now".as_ref(),
                UNIT.as_ref(),
            ],
        )?;
        remove_definition(&file)?;
        command("systemctl", &["--user".as_ref(), "daemon-reload".as_ref()])
    }

    pub(super) fn restart_if_active() -> io::Result<bool> {
        if !definition()?.try_exists()? {
            return Ok(false);
        }
        let status = Command::new("systemctl")
            .args(["--user", "is-active", UNIT])
            .output()?;
        if status.status.code() == Some(3) {
            return Ok(false);
        }
        if !status.status.success() {
            return Err(io::Error::other("systemctl --user is-active failed"));
        }
        command(
            "systemctl",
            &["--user".as_ref(), "try-restart".as_ref(), UNIT.as_ref()],
        )?;
        Ok(true)
    }

    pub(super) fn installed() -> io::Result<bool> {
        if !definition()?.try_exists()? {
            return Ok(false);
        }
        let result = Command::new("systemctl")
            .args(["--user", "is-enabled", UNIT])
            .output()?;
        Ok(result.stdout.starts_with(b"enabled\n"))
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::*;

    fn definition() -> io::Result<PathBuf> {
        Ok(env_dir("HOME")?
            .join("Library/LaunchAgents")
            .join(format!("{LABEL}.plist")))
    }

    fn domain() -> String {
        // SAFETY: geteuid has no arguments or preconditions.
        format!("gui/{}", unsafe { libc::geteuid() })
    }

    fn bootout(domain: &str) -> io::Result<()> {
        let service = format!("{domain}/{LABEL}");
        let loaded = Command::new("launchctl")
            .args(["print", &service])
            .output()?
            .status
            .success();
        if loaded {
            command("launchctl", &["bootout".as_ref(), service.as_ref()])?;
        }
        Ok(())
    }

    pub(super) fn install(exe: &Path, log: &Path) -> io::Result<()> {
        let file = definition()?;
        let domain = domain();
        let plist = launch_agent(exe, log)?;
        bootout(&domain)?;
        write_definition(&file, plist)?;
        command(
            "launchctl",
            &["enable".as_ref(), format!("{domain}/{LABEL}").as_ref()],
        )?;
        command(
            "launchctl",
            &["bootstrap".as_ref(), domain.as_ref(), file.as_os_str()],
        )
    }

    pub(super) fn uninstall() -> io::Result<()> {
        bootout(&domain())?;
        remove_definition(&definition()?)
    }

    pub(super) fn restart_if_active() -> io::Result<bool> {
        if !installed()? {
            return Ok(false);
        }
        let service = format!("{}/{LABEL}", domain());
        let status = Command::new("launchctl")
            .args(["print", &service])
            .output()?;
        if !status.status.success() {
            return Err(io::Error::other("launchctl print failed"));
        }
        if !String::from_utf8_lossy(&status.stdout)
            .lines()
            .any(|line| line.trim() == "state = running")
        {
            return Ok(false);
        }
        command(
            "launchctl",
            &["kickstart".as_ref(), "-k".as_ref(), service.as_ref()],
        )?;
        Ok(true)
    }

    pub(super) fn installed() -> io::Result<bool> {
        definition()?.try_exists()
    }
}

#[cfg(windows)]
mod platform {
    use super::*;

    fn system(program: &str) -> io::Result<PathBuf> {
        Ok(env_dir("SystemRoot")?.join("System32").join(program))
    }

    fn sid() -> io::Result<String> {
        let output = Command::new(system("whoami.exe")?)
            .args(["/user", "/fo", "csv", "/nh"])
            .output()?;
        if output.status.success() {
            // The final CSV field is the ASCII user SID even with a localized user name.
            if let Some((_, sid)) = String::from_utf8_lossy(&output.stdout)
                .trim()
                .rsplit_once(',')
            {
                let sid = sid.trim_matches('"');
                if sid.starts_with("S-1-")
                    && sid[4..].bytes().all(|c| c.is_ascii_digit() || c == b'-')
                {
                    return Ok(sid.into());
                }
            }
        }
        Err(io::Error::other(
            "could not determine the current Windows user SID",
        ))
    }

    fn query(task: &str) -> io::Result<bool> {
        Ok(Command::new(system("schtasks.exe")?)
            .args(["/Query", "/TN", task])
            .output()?
            .status
            .success())
    }

    fn stop(schtasks: &Path, task: &str) {
        // /End may report that the task is already stopped.
        let _ = command(schtasks, &["/End".as_ref(), "/TN".as_ref(), task.as_ref()]);
    }

    pub(super) fn install(exe: &Path, log: &Path) -> io::Result<()> {
        let sid = sid()?;
        let task = format!("Tasklode-{sid}");
        let dir = config_dir()?.join("tasklode");
        let script = dir.join("service.vbs");
        let definition = dir.join("service.xml");
        let launcher = windows_launcher(exe, log)?;
        let xml = scheduled_task(&sid, &system("wscript.exe")?, &script)?;
        // Windows Script Host reads Unicode scripts with a UTF-16LE BOM.
        let script_bytes = [0xff, 0xfe]
            .into_iter()
            .chain(launcher.encode_utf16().flat_map(u16::to_le_bytes))
            .collect::<Vec<_>>();
        write_definition(&script, script_bytes)?;
        write_definition(&definition, xml)?;
        let schtasks = system("schtasks.exe")?;
        if query(&task)? {
            stop(&schtasks, &task);
        }
        command(
            &schtasks,
            &[
                "/Create".as_ref(),
                "/TN".as_ref(),
                task.as_ref(),
                "/XML".as_ref(),
                definition.as_os_str(),
                "/F".as_ref(),
            ],
        )?;
        command(&schtasks, &["/Run".as_ref(), "/TN".as_ref(), task.as_ref()])
    }

    pub(super) fn uninstall() -> io::Result<()> {
        let task = format!("Tasklode-{}", sid()?);
        if query(&task)? {
            let schtasks = system("schtasks.exe")?;
            stop(&schtasks, &task);
            command(
                &schtasks,
                &[
                    "/Delete".as_ref(),
                    "/TN".as_ref(),
                    task.as_ref(),
                    "/F".as_ref(),
                ],
            )?;
        }
        let dir = config_dir()?.join("tasklode");
        remove_definition(&dir.join("service.vbs"))?;
        remove_definition(&dir.join("service.xml"))
    }

    pub(super) fn restart_if_active() -> io::Result<bool> {
        let task = format!("Tasklode-{}", sid()?);
        if !query(&task)? {
            return Ok(false);
        }
        // schtasks /Query returns localized status text.
        let status = Command::new(system(r"WindowsPowerShell\v1.0\powershell.exe")?)
            .args(["-NoProfile", "-NonInteractive", "-Command",
                &format!("(Get-ScheduledTask -TaskPath '\\' -TaskName '{task}' -ErrorAction Stop).State -eq 'Running'")])
            .output()?;
        if !status.status.success() {
            return Err(io::Error::other("Get-ScheduledTask failed"));
        }
        match String::from_utf8_lossy(&status.stdout).trim() {
            "True" => (),
            "False" => return Ok(false),
            _ => return Err(io::Error::other("unexpected Get-ScheduledTask response")),
        }
        let schtasks = system("schtasks.exe")?;
        command(&schtasks, &["/End".as_ref(), "/TN".as_ref(), task.as_ref()])?;
        command(&schtasks, &["/Run".as_ref(), "/TN".as_ref(), task.as_ref()])?;
        Ok(true)
    }

    pub(super) fn installed() -> io::Result<bool> {
        query(&format!("Tasklode-{}", sid()?))
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
mod platform {
    use super::*;

    pub(super) fn installed() -> io::Result<bool> {
        Ok(false)
    }

    pub(super) fn install(_: &Path, _: &Path) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }

    pub(super) fn uninstall() -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }

    pub(super) fn restart_if_active() -> io::Result<bool> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_probe_retries_until_the_service_reports_the_release() {
        let mut versions = ["0.0.15", "0.0.16"].into_iter();
        assert!(wait_for_version("0.0.16", |port, request| {
            assert_eq!(port, DEFAULT_PORT);
            match request {
                "HEAD /api/repositories" => {
                    Ok("HTTP/1.1 200 OK\r\nX-Tasklode-Service: all\r\n\r\n".into())
                }
                "GET /api/about" => Ok(format!(
                    "HTTP/1.1 200 OK\r\n\r\n{}",
                    json!({"version": versions.next().unwrap()})
                )),
                _ => panic!("unexpected request: {request}"),
            }
        }));
        assert_eq!(versions.next(), None);
    }

    #[test]
    fn restart_requires_a_matching_about_response() {
        let response = "HTTP/1.1 200 OK\r\n\r\n{\"version\":\"0.0.16\"}";
        let message = restart_message("v0.0.16", "linux", Ok(true), |v| about_matches(response, v));
        assert_eq!(
            message.as_deref(),
            Some("Restarted the Tasklode service: now 0.0.16")
        );
        let stale =
            restart_message("0.0.17", "linux", Ok(true), |v| about_matches(response, v)).unwrap();
        assert!(stale.contains("Could not confirm Tasklode 0.0.17"));
        assert!(stale.ends_with("systemctl --user restart tasklode.service"));
        assert!(!about_matches(&response.replace("200", "404"), "0.0.16"));
        assert!(!about_matches("HTTP/1.1 200 OK\r\n\r\ninvalid", "0.0.16"));
    }

    #[test]
    fn skipped_and_failed_restarts_do_not_probe_the_server() {
        let skip = |_: &str| panic!("unexpected version probe");
        assert!(restart_message("v1.0.0", "linux", Ok(false), skip).is_none());
        for (os, command) in [
            ("linux", "systemctl --user restart tasklode.service"),
            (
                "macos",
                "launchctl kickstart -k gui/$(id -u)/com.tasklode.service",
            ),
            (
                "windows",
                "schtasks.exe /End /TN $task; schtasks.exe /Run /TN $task",
            ),
            ("other", "tasklode serve --all --no-open"),
        ] {
            let message =
                restart_message("v1.0.0", os, Err(io::Error::other("failed")), skip).unwrap();
            assert!(message.ends_with(command));
        }
    }

    #[test]
    fn generates_systemd_user_unit_with_escaped_paths() {
        let unit = systemd_unit(
            Path::new("/test/With Spaces/%d/\"tasklode\""),
            Path::new("/test/state %h/service.log"),
            Path::new("/test/settings dir"),
        )
        .unwrap();
        assert!(unit.contains(
            "ExecStart=:\"/test/With Spaces/%%d/\\\"tasklode\\\"\" serve --all --no-open\n"
        ));
        assert!(unit.contains("Environment=\"XDG_CONFIG_HOME=/test/settings dir\"\n"));
        assert!(
            unit.contains(
                "StandardOutput=append:/test/state %%h/service.log\nStandardError=inherit"
            )
        );
        assert!(unit.contains("WantedBy=default.target"));
        assert!(
            systemd_unit(
                Path::new("/broken\npath"),
                Path::new("/log"),
                Path::new("/config")
            )
            .is_err()
        );
    }

    #[test]
    fn generates_mac_launch_agent_with_xml_escaping() {
        let plist = launch_agent(
            Path::new("/test/A & B/tasklode"),
            Path::new("/test/logs/service.log"),
        )
        .unwrap();
        assert!(plist.contains("<key>Label</key><string>com.tasklode.service</string>"));
        assert!(plist.contains("<string>/test/A &amp; B/tasklode</string><string>serve</string><string>--all</string><string>--no-open</string>"));
        assert!(plist.contains("<key>RunAtLoad</key><true/>"));
        for stream in ["Out", "Error"] {
            assert!(plist.contains(&format!(
                "<key>Standard{stream}Path</key><string>/test/logs/service.log</string>"
            )));
        }
    }

    #[test]
    fn generates_windows_task_for_the_current_user_and_hidden_launcher() {
        let sid = "S-1-5-21-1-2-3-1000";
        let script = Path::new(r"C:\Test & Co\service.vbs");
        let task =
            scheduled_task(sid, Path::new(r"C:\Windows\System32\wscript.exe"), script).unwrap();
        assert!(task.contains(&format!(
            "<LogonTrigger><UserId>{sid}</UserId></LogonTrigger>"
        )));
        assert!(task.contains(&format!("<UserId>{sid}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel>")));
        assert!(task.contains("<ExecutionTimeLimit>PT0S</ExecutionTimeLimit>"));
        assert!(task.contains(
            r#"<Arguments>//B //NoLogo &quot;C:\Test &amp; Co\service.vbs&quot;</Arguments>"#
        ));
        let launcher = windows_launcher(
            Path::new(r"C:\Test & Co\tasklode.exe"),
            Path::new(r"C:\Test Logs\service.log"),
        )
        .unwrap();
        assert!(launcher.contains(r#"env("TASKLODE_SERVICE_LOG") = "C:\Test Logs\service.log""#));
        assert!(launcher.contains(r#"" serve --all --no-open", 0, True)"#));
    }
}
