//! Turns whatever the user typed into a URL or a search query.

use std::net::IpAddr;

use url::Url;

/// The internal start page. It is rendered from `assets/start.html`.
pub const START_PAGE: &str = "hare://start";

/// Where a typed address should take us.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Destination {
    Url(String),
    Search(String),
}

/// Resolve omnibox input.
///
/// * a known URL scheme is kept as-is
/// * something that looks like a host gets `https://` (or `http://` for local hosts)
/// * Windows drive paths become `file://` URLs
/// * everything else becomes a search query using `search_base`
///
/// `search_base` is either a full prefix such as `https://duckduckgo.com/?q=` or a
/// template containing `{query}`.
pub fn resolve(input: &str, search_base: &str) -> Option<Destination> {
    let input = input.trim();
    if input.is_empty() {
        return None;
    }

    if input == START_PAGE {
        return Some(Destination::Url(START_PAGE.to_string()));
    }

    if input.chars().any(char::is_whitespace) {
        return Some(Destination::Search(search_url(search_base, input)));
    }

    if let Ok(url) = Url::parse(input) {
        if matches!(url.scheme(), "http" | "https" | "file" | "about" | "data") {
            return Some(Destination::Url(input.to_string()));
        }
    }

    if let Some(path) = windows_path_to_file_url(input) {
        return Some(Destination::Url(path));
    }

    let host = host_part(input);
    if looks_like_host(host) {
        let scheme = if is_local_host(host) { "http" } else { "https" };
        return Some(Destination::Url(format!("{scheme}://{input}")));
    }

    Some(Destination::Search(search_url(search_base, input)))
}

fn search_url(base: &str, query: &str) -> String {
    let encoded = percent_encode_query(query);
    if base.contains("{query}") {
        base.replace("{query}", &encoded)
    } else {
        format!("{base}{encoded}")
    }
}

/// RFC 3986 percent-encoding, leaving only unreserved characters alone.
/// Spaces become `%20` (not `+`) so the result also works in URL templates.
fn percent_encode_query(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// `host:port`, `[::1]:8080`, `user@host` -> just the host.
fn host_part(input: &str) -> &str {
    let authority = input
        .split(['/', '?', '#'])
        .next()
        .unwrap_or(input)
        .rsplit('@')
        .next()
        .unwrap_or(input);

    if let Some(rest) = authority.strip_prefix('[') {
        return rest.split(']').next().unwrap_or(rest);
    }
    authority.split(':').next().unwrap_or(authority)
}

fn looks_like_host(host: &str) -> bool {
    if host.is_empty() {
        return false;
    }
    host.eq_ignore_ascii_case("localhost")
        || host.parse::<IpAddr>().is_ok()
        || (host.contains('.') && !host.starts_with('.') && !host.ends_with('.'))
}

fn is_local_host(host: &str) -> bool {
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => ip.is_loopback() || ip.is_private() || ip.is_link_local(),
        Ok(IpAddr::V6(ip)) => ip.is_loopback() || ip.is_unique_local(),
        Err(_) => false,
    }
}

/// `C:\Users\me` or `C:/Users/me` -> `file:///C:/Users/me`.
fn windows_path_to_file_url(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    if bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
    {
        let path = input.replace('\\', "/");
        return Some(format!("file:///{path}"));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const DDG: &str = "https://duckduckgo.com/?q=";

    fn url(input: &str) -> String {
        match resolve(input, DDG).unwrap() {
            Destination::Url(url) => url,
            other => panic!("expected URL, got {other:?}"),
        }
    }

    fn search(input: &str) -> String {
        match resolve(input, DDG).unwrap() {
            Destination::Search(url) => url,
            other => panic!("expected search, got {other:?}"),
        }
    }

    #[test]
    fn empty_input_is_ignored() {
        assert_eq!(resolve("   ", DDG), None);
    }

    #[test]
    fn explicit_urls_are_kept() {
        assert_eq!(
            url("https://example.com/a?b=c"),
            "https://example.com/a?b=c"
        );
        assert_eq!(url("http://localhost:3000"), "http://localhost:3000");
        assert_eq!(url("about:blank"), "about:blank");
    }

    #[test]
    fn bare_hosts_get_a_scheme() {
        assert_eq!(url("example.com"), "https://example.com");
        assert_eq!(url("example.com:8443/x"), "https://example.com:8443/x");
        assert_eq!(url("localhost:8080"), "http://localhost:8080");
        assert_eq!(url("127.0.0.1"), "http://127.0.0.1");
        assert_eq!(url("192.168.1.5/admin"), "http://192.168.1.5/admin");
        assert_eq!(url("[::1]:9000"), "http://[::1]:9000");
    }

    #[test]
    fn words_become_searches() {
        assert_eq!(search("hello world"), format!("{DDG}hello%20world"));
        assert_eq!(search("rust?"), format!("{DDG}rust%3F"));
    }

    #[test]
    fn search_template_is_supported() {
        assert_eq!(
            resolve("hare browser", "https://example.com/find?q={query}"),
            Some(Destination::Search(
                "https://example.com/find?q=hare%20browser".to_string()
            ))
        );
    }

    #[test]
    fn unknown_schemes_are_searched_not_executed() {
        assert_eq!(
            search("javascript:alert(1)"),
            format!("{DDG}javascript%3Aalert%281%29")
        );
    }

    #[test]
    fn start_page_is_preserved() {
        assert_eq!(url(START_PAGE), START_PAGE);
    }

    #[test]
    fn windows_paths_become_file_urls() {
        assert_eq!(
            url(r"C:\Users\me\holiday.mp4"),
            "file:///C:/Users/me/holiday.mp4"
        );
    }
}
