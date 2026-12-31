//! Which proxy a request takes on macOS: `HTTPS_PROXY`, `HTTP_PROXY`,
//! `ALL_PROXY` and `NO_PROXY`, then the system settings.
//!
//! reqwest's own reading of the system settings stops at the manual HTTP and
//! HTTPS proxies: it evaluates no PAC file and ignores the exceptions list.
//! CFNetwork applies both the way Safari does, so the system half is asked of
//! it. As in CFNetwork, a PAC file decides alone: the exceptions list and
//! "exclude simple hostnames" hold for the manual proxies only.

use hyper_util::client::proxy::matcher::Matcher;
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};
use system_configuration::core_foundation::array::{CFArray, CFArrayRef};
use system_configuration::core_foundation::base::{CFType, TCFType};
use system_configuration::core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
use system_configuration::core_foundation::error::CFErrorRef;
use system_configuration::core_foundation::number::CFNumber;
use system_configuration::core_foundation::runloop::{
    CFRunLoop, CFRunLoopSource, CFRunLoopSourceInvalidate, CFRunLoopSourceRef,
};
use system_configuration::core_foundation::string::{CFString, CFStringRef};
use system_configuration::core_foundation::url::{
    CFURLCreateWithString, CFURLGetString, CFURLRef, CFURL,
};
use tokio_tungstenite::tungstenite::http::Uri;

/// An unreachable PAC host must not hold a request for its whole deadline.
const PAC_TIMEOUT: Duration = Duration::from_secs(10);
/// How long a PAC file's answer, or its failure, is reused. reqwest asks on
/// every connection, and an answer changes with the network the Mac is on.
const PAC_REUSE: Duration = Duration::from_secs(30);

type Dictionary = CFDictionary<CFString, CFType>;

/// `CFStreamClientContext`, whose callbacks are all left null.
#[repr(C)]
struct StreamContext {
    version: isize,
    info: *mut c_void,
    retain: *const c_void,
    release: *const c_void,
    copy_description: *const c_void,
}

#[link(name = "CFNetwork", kind = "framework")]
extern "C" {
    static kCFProxyTypeKey: CFStringRef;
    static kCFProxyHostNameKey: CFStringRef;
    static kCFProxyPortNumberKey: CFStringRef;
    static kCFProxyAutoConfigurationURLKey: CFStringRef;
    static kCFProxyTypeNone: CFStringRef;
    static kCFProxyTypeHTTP: CFStringRef;
    static kCFProxyTypeHTTPS: CFStringRef;
    static kCFProxyTypeAutoConfigurationURL: CFStringRef;

    fn CFNetworkCopySystemProxySettings() -> CFDictionaryRef;
    fn CFNetworkCopyProxiesForURL(url: CFURLRef, settings: CFDictionaryRef) -> CFArrayRef;
    fn CFNetworkExecuteProxyAutoConfigurationURL(
        pac: CFURLRef, target: CFURLRef,
        callback: extern "C" fn(*mut c_void, CFArrayRef, CFErrorRef), context: *mut StreamContext,
    ) -> CFRunLoopSourceRef;
}

/// The proxy variables, empty where unset.
#[derive(Default)]
pub(super) struct Environment {
    pub(super) http: String,
    pub(super) https: String,
    pub(super) all: String,
    pub(super) no: String,
}

impl Environment {
    fn read() -> Self {
        let first = |names: [&str; 2]| {
            names.iter().find_map(|name| std::env::var(name).ok()).unwrap_or_default()
        };
        Self {
            http: first(["HTTP_PROXY", "http_proxy"]),
            https: first(["HTTPS_PROXY", "https_proxy"]),
            all: first(["ALL_PROXY", "all_proxy"]),
            no: first(["NO_PROXY", "no_proxy"]),
        }
    }
}

/// The proxy for `url` as an address, with any user name and password the
/// environment gave; `None` to connect directly. Blocks while a PAC file is
/// fetched and run.
pub(super) fn route(url: &str) -> Option<String> {
    // SAFETY: returns a retained dictionary, or null.
    let settings = unsafe {
        let settings = CFNetworkCopySystemProxySettings();
        (!settings.is_null()).then(|| Dictionary::wrap_under_create_rule(settings))
    };
    route_with(url, &Environment::read(), settings.as_ref())
}

/// [`route`] with the variables and the system settings handed in.
pub(super) fn route_with(
    url: &str, environment: &Environment, settings: Option<&Dictionary>,
) -> Option<String> {
    let uri: Uri = url.parse().ok()?;
    // hyper-util reads the values, so they mean what they mean to reqwest.
    let takes = |proxy: &str, no: &str| {
        Matcher::builder().all(proxy).no(no).build_lossy().intercept(&uri).is_some()
    };
    if !takes("http://any.invalid", &environment.no) {
        return None;
    }
    let own = match uri.scheme_str() {
        Some("https") => &environment.https,
        _ => &environment.http,
    };
    if let Some(proxy) = [own, &environment.all].into_iter().find(|value| takes(value, "")) {
        return Some(match proxy.contains("://") {
            true => proxy.clone(),
            false => format!("http://{proxy}"),
        });
    }
    system_route(url, settings?)
}

fn system_route(url: &str, settings: &Dictionary) -> Option<String> {
    let target = cf_url(url)?;
    // SAFETY: both arguments are live; the array returned is retained.
    let proxies = unsafe {
        let proxies = CFNetworkCopyProxiesForURL(
            target.as_concrete_TypeRef(),
            settings.as_concrete_TypeRef(),
        );
        (!proxies.is_null()).then(|| CFArray::<*const c_void>::wrap_under_create_rule(proxies))
    }?;
    first_usable(&proxies, url)
}

/// The first entry of a CFNetwork proxy list that reqwest can use. SOCKS is
/// passed over (reqwest is built without it), and the list is not a failover
/// chain: a proxy that does not answer is an error.
fn first_usable(proxies: &CFArray<*const c_void>, url: &str) -> Option<String> {
    for entry in proxies.iter() {
        // SAFETY: CFNetwork's proxy lists hold dictionaries keyed by strings.
        let entry = unsafe { Dictionary::wrap_under_get_rule(*entry as CFDictionaryRef) };
        // SAFETY (this block and the reads below): constants CFNetwork exports.
        let (none, http, https, automatic) = unsafe {
            (
                CFString::wrap_under_get_rule(kCFProxyTypeNone),
                CFString::wrap_under_get_rule(kCFProxyTypeHTTP),
                CFString::wrap_under_get_rule(kCFProxyTypeHTTPS),
                CFString::wrap_under_get_rule(kCFProxyTypeAutoConfigurationURL),
            )
        };
        let text =
            |key: CFStringRef| entry.find(key).and_then(|value| value.downcast::<CFString>());
        let Some(kind) = text(unsafe { kCFProxyTypeKey }) else { continue };
        if kind == none {
            return None;
        }
        // "HTTPS" is CFNetwork's name for the proxy of https addresses, which
        // is spoken to in plain HTTP (CONNECT) like the other.
        if kind == http || kind == https {
            let host = text(unsafe { kCFProxyHostNameKey })?.to_string();
            let host = match host.contains(':') {
                true => format!("[{host}]"),
                false => host,
            };
            let port = entry
                .find(unsafe { kCFProxyPortNumberKey })
                .and_then(|value| value.downcast::<CFNumber>())
                .and_then(|value| value.to_i32());
            return Some(match port {
                Some(port) => format!("http://{host}:{port}"),
                None => format!("http://{host}"),
            });
        }
        if kind == automatic {
            let pac = entry.find(unsafe { kCFProxyAutoConfigurationURLKey })?;
            // SAFETY: the value under this key is a CFURL.
            let pac = unsafe {
                CFString::wrap_under_get_rule(CFURLGetString(pac.as_CFTypeRef() as CFURLRef))
            };
            return from_pac(&pac.to_string(), url);
        }
    }
    None
}

fn cf_url(text: &str) -> Option<CFURL> {
    let text = CFString::new(text);
    // SAFETY: a live string; the URL returned is retained, or null.
    unsafe {
        let url =
            CFURLCreateWithString(std::ptr::null(), text.as_concrete_TypeRef(), std::ptr::null());
        (!url.is_null()).then(|| CFURL::wrap_under_create_rule(url))
    }
}

/// What the PAC file at `pac` says for `url`, reused for [`PAC_REUSE`].
fn from_pac(pac: &str, url: &str) -> Option<String> {
    type Answers = HashMap<(String, String), (Instant, Option<String>)>;
    static ANSWERS: LazyLock<Mutex<Answers>> = LazyLock::new(Mutex::default);
    let answers = || ANSWERS.lock().unwrap_or_else(PoisonError::into_inner);

    let key = (pac.to_string(), url.to_string());
    if let Some((asked, answer)) = answers().get(&key) {
        if asked.elapsed() < PAC_REUSE {
            return answer.clone();
        }
    }
    // A thread of its own: the answer arrives through a run loop, and the
    // caller's may be an async worker or already running one.
    let (pac, url) = key.clone();
    let answer = std::thread::Builder::new()
        .name("proxy-pac".into())
        .spawn(move || run_pac(&pac, &url))
        .ok()
        .and_then(|thread| thread.join().ok())
        .flatten();
    let mut answers = answers();
    answers.retain(|_, (asked, _)| asked.elapsed() < PAC_REUSE);
    answers.insert(key, (Instant::now(), answer.clone()));
    answer
}

/// Fetch and run the PAC file. A file that cannot be fetched or run means a
/// direct connection, as it does in Safari.
fn run_pac(pac: &str, url: &str) -> Option<String> {
    struct Request {
        url: String,
        answer: Option<String>,
    }
    extern "C" fn done(info: *mut c_void, proxies: CFArrayRef, _error: CFErrorRef) {
        // SAFETY: `info` is the `Request` below, which outlives the run loop;
        // `proxies` is null on failure and borrowed otherwise.
        unsafe {
            let request = &mut *info.cast::<Request>();
            if !proxies.is_null() {
                let proxies = CFArray::<*const c_void>::wrap_under_get_rule(proxies);
                request.answer = first_usable(&proxies, &request.url);
            }
        }
        CFRunLoop::get_current().stop();
    }

    let (pac, target) = (cf_url(pac)?, cf_url(url)?);
    let mut request = Request { url: url.to_string(), answer: None };
    let mut context = StreamContext {
        version: 0,
        info: std::ptr::addr_of_mut!(request).cast(),
        retain: std::ptr::null(),
        release: std::ptr::null(),
        copy_description: std::ptr::null(),
    };
    let mode = CFString::new("LatticeProxyAutoConfig");
    // SAFETY: the source is returned retained, and invalidated before
    // `request` goes, so `done` cannot run after this function.
    unsafe {
        let source = CFNetworkExecuteProxyAutoConfigurationURL(
            pac.as_concrete_TypeRef(),
            target.as_concrete_TypeRef(),
            done,
            &mut context,
        );
        if source.is_null() {
            return None;
        }
        let source = CFRunLoopSource::wrap_under_create_rule(source);
        CFRunLoop::get_current().add_source(&source, mode.as_concrete_TypeRef());
        CFRunLoop::run_in_mode(mode.as_concrete_TypeRef(), PAC_TIMEOUT, false);
        CFRunLoopSourceInvalidate(source.as_concrete_TypeRef());
    }
    request.answer
}

#[cfg(test)]
mod tests;
