//! HTTP-level tests of the router, run against the real middleware and handlers.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sunshine_core::api;
use sunshine_core::db::Db;
use sunshine_core::settings::ServerSettings;
use sunshine_core::state::{AppState, Asset, Assets, Listener, ListenerKind};
use tower::ServiceExt;

const PORT: u16 = 8787;
const HOST: &str = "192.168.1.20:8787";

struct MemAssets;

impl Assets for MemAssets {
    fn get(&self, path: &str) -> Option<Asset> {
        match path {
            "index.html" => Some(Asset {
                bytes: b"<html>app</html>".to_vec(),
                mime: "text/html; charset=utf-8".into(),
            }),
            "assets/app.js" => Some(Asset {
                bytes: b"console.log(1)".to_vec(),
                mime: "text/javascript".into(),
            }),
            _ => None,
        }
    }
}

struct Harness {
    state: Arc<AppState>,
    _dir: tempfile::TempDir,
}

impl Harness {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(Db::open_in_memory().unwrap());
        sunshine_core::sources::register_defaults(&db).unwrap();
        let settings = ServerSettings::defaults(dir.path());
        let state = AppState::new(db, dir.path().to_path_buf(), Arc::new(MemAssets), settings);
        Harness { state, _dir: dir }
    }

    fn router(&self, kind: ListenerKind) -> Router {
        api::router(self.state.clone(), Listener { kind, port: PORT })
    }

    fn dir(&self) -> &std::path::Path {
        self._dir.path()
    }
}

struct Req {
    method: Method,
    uri: String,
    headers: Vec<(&'static str, String)>,
    body: Option<Value>,
}

fn get(uri: &str) -> Req {
    Req {
        method: Method::GET,
        uri: uri.into(),
        headers: vec![("host", HOST.into())],
        body: None,
    }
}

/// A well-formed same-origin request, as the app's own interface would send.
fn send(method: Method, uri: &str, body: Value) -> Req {
    Req {
        method,
        uri: uri.into(),
        headers: vec![("host", HOST.into()), ("origin", format!("http://{HOST}"))],
        body: Some(body),
    }
}

impl Req {
    fn header(mut self, name: &'static str, value: &str) -> Self {
        self.headers.retain(|(n, _)| *n != name);
        self.headers.push((name, value.into()));
        self
    }
    fn without(mut self, name: &'static str) -> Self {
        self.headers.retain(|(n, _)| *n != name);
        self
    }
}

async fn call(router: &Router, req: Req) -> (StatusCode, axum::http::HeaderMap, Value, String) {
    let mut builder = Request::builder().method(req.method).uri(req.uri);
    for (n, v) in req.headers {
        builder = builder.header(n, v);
    }
    let body = match req.body {
        Some(v) => {
            builder = builder.header(header::CONTENT_TYPE, "application/json");
            Body::from(serde_json::to_vec(&v).unwrap())
        }
        None => Body::empty(),
    };
    let response = router
        .clone()
        .oneshot(builder.body(body).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, headers, json, text)
}

fn server_input(dir: &std::path::Path) -> Value {
    json!({
        "bind_address": "127.0.0.1",
        "port": PORT,
        "allow_non_private": false,
        "extra_hosts": [],
        "reports_dir": dir.join("reports").display().to_string(),
    })
}

// ---- host check ------------------------------------------------------------------------------

#[tokio::test]
async fn serves_the_session_to_a_normal_request() {
    let h = Harness::new();
    let (status, _, body, _) = call(&h.router(ListenerKind::Lan), get("/api/session")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["profiles"].as_array().unwrap().len(), 2);
    assert_eq!(body["is_local"], false);
    let (_, _, body, _) = call(&h.router(ListenerKind::Local), get("/api/session")).await;
    assert_eq!(body["is_local"], true);
}

#[tokio::test]
async fn rejects_unexpected_host_headers() {
    let h = Harness::new();
    let r = h.router(ListenerKind::Lan);
    for bad in [
        "evil.example:8787",
        "evil.example",
        "192.168.1.20:9999",
        "192.168.1.20",
    ] {
        let (status, _, body, _) = call(&r, get("/api/session").header("host", bad)).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{bad}");
        assert!(body["error"].as_str().unwrap().contains("not allowed"));
    }
    let (status, ..) = call(&r, get("/api/session").without("host")).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    // Static files are guarded too, not just the API.
    let (status, ..) = call(&r, get("/").header("host", "evil.example:8787")).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn accepts_localhost_and_listed_host_names() {
    let h = Harness::new();
    let r = h.router(ListenerKind::Local);
    let (status, ..) = call(&r, get("/api/session").header("host", "localhost:8787")).await;
    assert_eq!(status, StatusCode::OK);

    let (status, ..) = call(&r, get("/api/session").header("host", "scanner.lan:8787")).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let mut input = server_input(h.dir());
    input["extra_hosts"] = json!(["Scanner.LAN"]);
    let (status, ..) = call(&r, send(Method::PUT, "/api/server", input)).await;
    assert_eq!(status, StatusCode::OK);
    // The host list applies immediately, without a restart.
    let (status, ..) = call(&r, get("/api/session").header("host", "scanner.lan:8787")).await;
    assert_eq!(status, StatusCode::OK);
}

// ---- origin check ----------------------------------------------------------------------------

#[tokio::test]
async fn state_changing_requests_must_come_from_the_app_itself() {
    let h = Harness::new();
    let r = h.router(ListenerKind::Local);
    let body = json!({ "name": "Alex" });

    let cases: Vec<(&str, Req)> = vec![
        (
            "no origin",
            send(Method::PUT, "/api/profiles/p1", body.clone()).without("origin"),
        ),
        (
            "foreign origin",
            send(Method::PUT, "/api/profiles/p1", body.clone())
                .header("origin", "http://evil.example"),
        ),
        (
            "null origin",
            send(Method::PUT, "/api/profiles/p1", body.clone()).header("origin", "null"),
        ),
        (
            "other lan device",
            send(Method::PUT, "/api/profiles/p1", body.clone())
                .header("origin", "http://192.168.1.50:8787"),
        ),
        (
            "wrong port",
            send(Method::PUT, "/api/profiles/p1", body.clone())
                .header("origin", "http://192.168.1.20:80"),
        ),
        (
            "https origin",
            send(Method::PUT, "/api/profiles/p1", body.clone())
                .header("origin", "https://192.168.1.20:8787"),
        ),
        (
            "foreign referer",
            send(Method::PUT, "/api/profiles/p1", body.clone())
                .without("origin")
                .header("referer", "http://evil.example/page"),
        ),
    ];
    for (label, req) in cases {
        let (status, _, resp, _) = call(&r, req).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{label}");
        assert!(
            resp["error"]
                .as_str()
                .unwrap()
                .contains("did not come from the app"),
            "{label}"
        );
    }
    assert_eq!(
        h.state.db.get_profile("p1").unwrap().unwrap().name,
        "Profile 1"
    );

    let (status, ..) = call(&r, send(Method::PUT, "/api/profiles/p1", body.clone())).await;
    assert_eq!(status, StatusCode::OK);

    // A same-origin Referer is accepted when the browser sends no Origin.
    let by_referer = send(Method::PUT, "/api/profiles/p2", json!({ "name": "Sam" }))
        .without("origin")
        .header("referer", &format!("http://{HOST}/settings"));
    let (status, ..) = call(&r, by_referer).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn reads_do_not_need_an_origin() {
    let h = Harness::new();
    let (status, ..) = call(&h.router(ListenerKind::Lan), get("/api/dashboard")).await;
    assert_eq!(status, StatusCode::OK);
}

// ---- local-only actions ----------------------------------------------------------------------

#[tokio::test]
async fn lan_clients_cannot_change_server_settings_or_profile_names() {
    let h = Harness::new();
    let r = h.router(ListenerKind::Lan);
    let denied = "only on the computer that runs the app";

    let (status, _, body, _) = call(&r, get("/api/server")).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(body["error"].as_str().unwrap().contains(denied));

    let (status, _, body, _) =
        call(&r, send(Method::PUT, "/api/server", server_input(h.dir()))).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(body["error"].as_str().unwrap().contains(denied));

    let (status, ..) = call(
        &r,
        send(
            Method::PUT,
            "/api/profiles/p1",
            json!({ "name": "Mallory" }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    assert_eq!(
        h.state.db.get_profile("p1").unwrap().unwrap().name,
        "Profile 1"
    );
    assert_eq!(h.state.settings().port, PORT);
}

#[tokio::test]
async fn local_client_can_change_server_settings_and_sees_restart_needed() {
    let h = Harness::new();
    h.state.set_runtime(sunshine_core::state::RuntimeInfo {
        local_addr: "127.0.0.1:50000".parse().unwrap(),
        lan_addr: None,
        lan_error: None,
        started_with: Some("127.0.0.1:8787".parse().unwrap()),
    });
    let r = h.router(ListenerKind::Local);

    let (status, _, view, _) = call(&r, get("/api/server")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(view["restart_required"], false);
    assert_eq!(view["local_url"], "http://127.0.0.1:50000");

    let mut input = server_input(h.dir());
    input["bind_address"] = json!("192.168.1.20");
    input["port"] = json!(8080);
    let (status, _, view, _) = call(&r, send(Method::PUT, "/api/server", input)).await;
    assert_eq!(status, StatusCode::OK, "{view}");
    assert_eq!(view["settings"]["bind_address"], "192.168.1.20");
    assert_eq!(view["settings"]["port"], 8080);
    assert_eq!(view["restart_required"], true);
    assert_eq!(h.state.settings().port, 8080);
    assert_eq!(h.state.db.audit_count("server.settings").unwrap(), 1);
}

#[tokio::test]
async fn server_settings_are_validated_with_readable_errors() {
    let h = Harness::new();
    let r = h.router(ListenerKind::Local);
    let cases = [
        (json!({"bind_address": "banana"}), "valid IP address"),
        (json!({"port": 0}), "port from 1 to 65535"),
        (json!({"port": 70000}), "port from 1 to 65535"),
        (
            json!({"bind_address": "0.0.0.0"}),
            "every network connection",
        ),
        (
            json!({"bind_address": "8.8.8.8"}),
            "not a private or local address",
        ),
        (json!({"reports_dir": "relative"}), "full path"),
        (json!({"extra_hosts": ["10.0.0.1"]}), "IP address"),
    ];
    for (patch, expected) in cases {
        let mut input = server_input(h.dir());
        for (k, v) in patch.as_object().unwrap() {
            input[k] = v.clone();
        }
        let (status, _, body, _) = call(&r, send(Method::PUT, "/api/server", input)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{patch}");
        let msg = body["error"].as_str().unwrap();
        assert!(msg.contains(expected), "{patch}: {msg}");
    }
    // Nothing invalid was saved.
    assert_eq!(h.state.settings().bind_address.to_string(), "127.0.0.1");
    assert_eq!(h.state.db.audit_count("server.settings").unwrap(), 0);
}

#[tokio::test]
async fn wide_listening_address_needs_explicit_confirmation() {
    let h = Harness::new();
    let r = h.router(ListenerKind::Local);
    let mut input = server_input(h.dir());
    input["bind_address"] = json!("0.0.0.0");
    input["allow_non_private"] = json!(true);
    let (status, _, view, _) = call(&r, send(Method::PUT, "/api/server", input)).await;
    assert_eq!(status, StatusCode::OK, "{view}");
    assert_eq!(view["settings"]["allow_non_private"], true);
}

// ---- profiles --------------------------------------------------------------------------------

#[tokio::test]
async fn renaming_validates_and_keeps_the_id() {
    let h = Harness::new();
    let r = h.router(ListenerKind::Local);
    let (status, _, body, _) = call(
        &r,
        send(Method::PUT, "/api/profiles/p1", json!({ "name": "  " })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body["error"].as_str().unwrap().contains("Enter a name"));

    let (status, _, body, _) = call(
        &r,
        send(Method::PUT, "/api/profiles/p1", json!({ "name": "Alex" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["profile"]["id"], "p1");
    assert_eq!(body["profile"]["name"], "Alex");

    let (status, _, body, _) = call(
        &r,
        send(Method::PUT, "/api/profiles/p2", json!({ "name": "ALEX" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body["error"].as_str().unwrap().contains("already uses"));

    let (status, ..) = call(
        &r,
        send(Method::PUT, "/api/profiles/zz", json!({ "name": "Nobody" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn actions_record_the_selected_profile_and_reject_unknown_ones() {
    let h = Harness::new();
    let r = h.router(ListenerKind::Local);
    let ok =
        send(Method::PUT, "/api/profiles/p1", json!({ "name": "Alex" })).header("x-profile", "p2");
    let (status, ..) = call(&r, ok).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(h.state.db.audit_count("profile.rename").unwrap(), 1);

    let bad = send(Method::PUT, "/api/profiles/p1", json!({ "name": "Zed" }))
        .header("x-profile", "ghost");
    let (status, _, body, _) = call(&r, bad).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        body["error"]
            .as_str()
            .unwrap()
            .contains("Choose a profile again")
    );
    assert_eq!(h.state.db.get_profile("p1").unwrap().unwrap().name, "Alex");
}

#[tokio::test]
async fn preferences_are_kept_per_profile_and_survive_across_clients() {
    let h = Harness::new();
    let lan = h.router(ListenerKind::Lan);
    let prefs = json!({ "metrics": ["sales_volume"], "community": "Gibsons, BC" });
    let (status, ..) = call(
        &lan,
        send(Method::PUT, "/api/profiles/p1/preferences", prefs.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // Another client (the local window) reads the same stored preferences.
    let (_, _, got, _) = call(
        &h.router(ListenerKind::Local),
        get("/api/profiles/p1/preferences"),
    )
    .await;
    assert_eq!(got, prefs);
    let (_, _, other, _) = call(&lan, get("/api/profiles/p2/preferences")).await;
    assert_eq!(other, json!({}));

    let (status, ..) = call(
        &lan,
        send(Method::PUT, "/api/profiles/p1/preferences", json!([1, 2])),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, ..) = call(&lan, get("/api/profiles/nope/preferences")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let big = json!({ "blob": "x".repeat(40 * 1024) });
    let (status, ..) = call(&lan, send(Method::PUT, "/api/profiles/p1/preferences", big)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let huge = json!({ "blob": "x".repeat(70 * 1024) });
    let (status, ..) = call(
        &lan,
        send(Method::PUT, "/api/profiles/p1/preferences", huge),
    )
    .await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
}

// ---- content ---------------------------------------------------------------------------------

#[tokio::test]
async fn dashboard_defaults_to_gibsons_and_marks_every_measure_unavailable() {
    let h = Harness::new();
    let (_, _, body, _) = call(&h.router(ListenerKind::Lan), get("/api/dashboard")).await;
    assert_eq!(body["community"]["name"], "Gibsons, BC");
    assert_eq!(body["community"]["is_default"], true);
    let measures = body["measures"].as_array().unwrap();
    assert_eq!(measures.len(), 5);
    assert!(
        measures
            .iter()
            .all(|m| m["status"] == "unavailable" && !m["reason"].as_str().unwrap().is_empty())
    );
}

#[tokio::test]
async fn data_status_reports_the_schedule_and_the_last_run() {
    let h = Harness::new();
    let r = h.router(ListenerKind::Lan);
    let (_, _, body, _) = call(&r, get("/api/data")).await;
    assert_eq!(body["schedule"]["time_zone"], "America/Vancouver");
    assert!(body["last_run"].is_null());
    assert!(body["schedule"]["next_run"].as_str().unwrap().contains('T'));

    let slot = chrono::Utc::now();
    let id = h
        .state
        .db
        .begin_scheduled_run(slot, slot, false)
        .unwrap()
        .unwrap();
    h.state.db.finish_run(id, "completed", "done").unwrap();
    let (_, _, body, _) = call(&r, get("/api/data")).await;
    assert_eq!(body["last_run"]["status"], "completed");
    assert_eq!(body["last_run"]["message"], "done");
}

#[tokio::test]
async fn serves_the_interface_with_security_headers() {
    let h = Harness::new();
    let r = h.router(ListenerKind::Lan);

    let (status, headers, _, text) = call(&r, get("/")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(text.contains("<html>app</html>"));
    assert!(
        headers[header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .starts_with("text/html")
    );
    assert_eq!(headers[header::CACHE_CONTROL], "no-store");
    assert!(
        headers[header::CONTENT_SECURITY_POLICY]
            .to_str()
            .unwrap()
            .contains("frame-ancestors 'none'")
    );
    assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    assert_eq!(headers[header::X_FRAME_OPTIONS], "DENY");

    // Page routes fall back to the interface; hashed assets are cached.
    let (status, _, _, text) = call(&r, get("/data")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(text.contains("app"));
    let (status, headers, _, _) = call(&r, get("/assets/app.js")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        headers[header::CACHE_CONTROL]
            .to_str()
            .unwrap()
            .contains("immutable")
    );

    let (status, ..) = call(&r, get("/assets/missing.js")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _, body, _) = call(&r, get("/api/nope")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(body["error"].is_string());
    let (status, ..) = call(&r, get("/../secret.txt")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (_, headers, _, _) = call(&r, get("/api/health")).await;
    assert_eq!(headers[header::CACHE_CONTROL], "no-store");
}

// ---- real sockets ----------------------------------------------------------------------------

async fn raw_get(addr: SocketAddr, host: &str, path: &str) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    let request = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut out = String::new();
    stream.read_to_string(&mut out).await.unwrap();
    out
}

async fn started(
    settings: ServerSettings,
    dir: &std::path::Path,
) -> (Arc<AppState>, sunshine_core::server::RunningServer) {
    let db = Arc::new(Db::open_in_memory().unwrap());
    let state = AppState::new(db, dir.to_path_buf(), Arc::new(MemAssets), settings);
    let server = sunshine_core::server::start(state.clone()).await.unwrap();
    (state, server)
}

#[tokio::test]
async fn default_settings_listen_on_this_computer_only() {
    let dir = tempfile::tempdir().unwrap();
    let mut settings = ServerSettings::defaults(dir.path());
    settings.port = 1; // privileged and almost certainly unavailable: forces the fallback path
    let (state, server) = started(settings, dir.path()).await;

    assert!(server.local_addr.ip().is_loopback());
    assert!(server.lan_addr.is_none());
    let runtime = state.runtime();
    assert_eq!(runtime.local_addr, server.local_addr);

    let host = server.local_addr.to_string();
    let reply = raw_get(server.local_addr, &host, "/api/session").await;
    assert!(reply.starts_with("HTTP/1.1 200"), "{reply}");
    assert!(reply.contains("\"is_local\":true"));
    let reply = raw_get(server.local_addr, "evil.example", "/api/session").await;
    assert!(reply.starts_with("HTTP/1.1 403"), "{reply}");
    server.shutdown().await;
}

#[tokio::test]
async fn a_busy_port_falls_back_to_a_free_local_port_and_says_why() {
    let dir = tempfile::tempdir().unwrap();
    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let mut settings = ServerSettings::defaults(dir.path());
    settings.port = taken.local_addr().unwrap().port();
    let (state, server) = started(settings, dir.path()).await;

    assert_ne!(server.local_addr.port(), taken.local_addr().unwrap().port());
    let error = state.runtime().lan_error.expect("the problem is recorded");
    assert!(error.contains("already in use"), "{error}");
    let reply = raw_get(
        server.local_addr,
        &server.local_addr.to_string(),
        "/api/health",
    )
    .await;
    assert!(reply.starts_with("HTTP/1.1 200"), "{reply}");
    server.shutdown().await;
}

#[tokio::test]
async fn a_lan_address_gets_its_own_listener_that_cannot_change_settings() {
    let Some(lan_ip) = sunshine_core::settings::primary_lan_ip() else {
        eprintln!("skipped: no LAN address on this computer");
        return;
    };
    if !sunshine_core::settings::is_private_or_local(lan_ip) {
        eprintln!("skipped: LAN address {lan_ip} is not private");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let mut settings = ServerSettings::defaults(dir.path());
    settings.bind_address = lan_ip;
    settings.port = 0; // let the OS choose
    let (state, server) = started(settings, dir.path()).await;
    let Some(lan_addr) = server.lan_addr else {
        eprintln!(
            "skipped: could not bind {lan_ip}: {:?}",
            state.runtime().lan_error
        );
        server.shutdown().await;
        return;
    };

    let lan_host = lan_addr.to_string();
    let reply = raw_get(lan_addr, &lan_host, "/api/server").await;
    assert!(
        reply.starts_with("HTTP/1.1 403"),
        "LAN listener must refuse settings: {reply}"
    );
    let reply = raw_get(lan_addr, &lan_host, "/api/session").await;
    assert!(reply.contains("\"is_local\":false"), "{reply}");

    let local_host = server.local_addr.to_string();
    assert!(server.local_addr.ip().is_loopback());
    let reply = raw_get(server.local_addr, &local_host, "/api/server").await;
    assert!(reply.starts_with("HTTP/1.1 200"), "{reply}");
    server.shutdown().await;
}

// ---- market data and on-demand checks ----------------------------------------------------------------

struct StubTask {
    result: std::sync::Mutex<Result<String, String>>,
    runs: std::sync::atomic::AtomicUsize,
}

impl StubTask {
    fn new(result: Result<&str, &str>) -> Arc<Self> {
        Arc::new(StubTask {
            result: std::sync::Mutex::new(result.map(String::from).map_err(String::from)),
            runs: std::sync::atomic::AtomicUsize::new(0),
        })
    }
}

impl sunshine_core::scheduler::ScanTask for StubTask {
    fn run(&self) -> sunshine_core::error::Result<String> {
        self.runs.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.result
            .lock()
            .unwrap()
            .clone()
            .map_err(sunshine_core::error::Error::Upstream)
    }
}

#[tokio::test]
async fn the_dashboard_takes_a_community_and_never_substitutes_another() {
    let h = Harness::new();
    let r = h.router(ListenerKind::Lan);

    let (status, _, body, _) = call(&r, get("/api/dashboard?community=sechelt")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["community"]["name"], "Sechelt, BC");
    assert_eq!(body["community"]["is_default"], false);
    assert_eq!(body["communities"].as_array().unwrap().len(), 6);

    let (_, _, body, _) = call(&r, get("/api/dashboard")).await;
    assert_eq!(body["community"]["id"], "gibsons");

    let (status, _, body, _) = call(&r, get("/api/dashboard?community=nanaimo")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(body["error"].as_str().unwrap().contains("no community"));
}

#[tokio::test]
async fn the_data_view_lists_sources_with_their_usage_rules() {
    let h = Harness::new();
    let (status, _, body, _) = call(&h.router(ListenerKind::Lan), get("/api/data")).await;
    assert_eq!(status, StatusCode::OK);
    let source = &body["sources"][0]["source"];
    assert_eq!(source["id"], "bc-ptt");
    assert_eq!(source["status"], "approved");
    assert_eq!(source["allow_automated_retrieval"], true);
    assert!(
        source["attribution"]
            .as_str()
            .unwrap()
            .contains("Open Government Licence")
    );
    assert!(
        body["sources"][0]["freshness"].is_null(),
        "nothing has been collected yet"
    );
    assert!(body["imports"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn check_now_runs_the_data_task_and_logs_it_under_the_selected_profile() {
    let h = Harness::new();
    let task = StubTask::new(Ok("BC Property Transfer Tax: nothing new."));
    h.state.set_scan_task(task.clone());
    let r = h.router(ListenerKind::Lan);

    let req = send(Method::POST, "/api/sync", json!({})).header("x-profile", "p2");
    let (status, _, body, _) = call(&r, req).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["run"]["trigger"], "manual");
    assert_eq!(body["run"]["status"], "completed");
    assert_eq!(
        body["run"]["message"],
        "BC Property Transfer Tax: nothing new."
    );
    assert_eq!(task.runs.load(std::sync::atomic::Ordering::SeqCst), 1);
    assert_eq!(h.state.db.audit_count("sync.manual").unwrap(), 1);

    let (_, _, data, _) = call(&r, get("/api/data")).await;
    assert_eq!(data["last_run"]["trigger"], "manual");
}

#[tokio::test]
async fn a_failed_check_is_logged_as_failed_and_not_hidden() {
    let h = Harness::new();
    h.state
        .set_scan_task(StubTask::new(Err("Could not reach the BC Data Catalogue.")));
    let (status, _, body, _) = call(
        &h.router(ListenerKind::Lan),
        send(Method::POST, "/api/sync", json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["run"]["status"], "failed");
    assert!(
        body["run"]["message"]
            .as_str()
            .unwrap()
            .contains("Could not reach")
    );
}

#[tokio::test]
async fn only_one_check_can_run_at_a_time() {
    let h = Harness::new();
    h.state.set_scan_task(StubTask::new(Ok("done")));
    let now = chrono::Utc::now();
    h.state.db.begin_manual_run(now).unwrap().unwrap(); // a run is in progress
    let (status, _, body, _) = call(
        &h.router(ListenerKind::Lan),
        send(Method::POST, "/api/sync", json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body["error"].as_str().unwrap().contains("already running"));
}

#[tokio::test]
async fn check_now_needs_the_apps_own_origin_and_a_known_profile() {
    let h = Harness::new();
    let task = StubTask::new(Ok("done"));
    h.state.set_scan_task(task.clone());
    let r = h.router(ListenerKind::Lan);

    let forged = send(Method::POST, "/api/sync", json!({})).header("origin", "http://evil.example");
    assert_eq!(call(&r, forged).await.0, StatusCode::FORBIDDEN);
    let unknown = send(Method::POST, "/api/sync", json!({})).header("x-profile", "ghost");
    assert_eq!(call(&r, unknown).await.0, StatusCode::BAD_REQUEST);
    assert_eq!(
        task.runs.load(std::sync::atomic::Ordering::SeqCst),
        0,
        "nothing ran"
    );
}

#[tokio::test]
async fn check_now_without_a_task_explains_itself() {
    let h = Harness::new();
    let (status, _, body, _) = call(
        &h.router(ListenerKind::Lan),
        send(Method::POST, "/api/sync", json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body["error"].as_str().unwrap().contains("no data check"));
}

#[tokio::test]
async fn the_dashboard_takes_a_year_and_rejects_nonsense() {
    let h = Harness::new();
    let r = h.router(ListenerKind::Lan);

    let (status, _, body, _) = call(&r, get("/api/dashboard?community=gibsons&year=2025")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["periods"]["requested_year"], 2025);

    let (status, _, body, _) = call(&r, get("/api/dashboard?year=twenty")).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body["error"].as_str().unwrap().contains("four-digit year"));
    let (status, ..) = call(&r, get("/api/dashboard?year=99999")).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // An empty year parameter means the default period, as a cleared selector would send.
    let (status, _, body, _) = call(&r, get("/api/dashboard?year=")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body["periods"]["requested_year"].is_null());
}

// ---- source registry ---------------------------------------------------------------------------------

fn change(body: Value) -> Value {
    body
}

#[tokio::test]
async fn anyone_on_the_network_can_read_the_registry_but_only_the_computer_can_change_it() {
    let h = Harness::new();
    let lan = h.router(ListenerKind::Lan);
    let (status, _, body, _) = call(&lan, get("/api/sources")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["sources"][0]["source"]["id"], "bc-ptt");
    assert_eq!(
        body["sources"][0]["source"]["trust_class"],
        "highly_trusted"
    );
    assert_eq!(body["sources"][0]["changes"][0]["field"], "registered");

    let ask = change(json!({ "allow_display": false, "reason": "Terms forbid display." }));
    let (status, _, body, _) =
        call(&lan, send(Method::PUT, "/api/sources/bc-ptt", ask.clone())).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(
        body["error"]
            .as_str()
            .unwrap()
            .contains("only on the computer that runs the app")
    );
    assert!(
        sunshine_core::sources::get(&h.state.db, "bc-ptt")
            .unwrap()
            .unwrap()
            .allow_display
    );

    let (status, ..) = call(
        &h.router(ListenerKind::Local),
        send(Method::PUT, "/api/sources/bc-ptt", ask),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn a_source_change_needs_the_apps_own_origin_a_known_profile_and_a_reason() {
    let h = Harness::new();
    let r = h.router(ListenerKind::Local);
    let ask = json!({ "allow_export": false, "reason": "Not cleared yet." });

    let forged = send(Method::PUT, "/api/sources/bc-ptt", ask.clone())
        .header("origin", "http://evil.example");
    assert_eq!(call(&r, forged).await.0, StatusCode::FORBIDDEN);
    let ghost = send(Method::PUT, "/api/sources/bc-ptt", ask.clone()).header("x-profile", "ghost");
    assert_eq!(call(&r, ghost).await.0, StatusCode::BAD_REQUEST);

    let no_reason = json!({ "allow_export": false });
    let (status, _, body, _) = call(&r, send(Method::PUT, "/api/sources/bc-ptt", no_reason)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body["error"].as_str().unwrap().contains("Say why"));
    assert!(
        sunshine_core::sources::get(&h.state.db, "bc-ptt")
            .unwrap()
            .unwrap()
            .allow_export,
        "nothing changed"
    );

    let (status, _, body, _) = call(&r, send(Method::PUT, "/api/sources/nope", ask)).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
}

#[tokio::test]
async fn a_change_is_recorded_under_the_selected_profile_and_returned_with_the_history() {
    let h = Harness::new();
    let r = h.router(ListenerKind::Local);
    let req = send(
        Method::PUT,
        "/api/sources/bc-ptt",
        json!({ "status": "unverified", "allow_display": false, "reason": "Re-reading the licence." }),
    )
    .header("x-profile", "p2");
    let (status, _, body, _) = call(&r, req).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["source"]["status"], "unverified");
    assert_eq!(body["recorded"].as_array().unwrap().len(), 2);
    let first = &body["recorded"][0];
    assert_eq!(first["profile_id"], "p2");
    assert_eq!(first["reason"], "Re-reading the licence.");
    assert_eq!(first["old_text"], "Approved");
    assert_eq!(first["new_text"], "Unverified");
    assert_eq!(
        body["changes"].as_array().unwrap().len(),
        3,
        "two changes and the registration"
    );
    assert_eq!(
        body["changes"][2]["field"], "registered",
        "newest first, so the beginning is last"
    );
    assert_eq!(h.state.db.audit_count("source.status").unwrap(), 1);
}

#[tokio::test]
async fn loosening_a_rule_needs_the_licence_confirmation_and_the_api_says_so() {
    let h = Harness::new();
    let r = h.router(ListenerKind::Local);
    send_ok(&r, json!({ "allow_export": false, "reason": "Paused." })).await;

    let (status, _, body, _) = call(
        &r,
        send(
            Method::PUT,
            "/api/sources/bc-ptt",
            json!({ "allow_export": true, "reason": "Cleared." }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body["error"].as_str().unwrap().contains("licence terms"));

    let (status, ..) = call(
        &r,
        send(
            Method::PUT,
            "/api/sources/bc-ptt",
            json!({ "allow_export": true, "reason": "Cleared.", "reviewed_terms": true }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

async fn send_ok(r: &Router, body: Value) {
    let (status, _, resp, _) = call(r, send(Method::PUT, "/api/sources/bc-ptt", body)).await;
    assert_eq!(status, StatusCode::OK, "{resp}");
}

#[tokio::test]
async fn asking_for_no_change_is_explained() {
    let h = Harness::new();
    let (status, _, body, _) = call(
        &h.router(ListenerKind::Local),
        send(
            Method::PUT,
            "/api/sources/bc-ptt",
            json!({ "allow_display": true, "reason": "Same." }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        body["error"]
            .as_str()
            .unwrap()
            .contains("Nothing was changed")
    );
}

#[tokio::test]
async fn bad_values_are_rejected_with_readable_errors() {
    let h = Harness::new();
    let r = h.router(ListenerKind::Local);
    for (body, expected) in [
        (
            json!({ "status": "maybe", "reason": "x" }),
            "approved, unverified or excluded",
        ),
        (
            json!({ "trust_class": "great", "reason": "x" }),
            "highly trusted, trusted or questionable",
        ),
        (
            json!({ "reason": "x".repeat(400), "allow_display": false }),
            "300 characters",
        ),
    ] {
        let (status, _, resp, _) = call(&r, send(Method::PUT, "/api/sources/bc-ptt", body)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(resp["error"].as_str().unwrap().contains(expected), "{resp}");
    }
}

#[tokio::test]
async fn excluding_a_source_stops_the_data_check_and_hides_its_figures() {
    let h = Harness::new();
    let task = StubTask::new(Ok("unused"));
    h.state.set_scan_task(task.clone());
    let local = h.router(ListenerKind::Local);

    // The real task refuses an excluded source; mimic it with the registry check it uses.
    send_ok(
        &local,
        json!({ "status": "excluded", "reason": "Licence under review." }),
    )
    .await;
    let err = sunshine_core::sources::require(
        &h.state.db,
        "bc-ptt",
        sunshine_core::sources::Use::AutomatedRetrieval,
    )
    .unwrap_err()
    .to_string();
    assert!(err.contains("not approved"), "{err}");

    let (_, _, d, _) = call(&local, get("/api/dashboard")).await;
    let sales = d["measures"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == "sales_volume")
        .unwrap();
    assert_eq!(sales["status"], "unavailable");
    assert!(sales["reason"].as_str().unwrap().contains("not approved"));
    assert!(d["sales_volume"].is_null());
}

#[tokio::test]
async fn the_data_view_carries_each_sources_history() {
    let h = Harness::new();
    send_ok(
        &h.router(ListenerKind::Local),
        json!({ "allow_display": false, "reason": "Terms." }),
    )
    .await;
    let (_, _, body, _) = call(&h.router(ListenerKind::Lan), get("/api/data")).await;
    let history = body["sources"][0]["changes"].as_array().unwrap();
    assert_eq!(history.len(), 2);
    assert_eq!(history[0]["field_label"], "Display");
    assert_eq!(history[0]["reason"], "Terms.");
}

// ---- property records (ticket #11) -----------------------------------------------------------

fn property_body() -> Value {
    json!({
        "address": "12 Test Road",
        "community": "gibsons",
        "postal_code": "v0n 1v5",
        "pid": "008724806",
        "bedrooms": 3,
        "bathrooms": 2.5,
        "lot_size_sqft": 43560,
        "notes": [{
            "kind": "source_note",
            "body": "Typed from a page I saved.",
            "source_name": "A listing page",
            "observed_on": "2026-12-06",
        }],
    })
}

async fn add_property(r: &Router, profile: &str) -> Value {
    let req = send(Method::POST, "/api/properties", property_body()).header("x-profile", profile);
    let (status, _, body, _) = call(r, req).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body
}

#[tokio::test]
async fn property_writes_need_the_apps_own_origin_and_a_known_profile() {
    let h = Harness::new();
    let r = h.router(ListenerKind::Lan);
    let body = property_body();

    let forged = send(Method::POST, "/api/properties", body.clone())
        .header("x-profile", "p1")
        .header("origin", "http://evil.example");
    assert_eq!(call(&r, forged).await.0, StatusCode::FORBIDDEN);

    let anonymous = send(Method::POST, "/api/properties", body.clone());
    let (status, _, resp, _) = call(&r, anonymous).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(resp["error"], "Choose a profile first.");

    let ghost = send(Method::POST, "/api/properties", body).header("x-profile", "ghost");
    assert_eq!(call(&r, ghost).await.0, StatusCode::BAD_REQUEST);

    let (_, _, list, _) = call(&r, get("/api/properties?archived=true")).await;
    assert_eq!(list["properties"].as_array().unwrap().len(), 0);

    // Every other write needs the same.
    let id = add_property(&r, "p1").await["property"]["id"]
        .as_i64()
        .unwrap();
    for (method, path, body) in [
        (
            Method::PUT,
            format!("/api/properties/{id}"),
            property_body(),
        ),
        (
            Method::POST,
            format!("/api/properties/{id}/archive"),
            json!({}),
        ),
        (
            Method::POST,
            format!("/api/properties/{id}/restore"),
            json!({}),
        ),
        (
            Method::POST,
            format!("/api/properties/{id}/notes"),
            json!({ "kind": "source_note", "body": "x" }),
        ),
    ] {
        let forged = send(method.clone(), &path, body.clone())
            .header("x-profile", "p1")
            .header("origin", "http://evil.example");
        assert_eq!(call(&r, forged).await.0, StatusCode::FORBIDDEN, "{path}");
        let anonymous = send(method, &path, body);
        assert_eq!(
            call(&r, anonymous).await.0,
            StatusCode::BAD_REQUEST,
            "{path}"
        );
    }
}

#[tokio::test]
async fn a_property_goes_through_its_whole_life_from_any_device() {
    let h = Harness::new();
    // The second user's device is on the network, not the owner's computer.
    let r = h.router(ListenerKind::Lan);

    let made = add_property(&r, "p1").await;
    let p = &made["property"];
    let id = p["id"].as_i64().unwrap();
    assert_eq!(p["address"], "12 Test Road");
    assert_eq!(p["postal_code"], "V0N 1V5");
    assert_eq!(p["pid"], "008-724-806");
    assert_eq!(p["community_name"], "Gibsons, BC");
    assert_eq!(p["collection_method"], "manual");
    assert_eq!(p["created_by"], "p1");
    assert_eq!(made["notes"][0]["created_by"], "p1");
    assert_eq!(made["notes"][0]["collection_method"], "manual");

    // Viewing needs no profile and no origin.
    let (status, _, view, _) = call(&r, get(&format!("/api/properties/{id}"))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(view["property"]["bathrooms"], 2.5);
    let (_, _, list, _) = call(&r, get("/api/properties")).await;
    assert_eq!(list["properties"].as_array().unwrap().len(), 1);
    assert!(list["communities"].as_array().unwrap().len() >= 6);
    assert_eq!(list["archived_count"], 0);

    // The other profile edits it. Both are attributed.
    let mut edit = property_body();
    edit.as_object_mut().unwrap().remove("notes");
    edit["bedrooms"] = json!(4);
    edit["year_built"] = json!(1995);
    let put =
        send(Method::PUT, &format!("/api/properties/{id}"), edit.clone()).header("x-profile", "p2");
    let (status, _, edited, _) = call(&r, put).await;
    assert_eq!(status, StatusCode::OK, "{edited}");
    assert_eq!(edited["property"]["bedrooms"], 4);
    assert_eq!(edited["property"]["updated_by"], "p2");
    assert_eq!(edited["property"]["created_by"], "p1");
    let newest = &edited["changes"][0];
    assert_eq!(
        (newest["action"].as_str(), newest["profile_id"].as_str()),
        (Some("edited"), Some("p2"))
    );
    assert_eq!(edited["changes"].as_array().unwrap().len(), 3);

    // Saving it again unchanged is refused.
    let again = send(Method::PUT, &format!("/api/properties/{id}"), edit).header("x-profile", "p2");
    let (status, _, resp, _) = call(&r, again).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(resp["error"].as_str().unwrap().contains("Nothing changed"));

    // A link is added later, under the profile that added it.
    let note = send(
        Method::POST,
        &format!("/api/properties/{id}/notes"),
        json!({ "kind": "reference", "body": "Listing page", "url": "https://example.com/listing" }),
    )
    .header("x-profile", "p2");
    let (status, _, with_link, _) = call(&r, note).await;
    assert_eq!(status, StatusCode::OK, "{with_link}");
    assert_eq!(with_link["notes"][0]["kind"], "reference");
    assert_eq!(with_link["notes"][0]["created_by"], "p2");

    // Archive it: it leaves the list but nothing is lost.
    let archive = send(
        Method::POST,
        &format!("/api/properties/{id}/archive"),
        json!({ "reason": "Sold." }),
    )
    .header("x-profile", "p1");
    let (status, _, archived, _) = call(&r, archive).await;
    assert_eq!(status, StatusCode::OK, "{archived}");
    assert_eq!(archived["property"]["archived_by"], "p1");
    assert_eq!(archived["changes"][0]["reason"], "Sold.");
    let (_, _, list, _) = call(&r, get("/api/properties")).await;
    assert_eq!(list["properties"].as_array().unwrap().len(), 0);
    assert_eq!(list["archived_count"], 1);
    let (_, _, list, _) = call(&r, get("/api/properties?archived=true")).await;
    assert_eq!(list["properties"].as_array().unwrap().len(), 1);

    // While archived it cannot be changed.
    let blocked = send(
        Method::PUT,
        &format!("/api/properties/{id}"),
        property_body(),
    )
    .header("x-profile", "p1");
    let (status, _, resp, _) = call(&r, blocked).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(resp["error"].as_str().unwrap().contains("Restore"));

    let restore = send(
        Method::POST,
        &format!("/api/properties/{id}/restore"),
        json!({}),
    )
    .header("x-profile", "p2");
    let (status, _, restored, _) = call(&r, restore).await;
    assert_eq!(status, StatusCode::OK, "{restored}");
    assert!(restored["property"]["archived_at"].is_null());
    let (_, _, list, _) = call(&r, get("/api/properties")).await;
    assert_eq!(list["properties"].as_array().unwrap().len(), 1);

    for (action, n) in [
        ("property.create", 1),
        ("property.edit", 1),
        ("property.note", 1),
        ("property.archive", 1),
        ("property.restore", 1),
    ] {
        assert_eq!(h.state.db.audit_count(action).unwrap(), n, "{action}");
    }
}

fn seen_body(day: &str, status: &str, price: Option<i64>) -> Value {
    json!({
        "listing_number": "r3164590",
        "observation": {
            "observed_on": day,
            "status": status,
            "asking_price": price,
            "source_name": "Zealty",
            "source_url": "https://www.zealty.ca/property/x",
        },
    })
}

#[tokio::test]
async fn daily_summaries_and_regions_are_settings_of_one_profile() {
    let h = Harness::new();
    let r = h.router(ListenerKind::Lan);

    let (s, settings) = as_profile(&r, "p2", get("/api/alerts/settings")).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(settings["frequency"], "each");
    let regions = settings["regions"].as_array().unwrap();
    assert_eq!(regions.len(), 6);
    assert!(regions.iter().all(|g| g["enabled"] == true));

    // p2 turns Sechelt off and asks for one summary per property per day.
    let (s, after) = as_profile(
        &r,
        "p2",
        send(
            Method::PUT,
            "/api/alerts/settings/regions",
            json!({ "rules": { "sechelt": false } }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{after}");
    let sechelt = after["regions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["id"] == "sechelt")
        .unwrap();
    assert_eq!(sechelt["enabled"], false);
    assert_eq!(sechelt["name"], "Sechelt, BC");
    let (s, after) = as_profile(
        &r,
        "p2",
        send(
            Method::PUT,
            "/api/alerts/settings/frequency",
            json!({ "frequency": "daily" }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{after}");
    assert_eq!(after["frequency"], "daily");
    let (_, p1) = as_profile(&r, "p1", get("/api/alerts/settings")).await;
    assert_eq!(p1["frequency"], "each", "p1's own");
    assert!(
        p1["regions"]
            .as_array()
            .unwrap()
            .iter()
            .all(|g| g["enabled"] == true)
    );

    // p1 adds a property in Gibsons and one in Sechelt. p2 hears of the first only.
    let id = add_property(&r, "p1").await["property"]["id"]
        .as_i64()
        .unwrap();
    let mut wharf = property_body();
    wharf["address"] = json!("2 Wharf Rd");
    wharf["community"] = json!("sechelt");
    wharf["pid"] = json!("008-724-807");
    let (s, _) = as_profile(&r, "p1", send(Method::POST, "/api/properties", wharf)).await;
    assert_eq!(s, StatusCode::OK);
    let (_, inbox) = as_profile(&r, "p2", get("/api/alerts")).await;
    assert_eq!(inbox["alerts"].as_array().unwrap().len(), 1);
    assert_eq!(inbox["alerts"][0]["address"], "12 Test Road");
    assert_eq!(inbox["frequency"], "daily");

    // A listing and a price cut on that property are folded into the same day's summary.
    let (_, added) = as_profile(
        &r,
        "p1",
        send(
            Method::POST,
            &format!("/api/properties/{id}/listings"),
            seen_body("2026-12-01", "active", Some(949_000)),
        ),
    )
    .await;
    let lid = added["listings"][0]["id"].as_i64().unwrap();
    as_profile(
        &r,
        "p1",
        send(
            Method::POST,
            &format!("/api/listings/{lid}/observations"),
            json!({ "observed_on": "2026-12-05", "status": "active", "asking_price": 925_000, "source_name": "Zealty" }),
        ),
    )
    .await;
    let (_, inbox) = as_profile(&r, "p2", get("/api/alerts")).await;
    assert_eq!(inbox["alerts"].as_array().unwrap().len(), 1, "one summary");
    assert_eq!(inbox["unread"], 1);
    let item = &inbox["alerts"][0];
    assert_eq!(item["entries"].as_array().unwrap().len(), 3);
    assert_eq!(
        item["kind_labels"],
        json!(["New property", "Listing added", "Price cut"])
    );
    let ids = item["ids"].clone();
    let (_, n) = as_profile(&r, "p2", get("/api/alerts/unread")).await;
    assert_eq!(n["unread"], 1);
    // p1 asked for nothing, so p1 sees p2-made changes one by one. p1 made none here.
    let (_, p1_inbox) = as_profile(&r, "p1", get("/api/alerts")).await;
    assert_eq!(p1_inbox["alerts"].as_array().unwrap().len(), 0);

    // The whole summary is read, then dismissed, in one request each.
    let (s, read) = as_profile(
        &r,
        "p2",
        send(Method::POST, "/api/alerts/read", json!({ "ids": ids })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{read}");
    assert_eq!(read["unread"], 0);
    let (s, gone) = as_profile(
        &r,
        "p2",
        send(Method::POST, "/api/alerts/dismiss", json!({ "ids": ids })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{gone}");
    assert_eq!(gone["alerts"].as_array().unwrap().len(), 0);
    let (_, kept) = as_profile(&r, "p2", get("/api/alerts?dismissed=true")).await;
    assert_eq!(kept["alerts"][0]["entries"].as_array().unwrap().len(), 3);

    // Mistakes are answered in plain words. An alert that is not p2's is not found.
    let (s, bad) = as_profile(
        &r,
        "p2",
        send(Method::POST, "/api/alerts/read", json!({ "ids": [] })),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert!(bad["error"].as_str().unwrap().contains("Choose"));
    let (s, _) = as_profile(
        &r,
        "p2",
        send(
            Method::POST,
            "/api/alerts/read",
            json!({ "ids": [999_999] }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, bad) = as_profile(
        &r,
        "p2",
        send(
            Method::PUT,
            "/api/alerts/settings/frequency",
            json!({ "frequency": "hourly" }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert!(bad["error"].as_str().unwrap().contains("daily summary"));
    let (s, bad) = as_profile(
        &r,
        "p2",
        send(
            Method::PUT,
            "/api/alerts/settings/regions",
            json!({ "rules": { "atlantis": true } }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert!(bad["error"].as_str().unwrap().contains("not a region"));

    // These need the app's own origin like every other change.
    for (method, path, body) in [
        (
            Method::PUT,
            "/api/alerts/settings/frequency",
            json!({ "frequency": "each" }),
        ),
        (
            Method::PUT,
            "/api/alerts/settings/regions",
            json!({ "rules": { "sechelt": true } }),
        ),
        (Method::POST, "/api/alerts/read", json!({ "ids": [1] })),
        (Method::POST, "/api/alerts/dismiss", json!({ "ids": [1] })),
    ] {
        let forged = send(method, path, body)
            .header("x-profile", "p2")
            .header("origin", "http://evil.example");
        assert_eq!(call(&r, forged).await.0, StatusCode::FORBIDDEN, "{path}");
    }
}

async fn as_profile(r: &Router, profile: &str, req: Req) -> (StatusCode, Value) {
    let (status, _, body, _) = call(r, req.header("x-profile", profile)).await;
    (status, body)
}

#[tokio::test]
async fn alerts_queue_per_profile_and_last_viewed_says_what_changed_since() {
    let h = Harness::new();
    let r = h.router(ListenerKind::Lan);

    // p1 adds a property. p2 is alerted, p1 is not, and the property is new to p2 only.
    let id = add_property(&r, "p1").await["property"]["id"]
        .as_i64()
        .unwrap();
    let (s, mine) = as_profile(&r, "p1", get("/api/alerts")).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(mine["alerts"].as_array().unwrap().len(), 0);
    let (_, theirs) = as_profile(&r, "p2", get("/api/alerts")).await;
    assert_eq!(theirs["unread"], 1);
    assert_eq!(theirs["alerts"][0]["kinds"][0], "new_property");
    assert_eq!(theirs["alerts"][0]["address"], "12 Test Road");
    assert_eq!(theirs["alerts"][0]["entries"][0]["caused_by"], "p1");
    let (_, n) = as_profile(&r, "p2", get("/api/alerts/unread")).await;
    assert_eq!(n["unread"], 1);

    let (_, list) = as_profile(&r, "p1", get("/api/properties")).await;
    assert!(
        list["properties"][0]["last_viewed_at"].is_string(),
        "p1 added it, so p1 has seen it"
    );
    assert_eq!(list["properties"][0]["unseen"], 0);
    let (_, list) = as_profile(&r, "p2", get("/api/properties")).await;
    assert!(
        list["properties"][0]["last_viewed_at"].is_null(),
        "never opened by p2"
    );
    let (_, _, bare, _) = call(&r, get("/api/properties")).await;
    assert!(bare["properties"][0]["last_viewed_at"].is_null());

    // p2 opens it: the page learns the date from before this visit, then the visit is recorded and
    // the alert about this property is read.
    let (_, page) = as_profile(&r, "p2", get(&format!("/api/properties/{id}"))).await;
    assert!(page["last_viewed_at"].is_null());
    let (s, viewed) = as_profile(
        &r,
        "p2",
        send(
            Method::POST,
            &format!("/api/properties/{id}/viewed"),
            json!({}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{viewed}");
    assert!(viewed["viewed_at"].is_string());
    let (_, again) = as_profile(&r, "p2", get(&format!("/api/properties/{id}"))).await;
    assert_eq!(again["last_viewed_at"], viewed["viewed_at"]);
    let (_, p1_page) = as_profile(&r, "p1", get(&format!("/api/properties/{id}"))).await;
    assert_ne!(
        p1_page["last_viewed_at"], viewed["viewed_at"],
        "p1's date is its own"
    );
    let (_, n) = as_profile(&r, "p2", get("/api/alerts/unread")).await;
    assert_eq!(n["unread"], 0);

    // p2 turns price cuts off for itself. p1 adds a listing and a price cut.
    let (s, settings) = as_profile(
        &r,
        "p2",
        send(
            Method::PUT,
            "/api/alerts/settings/defaults",
            json!({ "rules": { "price_cut": false } }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{settings}");
    assert_eq!(settings["defaults"]["price_cut"], false);
    let (_, p1_settings) = as_profile(&r, "p1", get("/api/alerts/settings")).await;
    assert_eq!(
        p1_settings["defaults"]["price_cut"], true,
        "p2's choice is not p1's"
    );
    assert_eq!(p1_settings["properties"][0]["address"], "12 Test Road");
    assert_eq!(p1_settings["properties"][0]["mode"], "default");

    let (s, added) = as_profile(
        &r,
        "p1",
        send(
            Method::POST,
            &format!("/api/properties/{id}/listings"),
            seen_body("2026-12-01", "active", Some(949_000)),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{added}");
    let lid = added["listings"][0]["id"].as_i64().unwrap();
    let (s, _) = as_profile(
        &r,
        "p1",
        send(
            Method::POST,
            &format!("/api/listings/{lid}/observations"),
            json!({ "observed_on": "2026-12-05", "status": "active", "asking_price": 925_000, "source_name": "Zealty" }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK);

    let (_, theirs) = as_profile(&r, "p2", get("/api/alerts")).await;
    assert_eq!(
        theirs["unread"], 1,
        "the listing alerts, the price cut was switched off"
    );
    assert_eq!(theirs["alerts"][0]["kinds"][0], "listing_added");
    assert_eq!(
        theirs["alerts"][0]["entries"][0]["observation"]["asking_price"],
        949_000
    );
    let (_, list) = as_profile(&r, "p2", get("/api/properties")).await;
    assert_eq!(
        list["properties"][0]["unseen"], 2,
        "two sightings recorded by p1 since p2 looked"
    );
    let (_, list) = as_profile(&r, "p1", get("/api/properties")).await;
    assert_eq!(
        list["properties"][0]["unseen"], 0,
        "p1's own entries are not news to p1"
    );

    // p2 mutes this one property, then reads and dismisses.
    let (s, muted) = as_profile(
        &r,
        "p2",
        send(
            Method::PUT,
            &format!("/api/alerts/settings/properties/{id}"),
            json!({ "mode": "off" }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{muted}");
    assert_eq!(muted["properties"][0]["mode"], "off");
    assert_eq!(muted["properties"][0]["effective"]["status_changed"], false);
    let alert_id = theirs["alerts"][0]["id"].as_i64().unwrap();
    let (s, after) = as_profile(
        &r,
        "p2",
        send(
            Method::POST,
            &format!("/api/alerts/{alert_id}/read"),
            json!({}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(after["unread"], 0);
    let (s, after) = as_profile(
        &r,
        "p2",
        send(
            Method::POST,
            &format!("/api/alerts/{alert_id}/dismiss"),
            json!({}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    // Only the dismissed one leaves the inbox. The earlier one was read, which keeps it listed.
    assert_eq!(after["alerts"].as_array().unwrap().len(), 1);
    assert_eq!(after["alerts"][0]["kinds"][0], "new_property");
    let (_, kept) = as_profile(&r, "p2", get("/api/alerts?dismissed=true")).await;
    assert_eq!(
        kept["alerts"].as_array().unwrap().len(),
        2,
        "dismissed alerts are kept"
    );

    // One profile cannot read or dismiss the other's alerts.
    let (s, _) = as_profile(
        &r,
        "p1",
        send(
            Method::POST,
            &format!("/api/alerts/{alert_id}/dismiss"),
            json!({}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // Bad requests are refused in plain words, and a missing profile is refused.
    let (s, bad) = as_profile(
        &r,
        "p1",
        send(
            Method::PUT,
            "/api/alerts/settings/defaults",
            json!({ "rules": { "nope": true } }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert!(bad["error"].as_str().unwrap().contains("not a kind"));
    let (s, _, _, _) = call(&r, get("/api/alerts")).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = as_profile(
        &r,
        "p1",
        send(Method::POST, "/api/properties/9999/viewed", json!({})),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // Changing settings needs the app's own origin, like every other change.
    let (s, _, _, _) = call(
        &r,
        send(
            Method::PUT,
            "/api/alerts/settings/defaults",
            json!({ "rules": { "price_cut": true } }),
        )
        .header("x-profile", "p1")
        .header("origin", "http://evil.example"),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn a_listing_is_mapped_to_a_property_seen_again_and_moved_if_it_was_mapped_wrongly() {
    let h = Harness::new();
    let r = h.router(ListenerKind::Lan);
    let first = add_property(&r, "p1").await["property"]["id"]
        .as_i64()
        .unwrap();
    let mut other = property_body();
    other["address"] = json!("14 Other Road");
    other["pid"] = json!("008-724-807");
    let (status, _, made, _) = call(
        &r,
        send(Method::POST, "/api/properties", other).header("x-profile", "p1"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{made}");
    let second = made["property"]["id"].as_i64().unwrap();

    // A listing is added to a property, and the property's physical details do not change.
    let before = call(&r, get(&format!("/api/properties/{first}"))).await.2;
    let add = send(
        Method::POST,
        &format!("/api/properties/{first}/listings"),
        seen_body("2026-12-05", "active", Some(949_000)),
    )
    .header("x-profile", "p1");
    let (status, _, added, _) = call(&r, add).await;
    assert_eq!(status, StatusCode::OK, "{added}");
    assert_eq!(added["property"], before["property"]);
    let listing = &added["listings"][0];
    assert_eq!(listing["property_id"], first);
    assert_eq!(listing["listing_number"], "R3164590");
    assert_eq!(listing["created_by"], "p1");
    assert_eq!(listing["current"]["asking_price"], 949_000);
    assert_eq!(listing["current"]["status_label"], "Active");
    let lid = listing["id"].as_i64().unwrap();

    // The list says what each property's listing last looked like.
    let (_, _, list, _) = call(&r, get("/api/properties")).await;
    let rows = list["properties"].as_array().unwrap();
    let listed = rows.iter().find(|p| p["id"] == first).unwrap();
    assert_eq!(listed["current_listing"]["status"], "active");
    assert_eq!(listed["current_listing"]["observed_on"], "2026-12-05");
    assert!(rows.iter().find(|p| p["id"] == second).unwrap()["current_listing"].is_null());

    // The same listing number cannot be added again, on this property or another.
    for to in [first, second] {
        let again = send(
            Method::POST,
            &format!("/api/properties/{to}/listings"),
            seen_body("2026-12-05", "active", None),
        )
        .header("x-profile", "p2");
        let (status, _, resp, _) = call(&r, again).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(
            resp["error"].as_str().unwrap().contains("already exists"),
            "{resp}"
        );
    }

    // Seen again later at a lower price: history grows, the current state follows.
    let seen_again = send(
        Method::POST,
        &format!("/api/listings/{lid}/observations"),
        json!({ "observed_on": "2026-12-06", "status": "active", "asking_price": 925_000, "source_name": "REW" }),
    )
    .header("x-profile", "p2");
    let (status, _, again, _) = call(&r, seen_again).await;
    assert_eq!(status, StatusCode::OK, "{again}");
    assert_eq!(again["property"]["id"], first);
    let l = &again["listings"][0];
    assert_eq!(l["observations"].as_array().unwrap().len(), 2);
    assert_eq!(l["current"]["asking_price"], 925_000);
    assert_eq!(l["current"]["created_by"], "p2");

    // The history says what each sighting shows, and which earlier sighting it is compared with.
    let newest = &l["observations"][0];
    assert_eq!(newest["events"][0]["kind"], "price_cut");
    assert_eq!(newest["events"][0]["change_dollars"], -24_000);
    assert_eq!(newest["events"][0]["change_percent"], -2.5);
    assert_eq!(newest["compared_with"]["observed_on"], "2026-12-05");
    assert_eq!(newest["compared_with"]["source_name"], "Zealty");
    let oldest = &l["observations"][1];
    assert_eq!(oldest["events"][0]["kind"], "first_seen");
    assert!(oldest["compared_with"].is_null());
    assert_eq!(l["current"]["events"][0]["kind"], "price_cut");

    // It was mapped to the wrong house. Moving it keeps what was seen and records the move.
    let mv = send(
        Method::POST,
        &format!("/api/listings/{lid}/move"),
        json!({ "property_id": second, "reason": "Typed the wrong house." }),
    )
    .header("x-profile", "p2");
    let (status, _, moved, _) = call(&r, mv).await;
    assert_eq!(status, StatusCode::OK, "{moved}");
    assert_eq!(moved["property"]["id"], second);
    let l = &moved["listings"][0];
    assert_eq!(l["observations"].as_array().unwrap().len(), 2);
    assert_eq!(l["moves"][0]["from_address"], "12 Test Road");
    assert_eq!(l["moves"][0]["to_address"], "14 Other Road");
    assert_eq!(l["moves"][0]["profile_id"], "p2");
    let (_, _, old, _) = call(&r, get(&format!("/api/properties/{first}"))).await;
    assert_eq!(old["listings"].as_array().unwrap().len(), 0);

    for (action, n) in [
        ("listing.create", 1),
        ("listing.observe", 1),
        ("listing.move", 1),
    ] {
        assert_eq!(h.state.db.audit_count(action).unwrap(), n, "{action}");
    }
}

#[tokio::test]
async fn listing_writes_need_the_apps_own_origin_a_profile_and_sensible_input() {
    let h = Harness::new();
    let r = h.router(ListenerKind::Lan);
    let pid = add_property(&r, "p1").await["property"]["id"]
        .as_i64()
        .unwrap();
    let lid = {
        let add = send(
            Method::POST,
            &format!("/api/properties/{pid}/listings"),
            seen_body("2026-12-05", "active", None),
        )
        .header("x-profile", "p1");
        call(&r, add).await.2["listings"][0]["id"].as_i64().unwrap()
    };
    let seen = json!({ "observed_on": "2026-12-05", "status": "sold", "source_name": "Zealty" });
    for (path, body) in [
        (
            format!("/api/properties/{pid}/listings"),
            seen_body("2026-12-05", "active", None),
        ),
        (format!("/api/listings/{lid}/observations"), seen.clone()),
        (
            format!("/api/listings/{lid}/move"),
            json!({ "property_id": pid }),
        ),
    ] {
        let forged = send(Method::POST, &path, body.clone())
            .header("x-profile", "p1")
            .header("origin", "http://evil.example");
        assert_eq!(call(&r, forged).await.0, StatusCode::FORBIDDEN, "{path}");
        let anonymous = send(Method::POST, &path, body);
        assert_eq!(
            call(&r, anonymous).await.0,
            StatusCode::BAD_REQUEST,
            "{path}"
        );
    }

    let post =
        |path: String, body: Value| send(Method::POST, &path, body).header("x-profile", "p1");
    let observe = format!("/api/listings/{lid}/observations");
    let error = |resp: &Value| resp["error"].as_str().unwrap().to_string();

    let mut bad = seen.clone();
    bad["status"] = json!("for sale");
    let (status, _, resp, _) = call(&r, post(observe.clone(), bad)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(error(&resp).contains("listed status"), "{resp}");

    let mut bad = seen.clone();
    bad["asking_price"] = json!("cheap");
    let (status, _, resp, _) = call(&r, post(observe.clone(), bad)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(error(&resp).contains("Check the numbers"), "{resp}");

    let (status, _, resp, _) = call(&r, post(observe.clone(), json!({}))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(error(&resp).contains("Enter the day"), "{resp}");

    // A link must be a plain web address.
    let mut bad = seen.clone();
    bad["source_url"] = json!("javascript:alert(1)");
    let (status, _, resp, _) = call(&r, post(observe, bad)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(error(&resp).contains("http"), "{resp}");

    // Unknown properties and listings are not found; a move needs a real target.
    for (path, body) in [
        (
            "/api/properties/99/listings".to_string(),
            seen_body("2026-12-05", "active", None),
        ),
        ("/api/listings/99/observations".to_string(), seen.clone()),
        ("/api/listings/abc/observations".to_string(), seen.clone()),
        (
            "/api/listings/99/move".to_string(),
            json!({ "property_id": pid }),
        ),
        (
            format!("/api/listings/{lid}/move"),
            json!({ "property_id": 99 }),
        ),
    ] {
        let (status, _, resp, _) = call(&r, post(path.clone(), body)).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{path}: {resp}");
    }
    let (status, _, resp, _) = call(
        &r,
        post(
            format!("/api/listings/{lid}/move"),
            json!({ "property_id": pid }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(error(&resp).contains("already belongs"), "{resp}");
}

#[tokio::test]
async fn property_mistakes_get_readable_answers() {
    let h = Harness::new();
    let r = h.router(ListenerKind::Lan);
    let post = |body: Value| send(Method::POST, "/api/properties", body).header("x-profile", "p1");
    let error = |resp: &Value| resp["error"].as_str().unwrap().to_string();

    let (status, _, resp, _) = call(&r, post(json!({ "community": "gibsons" }))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(error(&resp).contains("Enter the address"), "{resp}");

    let (status, _, resp, _) = call(
        &r,
        post(json!({ "address": "1 A St", "community": "area-a" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(error(&resp).contains("listed community"), "{resp}");

    let (status, _, resp, _) = call(
        &r,
        post(json!({ "address": "1 A St", "community": "gibsons", "bedrooms": "three" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(error(&resp).contains("Check the numbers"), "{resp}");

    let (status, _, resp, _) = call(
        &r,
        post(json!({ "address": "1 A St", "community": "gibsons", "pid": "123" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(error(&resp).contains("nine digits"), "{resp}");

    // A link that is not a plain web address is refused, so it can never become a clickable link.
    add_property(&r, "p1").await;
    for bad in [
        "javascript:alert(1)",
        "https://zealty.ca@evil.example/",
        "file:///C:/x",
    ] {
        let note = send(
            Method::POST,
            "/api/properties/1/notes",
            json!({ "kind": "reference", "body": "Link", "url": bad }),
        )
        .header("x-profile", "p1");
        let (status, _, resp, _) = call(&r, note).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
        assert!(error(&resp).contains("http"), "{resp}");
    }

    // The same property twice is refused and points at the existing record.
    let (status, _, resp, _) = call(&r, post(property_body())).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(error(&resp).contains("record 1"), "{resp}");

    // Unknown records are not found, and a bad number is not a crash.
    for path in [
        "/api/properties/99",
        "/api/properties/abc",
        "/api/properties/0",
        "/api/properties/-1",
    ] {
        let (status, _, resp, _) = call(&r, get(path)).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
        assert!(error(&resp).contains("no property record"), "{path}");
    }
    let put = send(Method::PUT, "/api/properties/99", property_body()).header("x-profile", "p1");
    assert_eq!(call(&r, put).await.0, StatusCode::NOT_FOUND);

    // Records cannot be deleted through the API.
    let delete = send(Method::DELETE, "/api/properties/1", json!({}));
    let status = call(&r, delete).await.0;
    assert!(
        status == StatusCode::NOT_FOUND || status == StatusCode::METHOD_NOT_ALLOWED,
        "{status}"
    );
    let (_, _, list, _) = call(&r, get("/api/properties")).await;
    assert_eq!(list["properties"].as_array().unwrap().len(), 1);
}
