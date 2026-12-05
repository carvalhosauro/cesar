//! Turns what the user types in the address bar into a URL.

use std::net::IpAddr;

use url::{Url, form_urlencoded::byte_serialize};

const DIRECT_SCHEMES: [&str; 4] = ["http", "https", "file", "about"];

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum SearchEngine {
    DuckDuckGo,
    Google,
    Kagi,
}

impl SearchEngine {
    pub fn label(self) -> &'static str {
        match self {
            SearchEngine::DuckDuckGo => "DuckDuckGo",
            SearchEngine::Google => "Google",
            SearchEngine::Kagi => "Kagi",
        }
    }

    pub fn search_url(self, query: &str) -> String {
        let q: String = byte_serialize(query.as_bytes()).collect();
        match self {
            SearchEngine::DuckDuckGo => format!("https://duckduckgo.com/?q={q}"),
            SearchEngine::Google => format!("https://www.google.com/search?q={q}"),
            SearchEngine::Kagi => format!("https://kagi.com/search?q={q}"),
        }
    }
}

/// Empty → `None`; known scheme → as typed; localhost/IP → `http://`;
/// a dotted host without spaces → `https://`; anything else → a search.
pub fn normalize_input(input: &str, engine: SearchEngine) -> Option<String> {
    let text = input.trim();
    if text.is_empty() {
        return None;
    }
    if let Ok(u) = Url::parse(text)
        && DIRECT_SCHEMES.contains(&u.scheme())
    {
        return Some(text.to_string());
    }
    if !text.contains(char::is_whitespace) {
        let host_port = text.split('/').next().unwrap_or(text);
        let host = host_port.rsplit_once(':').map_or(host_port, |(h, _)| h);
        if host == "localhost" || host.parse::<IpAddr>().is_ok() {
            return Some(format!("http://{text}"));
        }
        if host.contains('.')
            && !host.starts_with('.')
            && !host.ends_with('.')
            && let Ok(u) = Url::parse(&format!("https://{text}"))
            && u.host_str().is_some()
        {
            return Some(format!("https://{text}"));
        }
    }
    Some(engine.search_url(text))
}

/// Second-level labels used under country TLDs (`co.uk`, `com.br`…).
const SECOND_LEVEL: [&str; 7] = ["co", "com", "net", "org", "gov", "edu", "ac"];

/// The site a URL belongs to (approximate registrable domain): the last two host
/// labels, or three under country second levels like `co.uk` / `com.br`.
/// `None` for URLs without a host (about:, file:).
pub fn site_key(url: &str) -> Option<String> {
    let host = Url::parse(url).ok()?.host_str()?.to_ascii_lowercase();
    if host.parse::<IpAddr>().is_ok() || !host.contains('.') {
        return Some(host);
    }
    let labels: Vec<&str> = host.split('.').collect();
    let n = labels.len();
    let take = if n >= 3 && labels[n - 1].len() == 2 && SECOND_LEVEL.contains(&labels[n - 2]) {
        3
    } else {
        2
    };
    Some(labels[n.saturating_sub(take)..].join("."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_inputs() {
        let d = SearchEngine::DuckDuckGo;
        assert_eq!(normalize_input("github.com", d).unwrap(), "https://github.com");
        assert_eq!(normalize_input("  https://x.org/a  ", d).unwrap(), "https://x.org/a");
        assert_eq!(normalize_input("localhost:8080", d).unwrap(), "http://localhost:8080");
        assert_eq!(normalize_input("192.168.0.1", d).unwrap(), "http://192.168.0.1");
        assert_eq!(
            normalize_input("rust gtk4", d).unwrap(),
            "https://duckduckgo.com/?q=rust+gtk4"
        );
        assert_eq!(normalize_input("about:blank", d).unwrap(), "about:blank");
        assert_eq!(normalize_input("   ", d), None);
    }

    #[test]
    fn site_key_is_the_base_domain() {
        assert_eq!(site_key("https://mail.google.com/mail/u/0"), Some("google.com".into()));
        assert_eq!(site_key("https://accounts.google.com/x"), Some("google.com".into()));
        assert_eq!(site_key("https://www.bbc.co.uk/news"), Some("bbc.co.uk".into()));
        assert_eq!(site_key("https://shop.example.com.br/a"), Some("example.com.br".into()));
        assert_eq!(site_key("http://localhost:8080/"), Some("localhost".into()));
        assert_eq!(site_key("about:blank"), None);
    }

    #[test]
    fn site_key_edge_cases() {
        // An IP address is its own site, not split into labels.
        assert_eq!(site_key("http://192.168.0.10/"), Some("192.168.0.10".into()));
        // A second-level label only counts under a two-letter country TLD.
        assert_eq!(site_key("https://shop.co.com/"), Some("co.com".into()));
        // The second-level label is the one right before the TLD, at any depth.
        assert_eq!(site_key("https://a.b.shop.co.uk/"), Some("shop.co.uk".into()));
    }

    #[test]
    fn search_urls_per_engine() {
        assert_eq!(SearchEngine::Kagi.search_url("a&b"), "https://kagi.com/search?q=a%26b");
    }
}
