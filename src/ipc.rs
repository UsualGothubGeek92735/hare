//! Messages exchanged between the two webviews and the Rust process.
//!
//! The chrome (toolbar) and every page send JSON through `window.ipc.postMessage`.
//! Rust sends state back with [`state_script`].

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
}

impl Command {
    /// Commands that are safe to accept from arbitrary web content.
    ///
    /// Any page can call `window.ipc.postMessage`, so navigation and app
    /// lifecycle commands are reserved for the trusted toolbar.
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
        )
    }
}

/// Parse one IPC payload. Anything malformed is ignored.
pub fn parse(message: &str) -> Option<Command> {
    serde_json::from_str(message).ok()
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NavState {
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
    }

    #[test]
    fn ignores_bad_payloads() {
        assert_eq!(parse("not json"), None);
        assert_eq!(parse(r#"{"cmd":"definitely-not-real"}"#), None);
        assert_eq!(parse(r#"{"cmd":"navigate"}"#), None);
    }

    #[test]
    fn only_safe_commands_come_from_pages() {
        assert!(Command::Back.is_page_safe());
        assert!(Command::ZoomIn.is_page_safe());
        assert!(!Command::Navigate { url: "x".into() }.is_page_safe());
        assert!(!Command::Ready.is_page_safe());
    }

    #[test]
    fn serializes_state_for_js() {
        let state = NavState {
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
    }

    #[test]
    fn escapes_line_separators() {
        let state = NavState {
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
