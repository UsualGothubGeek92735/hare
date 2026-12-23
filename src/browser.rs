//! Windows UI: one tao window with a toolbar webview and a content webview.
//!
//! Why two WebViews instead of a native toolbar? It keeps the chrome crisp at
//! any DPI with a tiny amount of code, and WebView2 shares one browser process
//! between both views, so the extra cost is small.

use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    window::{Theme as TaoTheme, Window, WindowBuilder},
};
use wry::{
    dpi::{LogicalPosition, LogicalSize as WryLogicalSize},
    MemoryUsageLevel, NewWindowResponse, PageLoadEvent, Rect, Theme as WryTheme, WebContext,
    WebView, WebViewBuilder, WebViewBuilderExtWindows, WebViewExtWindows,
};

use crate::{
    address::{self, Destination, START_PAGE},
    config::Config,
    ipc::{self, Command, NavState},
};

const TOOLBAR_HEIGHT: f64 = 52.0;
const CHROME_HTML: &str = include_str!("assets/chrome.html");
const START_HTML: &str = include_str!("assets/start.html");
const SHORTCUTS_JS: &str = include_str!("assets/shortcuts.js");

enum AppEvent {
    Command(Command),
    NavigationStarted(String),
    LoadFinished,
    TitleChanged(String),
}

struct UiState {
    url: String,
    title: String,
    loading: bool,
    zoom: f64,
    dirty: bool,
}

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut config = Config::load();

    let event_loop = EventLoopBuilder::<AppEvent>::with_user_event().build();

    let window = WindowBuilder::new()
        .with_title("Hare")
        .with_inner_size(LogicalSize::new(config.window_width, config.window_height))
        .with_min_inner_size(LogicalSize::new(480.0, 360.0))
        .with_maximized(config.maximized)
        .with_theme(Some(TaoTheme::Dark))
        .build(&event_loop)?;

    let webview_dir = Config::webview_dir().filter(|dir| std::fs::create_dir_all(dir).is_ok());
    let mut context = WebContext::new(webview_dir);

    let starts_on_start_page = config.homepage == START_PAGE;
    let initial_url = if starts_on_start_page {
        START_PAGE.to_string()
    } else {
        config.homepage.clone()
    };

    let chrome_html = CHROME_HTML.replace("/*__SHORTCUTS__*/", SHORTCUTS_JS);

    let proxy_toolbar = event_loop.create_proxy();
    let toolbar = WebViewBuilder::new_with_web_context(&mut context)
        .with_html(chrome_html)
        .with_bounds(rect(0.0, 0.0, 900.0, TOOLBAR_HEIGHT))
        .with_background_color((23, 24, 27, 255))
        .with_devtools(false)
        .with_hotkeys_zoom(false)
        .with_browser_accelerator_keys(false)
        .with_default_context_menus(false)
        .with_theme(WryTheme::Dark)
        .with_ipc_handler(move |request| {
            if let Some(command) = ipc::parse(request.body()) {
                let _ = proxy_toolbar.send_event(AppEvent::Command(command));
            }
        })
        .build_as_child(&window)?;

    let proxy_content_ipc = event_loop.create_proxy();
    let proxy_nav = event_loop.create_proxy();
    let proxy_title = event_loop.create_proxy();
    let proxy_load = event_loop.create_proxy();
    let proxy_new_window = event_loop.create_proxy();

    let mut content_builder = WebViewBuilder::new_with_web_context(&mut context)
        .with_bounds(rect(0.0, TOOLBAR_HEIGHT, 900.0, 600.0))
        .with_initialization_script(SHORTCUTS_JS)
        .with_devtools(true)
        .with_hotkeys_zoom(false)
        .with_ipc_handler(move |request| {
            if let Some(command) = ipc::parse(request.body()) {
                // Pages share this bridge; only accept harmless commands.
                if command.is_page_safe() {
                    let _ = proxy_content_ipc.send_event(AppEvent::Command(command));
                }
            }
        })
        .with_navigation_handler(move |url| {
            let _ = proxy_nav.send_event(AppEvent::NavigationStarted(url));
            true
        })
        .with_document_title_changed_handler(move |title| {
            let _ = proxy_title.send_event(AppEvent::TitleChanged(title));
        })
        .with_on_page_load_handler(move |event, _url| {
            if matches!(event, PageLoadEvent::Finished) {
                let _ = proxy_load.send_event(AppEvent::LoadFinished);
            }
        })
        .with_new_window_req_handler(move |url, _features| {
            let _ = proxy_new_window.send_event(AppEvent::Command(Command::Navigate { url }));
            NewWindowResponse::Deny
        });

    content_builder = if starts_on_start_page {
        content_builder.with_html(start_html(&config))
    } else {
        content_builder.with_url(&initial_url)
    };

    let content = content_builder.build_as_child(&window)?;

    layout(&window, &toolbar, &content)?;
    if config.zoom != 1.0 {
        let _ = content.zoom(config.zoom);
    }
    let _ = content.focus();

    let mut state = UiState {
        url: initial_url,
        title: if starts_on_start_page {
            "New Tab".to_string()
        } else {
            String::new()
        },
        loading: false,
        zoom: config.zoom,
        dirty: true,
    };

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
                    let _ = layout(&window, &toolbar, &content);
                }
                WindowEvent::Focused(focused) => {
                    let level = if focused {
                        MemoryUsageLevel::Normal
                    } else {
                        MemoryUsageLevel::Low
                    };
                    let _ = content.set_memory_usage_level(level);
                    let _ = toolbar.set_memory_usage_level(level);
                }
                _ => {}
            },
            Event::UserEvent(event) => match event {
                AppEvent::Command(command) => match command {
                    Command::Ready => state.dirty = true,
                    Command::Navigate { url } => navigate(&content, &config, &mut state, &url),
                    Command::Back => {
                        let _ = content.go_back();
                        state.dirty = true;
                    }
                    Command::Forward => {
                        let _ = content.go_forward();
                        state.dirty = true;
                    }
                    Command::Reload => {
                        let _ = content.reload();
                        state.loading = true;
                        state.dirty = true;
                    }
                    Command::Stop => {
                        if state.loading {
                            let _ = content.evaluate_script("window.stop()");
                            state.loading = false;
                            state.dirty = true;
                        }
                    }
                    Command::Home => {
                        let home = config.homepage.clone();
                        navigate(&content, &config, &mut state, &home);
                    }
                    Command::FocusUrl => {
                        let _ = toolbar.focus();
                        let _ =
                            toolbar.evaluate_script("window.hareFocusUrl&&window.hareFocusUrl()");
                    }
                    Command::FocusPage => {
                        let _ = content.focus();
                    }
                    Command::ZoomIn => {
                        state.zoom = round_zoom(state.zoom + 0.1).min(2.0);
                        let _ = content.zoom(state.zoom);
                        state.dirty = true;
                    }
                    Command::ZoomOut => {
                        state.zoom = round_zoom(state.zoom - 0.1).max(0.5);
                        let _ = content.zoom(state.zoom);
                        state.dirty = true;
                    }
                    Command::ZoomReset => {
                        state.zoom = 1.0;
                        let _ = content.zoom(1.0);
                        state.dirty = true;
                    }
                    Command::DevTools => content.open_devtools(),
                },
                AppEvent::NavigationStarted(url) => {
                    if !is_internal_url(&url) {
                        state.url = url;
                        state.loading = true;
                        state.dirty = true;
                    }
                }
                AppEvent::LoadFinished => {
                    state.loading = false;
                    state.dirty = true;
                }
                AppEvent::TitleChanged(title) => {
                    state.title = title;
                    state.dirty = true;
                }
            },
            Event::MainEventsCleared if state.dirty => {
                state.dirty = false;
                let nav = NavState {
                    url: state.url.clone(),
                    title: state.title.clone(),
                    can_back: content.can_go_back().unwrap_or(false),
                    can_forward: content.can_go_forward().unwrap_or(false),
                    loading: state.loading,
                    zoom: state.zoom,
                };
                let _ = toolbar.evaluate_script(&ipc::state_script(&nav));

                let title = if state.title.trim().is_empty() {
                    "Hare".to_string()
                } else {
                    format!("{} - Hare", state.title)
                };
                window.set_title(&title);
            }
            _ => {}
        }
    });
}

fn round_zoom(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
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

fn navigate(content: &WebView, config: &Config, state: &mut UiState, input: &str) {
    let Some(destination) = address::resolve(input, &config.search_engine) else {
        return;
    };
    let url = match destination {
        Destination::Url(url) | Destination::Search(url) => url,
    };

    if url == START_PAGE {
        let _ = content.load_html(&start_html(config));
        state.url = START_PAGE.to_string();
        state.title = "New Tab".to_string();
        state.loading = false;
    } else {
        let _ = content.load_url(&url);
        state.url = url;
        state.title.clear();
        state.loading = true;
    }
    state.dirty = true;
    let _ = content.focus();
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

fn layout(window: &Window, toolbar: &WebView, content: &WebView) -> wry::Result<()> {
    let size = window.inner_size().to_logical::<f64>(window.scale_factor());
    let toolbar_height = TOOLBAR_HEIGHT.min((size.height / 3.0).max(1.0));
    toolbar.set_bounds(rect(0.0, 0.0, size.width, toolbar_height))?;
    content.set_bounds(rect(
        0.0,
        toolbar_height,
        size.width,
        (size.height - toolbar_height).max(1.0),
    ))?;
    Ok(())
}

/// `load_html` reports synthetic URLs; don't show those in the omnibox.
fn is_internal_url(url: &str) -> bool {
    url.is_empty()
        || url == "about:blank"
        || url.starts_with("data:text/html")
        || url.starts_with("chrome-error://")
        || url.starts_with("edge-error://")
}
