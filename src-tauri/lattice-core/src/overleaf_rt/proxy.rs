//! The connection under the realtime websocket, through the proxy the other
//! Overleaf requests use.
//!
//! tokio-tungstenite dials the server itself and knows no proxy, so on a
//! network that only lets traffic out through one, sync worked while the live
//! channel timed out. The choice is left to hyper-util's [`Matcher`], which is
//! what reqwest asks (HTTPS_PROXY, ALL_PROXY, NO_PROXY, then the macOS or
//! Windows system proxy), so the handshake and the websocket cannot disagree
//! about it. Like reqwest it evaluates no PAC file.

use super::USER_AGENT;
use hyper_util::client::proxy::matcher::{Intercept, Matcher};
use std::io;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::http::Uri;

/// A proxy that accepts the connection and then says nothing would otherwise
/// hold the join forever.
const TUNNEL_TIMEOUT: Duration = Duration::from_secs(20);
/// Far more than any proxy's answer to a CONNECT; bounds one that streams.
const MAX_ANSWER: usize = 8 * 1024;

pub(super) trait Transport: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Transport for T {}

/// The websocket's TLS settings: certificates are checked by the operating
/// system's verifier, as reqwest's are (`http.rs`). tokio-tungstenite's own
/// default trusts only the bundled webpki roots, which rejects a network whose
/// root CA is installed in the system store (a corporate or school proxy).
pub(super) fn system_tls_config() -> Result<Arc<rustls::ClientConfig>, String> {
    use rustls_platform_verifier::ConfigVerifierExt;
    // The verifier builds its config on the process-default crypto provider.
    crate::http::install_tls_provider();
    rustls::ClientConfig::with_platform_verifier()
        .map(Arc::new)
        .map_err(|e| format!("Could not load the system's trusted certificates: {e}"))
}

/// A byte stream to `origin` (an `http(s)://` address, the scheme proxy rules
/// are written against), tunneled where `proxies` names one for it. TLS to
/// `origin` itself is the caller's; `tls` is for an `https://` proxy.
pub(super) async fn dial(
    origin: &str, proxies: &Matcher, tls: &Arc<rustls::ClientConfig>,
) -> io::Result<Box<dyn Transport>> {
    let origin: Uri = origin.parse().map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
    let host = origin.host().ok_or_else(|| io::Error::other("the address has no host"))?;
    let default_port = if origin.scheme_str() == Some("https") { 443 } else { 80 };
    let authority = format!("{host}:{}", origin.port_u16().unwrap_or(default_port));
    // A SOCKS proxy is left out: reqwest is built without SOCKS support, so
    // there is no way the other requests use one.
    let proxy = proxies
        .intercept(&origin)
        .filter(|proxy| matches!(proxy.uri().scheme_str(), Some("http" | "https")));
    let Some(proxy) = proxy else {
        return Ok(Box::new(TcpStream::connect(&authority).await?));
    };
    // Only the proxy's answer goes into the error, never its address or the
    // password in it: this text reaches the app log and bug reports.
    tokio::time::timeout(TUNNEL_TIMEOUT, tunnel(&proxy, &authority, tls))
        .await
        .unwrap_or_else(|_| Err(io::ErrorKind::TimedOut.into()))
        .map_err(|e| io::Error::new(e.kind(), format!("through the proxy: {e}")))
}

async fn tunnel(
    proxy: &Intercept, authority: &str, tls: &Arc<rustls::ClientConfig>,
) -> io::Result<Box<dyn Transport>> {
    let host = proxy.uri().host().ok_or_else(|| io::Error::other("its address has no host"))?;
    let secure = proxy.uri().scheme_str() == Some("https");
    let port = proxy.uri().port_u16().unwrap_or(if secure { 443 } else { 80 });
    let tcp = TcpStream::connect(format!("{host}:{port}")).await?;
    let mut stream: Box<dyn Transport> = if secure {
        // An IPv6 literal is bracketed in a URI and bare in a certificate.
        let name = host.trim_start_matches('[').trim_end_matches(']').to_string();
        let name = rustls::pki_types::ServerName::try_from(name)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
        Box::new(tokio_rustls::TlsConnector::from(tls.clone()).connect(name, tcp).await?)
    } else {
        Box::new(tcp)
    };

    let mut request = format!(
        "CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\nUser-Agent: {USER_AGENT}\r\n"
    )
    .into_bytes();
    if let Some(auth) = proxy.basic_auth() {
        request.extend_from_slice(b"Proxy-Authorization: ");
        request.extend_from_slice(auth.as_bytes());
        request.extend_from_slice(b"\r\n");
    }
    request.extend_from_slice(b"\r\n");
    stream.write_all(&request).await?;
    stream.flush().await?;

    // A byte at a time, so nothing past the answer is taken from the tunnel.
    let mut answer = Vec::new();
    while !answer.ends_with(b"\r\n\r\n") {
        if answer.len() >= MAX_ANSWER {
            return Err(io::Error::other("its answer is too long"));
        }
        answer.push(stream.read_u8().await?);
    }
    let status = std::str::from_utf8(&answer)
        .ok()
        .and_then(|answer| answer.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or_else(|| io::Error::other("it did not answer in HTTP"))?;
    if !(200..300).contains(&status) {
        return Err(io::Error::other(format!("it refused the connection (HTTP {status})")));
    }
    Ok(stream)
}

#[cfg(test)]
mod tests;
