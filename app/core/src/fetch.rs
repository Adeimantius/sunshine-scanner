//! Getting the publisher's files. Two implementations of one trait:
//!
//! * [`HttpFetcher`] reads the BC Data Catalogue over HTTPS.
//! * [`DirFetcher`] reads a folder laid out like the project's `downloads/` cache
//!   (`pkg_<year>.json` and `municipal_monthly_<year>.csv`), for offline use and tests.

use std::path::PathBuf;
use std::time::Duration;

use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::Value;

use crate::error::{Error, Result};

pub const PACKAGE_URL: &str =
    "https://catalogue.data.gov.bc.ca/api/3/action/package_show?id=property-transfer-tax-data-";
const USER_AGENT: &str = "sunshine-scanner/0.1 (personal research)";
const MAX_PACKAGE_BYTES: u64 = 2 * 1024 * 1024;
const MAX_CSV_BYTES: u64 = 40 * 1024 * 1024;

/// What the catalogue says about one year's municipal monthly CSV.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackageInfo {
    pub year: i32,
    pub dataset_slug: String,
    pub resource_url: String,
    /// The publisher's last-modified time for the file, as UTC (`2026-11-16T20:24:02Z`).
    pub resource_modified: String,
    /// When this information was obtained from the publisher.
    pub retrieved_at: String,
}

pub trait Fetcher: Send + Sync {
    /// `Ok(None)` means the publisher has no dataset for that year (yet).
    fn package(&self, year: i32) -> Result<Option<PackageInfo>>;
    /// The CSV bytes and the time they were collected.
    fn csv(&self, package: &PackageInfo) -> Result<(Vec<u8>, String)>;
}

pub fn iso(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Secs, true)
}

/// Picks the municipal monthly CSV out of a CKAN `package_show` response.
pub fn parse_package(year: i32, json: &Value, retrieved_at: &str) -> Result<PackageInfo> {
    let result = json
        .get("result")
        .ok_or_else(|| Error::Upstream(format!("The {year} dataset description had no result.")))?;
    let slug = result
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let resources = result
        .get("resources")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            Error::Upstream(format!("The {year} dataset description lists no files."))
        })?;
    for res in resources {
        let text = |k: &str| res.get(k).and_then(Value::as_str).unwrap_or_default();
        let label = format!("{} {}", text("name"), text("url")).to_lowercase();
        if label.contains("unicip") && text("format").eq_ignore_ascii_case("csv") {
            let modified = text("last_modified");
            let modified = if modified.len() >= 19 {
                format!("{}Z", &modified[..19])
            } else {
                String::new()
            };
            return Ok(PackageInfo {
                year,
                dataset_slug: slug,
                resource_url: text("url").to_string(),
                resource_modified: modified,
                retrieved_at: retrieved_at.to_string(),
            });
        }
    }
    Err(Error::Upstream(format!(
        "The {year} dataset has no municipal monthly CSV file."
    )))
}

/// Only HTTPS files hosted by the BC government are downloaded, whatever a catalogue entry says.
pub fn check_download_url(url: &str) -> Result<()> {
    let rest = url.strip_prefix("https://").ok_or_else(|| {
        Error::Upstream(format!(
            "Refusing to download {url}: it is not an https address."
        ))
    })?;
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = host
        .rsplit('@')
        .next()
        .unwrap_or_default()
        .split(':')
        .next()
        .unwrap_or_default();
    if host == "gov.bc.ca" || host.ends_with(".gov.bc.ca") {
        Ok(())
    } else {
        Err(Error::Upstream(format!(
            "Refusing to download from {host}: it is not a BC government site."
        )))
    }
}

pub struct HttpFetcher {
    agent: ureq::Agent,
}

impl HttpFetcher {
    pub fn new() -> Self {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(90)))
            .user_agent(USER_AGENT)
            .tls_config(
                ureq::tls::TlsConfig::builder()
                    .provider(ureq::tls::TlsProvider::NativeTls)
                    .build(),
            )
            .build();
        HttpFetcher {
            agent: config.into(),
        }
    }
}

impl Default for HttpFetcher {
    fn default() -> Self {
        Self::new()
    }
}

fn describe(e: &ureq::Error, what: &str) -> Error {
    Error::Upstream(format!(
        "Could not get {what}: {e}. Check the internet connection and try again."
    ))
}

impl Fetcher for HttpFetcher {
    fn package(&self, year: i32) -> Result<Option<PackageInfo>> {
        let url = format!("{PACKAGE_URL}{year}");
        let mut response = match self.agent.get(&url).call() {
            Ok(r) => r,
            Err(ureq::Error::StatusCode(404)) => return Ok(None),
            Err(e) => return Err(describe(&e, &format!("the {year} dataset description"))),
        };
        let bytes = response
            .body_mut()
            .with_config()
            .limit(MAX_PACKAGE_BYTES)
            .read_to_vec()
            .map_err(|e| describe(&e, &format!("the {year} dataset description")))?;
        let json: Value = serde_json::from_slice(&bytes).map_err(|_| {
            Error::Upstream(format!("The {year} dataset description was not readable."))
        })?;
        parse_package(year, &json, &iso(Utc::now())).map(Some)
    }

    fn csv(&self, package: &PackageInfo) -> Result<(Vec<u8>, String)> {
        check_download_url(&package.resource_url)?;
        let what = format!("the {} file", package.year);
        let mut response = self
            .agent
            .get(&package.resource_url)
            .call()
            .map_err(|e| describe(&e, &what))?;
        let bytes = response
            .body_mut()
            .with_config()
            .limit(MAX_CSV_BYTES)
            .read_to_vec()
            .map_err(|e| describe(&e, &what))?;
        Ok((bytes, iso(Utc::now())))
    }
}

/// Reads `pkg_<year>.json` and `municipal_monthly_<year>.csv` from a folder. "Collected at" is
/// each file's modified time, which is when the file was downloaded into the cache.
pub struct DirFetcher {
    dir: PathBuf,
}

impl DirFetcher {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        DirFetcher { dir: dir.into() }
    }

    fn mtime(path: &std::path::Path) -> Result<String> {
        let modified = std::fs::metadata(path)?.modified()?;
        Ok(iso(DateTime::<Utc>::from(modified)))
    }
}

impl Fetcher for DirFetcher {
    fn package(&self, year: i32) -> Result<Option<PackageInfo>> {
        let path = self.dir.join(format!("pkg_{year}.json"));
        if !path.exists() {
            return Ok(None);
        }
        let json: Value = serde_json::from_slice(&std::fs::read(&path)?)
            .map_err(|_| Error::Upstream(format!("{} is not readable JSON.", path.display())))?;
        parse_package(year, &json, &Self::mtime(&path)?).map(Some)
    }

    fn csv(&self, package: &PackageInfo) -> Result<(Vec<u8>, String)> {
        let path = self
            .dir
            .join(format!("municipal_monthly_{}.csv", package.year));
        let bytes = std::fs::read(&path)
            .map_err(|e| Error::Upstream(format!("Could not read {}: {e}", path.display())))?;
        Ok((bytes, Self::mtime(&path)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn package_json() -> Value {
        json!({ "result": {
            "name": "property-transfer-tax-data-2026",
            "resources": [
                { "name": "Data Dictionary 2026", "url": "https://x/dd.pdf", "format": "PDF", "last_modified": "2022-05-03T00:00:00" },
                { "name": "Municipal Monthly", "url": "https://catalogue.data.gov.bc.ca/dataset/a/resource/b/download/municipal_monthly_2026.csv",
                  "format": "CSV", "last_modified": "2026-11-16T20:24:02.123456" },
                { "name": "Provincial Monthly", "url": "https://x/provincial_monthly_2026.csv", "format": "CSV", "last_modified": "2026-11-16T20:00:00" }
            ] } })
    }

    #[test]
    fn picks_the_municipal_csv_and_normalises_its_modified_time() {
        let p = parse_package(2026, &package_json(), "2026-12-05T17:00:00Z").unwrap();
        assert_eq!(p.dataset_slug, "property-transfer-tax-data-2026");
        assert!(p.resource_url.ends_with("municipal_monthly_2026.csv"));
        assert_eq!(p.resource_modified, "2026-11-16T20:24:02Z");
        assert_eq!(p.retrieved_at, "2026-12-05T17:00:00Z");
    }

    #[test]
    fn explains_a_package_without_the_file() {
        let none = json!({ "result": { "name": "x", "resources": [] } });
        assert!(
            parse_package(2026, &none, "t")
                .unwrap_err()
                .to_string()
                .contains("no municipal monthly CSV")
        );
        assert!(parse_package(2026, &json!({}), "t").is_err());
        assert!(parse_package(2026, &json!({"result": {"name": "x"}}), "t").is_err());
    }

    #[test]
    fn downloads_only_from_bc_government_https_hosts() {
        for ok in [
            "https://catalogue.data.gov.bc.ca/dataset/a/download/f.csv",
            "https://gov.bc.ca/f.csv",
            "https://catalogue.data.gov.bc.ca:443/f.csv",
        ] {
            assert!(check_download_url(ok).is_ok(), "{ok}");
        }
        for bad in [
            "http://catalogue.data.gov.bc.ca/f.csv",
            "https://evil.example/f.csv",
            "https://gov.bc.ca.evil.example/f.csv",
            "https://evilgov.bc.ca/f.csv",
            "https://catalogue.data.gov.bc.ca@evil.example/f.csv",
            "ftp://catalogue.data.gov.bc.ca/f.csv",
            "file:///C:/secrets.csv",
        ] {
            assert!(check_download_url(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn dir_fetcher_reads_the_cache_layout() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("pkg_2026.json"), package_json().to_string()).unwrap();
        std::fs::write(dir.path().join("municipal_monthly_2026.csv"), "a,b\n1,2\n").unwrap();
        let f = DirFetcher::new(dir.path());
        assert!(f.package(2025).unwrap().is_none());
        let p = f.package(2026).unwrap().unwrap();
        assert!(p.retrieved_at.ends_with('Z'));
        let (bytes, at) = f.csv(&p).unwrap();
        assert_eq!(bytes, b"a,b\n1,2\n");
        assert!(at.ends_with('Z'));

        std::fs::remove_file(dir.path().join("municipal_monthly_2026.csv")).unwrap();
        assert!(
            f.csv(&p)
                .unwrap_err()
                .to_string()
                .contains("Could not read")
        );
    }
}
