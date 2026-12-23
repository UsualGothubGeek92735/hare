//! Windows UI: one tao window with a glass toolbar and one WebView per tab.
//!
//! The toolbar is a separate WebView so it can be styled like Chrome's chrome
//! without touching page content. Hidden tabs stay alive but get a low memory
//! hint; everything is event driven, with no polling or animation loops in
//! Rust.

use std::error::Error;

use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
    window::{Theme as TaoTheme, Window, WindowBuilder},
};
use url::Url;
use wry::{
    dpi::{LogicalPosition, LogicalSize as WryLogicalSize},
    MemoryUsageLevel, NewWindowResponse, PageLoadEvent, Rect, Theme as WryTheme, WebContext,
    WebView, WebViewBuilder, WebViewBuilderExtWindows, WebViewExtWindows,
};

use crate::{
    address::{self, Destination, START_PAGE},
    config::Config,
    ipc::{self, Command, NavState, TabInfo},
};

const TOOLBAR_HEIGHT: f64 = 88.0;
const CHROME_HTML: &str = include_str!("assets/chrome.html");
const START_HTML: &str = include_str!("assets/start.html");
const SHORTCUTS_JS: &str = include_str!("assets/shortcuts.js");

enum AppEvent {
    Toolbar(Command),
    Page { tab: u64, command: Command },
    NavigationStarted { tab: u64, url: String },
    LoadFinished { tab: u64 },
    TitleChanged { tab: u64, title: String },
    NewWindow { url: String },
}

enum Initial {
    Start,
    Url(String),
}

struct Tab {
    id: u64,
    webview: WebView,
    url: String,
    title: String,
    loading: bool,
}

impl Tab {
    fn display_title(&self) -> String {
        let title = self.title.trim();
        if !title.is_empty() {
            return title.to_string();
        }
        if self.url == START_PAGE {
            return "New Tab".to_string();
        }
        Url::parse(&self.url)
            .ok()
            .and_then(|url| url.host_str().map(str::to_string))
            .unwrap_or_else(|| self.url.clone())
    }

    fn navigate(&mut self, input: &str, config: &Config) {
        let Some(destination) = address::resolve(input, &config.search_engine) else {
            return;
        };
        let url = match destination {
            Destination::Url(url) | Destination::Search(url) => url,
        };

        if url == START_PAGE {
            let _ = self.webview.load_html(&start_html(config));
            self.url = START_PAGE.to_string();
            self.title = "New Tab".to_string();
            self.loading = false;
        } else {
            let _ = self.webview.load_url(&url);
            self.url = url;
            self.title.clear();
            self.loading = true;
        }
    }
}

struct UiState {
    tabs: Vec<Tab>,
    active: u64,
    next_id: u64,
    zoom: f64,
    dirty: bool,
    focused: bool,
}

impl UiState {
    fn new(zoom: f64) -> Self {
        Self {
            tabs: Vec::new(),
            active: 0,
            next_id: 1,
            zoom,
            dirty: true,
            focused: true,
        }
    }

    fn active_tab(&self) -> Option<&Tab> {
        let active = self.active;
        self.tabs.iter().find(|tab| tab.id == active)
    }

    fn active_tab_mut(&mut self) -> Option<&mut Tab> {
        let active = self.active;
        self.tabs.iter_mut().find(|tab| tab.id == active)
    }

    fn tab_mut(&mut self, id: u64) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|tab| tab.id == id)
    }

    fn activate(&mut self, id: u64) {
        if !self.tabs.iter().any(|tab| tab.id == id) {
            return;
        }
        let previous = self.active;
        if previous != id {
            if let Some(tab) = self.tabs.iter().find(|tab| tab.id == previous) {
                let _ = tab.webview.set_visible(false);
                let _ = tab.webview.set_memory_usage_level(MemoryUsageLevel::Low);
            }
        }
        self.active = id;
        if let Some(tab) = self.tabs.iter().find(|tab| tab.id == id) {
            let _ = tab.webview.set_visible(true);
            let _ = tab.webview.set_memory_usage_level(MemoryUsageLevel::Normal);
            let _ = tab.webview.focus();
        }
        self.dirty = true;
    }
}

pub fn run() -> Result<(), Box<dyn Error>> {
    let mut config = Config::load();

    let event_loop = EventLoopBuilder::<AppEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let window = WindowBuilder::new()
        .with_title("Hare")
        .with_inner_size(LogicalSize::new(config.window_width, config.window_height))
        .with_min_inner_size(LogicalSize::new(480.0, 360.0))
        .with_maximized(config.maximized)
        .with_theme(Some(TaoTheme::Dark))
        .build(&event_loop)?;

    // Real Windows 11 Mica behind the title bar/frame. Harmless if unsupported.
    if config.mica {
        let _ = window_vibrancy::apply_mica(&window, Some(true));
    }

    let nonce = ipc::new_nonce();
    let shortcuts_js = SHORTCUTS_JS.replace("__HARE_NONCE__", &nonce);
    let chrome_html = CHROME_HTML
        .replace("/*__SHORTCUTS__*/", &shortcuts_js)
        .replace(
            "__GLASS_MODE__",
            if config.mica { "glass" } else { "opaque" },
        );

    let webview_dir = Config::webview_dir().filter(|dir| std::fs::create_dir_all(dir).is_ok());
    let mut context = WebContext::new(webview_dir);

    let proxy_toolbar = proxy.clone();
    let toolbar = WebViewBuilder::new_with_web_context(&mut context)
        .with_html(chrome_html)
        .with_bounds(rect(0.0, 0.0, 900.0, TOOLBAR_HEIGHT))
        .with_transparent(config.mica)
        .with_background_color((15, 17, 21, 255))
        .with_devtools(false)
        .with_hotkeys_zoom(false)
        .with_browser_accelerator_keys(false)
        .with_default_context_menus(false)
        .with_theme(WryTheme::Dark)
        .with_ipc_handler(move |request| {
            if let Some(command) = ipc::parse(request.body()) {
                let _ = proxy_toolbar.send_event(AppEvent::Toolbar(command));
            }
        })
        .build_as_child(&window)?;

    let mut state = UiState::new(config.zoom);
    let starts_on_start_page = config.homepage == START_PAGE;
    let initial = if starts_on_start_page {
        Initial::Start
    } else {
        Initial::Url(config.homepage.clone())
    };

    open_tab(
        &mut state,
        &window,
        &mut context,
        &proxy,
        &config,
        &nonce,
        &shortcuts_js,
        initial,
    )?;
    layout(&window, &toolbar, &state.tabs)?;

    if starts_on_start_page {
        focus_url(&toolbar);
    }

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        // WebView2's profile lives in the WebContext; keep it alive for the
        // whole process lifetime.
        let _keep_context_alive = &context;

        match event {
            Event::WindowEvent { event, .. } => match event {
                WindowEvent::CloseRequested => {
                    persist(&window, &mut config, &state);
                    *control_flow = ControlFlow::Exit;
                }
                WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                    let _ = layout(&window, &toolbar, &state.tabs);
                }
                WindowEvent::Focused(focused) => {
                    state.focused = focused;
                    let level = if focused {
                        MemoryUsageLevel::Normal
                    } else {
                        MemoryUsageLevel::Low
                    };
                    for tab in &state.tabs {
                        let tab_level = if focused && tab.id == state.active {
                            level
                        } else {
                            MemoryUsageLevel::Low
                        };
                        let _ = tab.webview.set_memory_usage_level(tab_level);
                    }
                    let _ = toolbar.set_memory_usage_level(level);
                    // Pause decorative animations while the app is in the
                    // background instead of burning CPU.
                    let script = if focused {
                        "document.body.classList.remove('inactive')"
                    } else {
                        "document.body.classList.add('inactive')"
                    };
                    let _ = toolbar.evaluate_script(script);
                }
                _ => {}
            },
            Event::UserEvent(event) => match event {
                AppEvent::Toolbar(command) => handle_command(
                    command,
                    &window,
                    &toolbar,
                    &mut context,
                    &proxy,
                    &mut config,
                    &nonce,
                    &shortcuts_js,
                    &mut state,
                    control_flow,
                ),
                AppEvent::Page { tab, command } => {
                    if tab == state.active {
                        handle_command(
                            command,
                            &window,
                            &toolbar,
                            &mut context,
                            &proxy,
                            &mut config,
                            &nonce,
                            &shortcuts_js,
                            &mut state,
                            control_flow,
                        );
                    }
                }
                AppEvent::NavigationStarted { tab, url } => {
                    if !is_internal_url(&url) {
                        if let Some(tab) = state.tab_mut(tab) {
                            tab.url = url;
                            tab.loading = true;
                        }
                        state.dirty = true;
                    }
                }
                AppEvent::LoadFinished { tab } => {
                    if let Some(tab) = state.tab_mut(tab) {
                        tab.loading = false;
                    }
                    state.dirty = true;
                }
                AppEvent::TitleChanged { tab, title } => {
                    if let Some(tab) = state.tab_mut(tab) {
                        tab.title = title;
                    }
                    state.dirty = true;
                }
                AppEvent::NewWindow { url } => {
                    let _ = open_tab(
                        &mut state,
                        &window,
                        &mut context,
                        &proxy,
                        &config,
                        &nonce,
                        &shortcuts_js,
                        Initial::Url(url),
                    );
                }
            },
            Event::MainEventsCleared if state.dirty => {
                state.dirty = false;
                sync_toolbar(&toolbar, &window, &state);
            }
            _ => {}
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn handle_command(
    command: Command,
    window: &Window,
    toolbar: &WebView,
    context: &mut WebContext,
    proxy: &EventLoopProxy<AppEvent>,
    config: &mut Config,
    nonce: &str,
    shortcuts: &str,
    state: &mut UiState,
    control_flow: &mut ControlFlow,
) {
    match command {
        Command::Ready => state.dirty = true,
        Command::Navigate { url } => {
            if let Some(tab) = state.active_tab_mut() {
                tab.navigate(&url, config);
                let _ = tab.webview.focus();
            }
            state.dirty = true;
        }
        Command::Back => {
            if let Some(tab) = state.active_tab_mut() {
                let _ = tab.webview.go_back();
            }
            state.dirty = true;
        }
        Command::Forward => {
            if let Some(tab) = state.active_tab_mut() {
                let _ = tab.webview.go_forward();
            }
            state.dirty = true;
        }
        Command::Reload => {
            if let Some(tab) = state.active_tab_mut() {
                let _ = tab.webview.reload();
                tab.loading = true;
            }
            state.dirty = true;
        }
        Command::Stop => {
            if let Some(tab) = state.active_tab_mut() {
                if tab.loading {
                    let _ = tab.webview.evaluate_script("window.stop()");
                    tab.loading = false;
                }
            }
            state.dirty = true;
        }
        Command::Home => {
            let home = config.homepage.clone();
            if let Some(tab) = state.active_tab_mut() {
                tab.navigate(&home, config);
                let _ = tab.webview.focus();
            }
            state.dirty = true;
        }
        Command::FocusUrl => focus_url(toolbar),
        Command::FocusPage => {
            if let Some(tab) = state.active_tab_mut() {
                let _ = tab.webview.focus();
            }
        }
        Command::ZoomIn => set_zoom(state, round_zoom(state.zoom + 0.1).min(2.0)),
        Command::ZoomOut => set_zoom(state, round_zoom(state.zoom - 0.1).max(0.5)),
        Command::ZoomReset => set_zoom(state, 1.0),
        Command::DevTools => {
            if let Some(tab) = state.active_tab_mut() {
                tab.webview.open_devtools();
            }
        }
        Command::NewTab => {
            if open_tab(
                state,
                window,
                context,
                proxy,
                config,
                nonce,
                shortcuts,
                Initial::Start,
            )
            .is_ok()
            {
                focus_url(toolbar);
            }
        }
        Command::CloseTab { id } => {
            close_tab(
                state,
                id.unwrap_or(state.active),
                window,
                config,
                control_flow,
            );
        }
        Command::SelectTab { id } => state.activate(id),
        Command::NextTab => cycle_tab(state, 1),
        Command::PrevTab => cycle_tab(state, -1),
        Command::SelectTabIndex { index } => select_tab_index(state, index),
        Command::Quit => {
            persist(window, config, state);
            *control_flow = ControlFlow::Exit;
        }
    }
}

fn set_zoom(state: &mut UiState, zoom: f64) {
    state.zoom = zoom;
    for tab in &state.tabs {
        let _ = tab.webview.zoom(zoom);
    }
    state.dirty = true;
}

fn cycle_tab(state: &mut UiState, direction: isize) {
    if state.tabs.len() < 2 {
        return;
    }
    let Some(position) = state.tabs.iter().position(|tab| tab.id == state.active) else {
        return;
    };
    let len = state.tabs.len() as isize;
    let next = (position as isize + direction).rem_euclid(len) as usize;
    let id = state.tabs[next].id;
    state.activate(id);
}

fn select_tab_index(state: &mut UiState, index: u8) {
    if state.tabs.is_empty() {
        return;
    }
    // Chrome: Ctrl+9 jumps to the last tab.
    let position = if index >= 9 {
        state.tabs.len() - 1
    } else {
        (index as usize).saturating_sub(1).min(state.tabs.len() - 1)
    };
    let id = state.tabs[position].id;
    state.activate(id);
}

fn close_tab(
    state: &mut UiState,
    id: u64,
    window: &Window,
    config: &mut Config,
    control_flow: &mut ControlFlow,
) {
    let Some(position) = state.tabs.iter().position(|tab| tab.id == id) else {
        return;
    };
    let was_active = state.active == id;
    state.tabs.remove(position);

    if state.tabs.is_empty() {
        persist(window, config, state);
        *control_flow = ControlFlow::Exit;
        return;
    }

    if was_active {
        let next = state.tabs[position.min(state.tabs.len() - 1)].id;
        state.activate(next);
    } else {
        state.dirty = true;
    }
}

fn focus_url(toolbar: &WebView) {
    let _ = toolbar.focus();
    let _ = toolbar.evaluate_script("window.hareFocusUrl&&window.hareFocusUrl()");
}

#[allow(clippy::too_many_arguments)]
fn open_tab(
    state: &mut UiState,
    window: &Window,
    context: &mut WebContext,
    proxy: &EventLoopProxy<AppEvent>,
    config: &Config,
    nonce: &str,
    shortcuts: &str,
    initial: Initial,
) -> wry::Result<()> {
    let id = state.next_id;
    state.next_id += 1;

    let loading = matches!(&initial, Initial::Url(_));
    let (url, title) = match &initial {
        Initial::Start => (START_PAGE.to_string(), "New Tab".to_string()),
        Initial::Url(url) => (url.clone(), String::new()),
    };

    let webview = build_content(
        window, context, proxy, config, id, nonce, shortcuts, &initial,
    )?;
    let _ = webview.zoom(state.zoom);

    state.tabs.push(Tab {
        id,
        webview,
        url,
        title,
        loading,
    });
    state.activate(id);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn build_content(
    window: &Window,
    context: &mut WebContext,
    proxy: &EventLoopProxy<AppEvent>,
    config: &Config,
    id: u64,
    nonce: &str,
    shortcuts: &str,
    initial: &Initial,
) -> wry::Result<WebView> {
    let ipc_nonce = nonce.to_string();
    let proxy_ipc = proxy.clone();
    let proxy_nav = proxy.clone();
    let proxy_title = proxy.clone();
    let proxy_load = proxy.clone();
    let proxy_window = proxy.clone();

    let mut builder = WebViewBuilder::new_with_web_context(context)
        .with_bounds(rect(0.0, TOOLBAR_HEIGHT, 900.0, 600.0))
        .with_initialization_script(shortcuts.to_string())
        .with_devtools(true)
        .with_hotkeys_zoom(false)
        .with_ipc_handler(move |request| {
            if let Some(command) = ipc::parse_page(request.body(), &ipc_nonce) {
                let _ = proxy_ipc.send_event(AppEvent::Page { tab: id, command });
            }
        })
        .with_navigation_handler(move |url| {
            let _ = proxy_nav.send_event(AppEvent::NavigationStarted { tab: id, url });
            true
        })
        .with_document_title_changed_handler(move |title| {
            let _ = proxy_title.send_event(AppEvent::TitleChanged { tab: id, title });
        })
        .with_on_page_load_handler(move |event, _url| {
            if matches!(event, PageLoadEvent::Finished) {
                let _ = proxy_load.send_event(AppEvent::LoadFinished { tab: id });
            }
        })
        .with_new_window_req_handler(move |url, _features| {
            let _ = proxy_window.send_event(AppEvent::NewWindow { url });
            NewWindowResponse::Deny
        });

    builder = match initial {
        Initial::Start => builder.with_html(start_html(config)),
        Initial::Url(url) => builder.with_url(url.as_str()),
    };

    builder.build_as_child(window)
}

fn sync_toolbar(toolbar: &WebView, window: &Window, state: &UiState) {
    let active = state.active_tab();
    let nav = NavState {
        tabs: state
            .tabs
            .iter()
            .map(|tab| TabInfo {
                id: tab.id,
                title: tab.display_title(),
                url: tab.url.clone(),
                active: tab.id == state.active,
                loading: tab.loading,
            })
            .collect(),
        url: active.map(|tab| tab.url.clone()).unwrap_or_default(),
        title: active
            .map(Tab::display_title)
            .unwrap_or_else(|| "Hare".to_string()),
        can_back: active
            .and_then(|tab| tab.webview.can_go_back().ok())
            .unwrap_or(false),
        can_forward: active
            .and_then(|tab| tab.webview.can_go_forward().ok())
            .unwrap_or(false),
        loading: active.map(|tab| tab.loading).unwrap_or(false),
        zoom: state.zoom,
    };
    let _ = toolbar.evaluate_script(&ipc::state_script(&nav));

    let title = if nav.title.trim().is_empty() {
        "Hare".to_string()
    } else {
        format!("{} - Hare", nav.title)
    };
    window.set_title(&title);
}

fn persist(window: &Window, config: &mut Config, state: &UiState) {
    if !window.is_maximized() {
        let size = window.inner_size().to_logical::<f64>(window.scale_factor());
        config.window_width = size.width;
        config.window_height = size.height;
    }
    config.maximized = window.is_maximized();
    config.zoom = state.zoom;
    let _ = config.save();
}

fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect {
        position: LogicalPosition::new(x, y).into(),
        size: WryLogicalSize::new(width.max(1.0), height.max(1.0)).into(),
    }
}

fn layout(window: &Window, toolbar: &WebView, tabs: &[Tab]) -> wry::Result<()> {
    let size = window.inner_size().to_logical::<f64>(window.scale_factor());
    let toolbar_height = TOOLBAR_HEIGHT.min((size.height / 3.0).max(1.0));
    toolbar.set_bounds(rect(0.0, 0.0, size.width, toolbar_height))?;

    let content = rect(
        0.0,
        toolbar_height,
        size.width,
        (size.height - toolbar_height).max(1.0),
    );
    for tab in tabs {
        tab.webview.set_bounds(content)?;
    }
    Ok(())
}

/// Start page with the configured search engine baked in as a JS string.
fn start_html(config: &Config) -> String {
    let mut base = serde_json::to_string(&config.search_engine)
        .unwrap_or_else(|_| format!("\"{}\"", crate::config::DEFAULT_SEARCH));
    // The value is embedded in a <script> block; keep it from closing the tag.
    for (from, to) in [
        ('<', "\\u003c"),
        ('>', "\\u003e"),
        ('&', "\\u0026"),
        ('\u{2028}', "\\u2028"),
        ('\u{2029}', "\\u2029"),
    ] {
        base = base.replace(from, to);
    }
    START_HTML.replace("__SEARCH_BASE__", &base)
}

fn round_zoom(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

/// `load_html` reports synthetic URLs; don't show those in the omnibox.
fn is_internal_url(url: &str) -> bool {
    url.is_empty()
        || url == "about:blank"
        || url.starts_with("data:text/html")
        || url.starts_with("chrome-error://")
        || url.starts_with("edge-error://")
}
