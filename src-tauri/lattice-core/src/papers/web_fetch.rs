//! A page's own HTML, as its server sends it.

use crate::link_preview::is_public_ip;
use crate::util::err;
use encoding_rs::{Encoding, UTF_8};
use reqwest::blocking::Response;
use reqwest::header::{HeaderMap, CONTENT_TYPE, COOKIE, LOCATION, REFERER, SET_COOKIE};
use std::collections::BTreeMap;
use std::net::{IpAddr, SocketAddr};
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
    /// No whole answer came back, so nothing was learned about the page.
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

/// Proxies that answer DNS with stand-in addresses (Clash's fake-ip) take
/// them from here, so a public site may resolve into it.
fn is_reachable_unasked(ip: IpAddr) -> bool {
    let stand_in = matches!(ip, IpAddr::V4(ip) if matches!(ip.octets(), [198, 18 | 19, ..]));
    stand_in || is_public_ip(ip)
}

/// The address to connect to, refused when any the host names is this
/// computer's or its network's.
fn public_address(url: &reqwest::Url) -> Result<SocketAddr, DownloadError> {
    let addresses = url
        .socket_addrs(|| None)
        .map_err(|error| DownloadError { message: err(error), offline: true })?;
    match addresses.first() {
        Some(first) if addresses.iter().all(|a| is_reachable_unasked(a.ip())) => Ok(*first),
        _ => Err(failed("Lattice does not open a local network address on its own.")),
    }
}

/// For an address a service is about to be asked to open unasked.
pub(super) fn require_public(url: &str) -> Result<(), String> {
    let url = reqwest::Url::parse(url).map_err(err)?;
    public_address(&url)?;
    Ok(())
}

/// A page the writer named.
pub(super) fn fetch_web_html(url: &str) -> Result<Download, DownloadError> {
    fetch(url, false)
}

/// A page nobody asked for just now, or an address a page chose: every hop
/// must be on the public network.
pub(super) fn fetch_public_html(url: &str) -> Result<Download, DownloadError> {
    fetch(url, true)
}

fn fetch(url: &str, public_only: bool) -> Result<Download, DownloadError> {
    let (response, url) = open(url, public_only, None)?;
    let response = response.error_for_status().map_err(unreached)?;
    let headers = response.headers().clone();
    let bytes = super::read_capped(response, LARGEST_PAGE)
        .map_err(|error| DownloadError { message: err(error), offline: true })?
        .ok_or_else(|| failed("The webpage HTML exceeds the 16 MB limit."))?;
    let html = decode(&headers, &bytes).ok_or_else(|| failed("The address is not a webpage."))?;
    Ok(Download { html, url: url.to_string() })
}

/// A picture a page shows, refused off the public network like anything else a
/// page chose; `None` when it is larger than `limit`. `referrer` is sent
/// because some image hosts answer only the page's own readers.
pub(super) fn fetch_public_picture(
    url: &str, referrer: &str, limit: usize,
) -> Result<Option<Vec<u8>>, DownloadError> {
    let (response, _) = open(url, true, Some(referrer))?;
    let status = response.status();
    // A busy or failing server says nothing about the picture.
    let busy = status.as_u16() == 429 || status.is_server_error();
    let response = response
        .error_for_status()
        .map_err(|error| DownloadError { message: err(error), offline: busy })?;
    super::read_capped(response, limit)
        .map_err(|error| DownloadError { message: err(error), offline: true })
}

/// The answer at the end of the redirects, and its address. They are followed
/// here rather than by the client so that cookies set on the way are sent
/// back: some publishers redirect in a loop without them.
fn open(
    url: &str, public_only: bool, referrer: Option<&str>,
) -> Result<(Response, reqwest::Url), DownloadError> {
    let mut url = reqwest::Url::parse(url).map_err(|error| failed(err(error)))?;
    let mut cookies: BTreeMap<(String, String), String> = BTreeMap::new();
    for _ in 0..=MOST_REDIRECTS {
        let host = url.host_str().unwrap_or_default().to_string();
        let sent: Vec<String> = cookies
            .iter()
            .filter(|((of, _), _)| *of == host)
            .map(|((_, name), value)| format!("{name}={value}"))
            .collect();
        let mut client =
            crate::http::blocking_as(super::LITERATURE_USER_AGENT, Duration::from_secs(30))
                .redirect(reqwest::redirect::Policy::none());
        if public_only {
            client = client.resolve(&host, public_address(&url)?);
        }
        let client = client.build().map_err(|error| failed(err(error)))?;
        let mut request = client.get(url.clone());
        if let Some(referrer) = referrer.filter(|referrer| referrer.starts_with("http")) {
            request = request.header(REFERER, referrer);
        }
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
        return Ok((response, url));
    }
    Err(failed("The webpage redirects too many times."))
}

/// The text in the encoding the server or the page declares, UTF-8 otherwise;
/// `None` for a file that is not text.
fn decode(headers: &HeaderMap, bytes: &[u8]) -> Option<String> {
    let marked = Encoding::for_bom(bytes).is_some();
    let binary = bytes.starts_with(b"%PDF-") || bytes.iter().take(4096).any(|b| *b == 0);
    if binary && !marked {
        return None;
    }
    let named = |text: &str| {
        let after = &text[text.find("charset=")? + "charset=".len()..];
        let label = after.trim_start_matches(['"', '\'']);
        let end = label.find(['"', '\'', ';', ' ', '>', '/']).unwrap_or(label.len());
        Encoding::for_label(&label.as_bytes()[..end])
    };
    let sent = headers.get(CONTENT_TYPE).and_then(|v| v.to_str().ok());
    let encoding = sent
        .and_then(|kind| named(&kind.to_ascii_lowercase()))
        .or_else(|| {
            let head = &bytes[..bytes.len().min(4096)];
            named(&String::from_utf8_lossy(head).to_ascii_lowercase())
        })
        .unwrap_or(UTF_8);
    Some(encoding.decode(bytes).0.into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A page is decoded in the character set it declares.
    #[test]
    fn a_page_is_read_in_the_encoding_it_declares() {
        // From scottaaronson.com/writings/bignumbers.html, which is windows-1252.
        let page = b"<meta content=\"text/html; charset=windows-1252\" http-equiv=\"Content-Type\"><p>neither aware of the other\x92s?</p>";
        let text = decode(&HeaderMap::new(), page).unwrap();
        assert!(text.ends_with("neither aware of the other\u{2019}s?</p>"), "{text}");
        assert_eq!(decode(&HeaderMap::new(), b"%PDF-1.7 ..."), None);
        assert_eq!(decode(&HeaderMap::new(), b"PK\x03\x04\x14\0\0\0"), None);
    }

    #[test]
    fn an_unasked_request_stays_off_the_local_network() {
        for url in
            ["http://127.0.0.1:8080/x", "http://192.168.1.1/", "http://[::1]/", "http://10.0.0.5/"]
        {
            assert!(require_public(url).is_err(), "{url}");
        }
        // 198.18.0.0/15 is where Clash's fake-ip answers come from.
        for url in ["http://93.184.215.14/", "http://198.18.0.12/"] {
            assert!(require_public(url).is_ok(), "{url}");
        }
    }

    /// A page chooses its pictures' addresses; none reaches the local network.
    #[test]
    fn a_picture_is_never_asked_of_the_local_network() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let local = format!("http://{}/figure.png", listener.local_addr().unwrap());
        assert!(fetch_public_picture(&local, "", 10).is_err());
        listener.set_nonblocking(true).unwrap();
        assert_eq!(listener.accept().unwrap_err().kind(), std::io::ErrorKind::WouldBlock);
    }
}
