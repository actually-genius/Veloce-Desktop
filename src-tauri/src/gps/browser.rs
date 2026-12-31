//! A browser with its own disposable profile. Website permissions stay
//! under browser control. Only the native exit lookup supplies coordinates.
use super::{pipe, Point, ACCURACY_METERS};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    io::{self, BufRead, BufReader, PipeReader, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command},
    sync::{mpsc, Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

const TIMEOUT: Duration = Duration::from_secs(25);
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
    let roots = [
        "ProgramW6432",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "LOCALAPPDATA",
    ]
    .into_iter()
    .filter_map(std::env::var_os)
    .map(PathBuf::from)
    .filter(|p| p.is_absolute())
    .collect::<Vec<_>>();
    [
        r"Google\Chrome\Application\chrome.exe",
        r"Microsoft\Edge\Application\msedge.exe",
        r"Chromium\Application\chrome.exe",
    ]
    .iter()
    .flat_map(|path| roots.iter().map(move |root| root.join(path)))
    .collect()
}

// Resolve aliases for deduplication only. Some launchers depend on argv[0].
pub(super) fn installed() -> VecDeque<PathBuf> {
    let mut seen = HashSet::new();
    candidates()
        .into_iter()
        .filter(|p| p.is_file() && seen.insert(p.canonicalize().unwrap_or_else(|_| p.clone())))
        .collect()
}
pub(super) fn label(path: &Path) -> &'static str {
    let name = path.to_string_lossy().to_ascii_lowercase();
    if name.contains("msedge") || name.contains("microsoft-edge") || name.contains("microsoft edge")
    {
        "Microsoft Edge"
    } else if name.contains("chromium") {
        "Chromium"
    } else {
        "Google Chrome"
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Health {
    Starting,
    Ready,
    Closed,
    Failed(&'static str),
}
struct Progress {
    health: Health,
    deadline: Option<Instant>,
    confirmed: bool,
    landing: Option<(tempfile::NamedTempFile, PathBuf)>,
}
pub(super) struct Browser {
    child: Child,
    progress: Arc<Mutex<Progress>>,
    stop: mpsc::SyncSender<Event>,
    profile: Option<tempfile::TempDir>,
}
enum Event {
    Message(Value),
    Point(Option<Point>),
    End,
    Malformed,
    Close,
}

impl Browser {
    pub fn open(path: &Path, point: Point, port: u16, lang: &str) -> io::Result<Self> {
        let mut cmd = Command::new(path);
        // v-in is the same loopback mixed inbound used by the VPN. Let it
        // resolve the CONNECT host. Do not fall back to a direct connection.
        cmd.arg(format!("--proxy-server=http://127.0.0.1:{port}"));
        #[cfg(test)]
        cmd.args(["--headless=new", "--disable-gpu"]);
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
        // The user cannot click the local GPS test or the Maps link until
        // Chromium has accepted the override and resumed the page. A file
        // refresh preserves the language fragment and needs no HTTP server.
        std::fs::write(&file, include_bytes!("waiting.html"))?;
        let mut landing = tempfile::NamedTempFile::new_in(profile.path())?;
        landing.write_all(include_bytes!("location.html"))?;
        let mut url = url::Url::from_file_path(&file).map_err(|_| io::ErrorKind::InvalidInput)?;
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
            "--disable-quic",
        ]);
        // Open the inert local page as the startup URL. Redirecting the
        // first attachment could race Chromium startup or hit a different tab.
        let (child, input, output) = pipe::spawn(&mut cmd, url.as_str())?;
        drop(cmd);
        let (send, receive) = mpsc::sync_channel(128);
        let progress = Arc::new(Mutex::new(Progress {
            health: Health::Starting,
            confirmed: false,
            landing: Some((landing, file)),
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
                let end = match read_messages(input, &send) {
                    Err(e) if e.kind() == io::ErrorKind::InvalidData => Event::Malformed,
                    _ => Event::End,
                };
                let _ = send.send(end);
            })?;
        thread::Builder::new()
            .name("gps-browser".into())
            .spawn(move || {
                let mut session = Protocol::new(
                    point,
                    #[cfg(test)]
                    test,
                );
                let result = session.run(output, receive, &progress);
                if let Ok(mut p) = progress.lock() {
                    p.health = match result {
                        Ok(()) => Health::Closed,
                        Err(e) => Health::Failed(match e.kind() {
                            io::ErrorKind::Other => "launch",
                            io::ErrorKind::PermissionDenied => "rejected",
                            io::ErrorKind::InvalidData => "protocol",
                            _ => "pipe",
                        }),
                    };
                    p.deadline = None;
                }
            })?;
        Ok(owner)
    }
    /// Follow a server switch live: push the new exit coordinates
    /// into every open tab instead of closing the window.
    pub fn set_point(&self, point: Point) {
        let _ = self.stop.try_send(Event::Point(Some(point)));
    }
    /// Drop the override while a switch is in flight so no tab can
    /// keep reporting the previous exit.
    pub fn clear_point(&self) {
        let _ = self.stop.try_send(Event::Point(None));
    }
    pub fn confirmed(&self) -> bool {
        self.progress.lock().map_or(true, |p| p.confirmed)
    }
    pub fn poll(&mut self) -> Health {
        let Ok(p) = self.progress.lock() else {
            return Health::Failed("protocol");
        };
        if p.deadline.is_some_and(|t| t <= Instant::now()) {
            return Health::Failed("timeout");
        }
        match self.child.try_wait() {
            Ok(None) => p.health,
            Ok(Some(s)) if s.success() && p.confirmed => Health::Closed,
            Ok(Some(_)) if matches!(p.health, Health::Failed(_)) => p.health,
            _ => Health::Failed("exited"),
        }
    }
}
impl Drop for Browser {
    fn drop(&mut self) {
        // Only this disposable child is ever stopped. Try graceful close
        // before terminating a hung browser, then reap it.
        let _ = self.stop.try_send(Event::Close);
        // Release an unpublished page before attempting Windows cleanup.
        if let Ok(mut progress) = self.progress.lock() {
            progress.landing.take();
        }
        for _ in 0..25 {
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
        if buf.is_empty() {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        if buf.pop() != Some(0) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let message = serde_json::from_slice(&buf).map_err(|_| io::ErrorKind::InvalidData)?;
        if tx.send(Event::Message(message)).is_err() {
            return Ok(());
        }
    }
}

// One request ID per operation. Resume a page only after acknowledgement
// of the override for that specific page session.
struct Protocol {
    point: Option<Point>,
    next: u64,
    pending: HashMap<u64, (String, &'static str, Instant)>,
    pages: HashSet<String>,
    #[cfg(test)]
    test: Option<TestPage>,
}
impl Protocol {
    fn new(point: Point, #[cfg(test)] test: Option<TestPage>) -> Self {
        Self {
            point: Some(point),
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
                Event::Point(point) => self.set_point(&mut out, point)?,
                Event::Malformed => return Err(io::ErrorKind::InvalidData.into()),
                Event::End => {
                    return if progress.lock().is_ok_and(|p| p.confirmed) && self.pages.is_empty() {
                        Ok(())
                    } else {
                        Err(io::ErrorKind::UnexpectedEof.into())
                    }
                }
                Event::Message(v) => self.handle(&mut out, &v)?,
            }
            let mut p = progress.lock().map_err(|_| io::ErrorKind::Other)?;
            if self.pending.is_empty() && !self.pages.is_empty() {
                if let Some((landing, path)) = p.landing.take() {
                    landing.persist(path).map_err(io::Error::other)?;
                }
                p.health = Health::Ready;
                p.confirmed = true;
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
    fn send_override(&mut self, out: &mut impl Write, sid: &str) -> io::Result<()> {
        match self.point {
            Some(p) => self.send(
                out,
                sid,
                "Emulation.setGeolocationOverride",
                json!({
                    "latitude":p.latitude,"longitude":p.longitude,"accuracy":ACCURACY_METERS
                }),
            ),
            None => self.send(out, sid, "Emulation.clearGeolocationOverride", json!({})),
        }
    }
    fn set_point(&mut self, out: &mut impl Write, point: Option<Point>) -> io::Result<()> {
        if self.point == point {
            return Ok(());
        }
        self.point = point;
        for sid in self.pages.clone() {
            self.send_override(out, &sid)?;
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
                if sid.is_empty() {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                if params["targetInfo"]["type"] != "page" {
                    // Older browsers may ignore the target filter. A worker
                    // must not stall a site or count as a confirmed GPS tab.
                    if params["waitingForDebugger"] == true {
                        self.send(out, sid, "Runtime.runIfWaitingForDebugger", json!({}))?;
                    }
                    return Ok(());
                }
                self.send_override(out, sid)?;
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
                if v["sessionId"].as_str().unwrap_or("") != sid {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                if v.get("error").is_some() {
                    return Err(io::ErrorKind::PermissionDenied.into());
                }
                if !v["result"].is_object() || v["result"]["errorText"].is_string() {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                if method == "Emulation.setGeolocationOverride"
                    || method == "Emulation.clearGeolocationOverride"
                {
                    // Only a freshly attached page is paused waiting;
                    // a live point update must not resume it again.
                    if self.pages.insert(sid.clone()) {
                        self.send(out, &sid, "Runtime.runIfWaitingForDebugger", json!({}))?;
                    }
                }
                // Only the test fixture navigates a tab, after both acks.
                #[cfg(test)]
                if method == "Runtime.runIfWaitingForDebugger" && self.pages.contains(&sid) {
                    if let Some(test) = self.test.take() {
                        self.send(out, &sid, "Page.navigate", json!({"url":test.origin}))?;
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
