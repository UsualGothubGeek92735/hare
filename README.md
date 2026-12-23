# hare

**A featherweight browser for Windows, written in Rust.**

[![Release](https://github.com/UsualGothubGeek92735/hare/actions/workflows/release.yml/badge.svg)](https://github.com/UsualGothubGeek92735/hare/actions/workflows/release.yml)
[![Latest release](https://img.shields.io/github/v/release/UsualGothubGeek92735/hare?label=download)](https://github.com/UsualGothubGeek92735/hare/releases/latest)

Hare is a small, fast, no-nonsense browser: a Rust core, a minimal WebView2-based
UI, and a Chrome-flavoured glass toolbar. It starts quickly, keeps background
tabs on a short leash, and gets out of the way. Native **ARM64** and **x64**
builds are produced for every change.

```
  ┌──────────────────────────────────────────────────────────────┐
  │  [ tab ] [ tab ] [+]                                         │
  │  ←  →  ↻   [ https://example.com                 ]        ⋮   │
  ├──────────────────────────────────────────────────────────────┤
  │                                                              │
  │                      the actual web page                     │
  │                                                              │
  └──────────────────────────────────────────────────────────────┘
```

## Why it is fast (and honest about how)

Hare does not ship a rendering engine. Windows already has one - the WebView2
runtime (Chromium/Edge) that ships with Windows 11 - and Hare drives it through
Rust with as little overhead as possible:

- **Rust core.** No Node, no Electron, no bundled Chromium. The executable is a
  few megabytes.
- **One shared WebView2 profile** for the toolbar and every tab, so cookies,
  cache and the browser process are shared.
- **Hidden tabs get a low-memory hint** and stay hidden; only the active tab is
  painted.
- **No background services**, no telemetry, no auto-updater, no extension
  runtime.
- **Animations stay on the compositor**: transforms and opacity only. There are
  no idle animation loops, and decorative motion pauses when the window loses
  focus. Glass is painted with gradients and specular edges, not expensive
  backdrop blurs.
- **ARM64-native** build for Windows-on-ARM, so it does not run under x64
  emulation on the Windows 11 ARM VM.
- **Real Windows 11 Mica** behind the title bar/frame.

The heavy lifting (HTML, CSS, JavaScript, media) is Chromium in WebView2. Hare's
own code is deliberately thin. That is the fastest practical design on a
resource-constrained Windows VM; a brand-new engine would be neither fast nor
compatible.

## The glass

Hare's chrome is a floating glass deck: a translucent smoky layer, a masked
1 px refractive rim, a bright top specular, and a highlight that follows the
pointer (coalesced to one animation frame). On Windows 11 the toolbar WebView is
transparent over real Mica, so the backdrop shows through; with `"mica": false`
the chrome falls back to a painted gradient. Motion uses spring curves on
transforms and opacity only, respects `prefers-reduced-motion`, and pauses when
the window is inactive.

It is inspired by the documented characteristics of Apple's Liquid Glass
material - a translucent functional layer above content, concentric rounded
shapes, specular response - but it is Hare's own CSS, not Apple code. Hare is
not affiliated with Apple.

## Requirements

- Windows 11 or Windows 10, x64 or ARM64.
- Microsoft Edge **WebView2 Runtime**. It is preinstalled on Windows 11. On
  Windows 10, install it from
  <https://developer.microsoft.com/microsoft-edge/webview2/>.

## Install

1. Open the [latest release](../../releases/latest).
2. Download `hare-windows-arm64.zip` (ARM64 Windows, including the QEMU Windows
   11 VM) or `hare-windows-x64.zip`.
3. Extract the zip somewhere, for example `%LOCALAPPDATA%\Hare`.
4. Run `hare.exe`.

No installer, no registry writes. Settings live in
`%APPDATA%\Hare\config.json`; the WebView2 profile lives in
`%LOCALAPPDATA%\Hare\WebView2`.

## Shortcuts

| Keys | Action |
| --- | --- |
| `Ctrl+L` | Focus the address bar |
| `Enter` | Navigate / search |
| `Ctrl+T` | New tab |
| `Ctrl+W` | Close tab |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Next / previous tab |
| `Ctrl+1` … `Ctrl+8` | Jump to tab |
| `Ctrl+9` | Last tab |
| `Ctrl+R`, `F5` | Reload |
| `Ctrl+H` | Home page |
| `Alt+Left` / `Alt+Right` | Back / forward |
| `Ctrl++` / `Ctrl+-` / `Ctrl+0` | Zoom in / out / reset |
| `F12` | DevTools |
| `Esc` | Stop loading |

## Configuration

`%APPDATA%\Hare\config.json`:

```json
{
  "window_width": 1100.0,
  "window_height": 760.0,
  "maximized": false,
  "homepage": "hare://start",
  "search_engine": "https://duckduckgo.com/?q=",
  "zoom": 1.0,
  "mica": true
}
```

`search_engine` may be a prefix (`https://duckduckgo.com/?q=`) or a template
containing `{query}`. `homepage` can be `hare://start` for the built-in start
page. Edit the file while Hare is closed.

## Build from source

```sh
rustup target add aarch64-pc-windows-msvc   # or x86_64-pc-windows-msvc
cargo build --release --target aarch64-pc-windows-msvc
```

On Windows (from PowerShell):

```powershell
cargo build --release
```

Core logic (address resolution, config, IPC) builds and tests on any platform:

```sh
cargo test
```

## How it is put together

| File | Purpose |
| --- | --- |
| `src/browser.rs` | tao window, toolbar, tab lifecycle, WebViews, event loop |
| `src/address.rs` | omnibox rules: URL vs. search vs. file path |
| `src/ipc.rs` | JSON messages between the webviews and Rust |
| `src/config.rs` | persistent settings |
| `src/assets/chrome.html` | toolbar UI |
| `src/assets/start.html` | start page |
| `src/assets/shortcuts.js` | keyboard shortcuts injected into pages |

Releases are built by `.github/workflows/release.yml`: every push to `main`
builds x64 and ARM64 binaries on native GitHub runners, then publishes a new
GitHub release with checksums and notes.

## Known limitations / roadmap

- No extension support (WebView2 does not expose a Chrome extension store).
- No ad blocker yet; WebView2 resource interception is the next performance
  feature on the list.
- Tabs stay alive when hidden (with a low-memory hint), so RAM grows with the
  number of open tabs. Tab discarding is on the roadmap.
- The toolbar is HTML in a WebView. It is small, but a native Win32 toolbar
  would save a few more megabytes.
- The glass is CSS-painted over a real Mica title bar. A fully custom window
  frame would allow glass behind the toolbar too.

## License

MIT - see [LICENSE](LICENSE).
