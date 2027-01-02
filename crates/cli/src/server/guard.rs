//! Keeps other websites out of the server (issue #265).
//!
//! A browser that can reach the server, and is signed in if it asks for that,
//! can do what its person can. Three ways a page on another site could use
//! the browser of someone who has the server open are closed here:
//!
//! - **DNS rebinding:** a page on `evil.example` makes its own name resolve to
//!   127.0.0.1, and from then on the browser treats the server as part of
//!   that page's site. Its requests then carry `Host: evil.example`, so the
//!   server answers only names it knows: IP addresses, `localhost`, and the
//!   names given with `--allowed-host` (the proxy's public name).
//! - **Cross-site requests:** a form on another site can POST without asking
//!   first. Requests that change something are refused when the browser says
//!   they come from another site (`Sec-Fetch-Site: cross-site`, or an
//!   `Origin` with another host). Programs and scripts send neither header,
//!   so they are not affected.
//! - **Framing:** pages can only be shown in a frame of the server's own pages
//!   (the report is), not in another site's.

use axum::http::{HeaderMap, HeaderValue, Method, header};
use std::net::{Ipv4Addr, Ipv6Addr};

/// The names, besides IP addresses and `localhost`, that the server answers
/// to (`--allowed-host`).
#[derive(Clone, Default)]
pub struct Hosts {
    names: Vec<String>,
}

impl Hosts {
    /// Names as people type them; a port or a trailing dot is dropped.
    pub fn new(names: &[String]) -> Result<Self, String> {
        let mut out = Vec::new();
        for name in names.iter().map(|n| n.trim()).filter(|n| !n.is_empty()) {
            let Some(clean) = host_name(name) else {
                return Err(format!(
                    "`{name}` isn't a host name: give the name people type in the address bar, like simulator.example.com"
                ));
            };
            if !clean
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')
            {
                return Err(format!(
                    "`{name}` isn't a host name: give the name people type in the address bar, like simulator.example.com"
                ));
            }
            out.push(clean);
        }
        Ok(Hosts { names: out })
    }

    pub fn names(&self) -> &[String] {
        &self.names
    }

    fn allows(&self, name: &str) -> bool {
        is_ip(name) || name == "localhost" || self.names.iter().any(|n| n == name)
    }
}

/// The host in a `Host` header or an origin's address: lowercase, without
/// port or trailing dot. IPv6 addresses keep their brackets.
fn host_name(authority: &str) -> Option<String> {
    let authority = authority.trim();
    let name = if let Some(rest) = authority.strip_prefix('[') {
        let end = rest.find(']')?;
        let after = &rest[end + 1..];
        if !(after.is_empty() || after.strip_prefix(':').is_some_and(is_port)) {
            return None;
        }
        &authority[..end + 2]
    } else {
        match authority.rsplit_once(':') {
            Some((name, port)) if is_port(port) => name,
            Some(_) => return None,
            None => authority,
        }
    };
    let name = name.trim_end_matches('.').to_ascii_lowercase();
    (!name.is_empty()).then_some(name)
}

fn is_port(s: &str) -> bool {
    !s.is_empty() && s.len() <= 5 && s.chars().all(|c| c.is_ascii_digit())
}

/// An IP address can't be rebound: only names resolve to something else.
fn is_ip(name: &str) -> bool {
    name.parse::<Ipv4Addr>().is_ok()
        || name
            .strip_prefix('[')
            .and_then(|n| n.strip_suffix(']'))
            .is_some_and(|n| n.parse::<Ipv6Addr>().is_ok())
}

/// Why a request is refused, if it is: it came by a name the server doesn't
/// answer to, or it changes something and came from another site.
/// `authority` is the request's `Host` (or HTTP/2's `:authority`).
pub fn refusal(
    hosts: &Hosts,
    method: &Method,
    authority: Option<&str>,
    headers: &HeaderMap,
) -> Option<String> {
    let Some(authority) = authority else {
        // Browsers always send a host; a request without one isn't from a page.
        return None;
    };
    let Some(host) = host_name(authority) else {
        return Some(format!("`{authority}` isn't a host this server answers to"));
    };
    if !hosts.allows(&host) {
        return Some(format!(
            "this server answers to its IP address, localhost and the names given with --allowed-host, \
             and `{host}` isn't one of them. If people reach it by that name, start it with \
             `--allowed-host {host}`"
        ));
    }
    if matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS) {
        return None;
    }
    let from_another_site =
        "the server takes changes only from its own pages, not from another website";
    let fetch_site = headers.get("sec-fetch-site").and_then(|v| v.to_str().ok());
    if fetch_site == Some("cross-site") {
        return Some(from_another_site.into());
    }
    if let Some(origin) = headers.get(header::ORIGIN) {
        let origin_host = origin
            .to_str()
            .ok()
            .and_then(|o| o.split_once("://"))
            .and_then(|(_, rest)| host_name(rest));
        // `null` (a sandboxed frame, a file) or another host: not our pages.
        // Ports aren't compared: a proxy may pass the public name without one.
        if origin_host.as_deref() != Some(host.as_str()) {
            return Some(from_another_site.into());
        }
    }
    None
}

/// Headers every response gets, so no other site can show the pages in a
/// frame and trick clicks, and no file is taken for a script.
pub fn protect(headers: &mut HeaderMap) {
    headers
        .entry(header::X_FRAME_OPTIONS)
        .or_insert(HeaderValue::from_static("SAMEORIGIN"));
    headers
        .entry(header::CONTENT_SECURITY_POLICY)
        .or_insert(HeaderValue::from_static("frame-ancestors 'self'"));
    headers
        .entry(header::X_CONTENT_TYPE_OPTIONS)
        .or_insert(HeaderValue::from_static("nosniff"));
}

#[cfg(test)]
mod tests {
    use super::{Hosts, host_name, refusal};
    use axum::http::{HeaderMap, HeaderValue, Method};

    fn headers(pairs: &[(&'static str, &'static str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (k, v) in pairs {
            map.insert(*k, HeaderValue::from_static(v));
        }
        map
    }

    #[test]
    fn host_names_lose_port_case_and_trailing_dot() {
        assert_eq!(
            host_name("Sim.Example.com.:443").as_deref(),
            Some("sim.example.com")
        );
        assert_eq!(host_name("localhost").as_deref(), Some("localhost"));
        assert_eq!(host_name("[::1]:8080").as_deref(), Some("[::1]"));
        assert_eq!(host_name("[::1]x"), None);
        assert_eq!(host_name("a:b"), None);
        assert_eq!(host_name(":80"), None);
    }

    #[test]
    fn answers_addresses_localhost_and_allowed_names_only() {
        let none = Hosts::default();
        let get = Method::GET;
        let no = HeaderMap::new();
        for ok in [
            "127.0.0.1:8080",
            "192.168.0.60:8095",
            "[::1]:8080",
            "localhost:8080",
            "LOCALHOST",
        ] {
            assert_eq!(refusal(&none, &get, Some(ok), &no), None, "{ok}");
        }
        let refused = refusal(&none, &get, Some("evil.example:8080"), &no).unwrap();
        assert!(refused.contains("--allowed-host evil.example"), "{refused}");
        assert!(refusal(&none, &get, Some("localhost.evil.example"), &no).is_some());
        assert!(refusal(&none, &get, Some("127.0.0.1.evil.example"), &no).is_some());
        assert!(refusal(&none, &get, Some("a:b:c"), &no).is_some());
        let sim = Hosts::new(&["Simulator.Example.com".into()]).unwrap();
        assert_eq!(
            refusal(&sim, &get, Some("simulator.example.com"), &no),
            None
        );
        assert!(refusal(&sim, &get, Some("other.example.com"), &no).is_some());
        // Not from a browser: nothing to check.
        assert_eq!(refusal(&none, &get, None, &no), None);
    }

    #[test]
    fn refuses_changes_from_other_sites() {
        let none = Hosts::default();
        let post = Method::POST;
        let host = Some("localhost:8080");
        let refused = |h: &[(&'static str, &'static str)]| refusal(&none, &post, host, &headers(h));
        assert!(refused(&[("origin", "https://evil.example")]).is_some());
        assert!(refused(&[("origin", "null")]).is_some());
        assert!(refused(&[("origin", "http://127.0.0.1:8080")]).is_some());
        assert!(refused(&[("sec-fetch-site", "cross-site")]).is_some());
        assert_eq!(refused(&[("origin", "http://localhost:8080")]), None);
        assert_eq!(
            refused(&[
                ("origin", "http://localhost:8080"),
                ("sec-fetch-site", "same-origin")
            ]),
            None
        );
        // A proxy that passes the name without the port.
        let sim = Hosts::new(&["sim.example.com".into()]).unwrap();
        let with = headers(&[("origin", "https://sim.example.com:8443")]);
        assert_eq!(refusal(&sim, &post, Some("sim.example.com"), &with), None);
        // Scripts send no origin.
        assert_eq!(refused(&[]), None);
        // Reading is fine from anywhere the host is right (CORS keeps the answer from other sites).
        let get = refusal(
            &none,
            &Method::GET,
            host,
            &headers(&[("origin", "https://evil.example")]),
        );
        assert_eq!(get, None);
    }

    #[test]
    fn allowed_hosts_must_be_names() {
        assert!(Hosts::new(&["sim.example.com:443".into()]).is_ok());
        assert!(Hosts::new(&["https://sim.example.com".into()]).is_err());
        assert!(Hosts::new(&["sim example".into()]).is_err());
        assert_eq!(Hosts::new(&[" ".into()]).unwrap().names().len(), 0);
    }
}
