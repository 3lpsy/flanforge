//! One candidate daemon, every requested case in order, then a clean stop before the result is
//! written.
use crate::{cases, daemon::Daemon, request::Request};
use serde_json::{Value, json};
use std::{
    fs::{DirBuilder, OpenOptions},
    io::Write,
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    time::Duration,
};

const BODY_LIMIT: usize = 16 * 1024 * 1024;

pub struct Context<'a> {
    pub request: &'a Request,
    pub daemon: &'a Daemon,
    client: reqwest::Client,
}

pub struct Reply {
    pub status: u16,
    pub body: Vec<u8>,
    headers: reqwest::header::HeaderMap,
}

impl Reply {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name)?.to_str().ok()
    }

    pub fn ensure_type(&self, expected: &str) -> Result<(), String> {
        match self.header("content-type") {
            Some(found) if found.starts_with(expected) => Ok(()),
            found => Err(format!("expected {expected}, got {found:?}")),
        }
    }

    pub fn json(&self) -> Result<Value, String> {
        serde_json::from_slice(&self.body).map_err(|e| format!("invalid JSON: {e}"))
    }
}

impl Context<'_> {
    /// Sends one request; `cookie` is a session, `body` a JSON document to POST.
    pub async fn send(
        &self,
        route: &str,
        cookie: Option<&str>,
        body: Option<&Value>,
    ) -> Result<Reply, String> {
        let url = format!("{}{route}", self.daemon.base);
        let mut request = match body {
            Some(body) => self.client.post(url).json(body),
            None => self.client.get(url),
        };
        if let Some(cookie) = cookie {
            request = request.header("cookie", cookie);
        }
        let response = request.send().await.map_err(|e| format!("{route}: {e}"))?;
        let status = response.status().as_u16();
        let headers = response.headers().clone();
        let body = response
            .bytes()
            .await
            .map_err(|e| format!("{route}: {e}"))?;
        if body.len() > BODY_LIMIT {
            return Err(format!("{route} exceeds 16 MiB"));
        }
        Ok(Reply {
            status,
            body: body.to_vec(),
            headers,
        })
    }

    /// A GET that must succeed.
    pub async fn get(&self, route: &str, cookie: Option<&str>) -> Result<Reply, String> {
        let reply = self.send(route, cookie, None).await?;
        if !(200..300).contains(&reply.status) {
            return Err(format!("GET {route} answered {}", reply.status));
        }
        Ok(reply)
    }
}

pub async fn check(request: &Request) -> Result<(), String> {
    let executable = request.executable();
    let info = std::fs::symlink_metadata(&executable)
        .map_err(|e| format!("{}: {e}", executable.display()))?;
    if !info.is_file() || info.mode() & 0o111 == 0 {
        return Err(format!(
            "{} is not an executable file",
            executable.display()
        ));
    }
    let state = request.work_root.join("daemon");
    DirBuilder::new()
        .mode(0o700)
        .create(&state)
        .map_err(|e| format!("cannot create the daemon state: {e}"))?;
    let outcome = serve(request, &executable, &state).await;
    let removed =
        std::fs::remove_dir_all(&state).map_err(|e| format!("cannot remove the daemon state: {e}"));
    let cases = outcome?;
    removed?;
    let report = json!({"schema": 1, "cases": cases, "is_cleanup_complete": true});
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits().cast_signed())
        .open(&request.results_path)
        .and_then(|mut file| file.write_all(report.to_string().as_bytes()))
        .map_err(|e| format!("cannot write the result: {e}"))
}

async fn serve(
    request: &Request,
    executable: &std::path::Path,
    state: &std::path::Path,
) -> Result<Vec<Value>, String> {
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| format!("cannot build the HTTP client: {e}"))?;
    let mut daemon = Daemon::start(executable, state).await?;
    let mut failure = daemon.ready(&client).await.err();
    let mut passed = Vec::new();
    {
        let context = Context {
            request,
            daemon: &daemon,
            client,
        };
        for case in &request.inventory {
            if failure.is_some() {
                break;
            }
            match run_case(&context, case).await {
                Ok(()) => passed.push(json!({"id": case, "status": "passed"})),
                Err(error) => failure = Some(format!("{case}: {error}")),
            }
        }
    }
    let tail = daemon.log_tail();
    let stopped = daemon.stop().await;
    if let Some(error) = failure {
        return Err(format!("{error}\n--- daemon log tail ---\n{tail}"));
    }
    stopped.map_err(|error| format!("{error}\n--- daemon log tail ---\n{tail}"))?;
    Ok(passed)
}

async fn run_case(context: &Context<'_>, case: &str) -> Result<(), String> {
    match case {
        "health" => cases::health(context).await,
        "ui" => cases::ui(context).await,
        "rum-off" => cases::rum_off(context).await,
        "layout" => cases::layout(context),
        other => Err(format!("unknown case {other}")),
    }
}
