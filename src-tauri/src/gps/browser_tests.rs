use super::*;
use std::net::{TcpListener, TcpStream};
fn attachment(id: &str) -> Value {
    json!({"method":"Target.attachedToTarget","params":{"sessionId":id,"targetInfo":{"type":"page"},"waitingForDebugger":true}})
}

#[test]
fn waits_for_matching_ack_before_resuming_each_page() {
    let mut p = Protocol::new(Point::new(0.0, -180.0).unwrap(), "about:blank".into(), None);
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
    assert_eq!(msgs[0]["params"]["accuracy"], 5000.0);
    assert_eq!(msgs[1]["method"], "Emulation.setGeolocationOverride");
    assert_eq!(msgs[2]["sessionId"], "second");
    assert_eq!(msgs[2]["method"], "Runtime.runIfWaitingForDebugger");
    assert!(p
        .handle(&mut out, &json!({"id":1,"sessionId":"second","result":{}}))
        .is_err());
}
#[test]
fn rejected_and_detached_targets_do_not_report_success() {
    let mut p = Protocol::new(Point::new(42.0, 3.0).unwrap(), "about:blank".into(), None);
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
            Health::Failed | Health::Closed => {
                panic!("Browser stopped before receiving samples {samples:?}")
            }
            Health::Ready if samples.len() == 4 => break,
            _ => {}
        }
        if let Ok((s, _)) = listener.accept() {
            if let Some(sample) = serve(s) {
                assert!(
                    sample.ends_with("/-33.875,151.2,5000"),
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
                samples.contains(&format!("{tab}/{method}/-33.875,151.2,5000")),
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
