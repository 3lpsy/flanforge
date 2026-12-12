//! The candidate daemon: its own libvirt starter document pointed at libvirt's in-process mock,
//! started from its exact path with a cleared environment and in its own process group, so a stop
//! also reaps the libvirt helpers it ran.
use rustix::process::{Pid, Signal, kill_process_group};
use std::{
    fs::{DirBuilder, OpenOptions},
    net::{Ipv4Addr, TcpListener},
    os::unix::{
        fs::{DirBuilderExt, OpenOptionsExt},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::{
    process::{Child, Command},
    time::{Instant, sleep, timeout},
};
use toml_edit::{DocumentMut, value};

const PATH: &str = "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin";

pub struct Daemon {
    child: Child,
    // Reaping frees the numeric ID for reuse, so the group kill is disarmed once reaped.
    group: Option<Pid>,
    executable: PathBuf,
    config: PathBuf,
    state: PathBuf,
    pub base: String,
}

/// The starter document with only what a check needs changed: loopback, private state and the
/// mock hypervisor, whose default pool and network the probe finds.
pub fn configure(starter: &str, port: u16, state: &Path) -> Result<String, String> {
    let mut document: DocumentMut = starter
        .parse()
        .map_err(|e| format!("the starter document is invalid TOML: {e}"))?;
    let path = |name: &str| state.join(name).display().to_string();
    document["server"]["listen"] = value(format!("127.0.0.1:{port}"));
    document["server"]["shutdown_grace_seconds"] = value(5);
    document["runtime"]["state_dir"] = value(path("runtime"));
    document["runtime"]["backend"]["uri"] = value("test:///default");
    document["runtime"]["backend"]["pool"] = value("default-pool");
    document["runtime"]["backend"]["network"] = value("default");
    document["runtime"]["backend"]["image_manifest_dir"] = value(path("bases"));
    document["forgejo"]["api_token_file"] = value(path("forgejo-token"));
    Ok(document.to_string())
}

impl Daemon {
    pub async fn start(executable: &Path, state: &Path) -> Result<Self, String> {
        let config = state.join("flanforge.toml");
        let generate = [
            "--config",
            path_str(&config)?,
            "config",
            "generate",
            "--backend",
            "libvirt",
        ];
        run_cli(executable, state, &generate).await?;
        let starter = std::fs::read_to_string(&config)
            .map_err(|e| format!("cannot read the generated starter: {e}"))?;
        let port = free_port()?;
        std::fs::write(&config, configure(&starter, port, state)?)
            .map_err(|e| format!("cannot write the check configuration: {e}"))?;
        for directory in ["runtime", "bases"] {
            DirBuilder::new()
                .mode(0o700)
                .create(state.join(directory))
                .map_err(|e| format!("cannot create {directory}: {e}"))?;
        }
        // A placeholder of the accepted shape; the starter's Forgejo is unreachable from a gate.
        private_file(
            &state.join("forgejo-token"),
            b"runtime-check-placeholder-token\n",
        )?;
        let log = OpenOptions::new()
            .create_new(true)
            .append(true)
            .mode(0o600)
            .open(state.join("daemon.log"))
            .map_err(|e| format!("cannot create the daemon log: {e}"))?;
        let err = log
            .try_clone()
            .map_err(|e| format!("cannot share the daemon log: {e}"))?;
        let mut command = cleared(executable, state);
        command
            .args(["--config", path_str(&config)?, "daemon", "run"])
            .stdout(Stdio::from(log))
            .stderr(Stdio::from(err))
            .kill_on_drop(true);
        command.as_std_mut().process_group(0);
        let child = command
            .spawn()
            .map_err(|e| format!("cannot start the candidate: {e}"))?;
        let group = child
            .id()
            .and_then(|id| i32::try_from(id).ok())
            .and_then(Pid::from_raw)
            .ok_or("the candidate has no process ID")?;
        Ok(Self {
            child,
            group: Some(group),
            executable: executable.to_path_buf(),
            config,
            state: state.to_path_buf(),
            base: format!("http://127.0.0.1:{port}"),
        })
    }

    /// Waits until /healthz answers, failing early when the process exits.
    pub async fn ready(&mut self, client: &reqwest::Client) -> Result<(), String> {
        let deadline = Instant::now() + Duration::from_secs(60);
        while Instant::now() < deadline {
            if let Ok(Some(status)) = self.child.try_wait() {
                self.group = None;
                return Err(format!("the candidate exited before readiness: {status}"));
            }
            let probe = client.get(format!("{}/healthz", self.base)).send().await;
            if probe.is_ok_and(|r| r.status().is_success()) {
                return Ok(());
            }
            sleep(Duration::from_millis(200)).await;
        }
        Err("the candidate did not become ready within 60 seconds".into())
    }

    /// Creates a password account through the candidate's own operator command.
    pub async fn add_user(&self, username: &str, password: &str) -> Result<(), String> {
        let file = self.state.join("password");
        private_file(&file, password.as_bytes())?;
        let add = [
            "--config",
            path_str(&self.config)?,
            "webui",
            "user",
            "add",
            username,
            "--password-file",
            path_str(&file)?,
        ];
        run_cli(&self.executable, &self.state, &add).await
    }

    /// The tail of the daemon's own log, for a failure report.
    pub fn log_tail(&self) -> String {
        let log = std::fs::read(self.state.join("daemon.log")).unwrap_or_default();
        String::from_utf8_lossy(&log[log.len().saturating_sub(4096)..]).into_owned()
    }

    /// Stops the group with SIGTERM and requires a clean exit within 20 seconds.
    pub async fn stop(mut self) -> Result<(), String> {
        let Some(group) = self.group else {
            return Err("the candidate already exited".into());
        };
        let signalled = kill_process_group(group, Signal::TERM);
        let result = match timeout(Duration::from_secs(20), self.child.wait()).await {
            Ok(Ok(status)) if status.success() => Ok(()),
            Ok(Ok(status)) => Err(format!("the candidate stopped uncleanly: {status}")),
            Ok(Err(e)) => Err(format!("cannot reap the candidate: {e}")),
            Err(_) => {
                let _ = kill_process_group(group, Signal::KILL);
                let _ = timeout(Duration::from_secs(5), self.child.wait()).await;
                Err("the candidate ignored SIGTERM for 20 seconds".into())
            }
        };
        self.group = None;
        signalled.map_err(|e| format!("cannot signal the candidate: {e}"))?;
        result
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        if let Some(group) = self.group.take() {
            let _ = kill_process_group(group, Signal::KILL);
        }
    }
}

/// The candidate with only a search path and a private home: no job, cache or credential variable.
fn cleared(executable: &Path, state: &Path) -> Command {
    let mut command = Command::new(executable);
    command
        .env_clear()
        .env("PATH", PATH)
        .env("HOME", state)
        .env("NO_COLOR", "1")
        .current_dir(state)
        .stdin(Stdio::null());
    command
}

/// One operator command of the candidate, which must exit 0 within 30 seconds.
async fn run_cli(executable: &Path, state: &Path, arguments: &[&str]) -> Result<(), String> {
    let mut command = cleared(executable, state);
    command.args(arguments).kill_on_drop(true);
    let output = timeout(Duration::from_secs(30), command.output())
        .await
        .map_err(|_| format!("flanforged {} did not finish", arguments.join(" ")))?
        .map_err(|e| format!("cannot run flanforged: {e}"))?;
    if output.status.success() {
        return Ok(());
    }
    Err(format!(
        "flanforged {}: {}\n{}{}",
        arguments.join(" "),
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    ))
}

fn private_file(path: &Path, contents: &[u8]) -> Result<(), String> {
    use std::io::Write as _;
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .and_then(|mut file| file.write_all(contents))
        .map_err(|e| format!("cannot write {}: {e}", path.display()))
}

fn path_str(path: &Path) -> Result<&str, String> {
    path.to_str()
        .ok_or_else(|| format!("{} is not UTF-8", path.display()))
}

fn free_port() -> Result<u16, String> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .map_err(|e| format!("cannot choose a loopback port: {e}"))?;
    listener
        .local_addr()
        .map(|a| a.port())
        .map_err(|e| e.to_string())
}
