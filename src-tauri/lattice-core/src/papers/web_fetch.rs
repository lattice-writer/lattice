//! A page's own HTML, as its server sends it.

use crate::util::err;
use reqwest::header::{COOKIE, LOCATION, SET_COOKIE};
use std::collections::BTreeMap;
use std::time::Duration;

/// Pages with their figures and fonts written into the HTML run to several
/// megabytes.
const LARGEST_PAGE: usize = 16 * 1024 * 1024;
const MOST_REDIRECTS: usize = 10;

pub(super) struct Download {
    pub(super) html: String,
    /// Where the redirects ended: the page's own links are read against it.
    pub(super) url: String,
}

#[derive(Debug)]
pub(super) struct DownloadError {
    pub(super) message: String,
    /// No server was reached, so nothing was learned about the page.
    pub(super) offline: bool,
}

impl From<DownloadError> for String {
    fn from(error: DownloadError) -> String {
        error.message
    }
}

fn failed(message: impl Into<String>) -> DownloadError {
    DownloadError { message: message.into(), offline: false }
}

fn unreached(error: reqwest::Error) -> DownloadError {
    DownloadError { offline: error.is_connect() || error.is_timeout(), message: err(error) }
}

/// Redirects are followed here rather than by the client so that cookies set
/// on the way are sent back: some publishers redirect in a loop without them.
pub(super) fn fetch_web_html(url: &str) -> Result<Download, DownloadError> {
    let client = crate::http::blocking_as(super::LITERATURE_USER_AGENT, Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|error| failed(err(error)))?;
    let mut url = reqwest::Url::parse(url).map_err(|error| failed(err(error)))?;
    let mut cookies: BTreeMap<(String, String), String> = BTreeMap::new();
    for _ in 0..=MOST_REDIRECTS {
        let host = url.host_str().unwrap_or_default().to_string();
        let sent: Vec<String> = cookies
            .iter()
            .filter(|((of, _), _)| *of == host)
            .map(|((_, name), value)| format!("{name}={value}"))
            .collect();
        let mut request = client.get(url.clone());
        if !sent.is_empty() {
            request = request.header(COOKIE, sent.join("; "));
        }
        let response = request.send().map_err(unreached)?;
        for set in response.headers().get_all(SET_COOKIE) {
            let pair = set.to_str().ok().and_then(|v| v.split(';').next()?.split_once('='));
            if let Some((name, value)) = pair {
                let key = (host.clone(), name.trim().to_string());
                cookies.insert(key, value.trim().to_string());
            }
        }
        if response.status().is_redirection() {
            let location = response.headers().get(LOCATION).and_then(|v| v.to_str().ok());
            url = location
                .and_then(|to| url.join(to).ok())
                .filter(|to| matches!(to.scheme(), "http" | "https"))
                .ok_or_else(|| failed("The webpage redirects nowhere."))?;
            continue;
        }
        let response = response.error_for_status().map_err(unreached)?;
        let bytes = super::read_capped(response, LARGEST_PAGE)
            .map_err(|error| failed(err(error)))?
            .ok_or_else(|| failed("The webpage HTML exceeds the 16 MB limit."))?;
        let html = String::from_utf8_lossy(&bytes).into_owned();
        return Ok(Download { html, url: url.to_string() });
    }
    Err(failed("The webpage redirects too many times."))
}
