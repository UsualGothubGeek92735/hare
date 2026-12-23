//! Messages exchanged between the webviews and the Rust process.
//!
//! The trusted toolbar sends JSON through `window.ipc.postMessage`.
//! Page shortcuts use the same bridge, but must carry a per-process nonce that
//! only the injected shortcut script knows about. Rust sends state back with
//! [`state_script`].

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "cmd", rename_all = "kebab-case")]
pub enum Command {
    /// Toolbar finished loading and can receive state.
    Ready,
    Navigate {
        url: String,
    },
    Back,
    Forward,
    Reload,
    Stop,
    Home,
    FocusUrl,
    FocusPage,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    DevTools,
    NewTab,
    CloseTab {
        #[serde(default)]
        id: Option<u64>,
    },
    SelectTab {
        id: u64,
    },
    NextTab,
    PrevTab,
    SelectTabIndex {
        index: u8,
    },
    Quit,
}

impl Command {
    /// Commands the injected page shortcut script is allowed to send.
    ///
    /// Even with a valid nonce, pages cannot navigate the browser, mark the
    /// toolbar ready, or quit the application.
    pub fn is_page_safe(&self) -> bool {
        matches!(
            self,
            Command::Back
                | Command::Forward
                | Command::Reload
                | Command::Stop
                | Command::Home
                | Command::FocusUrl
                | Command::FocusPage
                | Command::ZoomIn
                | Command::ZoomOut
                | Command::ZoomReset
                | Command::DevTools
                | Command::NewTab
                | Command::CloseTab { .. }
                | Command::NextTab
                | Command::PrevTab
                | Command::SelectTabIndex { .. }
        )
    }
}

/// Parse a toolbar payload. The toolbar is local, trusted HTML.
pub fn parse(message: &str) -> Option<Command> {
    serde_json::from_str(message).ok()
}

/// Parse a payload from page content, requiring the secret nonce.
pub fn parse_page(message: &str, nonce: &str) -> Option<Command> {
    let value: serde_json::Value = serde_json::from_str(message).ok()?;
    if value.get("nonce").and_then(|value| value.as_str()) != Some(nonce) {
        return None;
    }
    let command: Command = serde_json::from_value(value).ok()?;
    command.is_page_safe().then_some(command)
}

/// Unguessable per-process token embedded in the injected shortcut script.
///
/// `RandomState` is seeded from the OS, so this does not need a crypto
/// dependency.
pub fn new_nonce() -> String {
    use std::hash::{BuildHasher, RandomState};

    let first = RandomState::new().hash_one(std::process::id());
    let second = RandomState::new().hash_one(std::time::SystemTime::now());
    format!("{first:016x}{second:016x}")
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TabInfo {
    pub id: u64,
    pub title: String,
    pub url: String,
    pub active: bool,
    pub loading: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NavState {
    pub tabs: Vec<TabInfo>,
    pub url: String,
    pub title: String,
    pub can_back: bool,
    pub can_forward: bool,
    pub loading: bool,
    pub zoom: f64,
}

/// JavaScript that hands the current state to the toolbar.
pub fn state_script(state: &NavState) -> String {
    let json = serde_json::to_string(state).unwrap_or_else(|_| "{}".to_string());
    // U+2028/U+2029 are valid JSON but were illegal in older JS string literals.
    let json = json
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029");
    format!("window.hareSetState&&window.hareSetState({json});")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_commands() {
        assert_eq!(
            parse(r#"{"cmd":"navigate","url":"example.com"}"#),
            Some(Command::Navigate {
                url: "example.com".into()
            })
        );
        assert_eq!(parse(r#"{"cmd":"back"}"#), Some(Command::Back));
        assert_eq!(parse(r#"{"cmd":"zoom-in"}"#), Some(Command::ZoomIn));
        assert_eq!(parse(r#"{"cmd":"dev-tools"}"#), Some(Command::DevTools));
        assert_eq!(
            parse(r#"{"cmd":"close-tab","id":7}"#),
            Some(Command::CloseTab { id: Some(7) })
        );
        assert_eq!(
            parse(r#"{"cmd":"close-tab"}"#),
            Some(Command::CloseTab { id: None })
        );
    }

    #[test]
    fn ignores_bad_payloads() {
        assert_eq!(parse("not json"), None);
        assert_eq!(parse(r#"{"cmd":"definitely-not-real"}"#), None);
        assert_eq!(parse(r#"{"cmd":"navigate"}"#), None);
    }

    #[test]
    fn page_messages_require_the_nonce() {
        let nonce = "abc123";
        assert_eq!(
            parse_page(r#"{"cmd":"new-tab","nonce":"abc123"}"#, nonce),
            Some(Command::NewTab)
        );
        assert_eq!(parse_page(r#"{"cmd":"new-tab"}"#, nonce), None);
        assert_eq!(
            parse_page(r#"{"cmd":"new-tab","nonce":"wrong"}"#, nonce),
            None
        );
    }

    #[test]
    fn pages_cannot_navigate_or_quit_even_with_a_nonce() {
        let nonce = "abc123";
        assert_eq!(
            parse_page(
                r#"{"cmd":"navigate","url":"https://evil.example","nonce":"abc123"}"#,
                nonce
            ),
            None
        );
        assert_eq!(
            parse_page(r#"{"cmd":"quit","nonce":"abc123"}"#, nonce),
            None
        );
        assert_eq!(
            parse_page(r#"{"cmd":"ready","nonce":"abc123"}"#, nonce),
            None
        );
    }

    #[test]
    fn nonces_look_random() {
        let a = new_nonce();
        let b = new_nonce();
        assert_eq!(a.len(), 32);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
    }

    #[test]
    fn serializes_state_for_js() {
        let state = NavState {
            tabs: vec![TabInfo {
                id: 1,
                title: "Example".into(),
                url: "https://example.com".into(),
                active: true,
                loading: false,
            }],
            url: "https://example.com".into(),
            title: "A \"quoted\" title".into(),
            can_back: true,
            can_forward: false,
            loading: false,
            zoom: 1.0,
        };
        let script = state_script(&state);
        assert!(script.starts_with("window.hareSetState&&window.hareSetState("));
        assert!(script.contains(r#""canBack":true"#));
        assert!(script.contains(r#""canForward":false"#));
        assert!(script.contains(r#"\"quoted\""#));
        assert!(script.contains(r#""active":true"#));
    }

    #[test]
    fn escapes_line_separators() {
        let state = NavState {
            tabs: vec![],
            url: "https://example.com".into(),
            title: "a\u{2028}b".into(),
            can_back: false,
            can_forward: false,
            loading: false,
            zoom: 1.0,
        };
        assert!(state_script(&state).contains(r"a\u2028b"));
    }
}
