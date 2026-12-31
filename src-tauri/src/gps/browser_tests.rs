use super::*;
use std::net::{TcpListener, TcpStream};
fn attachment(id: &str) -> Value {
    json!({"method":"Target.attachedToTarget","params":{"sessionId":id,"targetInfo":{"type":"page"},"waitingForDebugger":true}})
}

#[test]
fn waits_for_matching_ack_before_resuming_each_page() {
    let mut p = Protocol::new(Point::new(0.0, -180.0).unwrap(), None);
    let mut out = Vec::new();
    p.handle(&mut out, &attachment("first")).unwrap();
    p.handle(&mut out, &attachment("second")).unwrap();
    assert!(p.pages.is_empty());
    assert!(!String::from_utf8_lossy(&out).contains("runIfWaiting"));
    p.handle(&mut out, &json!({"id":2,"sessionId":"second","result":{}}))
        .unwrap();
    assert!(p.pages.contains("second"));
    assert!(!p.pages.contains("first"));
    let msgs = out
        .split(|b| *b == 0)
        .filter(|m| !m.is_empty())
        .map(|m| serde_json::from_slice::<Value>(m).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(msgs[0]["params"]["accuracy"], ACCURACY_METERS);
    assert_eq!(msgs[1]["method"], "Emulation.setGeolocationOverride");
    assert_eq!(msgs[2]["sessionId"], "second");
    assert_eq!(msgs[2]["method"], "Runtime.runIfWaitingForDebugger");
    assert!(p
        .handle(&mut out, &json!({"id":1,"sessionId":"second","result":{}}))
        .is_err());
}
#[test]
fn point_updates_live_and_clear_never_resumes_a_page_twice() {
    let mut p = Protocol::new(Point::new(52.52, 13.405).unwrap(), None);
    let mut out = Vec::new();
    p.handle(&mut out, &attachment("tab")).unwrap();
    p.handle(&mut out, &json!({"id":1,"sessionId":"tab","result":{}}))
        .unwrap();
    out.clear();
    // Server switch: the open tab gets the new exit in place.
    p.set_point(&mut out, Point::new(50.45, 30.52)).unwrap();
    let msgs = out
        .split(|b| *b == 0)
        .filter(|m| !m.is_empty())
        .map(|m| serde_json::from_slice::<Value>(m).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(msgs.len(), 1);
    assert_eq!(msgs[0]["method"], "Emulation.setGeolocationOverride");
    assert_eq!(msgs[0]["params"]["latitude"], 50.45);
    assert_eq!(msgs[0]["params"]["accuracy"], ACCURACY_METERS);
    // Its ack must not resume the already-running page again.
    out.clear();
    p.handle(&mut out, &json!({"id":2,"sessionId":"tab","result":{}}))
        .unwrap();
    assert!(out.is_empty());
    // Switching again first clears the stale override.
    p.set_point(&mut out, None).unwrap();
    assert!(String::from_utf8_lossy(&out).contains("clearGeolocationOverride"));
    // A tab attaching while cleared is resumed with no override.
    p.handle(&mut out, &attachment("new")).unwrap();
    assert!(String::from_utf8_lossy(&out).contains("clearGeolocationOverride"));
}
#[test]
fn rejected_and_detached_targets_do_not_report_success() {
    let mut p = Protocol::new(Point::new(42.0, 3.0).unwrap(), None);
    let mut out = Vec::new();
    p.handle(&mut out, &attachment("tab")).unwrap();
    assert!(p
        .handle(
            &mut out,
            &json!({"id":1,"sessionId":"tab","error":{"code":-1}})
        )
        .is_err());
    p.handle(&mut out, &attachment("new")).unwrap();
    p.handle(
        &mut out,
        &json!({"method":"Target.detachedFromTarget","params":{"sessionId":"new"}}),
    )
    .unwrap();
    p.handle(&mut out, &json!({"id":2,"sessionId":"new","result":{}}))
        .unwrap();
    assert!(p.pages.is_empty() && p.pending.is_empty());
}
fn serve(mut s: TcpStream) -> Option<String> {
    s.set_read_timeout(Some(Duration::from_millis(700)))
        .unwrap();
    let mut request = String::new();
    BufReader::new(&s).read_line(&mut request).ok()?;
    let path = request.split_whitespace().nth(1)?;
    let html = match path {
        "/" | "/second" => {
            r#"<!doctype html><script>
        const report = (name, value) => fetch('/sample/' + (location.pathname == '/' ? 'one' : 'two') + '/' + name + '/' + value);
        const success = name => ({coords:c}) => report(name,[c.latitude,c.longitude,c.accuracy].join(','));
        const error = e => report('error',e.code);
        navigator.geolocation.getCurrentPosition(success('get'), error, {maximumAge:0, timeout:7000});
        const watch = navigator.geolocation.watchPosition(p => {
            navigator.geolocation.clearWatch(watch);
            success('watch')(p);
        }, error, {maximumAge:0, timeout:7000});
        if(location.pathname == '/') window.open('/second','_blank');
        </script>"#
        }
        _ => "",
    };
    write!(s,"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",html.len(),html).ok()?;
    path.strip_prefix("/sample/").map(str::to_owned)
}

#[test]
#[ignore = "set VELOCE_GPS_TEST_BROWSER to an installed Chrome, Chromium or Edge executable"]
fn real_browser_reads_position_in_two_tabs() {
    let path = std::env::var_os("VELOCE_GPS_TEST_BROWSER").expect("missing test browser");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let mut cmd = Command::new(path);
    cmd.args([
        "--headless=new",
        "--disable-gpu",
        "--disable-popup-blocking",
    ]);
    let mut browser = Browser::launch(
        cmd,
        Point::new(-33.875, 151.2).unwrap(),
        "en",
        Some(TestPage { origin }),
    )
    .unwrap();
    let profile = browser.profile.as_ref().unwrap().path().to_owned();
    let mut samples = HashSet::new();
    let deadline = Instant::now() + Duration::from_secs(30);
    while Instant::now() < deadline {
        match browser.poll() {
            Health::Failed(_) | Health::Closed => {
                panic!("Browser stopped before receiving samples {samples:?}")
            }
            Health::Ready if samples.len() == 4 => break,
            _ => {}
        }
        if let Ok((s, _)) = listener.accept() {
            if let Some(sample) = serve(s) {
                assert!(
                    sample.ends_with("/-33.875,151.2,25"),
                    "Unexpected fix {sample}"
                );
                samples.insert(sample);
            }
        } else {
            thread::sleep(Duration::from_millis(15));
        }
    }
    assert_eq!(browser.poll(), Health::Ready);
    for tab in ["one", "two"] {
        for method in ["get", "watch"] {
            assert!(
                samples.contains(&format!("{tab}/{method}/-33.875,151.2,25")),
                "Missing observation {samples:?}"
            );
        }
    }
    // Route the actual child through the same off transition as a Settings toggle.
    let mut controller = super::super::Controller::default();
    controller.connect(true, 12334);
    controller.enable(true);
    let lookup = controller.begin_lookup();
    controller.finish_lookup(lookup, &json!({"latitude":-33.875,"longitude":151.2}));
    controller.browser = Some(browser);
    controller.tick();
    assert_eq!(controller.status()["browser"], "ready");
    controller.enable(false);
    assert_eq!(controller.status()["state"], "off");
    assert!(controller.browser.is_none() && controller.feed.is_none());
    for _ in 0..30 {
        if !profile.exists() {
            return;
        }
        thread::sleep(Duration::from_millis(100));
    }
    panic!("Temporary browser profile remained after shutdown");
}

#[test]
fn workers_are_resumed_without_counting_as_pages() {
    let mut p = Protocol::new(Point::new(1.0, 2.0).unwrap(), None);
    let mut out = Vec::new();
    let mut worker = attachment("worker");
    worker["params"]["targetInfo"]["type"] = json!("service_worker");
    p.handle(&mut out, &worker).unwrap();
    let msg: Value = serde_json::from_slice(&out[..out.len() - 1]).unwrap();
    assert_eq!(msg["method"], "Runtime.runIfWaitingForDebugger");
    p.handle(&mut out, &json!({"id":1,"sessionId":"worker","result":{}}))
        .unwrap();
    assert!(p.pages.is_empty() && p.pending.is_empty());
    p.handle(&mut out, &attachment("tab")).unwrap();
    p.handle(&mut out, &json!({"id":2,"sessionId":"tab","result":{}}))
        .unwrap();
    p.handle(&mut out, &json!({"id":3,"sessionId":"tab","result":{}}))
        .unwrap();
    assert!(!String::from_utf8_lossy(&out).contains("Page.navigate"));
    assert!(p.pages.contains("tab") && p.pending.is_empty());
}

#[test]
fn installation_names_and_failures_are_distinguishable() {
    assert_eq!(label(Path::new("msedge.exe")), "Microsoft Edge");
    assert_eq!(
        label(Path::new("Chromium/Application/chrome.exe")),
        "Chromium"
    );
    assert_eq!(
        label(Path::new("Google/Chrome/Application/chrome.exe")),
        "Google Chrome"
    );
    let mut g = super::super::Controller::default();
    g.connect(true, 12334);
    g.enable(true);
    let lookup = g.begin_lookup();
    g.finish_lookup(lookup, &json!({"latitude":1,"longitude":2}));
    g.try_next("unavailable");
    assert_eq!(g.status()["browser"], "unavailable");
    let tmp = tempfile::tempdir().unwrap();
    g.alternatives.push_back(tmp.path().join("msedge.exe"));
    g.try_next("unavailable");
    assert_eq!(g.status()["browser"], "launch");
    assert_eq!(g.status()["browserName"], "Microsoft Edge");
    assert!(g.browser.is_none());
    g.alternatives.push_back(tmp.path().join("chrome.exe"));
    g.disconnect();
    assert!(g.alternatives.is_empty());
    assert!(g.status()["browserName"].is_null());
}

#[test]
#[ignore = "set VELOCE_GPS_TEST_BROWSER to an installed Chrome, Chromium or Edge executable"]
fn real_browser_fallback_close_reopen_and_timeout() {
    let path =
        PathBuf::from(std::env::var_os("VELOCE_GPS_TEST_BROWSER").expect("missing test browser"));
    let proxy = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut controller = super::super::Controller::default();
    controller.connect(true, proxy.local_addr().unwrap().port());
    controller.enable(true);
    let lookup = controller.begin_lookup();
    controller.finish_lookup(lookup, &json!({"latitude":1,"longitude":2}));
    let tmp = tempfile::tempdir().unwrap();
    let mut profiles = HashSet::new();
    for cycle in 0..3 {
        controller.alternatives =
            VecDeque::from([tmp.path().join("absent.exe"), path.clone(), path.clone()]);
        controller.browser_lang = "fa".into();
        controller.try_next("unavailable");
        assert_eq!(controller.status()["browser"], "starting");
        assert_eq!(controller.alternatives.len(), 1);
        let deadline = Instant::now() + Duration::from_secs(40);
        while Instant::now() < deadline && controller.browser_state == "starting" {
            controller.tick();
            thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(controller.status()["browser"], "ready");
        assert!(controller.alternatives.is_empty());
        let b = controller.browser.as_ref().unwrap();
        let profile = b.profile.as_ref().unwrap().path().to_owned();
        assert!(profiles.insert(profile.clone()));
        let html = std::fs::read_to_string(profile.join("location.html")).unwrap();
        assert_eq!(html, include_str!("location.html"));
        match cycle {
            0 => controller.browser(false, "en"),
            1 => {
                // User closes the window independently of Settings.
                b.stop.send(Event::Close).unwrap();
                for _ in 0..200 {
                    controller.tick();
                    if controller.browser.is_none() {
                        break;
                    }
                    thread::sleep(Duration::from_millis(25));
                }
            }
            _ => {
                b.progress.lock().unwrap().deadline = Some(Instant::now());
                controller.tick();
                assert_eq!(controller.status()["browser"], "timeout");
                controller.browser(false, "en");
            }
        }
        assert_eq!(controller.status()["browser"], "idle");
        assert!(controller.browser.is_none() && controller.alternatives.is_empty());
        for _ in 0..40 {
            if !profile.exists() {
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
        assert!(!profile.exists());
    }
}

#[test]
fn local_actions_are_gated_on_both_positive_acknowledgements() {
    for case in ["rejected", "wrong-session", "interrupted", "success"] {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("location.html");
        std::fs::write(&file, include_bytes!("waiting.html")).unwrap();
        let mut complete = tempfile::NamedTempFile::new_in(dir.path()).unwrap();
        complete.write_all(include_bytes!("location.html")).unwrap();
        let progress = Mutex::new(Progress {
            health: Health::Starting,
            confirmed: false,
            landing: Some((complete, file.clone())),
            deadline: Some(Instant::now() + TIMEOUT),
        });
        let (tx, rx) = mpsc::sync_channel(10);
        tx.send(Event::Message(json!({"id":1,"result":{}})))
            .unwrap();
        tx.send(Event::Message(attachment("tab"))).unwrap();
        tx.send(Event::Message(
            json!({"id":2,"sessionId":"tab","result":{}}),
        ))
        .unwrap();
        match case {
            "interrupted" => tx.send(Event::End).unwrap(),
            "rejected" => tx
                .send(Event::Message(
                    json!({"id":3,"sessionId":"tab","error":{"code":-32000}}),
                ))
                .unwrap(),
            "wrong-session" => tx
                .send(Event::Message(
                    json!({"id":3,"sessionId":"another","result":{}}),
                ))
                .unwrap(),
            _ => tx
                .send(Event::Message(
                    json!({"id":3,"sessionId":"tab","result":{}}),
                ))
                .unwrap(),
        }
        tx.send(Event::Close).unwrap();
        let mut protocol = Protocol::new(Point::new(1.0, 2.0).unwrap(), None);
        let mut output = Vec::new();
        let result = protocol.run(&mut output, rx, &progress);
        assert_eq!(result.is_ok(), case == "success", "{case}");
        assert_eq!(
            progress.lock().unwrap().confirmed,
            case == "success",
            "{case}"
        );
        let html = std::fs::read_to_string(file).unwrap();
        assert_eq!(
            html.contains("https://www.google.com/maps/"),
            case == "success",
            "{case}"
        );
        assert!(!String::from_utf8_lossy(&output).contains("Browser.grantPermissions"));
    }
}
