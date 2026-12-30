//! A browser with its own disposable profile. Website permissions stay
//! under browser control. Only the native exit lookup supplies coordinates.
use super::{pipe, Point};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    io::{self, BufRead, BufReader, PipeReader, Read, Write},
    path::PathBuf,
    process::{Child, Command},
    sync::{mpsc, Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

const TIMEOUT: Duration = Duration::from_secs(15);
const MAX_MESSAGE: u64 = 1024 * 1024;

#[cfg(target_os = "linux")]
fn candidates() -> Vec<PathBuf> {
    [
        "/usr/bin/google-chrome-stable",
        "/usr/bin/google-chrome",
        "/usr/bin/chromium",
        "/usr/bin/chromium-browser",
        "/usr/bin/microsoft-edge-stable",
        "/opt/google/chrome/chrome",
        "/opt/microsoft/msedge/msedge",
    ]
    .iter()
    .map(PathBuf::from)
    .collect()
}
#[cfg(target_os = "macos")]
fn candidates() -> Vec<PathBuf> {
    [
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
        "/Applications/Chromium.app/Contents/MacOS/Chromium",
    ]
    .iter()
    .map(PathBuf::from)
    .collect()
}
#[cfg(windows)]
fn candidates() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for root in ["ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"] {
        if let Some(dir) = std::env::var_os(root)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
        {
            for path in [
                r"Microsoft\Edge\Application\msedge.exe",
                r"Google\Chrome\Application\chrome.exe",
                r"Chromium\Application\chrome.exe",
            ] {
                paths.push(dir.join(path));
            }
        }
    }
    paths
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Health {
    Starting,
    Ready,
    Closed,
    Failed,
}
struct Progress {
    health: Health,
    deadline: Option<Instant>,
}
pub(super) struct Browser {
    child: Child,
    progress: Arc<Mutex<Progress>>,
    stop: mpsc::SyncSender<Event>,
    profile: Option<tempfile::TempDir>,
}
enum Event {
    Message(Value),
    End,
    Close,
}

impl Browser {
    pub fn open(point: Point, port: u16, lang: &str) -> io::Result<Self> {
        let path = candidates()
            .into_iter()
            .find(|p| p.is_file())
            .ok_or(io::ErrorKind::NotFound)?;
        let mut cmd = Command::new(path);
        cmd.arg(format!("--proxy-server=socks5://127.0.0.1:{port}"));
        let lang = match lang {
            "fa" | "ar" | "de" | "ru" | "tr" | "zh" => lang,
            _ => "en",
        };
        Self::launch(
            cmd,
            point,
            lang,
            #[cfg(test)]
            None,
        )
    }
    fn launch(
        mut cmd: Command,
        point: Point,
        lang: &str,
        #[cfg(test)] test: Option<TestPage>,
    ) -> io::Result<Self> {
        let profile = tempfile::Builder::new().prefix("veloce-gps-").tempdir()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(profile.path(), std::fs::Permissions::from_mode(0o700))?;
        }
        let file = profile.path().join("location.html");
        std::fs::write(&file, include_str!("location.html"))?;
        let mut url = url::Url::from_file_path(file).map_err(|_| io::ErrorKind::InvalidInput)?;
        url.set_fragment(Some(lang));
        let mut directory = std::ffi::OsString::from("--user-data-dir=");
        directory.push(profile.path());
        cmd.arg(directory).args([
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-background-mode",
            "--disable-background-networking",
            "--disable-extensions",
            "--disable-sync",
        ]);
        let (child, input, output) = pipe::spawn(&mut cmd)?;
        drop(cmd);
        let (send, receive) = mpsc::sync_channel(128);
        let progress = Arc::new(Mutex::new(Progress {
            health: Health::Starting,
            deadline: Some(Instant::now() + TIMEOUT),
        }));
        let owner = Self {
            child,
            progress: progress.clone(),
            stop: send.clone(),
            profile: Some(profile),
        };
        thread::Builder::new()
            .name("gps-reader".into())
            .spawn(move || {
                let _ = read_messages(input, &send);
                let _ = send.send(Event::End);
            })?;
        thread::Builder::new()
            .name("gps-browser".into())
            .spawn(move || {
                let mut session = Protocol::new(
                    point,
                    url.to_string(),
                    #[cfg(test)]
                    test,
                );
                let result = session.run(output, receive, &progress);
                if let Ok(mut p) = progress.lock() {
                    p.health = if result.is_err() {
                        Health::Failed
                    } else {
                        Health::Closed
                    };
                    p.deadline = None;
                }
            })?;
        Ok(owner)
    }
    pub fn poll(&mut self) -> Health {
        let Ok(p) = self.progress.lock() else {
            return Health::Failed;
        };
        if p.deadline.is_some_and(|t| t <= Instant::now()) {
            return Health::Failed;
        }
        match self.child.try_wait() {
            Ok(None) => p.health,
            Ok(Some(s)) if s.success() && p.health == Health::Ready => Health::Closed,
            Ok(Some(_)) if p.health == Health::Closed => Health::Closed,
            _ => Health::Failed,
        }
    }
}
impl Drop for Browser {
    fn drop(&mut self) {
        // Only this disposable child is ever stopped. Try graceful close
        // before terminating a hung browser, then reap it.
        let _ = self.stop.try_send(Event::Close);
        for _ in 0..15 {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        if !matches!(self.child.try_wait(), Ok(Some(_))) && self.child.kill().is_ok() {
            let _ = self.child.wait();
        }
        // A terminating renderer can briefly have files open on Windows.
        if let Some(dir) = self.profile.take() {
            let path = dir.path().to_owned();
            if dir.close().is_err() {
                let _ = thread::Builder::new()
                    .name("gps-cleanup".into())
                    .spawn(move || {
                        for _ in 0..5 {
                            thread::sleep(Duration::from_millis(500));
                            if std::fs::remove_dir_all(&path).is_ok() {
                                break;
                            }
                        }
                    });
            }
        }
    }
}
fn read_messages(input: PipeReader, tx: &mpsc::SyncSender<Event>) -> io::Result<()> {
    let mut reader = BufReader::new(input);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        reader.by_ref().take(MAX_MESSAGE).read_until(0, &mut buf)?;
        if buf.pop() != Some(0) {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        let message = serde_json::from_slice(&buf)?;
        if tx.send(Event::Message(message)).is_err() {
            return Ok(());
        }
    }
}

// One request ID per operation. Resume a page only after acknowledgement
// of the override for that specific page session.
struct Protocol {
    point: Point,
    landing: Option<String>,
    next: u64,
    pending: HashMap<u64, (String, &'static str, Instant)>,
    pages: HashSet<String>,
    #[cfg(test)]
    test: Option<TestPage>,
}
impl Protocol {
    fn new(point: Point, landing: String, #[cfg(test)] test: Option<TestPage>) -> Self {
        Self {
            point,
            landing: Some(landing),
            next: 0,
            pending: HashMap::new(),
            pages: HashSet::new(),
            #[cfg(test)]
            test,
        }
    }
    fn send(
        &mut self,
        out: &mut impl Write,
        sid: &str,
        method: &'static str,
        params: Value,
    ) -> io::Result<()> {
        self.next += 1;
        let mut request = json!({"id":self.next,"method":method,"params":params});
        if !sid.is_empty() {
            request["sessionId"] = json!(sid);
        }
        self.pending.insert(
            self.next,
            (sid.to_owned(), method, Instant::now() + TIMEOUT),
        );
        let mut bytes = serde_json::to_vec(&request)?;
        bytes.push(0);
        out.write_all(&bytes)
    }
    fn run(
        &mut self,
        mut out: impl Write,
        receive: mpsc::Receiver<Event>,
        progress: &Mutex<Progress>,
    ) -> io::Result<()> {
        #[cfg(test)]
        if let Some(test) = &self.test {
            self.send(
                &mut out,
                "",
                "Browser.grantPermissions",
                json!({"origin":test.origin,"permissions":["geolocation"]}),
            )?;
        }
        self.send(
            &mut out,
            "",
            "Target.setAutoAttach",
            json!({
                "autoAttach":true,"waitForDebuggerOnStart":true,"flatten":true,
                "filter":[{"type":"page"},{"exclude":true}]
            }),
        )?;
        while let Ok(event) = receive.recv() {
            match event {
                Event::Close => return self.send(&mut out, "", "Browser.close", json!({})),
                Event::End => {
                    return if self.landing.is_none() {
                        Ok(())
                    } else {
                        Err(io::ErrorKind::UnexpectedEof.into())
                    }
                }
                Event::Message(v) => self.handle(&mut out, &v)?,
            }
            let mut p = progress.lock().map_err(|_| io::ErrorKind::Other)?;
            if self.pending.is_empty() && !self.pages.is_empty() {
                p.health = Health::Ready;
                p.deadline = None;
            } else {
                p.health = Health::Starting;
                p.deadline = self
                    .pending
                    .values()
                    .map(|x| x.2)
                    .min()
                    .or(p.deadline)
                    .or_else(|| Some(Instant::now() + TIMEOUT));
            }
        }
        Ok(())
    }
    fn handle(&mut self, out: &mut impl Write, v: &Value) -> io::Result<()> {
        let params = &v["params"];
        match v["method"].as_str() {
            Some("Target.attachedToTarget") => {
                let sid = params["sessionId"]
                    .as_str()
                    .ok_or(io::ErrorKind::InvalidData)?;
                if params["targetInfo"]["type"] != "page" || sid.is_empty() {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                self.send(out,sid,"Emulation.setGeolocationOverride",json!({
                    "latitude":self.point.latitude,"longitude":self.point.longitude,"accuracy":5000.0
                }))?;
            }
            Some("Target.detachedFromTarget") => {
                if let Some(sid) = params["sessionId"].as_str() {
                    self.pages.remove(sid);
                    self.pending.retain(|_, (s, _, _)| s != sid);
                }
            }
            _ => {
                let Some((sid, method, _)) =
                    v["id"].as_u64().and_then(|id| self.pending.remove(&id))
                else {
                    return Ok(());
                };
                if v["sessionId"].as_str().unwrap_or("") != sid
                    || !v["result"].is_object()
                    || v.get("error").is_some()
                    || v["result"]["errorText"].is_string()
                {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                if method == "Emulation.setGeolocationOverride" {
                    self.pages.insert(sid.clone());
                    self.send(out, &sid, "Runtime.runIfWaitingForDebugger", json!({}))?;
                    if let Some(landing) = self.landing.take() {
                        #[cfg(test)]
                        let landing = self
                            .test
                            .as_ref()
                            .map(|t| t.origin.clone())
                            .unwrap_or(landing);
                        self.send(out, &sid, "Page.navigate", json!({"url":landing}))?;
                    }
                }
            }
        }
        Ok(())
    }
}
#[cfg(test)]
struct TestPage {
    origin: String,
}
#[cfg(test)]
#[path = "browser_tests.rs"]
mod tests;
