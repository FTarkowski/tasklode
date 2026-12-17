use std::env;
use std::ffi::OsStr;
use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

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

fn is_serving(port: u16) -> bool {
    let timeout = Duration::from_millis(300);
    let probe = || -> io::Result<bool> {
        let mut stream =
            TcpStream::connect_timeout(&SocketAddr::from(([127, 0, 0, 1], port)), timeout)?;
        stream.set_read_timeout(Some(timeout))?;
        stream.set_write_timeout(Some(timeout))?;
        write!(
            stream,
            "HEAD /api/repositories HTTP/1.1\r\nHost: tasklode.localhost:{port}\r\nConnection: close\r\n\r\n"
        )?;
        // Bound the response size even if another local program owns this port.
        use std::io::Read;
        let mut line = String::new();
        let mut response = BufReader::new(stream.take(4096));
        response.read_line(&mut line)?;
        if !line.starts_with("HTTP/1.1 200 ") {
            return Ok(false);
        }
        for line in response.lines() {
            let line = line?;
            if line.is_empty() {
                break;
            }
            if line.eq_ignore_ascii_case("x-tasklode-service: all") {
                return Ok(true);
            }
        }
        Ok(false)
    };
    probe().unwrap_or(false)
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

    pub(super) fn installed() -> io::Result<bool> {
        query(&format!("Tasklode-{}", sid()?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
