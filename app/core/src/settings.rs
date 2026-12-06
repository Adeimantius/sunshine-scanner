//! Server settings: where the app listens and where reports are written.
//!
//! The app has no login, so the network boundary is the access control. These rules keep the
//! default narrow (this computer only) and make any wider listening address a deliberate choice.

use std::net::{IpAddr, SocketAddr, TcpListener};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::db::Db;
use crate::error::{Error, Result};

pub const DEFAULT_PORT: u16 = 8787;
pub const MAX_EXTRA_HOSTS: usize = 8;
const SETTINGS_KEY: &str = "server";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerSettings {
    /// Address the app listens on. Defaults to this computer only.
    pub bind_address: IpAddr,
    pub port: u16,
    /// Explicit confirmation that a non-private, non-loopback listening address is intended.
    pub allow_non_private: bool,
    /// Extra host names (not IP addresses) that are accepted in the `Host` header.
    pub extra_hosts: Vec<String>,
    pub reports_dir: PathBuf,
}

impl ServerSettings {
    pub fn defaults(data_dir: &Path) -> Self {
        ServerSettings {
            bind_address: IpAddr::from([127, 0, 0, 1]),
            port: DEFAULT_PORT,
            allow_non_private: false,
            extra_hosts: Vec::new(),
            reports_dir: data_dir.join("reports"),
        }
    }

    pub fn socket_addr(&self) -> SocketAddr {
        SocketAddr::new(self.bind_address, self.port)
    }
}

/// Raw values from the settings form. Numbers arrive wide so out-of-range values can be reported.
#[derive(Clone, Debug, Deserialize)]
pub struct ServerSettingsInput {
    pub bind_address: String,
    pub port: i64,
    #[serde(default)]
    pub allow_non_private: bool,
    #[serde(default)]
    pub extra_hosts: Vec<String>,
    pub reports_dir: String,
}

/// True for loopback, RFC 1918 / unique-local, and link-local addresses.
pub fn is_private_or_local(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_link_local(),
        IpAddr::V6(v6) => v6.is_loopback() || v6.is_unique_local() || v6.is_unicast_link_local(),
    }
}

/// Validates the form values. Returns the settings to save plus non-blocking warnings.
///
/// `active` is the address the running server holds, so keeping the current address does not
/// trigger a false "port already in use" warning.
pub fn validate(
    input: &ServerSettingsInput,
    active: Option<SocketAddr>,
) -> Result<(ServerSettings, Vec<String>)> {
    let mut warnings = Vec::new();

    let bind_address: IpAddr = input.bind_address.trim().parse().map_err(|_| {
        Error::validation("Enter a valid IP address, for example 127.0.0.1 or 192.168.1.20.")
    })?;

    if !(1..=65535).contains(&input.port) {
        return Err(Error::validation("Enter a port from 1 to 65535."));
    }
    let port = input.port as u16;

    if !is_private_or_local(bind_address) && !input.allow_non_private {
        let which = if bind_address.is_unspecified() {
            "listens on every network connection of this computer, including any that reach the internet"
        } else {
            "is not a private or local address"
        };
        return Err(Error::validation(format!(
            "{bind_address} {which}. Choose a private address such as 192.168.1.20, \
             or confirm that you want this address."
        )));
    }

    let extra_hosts = normalize_extra_hosts(&input.extra_hosts)?;
    let reports_dir = validate_reports_dir(&input.reports_dir, &mut warnings)?;

    let wanted = SocketAddr::new(bind_address, port);
    if Some(wanted) != active {
        match TcpListener::bind(wanted) {
            Ok(listener) => drop(listener),
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => warnings.push(format!(
                "Port {port} is already in use on {bind_address}. The app cannot listen there \
                 until the other program stops, and will run on this computer only."
            )),
            Err(e) if e.kind() == std::io::ErrorKind::AddrNotAvailable => warnings.push(format!(
                "This computer does not currently have the address {bind_address}. The app will \
                 run on this computer only until it does."
            )),
            Err(e) => warnings.push(format!("The app could not test {wanted}: {e}")),
        }
    }

    let allow_non_private = input.allow_non_private && !is_private_or_local(bind_address);

    Ok((
        ServerSettings {
            bind_address,
            port,
            allow_non_private,
            extra_hosts,
            reports_dir,
        },
        warnings,
    ))
}

fn normalize_extra_hosts(raw: &[String]) -> Result<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    for entry in raw.iter().map(|s| s.trim()).filter(|s| !s.is_empty()) {
        let lower = entry.to_ascii_lowercase();
        let (name, port) = match lower.rsplit_once(':') {
            Some((n, p)) => (n, Some(p)),
            None => (lower.as_str(), None),
        };
        if let Some(p) = port
            && p.parse::<u16>().map(|p| p == 0).unwrap_or(true)
        {
            return Err(Error::validation(format!(
                "\"{entry}\" has an invalid port. Use a number from 1 to 65535."
            )));
        }
        if name.parse::<IpAddr>().is_ok() {
            return Err(Error::validation(format!(
                "\"{entry}\" is an IP address. IP addresses of this computer are accepted \
                 automatically; list host names only."
            )));
        }
        let valid_label = |l: &str| {
            !l.is_empty()
                && l.len() <= 63
                && !l.starts_with('-')
                && !l.ends_with('-')
                && l.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        };
        if name.len() > 253 || !name.split('.').all(valid_label) {
            return Err(Error::validation(format!(
                "\"{entry}\" is not a valid host name. Use letters, digits, hyphens and dots."
            )));
        }
        if !out.contains(&lower) {
            out.push(lower);
        }
    }
    if out.len() > MAX_EXTRA_HOSTS {
        return Err(Error::validation(format!(
            "List at most {MAX_EXTRA_HOSTS} extra host names."
        )));
    }
    Ok(out)
}

fn validate_reports_dir(raw: &str, warnings: &mut Vec<String>) -> Result<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(Error::validation("Enter a folder for saved reports."));
    }
    let path = PathBuf::from(trimmed);
    if !path.is_absolute() {
        return Err(Error::validation(
            "Enter the full path of the reports folder, for example D:\\Reports.",
        ));
    }
    ensure_writable_dir(&path).map_err(|e| {
        Error::validation(format!(
            "The app cannot write to \"{}\": {e}. Choose a folder you can write to.",
            path.display()
        ))
    })?;
    if path.ancestors().any(|a| a.join(".git").exists()) {
        warnings.push(
            "This folder is inside a git repository. Reports hold personal research, so keep \
             them out of version control."
                .into(),
        );
    }
    Ok(path)
}

/// Creates the directory if needed and proves it is writable by writing and removing a file.
pub fn ensure_writable_dir(path: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(path)?;
    let probe = path.join(format!(".write-test-{}", std::process::id()));
    std::fs::write(&probe, b"ok")?;
    std::fs::remove_file(&probe)
}

/// Loads saved settings, falling back to defaults. A saved wide address without its explicit
/// confirmation (for example from an edited database) is replaced by the local default.
pub fn load(db: &Db, data_dir: &Path) -> Result<ServerSettings> {
    let defaults = ServerSettings::defaults(data_dir);
    let Some(raw) = db.get_setting(SETTINGS_KEY)? else {
        return Ok(defaults);
    };
    let Ok(mut s) = serde_json::from_str::<ServerSettings>(&raw) else {
        tracing::warn!("saved server settings could not be read; using defaults");
        return Ok(defaults);
    };
    if s.port == 0 {
        s.port = DEFAULT_PORT;
    }
    if !is_private_or_local(s.bind_address) && !s.allow_non_private {
        s.bind_address = defaults.bind_address;
    }
    Ok(s)
}

pub fn save(db: &Db, settings: &ServerSettings) -> Result<()> {
    let raw = serde_json::to_string(settings).map_err(|e| Error::Internal(e.to_string()))?;
    db.set_setting(SETTINGS_KEY, &raw)
}

/// This computer's likely LAN address, found without sending any packet: connecting a UDP
/// socket only selects a route, and the chosen local address is read back.
pub fn primary_lan_ip() -> Option<IpAddr> {
    let socket = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    let ip = socket.local_addr().ok()?.ip();
    (!ip.is_unspecified() && !ip.is_loopback()).then_some(ip)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(dir: &Path) -> ServerSettingsInput {
        ServerSettingsInput {
            bind_address: "127.0.0.1".into(),
            port: 8787,
            allow_non_private: false,
            extra_hosts: vec![],
            reports_dir: dir.display().to_string(),
        }
    }

    #[test]
    fn classifies_addresses() {
        for ok in [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.9",
            "192.168.1.20",
            "169.254.1.1",
            "::1",
            "fd00::1",
            "fe80::1",
        ] {
            assert!(is_private_or_local(ok.parse().unwrap()), "{ok}");
        }
        for bad in ["0.0.0.0", "8.8.8.8", "203.0.113.5", "::", "2001:db8::1"] {
            assert!(!is_private_or_local(bad.parse().unwrap()), "{bad}");
        }
    }

    #[test]
    fn accepts_private_address_without_override() {
        let dir = tempfile::tempdir().unwrap();
        let mut i = input(dir.path());
        i.bind_address = "192.168.1.20".into();
        i.port = 8080;
        let (s, _) = validate(&i, Some("192.168.1.20:8080".parse().unwrap())).unwrap();
        assert_eq!(s.socket_addr(), "192.168.1.20:8080".parse().unwrap());
        assert!(!s.allow_non_private);
    }

    #[test]
    fn refuses_public_and_unspecified_addresses_without_override() {
        let dir = tempfile::tempdir().unwrap();
        for ip in ["0.0.0.0", "8.8.8.8"] {
            let mut i = input(dir.path());
            i.bind_address = ip.into();
            let err = validate(&i, None).unwrap_err().to_string();
            assert!(err.contains(ip), "{err}");
        }
    }

    #[test]
    fn override_allows_unspecified_address() {
        let dir = tempfile::tempdir().unwrap();
        let mut i = input(dir.path());
        i.bind_address = "0.0.0.0".into();
        i.allow_non_private = true;
        let (s, _) = validate(&i, Some("0.0.0.0:8787".parse().unwrap())).unwrap();
        assert!(s.allow_non_private);
    }

    #[test]
    fn override_flag_is_dropped_for_private_addresses() {
        let dir = tempfile::tempdir().unwrap();
        let mut i = input(dir.path());
        i.allow_non_private = true;
        let (s, _) = validate(&i, Some("127.0.0.1:8787".parse().unwrap())).unwrap();
        assert!(!s.allow_non_private);
    }

    #[test]
    fn rejects_bad_ip_and_ports() {
        let dir = tempfile::tempdir().unwrap();
        let mut i = input(dir.path());
        i.bind_address = "not-an-ip".into();
        assert!(validate(&i, None).is_err());
        for port in [0, -1, 65536, 100000] {
            let mut i = input(dir.path());
            i.port = port;
            assert!(validate(&i, None).is_err(), "{port}");
        }
        for port in [1, 80, 65535] {
            let mut i = input(dir.path());
            i.port = port;
            let r = validate(
                &i,
                Some(SocketAddr::new("127.0.0.1".parse().unwrap(), port as u16)),
            );
            assert!(r.is_ok(), "{port}");
        }
    }

    #[test]
    fn warns_when_port_is_in_use() {
        let dir = tempfile::tempdir().unwrap();
        let taken = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut i = input(dir.path());
        i.port = taken.local_addr().unwrap().port() as i64;
        let (_, warnings) = validate(&i, None).unwrap();
        assert!(
            warnings.iter().any(|w| w.contains("already in use")),
            "{warnings:?}"
        );
        // Keeping the address the running server holds is not a conflict.
        let (_, warnings) = validate(&i, Some(taken.local_addr().unwrap())).unwrap();
        assert!(warnings.iter().all(|w| !w.contains("already in use")));
    }

    #[test]
    fn normalizes_extra_hosts() {
        let hosts = normalize_extra_hosts(&[
            " Scanner.LAN ".into(),
            "scanner.lan".into(),
            "".into(),
            "pc:9000".into(),
        ])
        .unwrap();
        assert_eq!(hosts, vec!["scanner.lan", "pc:9000"]);
        assert!(normalize_extra_hosts(&["192.168.1.2".into()]).is_err());
        assert!(normalize_extra_hosts(&["bad host".into()]).is_err());
        assert!(normalize_extra_hosts(&["-bad.lan".into()]).is_err());
        assert!(normalize_extra_hosts(&["a:0".into()]).is_err());
        assert!(normalize_extra_hosts(&["a:99999".into()]).is_err());
        let many: Vec<String> = (0..9).map(|n| format!("h{n}.lan")).collect();
        assert!(normalize_extra_hosts(&many).is_err());
    }

    #[test]
    fn reports_dir_must_be_absolute_and_writable() {
        let dir = tempfile::tempdir().unwrap();
        let mut i = input(dir.path());
        i.reports_dir = "relative/path".into();
        assert!(validate(&i, None).is_err());
        i.reports_dir = "  ".into();
        assert!(validate(&i, None).is_err());

        // A new nested folder is created.
        let nested = dir.path().join("a").join("b");
        i.reports_dir = nested.display().to_string();
        validate(&i, Some("127.0.0.1:8787".parse().unwrap())).unwrap();
        assert!(nested.is_dir());

        // A path under a regular file cannot be created.
        let file = dir.path().join("file.txt");
        std::fs::write(&file, "x").unwrap();
        i.reports_dir = file.join("sub").display().to_string();
        assert!(validate(&i, None).is_err());
    }

    #[test]
    fn load_falls_back_and_never_widens_without_confirmation() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open_in_memory().unwrap();
        let s = load(&db, dir.path()).unwrap();
        assert_eq!(s, ServerSettings::defaults(dir.path()));

        let mut wide = ServerSettings::defaults(dir.path());
        wide.bind_address = "0.0.0.0".parse().unwrap();
        save(&db, &wide).unwrap();
        assert_eq!(
            load(&db, dir.path()).unwrap().bind_address,
            "127.0.0.1".parse::<IpAddr>().unwrap()
        );

        wide.allow_non_private = true;
        save(&db, &wide).unwrap();
        assert_eq!(
            load(&db, dir.path()).unwrap().bind_address,
            "0.0.0.0".parse::<IpAddr>().unwrap()
        );

        db.set_setting(SETTINGS_KEY, "{not json").unwrap();
        assert_eq!(
            load(&db, dir.path()).unwrap(),
            ServerSettings::defaults(dir.path())
        );
    }
}
