use super::*;
use std::io::{BufRead, BufReader};
use std::net::TcpStream;
use std::time::Duration;
fn berlin() -> Value {
    json!({"latitude":52.52,"longitude":"13.405"})
}
fn lookup(g: &mut Controller, exit: &Value) {
    let token = g.begin_lookup();
    assert!(g.finish_lookup(token, exit));
}
#[test]
fn rejects_partial_invalid_and_non_finite_samples() {
    for value in [
        Value::Null,
        json!(true),
        json!([]),
        json!("NaN"),
        json!(""),
        json!("+inf"),
        json!(91),
    ] {
        assert!(Point::parse(&json!({"latitude":value,"longitude":1})).is_none());
    }
    assert!(Point::new(f64::NAN, 1.0).is_none());
    assert!(Point::new(1.0, f64::INFINITY).is_none());
    assert!(Point::new(0.0, -180.001).is_none());
    assert!(Point::new(-90.0, 180.0).is_some());
    assert!(Point::new(90.0, -180.0).is_some());
    assert!(Point::new(0.0, 0.0).is_some());
    assert!(Point::parse(&json!({"latitude":1})).is_none());
    assert_eq!(Point::parse(&berlin()), Point::new(52.52, 13.405));
}
#[test]
fn consent_only_comes_from_a_local_boolean_setting() {
    for store in [
        Value::Null,
        json!({}),
        json!({"settings":{"gpsSpoofing":"true"}}),
        json!({"settings":{"gpsSpoofing":1}}),
        json!({"sources":[{"settings":{"gpsSpoofing":true}}]}),
    ] {
        assert!(!consent(&store));
    }
    assert!(consent(&json!({"settings":{"gpsSpoofing":true}})));
}
#[test]
fn opt_in_alone_or_proxy_cannot_start_a_provider() {
    let mut g = Controller::default();
    assert_eq!(g.status(), json!({"state":"off"}));
    g.enable(true);
    assert_eq!(g.status()["state"], "disconnected");
    g.connect(false, 10808);
    lookup(&mut g, &berlin());
    g.browser(true, "en");
    assert_eq!(g.status(), json!({"state":"proxy"}));
    assert!(!g.needs_tick());
    assert!(g.browser.is_none() && g.feed.is_none());
    g.connect(true, 12334);
    assert_eq!(g.status()["state"], "waiting");
    for _ in 0..5 {
        lookup(&mut g, &Value::Null);
    }
    assert_eq!(g.status()["state"], "missing");
    assert!(!g.needs_tick());
    lookup(&mut g, &berlin());
    assert!(g.needs_tick());
    lookup(&mut g, &json!({"countryCode":"DE"}));
    assert_eq!(g.status()["state"], "missing");
    assert!(g.feed.is_none());
}
#[test]
fn stale_lookup_cannot_replace_the_exit_on_a_reused_port() {
    let mut g = Controller::default();
    g.enable(true);
    g.connect(true, 12334);
    let stale = g.begin_lookup();
    g.connect(true, 12334);
    let old = g.begin_lookup();
    let latest = g.begin_lookup();
    assert!(!g.finish_lookup(stale, &berlin()));
    assert!(!g.finish_lookup(old, &berlin()));
    assert!(g.feed.is_none());
    assert!(g.finish_lookup(latest, &json!({"latitude":0,"longitude":0})));
    assert_eq!(g.status()["latitude"], 0.0);
    let racing = g.begin_lookup();
    g.disconnect();
    assert!(!g.finish_lookup(racing, &berlin()));
    assert_eq!(g.status()["state"], "disconnected");
    assert!(g.feed.is_none());
}
fn subscribe(g: &Controller) -> BufReader<TcpStream> {
    let port = g.feed.as_ref().unwrap().port;
    let s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    BufReader::new(s)
}
fn frame(s: &mut BufReader<TcpStream>) {
    for prefix in ["$GPGGA,", "$GPRMC,"] {
        let mut line = String::new();
        s.read_line(&mut line).unwrap();
        assert!(line.starts_with(prefix) && line.ends_with("\r\n"), "{line}");
        assert!(line.contains("5231.20000,N,01324.30000,E"));
        let (body, expected) = line[1..].trim().split_once('*').unwrap();
        assert_eq!(
            body.bytes().fold(0, |a, b| a ^ b),
            u8::from_str_radix(expected, 16).unwrap()
        );
    }
}
fn closed(s: &mut BufReader<TcpStream>) {
    match s.read_line(&mut String::new()) {
        Ok(n) => assert_eq!(n, 0),
        Err(e) => assert!(matches!(
            e.kind(),
            std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::ConnectionAborted
        )),
    }
}
#[test]
fn real_tcp_readers_stop_on_disable_switch_and_disconnect() {
    let mut g = Controller::default();
    g.connect(true, 12334);
    lookup(&mut g, &berlin());
    assert!(g.feed.is_none());
    assert_eq!(g.status(), json!({"state":"off"}));
    g.enable(true);
    let mut a = subscribe(&g);
    let mut b = subscribe(&g);
    g.tick();
    frame(&mut a);
    frame(&mut b);
    assert_eq!(g.status()["clients"], 2);
    g.enable(true);
    g.tick();
    frame(&mut a);
    frame(&mut b);
    g.enable(false);
    closed(&mut a);
    closed(&mut b);
    assert!(!g.needs_tick());
    g.enable(true);
    let mut c = subscribe(&g);
    g.tick();
    frame(&mut c);
    // Server switch: the stale Berlin fix is invalidated at once
    // (nothing is published while waiting), but the reader stays
    // connected and follows the new exit without reconnecting.
    g.invalidate();
    assert_eq!(g.status(), json!({"state":"disconnected"}));
    g.connect(true, 12334);
    assert_eq!(g.status(), json!({"state":"waiting"}));
    g.tick();
    lookup(&mut g, &json!({"latitude":50.45,"longitude":30.52}));
    g.tick();
    let mut line = String::new();
    c.read_line(&mut line).unwrap();
    assert!(line.contains("5027.00000,N,03031.20000,E"), "{line}");
    c.read_line(&mut line).unwrap();
    g.disconnect();
    closed(&mut c);
    assert!(g.feed.is_none());
}
#[test]
fn disabled_while_lookup_was_in_flight_is_still_off() {
    let mut g = Controller::default();
    g.enable(true);
    g.connect(true, 12334);
    let token = g.begin_lookup();
    g.enable(false);
    assert!(g.finish_lookup(token, &berlin()));
    assert!(g.feed.is_none());
    assert_eq!(g.status(), json!({"state":"off"}));
}
