//! Lattice issue #2030: a network configured only by a PAC file, and the
//! system's exceptions list. The settings are handed to CFNetwork as a
//! dictionary, so no test reads or changes the Mac's own.

use super::{route_with, Dictionary, Environment};
use std::io::{Read, Write};
use std::net::TcpListener;
use system_configuration::core_foundation::array::CFArray;
use system_configuration::core_foundation::base::TCFType;
use system_configuration::core_foundation::number::CFNumber;
use system_configuration::core_foundation::string::CFString;

/// The settings keys, as `scutil --proxy` prints them.
fn settings(numbers: &[(&str, i32)], strings: &[(&str, &str)], exceptions: &[&str]) -> Dictionary {
    let mut pairs = Vec::new();
    for (key, value) in numbers {
        pairs.push((CFString::new(key), CFNumber::from(*value).as_CFType()));
    }
    for (key, value) in strings {
        pairs.push((CFString::new(key), CFString::new(value).as_CFType()));
    }
    let exceptions: Vec<CFString> = exceptions.iter().map(|host| CFString::new(host)).collect();
    pairs.push((CFString::new("ExceptionsList"), CFArray::from_CFTypes(&exceptions).as_CFType()));
    Dictionary::from_CFType_pairs(&pairs)
}

fn manual() -> Dictionary {
    settings(
        &[("HTTPSEnable", 1), ("HTTPSPort", 3128), ("ExcludeSimpleHostnames", 1)],
        &[("HTTPSProxy", "proxy.example")],
        &["corp.example", "*.intra.example", "192.168.0.0/16"],
    )
}

#[test]
fn the_exceptions_list_reaches_its_hosts_directly() {
    let none = Environment::default();
    let settings = manual();
    let route = |url| route_with(url, &none, Some(&settings));

    assert_eq!(route("https://www.overleaf.com").as_deref(), Some("http://proxy.example:3128"));
    for excluded in [
        "https://corp.example",
        "https://git.intra.example",
        "https://192.168.1.4",
        "https://intranet",
        "https://127.0.0.1:8080",
    ] {
        assert_eq!(route(excluded), None, "{excluded}");
    }
}

#[test]
fn the_environment_comes_before_the_system() {
    let settings = manual();
    let environment = Environment {
        https: "writer:secret@127.0.0.1:7890".into(),
        no: "example.org".into(),
        ..Environment::default()
    };
    let route = |url| route_with(url, &environment, Some(&settings));

    assert_eq!(
        route("https://www.overleaf.com").as_deref(),
        Some("http://writer:secret@127.0.0.1:7890")
    );
    assert_eq!(route("https://example.org"), None);
    // HTTPS_PROXY says nothing about http, and the system has no proxy for it.
    assert_eq!(route("http://www.overleaf.com"), None);
}

/// Serve `script` as a PAC file and return its address. CFNetwork may try
/// TLS against it first; only the plain request is answered.
fn serve(script: &'static str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind the PAC server");
    let address = listener.local_addr().expect("its address");
    std::thread::spawn(move || {
        for mut client in listener.incoming().map_while(Result::ok) {
            std::thread::spawn(move || {
                let mut request = [0; 4096];
                let read = client.read(&mut request).unwrap_or(0);
                if request[..read].starts_with(b"GET ") {
                    let _ = write!(
                        client,
                        "HTTP/1.1 200 OK\r\nContent-Type: application/x-ns-proxy-autoconfig\r\n\
                         Content-Length: {}\r\nConnection: close\r\n\r\n{script}",
                        script.len()
                    );
                }
            });
        }
    });
    format!("http://{address}/proxy.pac")
}

fn automatic(pac: &str) -> Dictionary {
    settings(&[("ProxyAutoConfigEnable", 1)], &[("ProxyAutoConfigURLString", pac)], &[])
}

#[test]
fn a_pac_file_chooses_the_proxy_per_address() {
    let pac = serve(
        "function FindProxyForURL(url, host) {
           if (host === 'direct.example') return 'DIRECT';
           if (host === 'socks.example') return 'SOCKS 127.0.0.1:1080; PROXY second.example:81';
           return 'PROXY pac.example:8888; DIRECT';
         }",
    );
    let settings = automatic(&pac);
    let none = Environment::default();
    let route = |url| route_with(url, &none, Some(&settings));

    assert_eq!(route("https://www.overleaf.com").as_deref(), Some("http://pac.example:8888"));
    assert_eq!(route("https://github.com").as_deref(), Some("http://pac.example:8888"));
    assert_eq!(route("https://direct.example"), None);
    assert_eq!(route("https://socks.example").as_deref(), Some("http://second.example:81"));
}

#[test]
fn a_pac_file_that_cannot_be_fetched_means_a_direct_connection() {
    // A port that was just free, so nothing answers on it.
    let port = TcpListener::bind("127.0.0.1:0").expect("a free port").local_addr().expect("it");
    let settings = automatic(&format!("http://{port}/proxy.pac"));
    assert_eq!(
        route_with("https://www.overleaf.com", &Environment::default(), Some(&settings)),
        None
    );
}
