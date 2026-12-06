//! Request safeguards that stand in for a login.
//!
//! The app has no authentication, so a web page opened in a browser on this network could try to
//! talk to it. Two checks close that route:
//!
//! * **Host check** (stops DNS rebinding): the `Host` header must be an IP address, `localhost`,
//!   or a host name the owner listed, on the port this listener serves.
//! * **Origin check** (stops cross-site requests): state-changing requests must carry an `Origin`
//!   (or, failing that, `Referer`) that is exactly the address the request was sent to.

use std::net::IpAddr;
use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::{HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::Response;

use crate::api::json_error;
use crate::state::{AppState, Listener};

/// A parsed `host[:port]`, lower-cased, with any trailing dot removed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Authority {
    pub host: String,
    /// `None` when the header had no port.
    pub port: Option<u16>,
}

impl Authority {
    pub fn parse(raw: &str) -> Option<Authority> {
        let raw = raw.trim();
        if raw.is_empty() || raw.len() > 300 || raw.contains(['@', '/', '\\', '?', '#', ' ']) {
            return None;
        }
        let (host, port) = if let Some(rest) = raw.strip_prefix('[') {
            let (inside, after) = rest.split_once(']')?;
            let port = match after {
                "" => None,
                a => Some(a.strip_prefix(':')?),
            };
            (format!("[{inside}]"), port)
        } else {
            match raw.rsplit_once(':') {
                Some((h, p)) if !h.contains(':') => (h.to_string(), Some(p)),
                Some(_) => return None, // unbracketed IPv6 is not valid here
                None => (raw.to_string(), None),
            }
        };
        let port = match port {
            None => None,
            Some(p) => Some(p.parse::<u16>().ok().filter(|p| *p != 0)?),
        };
        let host = host.trim_end_matches('.').to_ascii_lowercase();
        if host.is_empty() {
            return None;
        }
        Some(Authority { host, port })
    }

    fn effective_port(&self) -> u16 {
        self.port.unwrap_or(80)
    }

    fn is_ip_literal(&self) -> bool {
        let h = self.host.trim_start_matches('[').trim_end_matches(']');
        h.parse::<IpAddr>().is_ok()
    }
}

/// True when `authority` is an acceptable `Host` for a listener on `port`.
///
/// IP addresses cannot be used for DNS rebinding, so any IP literal on the right port is fine.
/// Other names must be `localhost` or listed in `extra_hosts` (entries are `name` or `name:port`).
pub fn host_allowed(authority: &Authority, port: u16, extra_hosts: &[String]) -> bool {
    if authority.effective_port() != port {
        // An entry with its own port can still match (reverse proxy on another port).
        return extra_hosts
            .iter()
            .any(|entry| entry_matches(entry, authority, port, true));
    }
    authority.is_ip_literal()
        || authority.host == "localhost"
        || extra_hosts
            .iter()
            .any(|entry| entry_matches(entry, authority, port, false))
}

fn entry_matches(
    entry: &str,
    authority: &Authority,
    listener_port: u16,
    explicit_only: bool,
) -> bool {
    let Some(entry) = Authority::parse(entry) else {
        return false;
    };
    if entry.host != authority.host {
        return false;
    }
    match entry.port {
        Some(p) => p == authority.effective_port(),
        None => !explicit_only && authority.effective_port() == listener_port,
    }
}

/// Extracts the authority of an `Origin` (`http://host:port`) or `Referer` (full URL) value.
pub fn origin_authority(value: &str) -> Option<Authority> {
    let rest = value.trim().strip_prefix("http://")?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    Authority::parse(&rest[..end])
}

fn is_state_changing(method: &Method) -> bool {
    !matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS)
}

pub async fn guard(State(state): State<Arc<AppState>>, req: Request, next: Next) -> Response {
    let listener = req.extensions().get::<Listener>().copied();
    let Some(listener) = listener else {
        return json_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Server is misconfigured.",
        );
    };
    let extra_hosts = state.extra_hosts();

    let host = req
        .headers()
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .and_then(Authority::parse);
    let Some(host) = host.filter(|h| host_allowed(h, listener.port, &extra_hosts)) else {
        return json_error(
            StatusCode::FORBIDDEN,
            "This address is not allowed. Open the app with its IP address or a host name listed in the server settings.",
        );
    };

    if is_state_changing(req.method()) {
        let origin = req
            .headers()
            .get(header::ORIGIN)
            .or_else(|| req.headers().get(header::REFERER))
            .and_then(|v| v.to_str().ok())
            .and_then(origin_authority);
        // Same origin means the request's origin is exactly the address it was sent to.
        let same = origin
            .map(|o| o.host == host.host && o.effective_port() == host.effective_port())
            .unwrap_or(false);
        if !same {
            return json_error(
                StatusCode::FORBIDDEN,
                "This request did not come from the app itself, so it was refused.",
            );
        }
    }

    let mut response = next.run(req).await;
    let headers = response.headers_mut();
    let set = |h: &mut axum::http::HeaderMap, name: header::HeaderName, value: &'static str| {
        h.insert(name, HeaderValue::from_static(value));
    };
    set(headers, header::X_CONTENT_TYPE_OPTIONS, "nosniff");
    // Not `no-referrer`: that makes some browser requests send `Origin: null`, which the origin
    // check (correctly) refuses. `same-origin` keeps the app's own requests identifiable while
    // sending nothing to other sites.
    set(headers, header::REFERRER_POLICY, "same-origin");
    set(headers, header::X_FRAME_OPTIONS, "DENY");
    set(
        headers,
        header::CONTENT_SECURITY_POLICY,
        "default-src 'self'; img-src 'self' data:; style-src 'self'; script-src 'self'; \
         connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'",
    );
    if !headers.contains_key(header::CACHE_CONTROL) {
        set(headers, header::CACHE_CONTROL, "no-store");
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(s: &str) -> Authority {
        Authority::parse(s).unwrap_or_else(|| panic!("should parse: {s}"))
    }

    #[test]
    fn parses_authorities() {
        assert_eq!(
            a("Example.COM:8080"),
            Authority {
                host: "example.com".into(),
                port: Some(8080)
            }
        );
        assert_eq!(
            a("localhost"),
            Authority {
                host: "localhost".into(),
                port: None
            }
        );
        assert_eq!(
            a("[::1]:9"),
            Authority {
                host: "[::1]".into(),
                port: Some(9)
            }
        );
        assert_eq!(a("host.lan.:80").host, "host.lan");
        for bad in [
            "", "a b", "a@b", "a/b", "a:0", "a:70000", "a:x", "::1", "[::1", "[::1]x", ":80",
        ] {
            assert!(Authority::parse(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn allows_ip_literals_and_localhost_on_the_listener_port() {
        let none: Vec<String> = vec![];
        for ok in [
            "127.0.0.1:8787",
            "192.168.1.20:8787",
            "[::1]:8787",
            "localhost:8787",
        ] {
            assert!(host_allowed(&a(ok), 8787, &none), "{ok}");
        }
        for bad in [
            "127.0.0.1:9",
            "localhost",
            "evil.example:8787",
            "evil.example",
            "127.0.0.1.evil.test:8787",
        ] {
            assert!(!host_allowed(&a(bad), 8787, &none), "{bad}");
        }
    }

    #[test]
    fn default_port_matches_a_listener_on_port_80() {
        let none: Vec<String> = vec![];
        assert!(host_allowed(&a("192.168.1.2"), 80, &none));
        assert!(!host_allowed(&a("192.168.1.2"), 8787, &none));
    }

    #[test]
    fn listed_host_names_are_allowed_on_the_listener_port_only() {
        let extra = vec!["scanner.lan".to_string()];
        assert!(host_allowed(&a("scanner.lan:8787"), 8787, &extra));
        assert!(host_allowed(&a("SCANNER.lan:8787"), 8787, &extra));
        assert!(!host_allowed(&a("scanner.lan:9999"), 8787, &extra));
        assert!(!host_allowed(&a("other.lan:8787"), 8787, &extra));
    }

    #[test]
    fn listed_host_with_a_port_matches_that_port() {
        let extra = vec!["scanner.lan:80".to_string()];
        assert!(host_allowed(&a("scanner.lan"), 8787, &extra));
        assert!(!host_allowed(&a("scanner.lan:8787"), 8787, &extra));
    }

    #[test]
    fn extracts_origin_and_referer_authorities() {
        assert_eq!(
            origin_authority("http://192.168.1.2:8787"),
            Some(a("192.168.1.2:8787"))
        );
        assert_eq!(
            origin_authority("http://192.168.1.2:8787/some/page?x=1"),
            Some(a("192.168.1.2:8787"))
        );
        assert_eq!(origin_authority("https://192.168.1.2:8787"), None);
        assert_eq!(origin_authority("null"), None);
        assert_eq!(origin_authority("http://evil.test@192.168.1.2:8787/"), None);
    }
}
