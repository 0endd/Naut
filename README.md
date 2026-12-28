# Naut for Windows

Naut is a desktop browser for Windows 11, built in Rust. It uses Microsoft Edge WebView2 to display websites. Naut manages the windows, tabs, bookmarks and media controls around each page.

You can keep a video in view while you work, control music without switching tabs, and arrange the toolbar around the sites and tools you use most.

[User guide](docs/guide.md) · [Keyboard shortcuts](docs/guide.md#controls) · [Build from source](#building-naut) · [Releases](https://github.com/0endd/Naut/releases)

## Browsing and bookmarks

- Drag a tab along the strip to reorder it, or pull it out to move the page into its own window.
- Drop one bookmark onto another to create a folder. Hover over a folder to open it while dragging. A thin line shows the insertion point.
- Search bookmarks and recent visits from the address bar. Open the library with **Ctrl+B**.
- Import bookmarks, history and saved tabs from supported Chromium and Firefox browsers. [Import guide](docs/guide.md#import)

## Music and video

Press **Alt+P** to open the player. You can dock a video in a corner, float it above other windows or use compact controls for music. The music player can show album art, a queue and synced lyrics when available.

The source tab handles playback. Keep it open while you listen. Naut can stay in the Windows system tray when you close the last window. **Ctrl+Shift+Q** quits the browser.

[Audio and video](docs/guide.md#audio-and-video) · [Background playback](docs/guide.md#background-playback) · [Screen sharing](docs/guide.md#streaming)

## Make it yours

Open **Settings** with **Ctrl+,** and search for a control by name.

| Section | What you can change |
| --- | --- |
| Appearance | Toolbar layout, themes, site colours, wallpapers and new-tab shortcuts |
| Quick settings | Which switches and shortcuts appear in the menu |
| Shortcuts | Keyboard bindings for tabs, navigation and playback |
| Extensions | Install and manage supported Chromium extensions |
| Performance | Sleeping tabs, offscreen previews and media buffering |

Naut bundles uBlock Origin and Vencord Web. Review enabled extensions before browsing. Some Chrome extension features are unavailable in WebView2. [Extension details and limitations](docs/guide.md#privacy-and-speed)

## Profiles and privacy

New profiles start with temporary site storage. To keep cookies and sign-ins between sessions, enable **Settings → Privacy → Keep me signed in** and restart Naut. Bookmarks, settings and downloads can remain on the PC even when site storage is temporary.

Naut stores profile data separately from the executable. New installations use `%LOCALAPPDATA%\Naut`. Existing installations can continue using `%LOCALAPPDATA%\Vesper`.

Naut is experimental and hasn’t had a security audit. [Privacy and performance](docs/guide.md#privacy-and-speed) · [Session and bookmark controls](docs/guide.md#tabs-and-bookmarks)

## How Naut works

Rust manages window and tab state, indexes bookmarks, searches settings and handles media updates. It can draw the toolbar while a page is active, letting the interactive controls sleep. WebView2 renders websites and handles page scripts and playback. Resource use depends on the sites, media and extensions you run.

For page inspection, enable **Developer tools** in Settings and press **F12**. [Developer tools guide](docs/guide.md#developer-tools)

## Building Naut

Use Rust stable with the Windows MSVC toolchain, Visual Studio C++ Build Tools, the Windows SDK and the Microsoft Edge WebView2 Runtime.

```powershell
cargo build --release --locked
cargo test --release --locked -- --test-threads=1
```

The executable is written to `target\release\naut.exe`. See [build and verification](docs/guide.md#build-and-verification) for bundled software and source links.
