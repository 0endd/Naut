# Naut for Windows · User guide

Naut is a Rust desktop browser with a custom interface and Microsoft Edge WebView2 for rendering. Run Naut.exe on Windows 11 with the current Evergreen WebView2 Runtime. To build it from this repository, see [Build and verification](#build-and-verification). Naut is an experimental build. It does not implement Gecko, Firefox Sync, general Firefox add-ons or LibreWolf's fingerprinting defenses. Use **Check for updates** in Settings to check GitHub Releases. Naut has not had a security audit.

Upgrades keep existing data in %LOCALAPPDATA%\Vesper. New profiles use %LOCALAPPDATA%\Naut. Regular windows start with temporary site storage on a fresh installation. Turn on **Settings > Privacy > Keep me signed in** and restart Naut to use a saved profile. Profile data belongs to the local Windows user and is separate from the executable.

## Developer Tools

Enable **Settings > General > Advanced > Developer tools**, then press **F12** or **Ctrl+Shift+I** on a web page. Drag the top edge to resize the bottom dock. Use the three-dot menu to reach tabs that do not fit. The dock uses a fixed dark theme independent of the browser colours.

- **Inspector** shows the document tree, matched CSS, and layout side by side. Pick an element on the page or search the tree. Switch the right pane between Layout, Computed, and Changes.
- **Console** shows script output and exceptions. Filter by text or severity. Only run expressions you understand.
- **Debugger** lists page scripts. Click a line number to set a breakpoint. When paused, inspect the call stack, step through code or resume.
- **Style Editor** lets you apply and revert temporary CSS changes. Reloading the page discards the edits.
- **Performance** tracks main-thread activity and layout work. **Memory** shows JavaScript heap usage, document counts and listeners for this page. These samples stop when you leave the panel. Use Windows Task Manager for total browser memory.
- **Storage** shows origin usage and quota. **Accessibility** lists accessible names, roles and states for up to 500 nodes within five levels. **Application** shows document frames, origins and security contexts.

Select **Network** and reload the page to capture its initial requests. Filter by text or resource type and select a row for details. The waterfall shows when each request started and how long it took. Pause stops recording, Resume starts it again, and Clear empties the list.

Network keeps the latest 500 requests in memory for the inspected tab. Recording continues across reloads and while you use Inspector or Console. Closing the panel or changing browser tabs discards the list. Query values are masked and request and response bodies are omitted. Paths can still contain private information.

## Tabs and bookmarks

With two or more tabs open, drag a tab down past the tab strip and release to move it to its own window. Drag along the strip to reorder it. Naut moves the live page, so a form or video can continue in the new window. Closing one window leaves the others open.

Drag a tab onto the visible part of another Naut window in the same session to move it there. You can move the only tab back this way. The empty window closes automatically. If the source is capture protected, enable protection in the destination first.

If a page crashes, use **Reload** or **Ctrl+R** to reopen its address. Unsaved form text and navigation history in the crashed page may be lost.

Drop a bookmark on the centre of another bookmark when **New folder** appears to group them. Drop near an edge to reorder. This works in the bookmark bar, folder menus and the unfiltered Library. Rename the resulting folder from its edit menu.

After deleting a bookmark or folder, click **Undo** or press **Ctrl+B** and choose **Undo delete**. This also restores nested folders. Naut keeps up to 16 recent deletions for this session and may discard older entries after large deletions.

Drag a folder onto the centre of another folder to move it inside. Hold it there briefly to open a submenu. To move a folder out, drop it onto its parent’s name or use the parent or **Bookmarks bar** target over the address field. A thin line shows the insertion point. A highlighted folder receives the item. Use the edges to reorder and **Esc** to cancel. The folder keeps its bookmarks and subfolders. Naut rejects moves into a descendant or a folder with a conflicting name.

Naut can draw the toolbar in Rust in each window and keep it there during keyboard tab switches when the toolbar controls match. Hovering over the toolbar, editing the address, or opening a menu brings the interactive controls back. Launch with `--classic-controls` to keep the WebView2 toolbar visible throughout.

## Background playback

Close the last regular window with **X** or **Alt+F4** to keep Naut in the Windows system tray. Click its icon or launch Naut again to reopen it. Right-click the icon and choose **Quit Naut** to exit completely. While the window is open you can also press **Ctrl+Shift+Q**. Quit before replacing the executable. You can turn off **Settings > Playback > Keep Naut in the system tray** to make the close button exit.

- Music can continue on the original site. Floating video and music players stay on screen. Docked players move to a floating window, the wallpaper stops, and the controls sleep. Active sites, extensions and downloads still use resources. Sites control whether they play while hidden.
- Incognito tabs close immediately. A window containing only private tabs exits.
- **Unload untouched tabs** checks for eligible pages after two seconds in the tray. Blank windows can release WebView2 completely. A saved profile with **Session recovery** enabled can also release it when only recoverable web addresses remain. Reopening then starts the runtime again and loads the selected address first. Dynamic page state, scroll position and blank tabs can be lost on this restart. Edited or busy pages can keep the runtime open.
- Rust indexes bookmark URLs, folders and icon origins in memory. Tab activity updates reuse the current settings in the controls view. Neither feature changes the saved bookmark format.

## Streaming

The small monitor icon beside the address bar is green when Windows confirms capture exclusion for the main window. Red means it is off. Streamproof mode starts off by default, including the first launch after upgrading from a version that enabled it automatically. When enabled, it uses a single one-pixel outline by default. Use **Settings → Streaming** to toggle startup protection, turn the outline on or off, choose whether it shows while protected or as an unprotected warning, and pick its colour and thickness. Use Ctrl+Shift+S to toggle Streamproof mode. Use Ctrl+Shift+M to mute the whole window, including interface sounds.

[Windows capture exclusion](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setwindowdisplayaffinity) is best effort. Share a specific game or other app when possible. Check the actual viewer output with an innocuous page, particularly after changing a capture method. OBS Window Capture with BitBlt returned black pixels in a local test. The Windows Graphics Capture source reported zero dimensions with protection on, but the unprotected baseline also looked black. Discord was not tested in a live call. Other capture paths may show content. Exclusion does not cover audio, separate native dialogs, other apps, or physical cameras.

## Controls

| Shortcut | Action |
|---|---|
| Ctrl+T / Ctrl+W | Open or close a tab |
| Ctrl+Shift+Q | Quit the current Naut window and stop playback |
| Ctrl+Shift+T | Reopen the last closed tab |
| Ctrl+Shift+K | Duplicate the active tab |
| Ctrl+1–8 / Ctrl+9 | Jump to tab 1–8 or the last tab |
| Ctrl+Tab / Ctrl+Shift+Tab | Next or previous tab |
| Ctrl+PgDn / Ctrl+PgUp | Cycle next or previous tab |
| Ctrl+L / Alt+D | Select the address bar |
| Ctrl+R / Ctrl+Shift+R | Reload or hard reload (bypass cache) |
| Ctrl++ / Ctrl+- / Ctrl+0 | Zoom in, out, or reset tab zoom |
| Ctrl+F / F11 | Find in page / toggle fullscreen |
| Alt+P | Toggle pop-out media player |
| F12 / Ctrl+Shift+I | Toggle docked Developer Tools (when enabled in Settings) |
| Ctrl+Shift+L | Lock or unlock the pop-out position |
| Alt+Left / Alt+Right | Back or forward |
| Ctrl+J | Show downloads for this window |
| Ctrl+H | Open History in Settings |
| Ctrl+Shift+N | New Incognito tab |
| Ctrl+D | Add or edit a bookmark |
| Ctrl+B | Show the library |
| Ctrl+Shift+B | Toggle the bookmarks toolbar |
| Ctrl+, | Open or focus the Settings tab |

Choose the star to name a bookmark and select a folder. Use New folder to add a subfolder. The library pencil edits names and parent folders. Empty folders can be deleted. The inline toolbar sits between Reload and the address bar. Imported LibreWolf toolbar folders appear directly here. Click a folder to open the menu, right-click a folder or bookmark to edit it directly (or focus it and press F2), drag to reorder folders, or middle-click a link to open a new tab. Extra items appear under the double-chevron. Folder ordering is stored in toolbar-order.json.

The address bar and new tab search show suggestions from this window's recent searches, visited pages and bookmarks. Use the arrow keys and Enter to select a result. Incognito skips suggestions. Choose **Settings > General > Default browser > Open Windows settings** to register the current executable and select Naut for HTTP and HTTPS links in Windows. External links open in the running Naut window (or wake it from the tray) as a new tab, and loopback HTTP OAuth callbacks remain allowed even in HTTPS-only mode. Repeat registration after moving Naut. Right-clicking Naut on the Windows taskbar also provides a **Jump List** with **New window** and **New Incognito window** shortcuts.

Naut blocks website requests to open other apps. If you enter a supported app link in the address bar yourself, Naut asks for confirmation before handing it to Windows.

Desktop wallpaper has a separate Dim control that starts at 0%. Wallpaper Engine scenes may look different because Naut uses local assets without the original scene effects.

## Audio and video

**Settings > Playback > Pop out when minimised** floats playing video above other windows and returns it on restore. A video already docked in a corner goes back to its corner if the source is still in the background. Manually opened players stay open. Music, protected video and muted looping clips are excluded from automatic detection.

- Click or right-click the Settings button, or focus it and press Down to open **Quick settings**. Adjust zoom, Memory saver, site dark mode, website colour matching, wallpaper power use, pop-out behaviour, background playback and sounds. Shortcuts lead to Extensions, Wallpapers, Privacy and Sessions. Choose **All settings > Quick settings** to hide or restore individual menu items. **Ctrl+,** opens the full settings tab. Clicking the zoom percentage restores the default zoom. Press Escape to close the menu.
- Open **History** from Quick settings, the Settings sidebar or Ctrl+H. Search by title or address and click a result to reopen it in a new tab. **Recent** holds up to 1,000 distinct pages from regular tabs, newest first. This list is kept in memory until the window closes. **Imported** shows history saved through Import. Clearing one list leaves the other list, bookmarks and saved tabs alone. Clearing Recent does not erase WebView2 profile data or the recently closed tab list.
- Open the full Settings tab from **Quick settings > All settings**, with Ctrl+, or at `naut://settings`. Search also opens matching controls in collapsed sections. Closing the Settings tab returns you to the tab you came from if it is still open.
- Start a song or video and press the player button beside Settings (or Alt+P). A video appears in the floating player while its tab shows **Playing in pop-out**. Choose **Return to tab** to bring it back without losing your place. Closing the floating player leaves playback in the original tab.
- **Pop out on tab switch** (Settings → Playback) automatically pops a playing video into a draggable, aspect-ratio-locked corner player inside the browser whenever you switch tabs, and returns it when you switch back. Hover over the video for detach, return, lock, volume, speed and ten-second skips.
- The music player shows the full artwork over a blurred background when the site provides a cover, a clickable/draggable timestamp seek bar, scrollable playlist/queue, and a lyrics toggle. Use the compact arrows button in the top bar to switch between the full layout and a slim compact bar. Use the outer buttons to go to the previous or next track on supported sites.
- Click the microphone to show lyrics automatically—synced lyrics load and follow playback right away (click any line to seek; scrolling pauses auto-centering briefly), falling back to plain site lyrics when timestamps aren't available.
- The music slider has a gentler curve at low volumes. Zero mutes the player. Separate tab and master volume settings still apply.
- Drag the video or album art to move the player. Press the padlock button in the pop-out (or **Ctrl+Shift+L**) to **lock its position and size** while keeping playback controls available. Press **Ctrl+Shift+L** to unlock it. The source tab handles playback and must stay open. Protected streams, cross-origin embeds and some custom players may be unavailable. The floating player requests the same capture exclusion setting as the main window.
- Tabs playing audio show a **Play / Pause** button right on the tab so you can pause or resume media without switching tabs.
- **Settings > Sounds > Master volume** adjusts all tabs from 0% to 200%. Click the percentage to reset it. Scroll over any individual tab to change that tab's volume by 5% per step. Shift + wheel scrolls the tab strip. Levels apply to standard HTML audio and video in the tab and accessible frames. Some embedded players and Web Audio apps manage their own volume. Zero uses WebView2 mute. Ctrl+Shift+M still controls the entire window.

Naut remembers the last tab volume you set for each site. New visits use that level. Other open tabs keep their own levels. Scroll back to 100% to forget an override. Normal windows save only the scheme, hostname, port and level in site-volume.json. Incognito tabs share a separate set of levels until you close the last private tab.

**Settings > Playback > Remember video playback position** (on by default) saves where you left off in long-form videos (including videos inside embedded iframes) periodically, on pause/tab switch, and right before a full quit (`Ctrl+Shift+Q` or window close) in `video-progress.json`. When you reopen the video or restart Naut (especially paired with **Continue where you left off**), Naut automatically seeks back to where you left off (rewound by 2 seconds for context). Short clips, live streams, music sites, explicit timestamp links, and Incognito tabs are skipped, and finished videos clear their saved spot automatically.

## Personalisation

**Settings > Appearance > Automatic dark mode for websites** requests dark colours from websites and uses WebView2 to adapt light pages. It works independently of your browser theme. Switch it off if a site's colours look wrong.

**Settings > Appearance > Wallpapers** controls the new-tab page. Choose **Use desktop** to follow the locally selected Wallpaper Engine project or Windows background. Automatic selection treats the primary display as Monitor 1. Select a specific monitor to override the mapping. Naut checks when you return to the new tab, move between monitors and every 30 seconds while the desktop background is visible. The refresh button also checks for changes.

- Wallpaper Engine video projects play their local MP4 or WebM directly. For supported scenes, Naut loads full-resolution artwork up to 34 megapixels, including compatible compressed textures and static layers. For compatible ASCII web wallpapers, Naut reads the local character grid, colour and effect settings. It draws the glyphs at the window’s pixel density and recreates the pulse, pointer glow, flicker, spark and edge lighting. Unsupported projects use their preview. Fill mode adds optional slow pan and zoom. Naut does not run scene packages, web projects, shaders or executables, or capture open windows.
- **Choose video** saves a local copy of an MP4 or WebM up to 256 MB. Playback loops silently. Codec support depends on the installed WebView2 runtime.
- **Low-power wallpaper** is on by default. After 12 seconds, character effects keep moving at a lower frame rate. Moving the pointer restores smooth motion for interactive effects. Other wallpaper motion pauses after 12 seconds. Naut releases video memory when you leave the new-tab page in low-power mode. All modes pause hidden backgrounds. Windows reduced motion and the Animations switch take priority.

Fresh installs and Restore defaults use Vencord (Discord) and FMHY Storage. The Discord vector comes from Simple Icons and the FMHY tile uses the site's application icon. Other custom shortcuts can use a larger icon advertised on the same site during a regular visit.

Use the **+** (**Add shortcut**) tile on the new tab page to add a shortcut directly, or right-click any shortcut to edit or remove it. Use Settings → Appearance to manage up to ten shortcuts, restore the defaults or hide them all.

Turn on **Quick settings > Match website colour** to match the active tab and toolbar to the website. Menus and background tabs use related shades so you can tell them apart from the page. Naut remembers recent site colours in memory. On new tabs it uses the wallpaper colour when available. Settings keeps your chosen theme. Image backgrounds and changing content can give an approximate match.


Open Settings → Appearance. Pick a base and accent under Custom colours. New-tab tiles, the Add shortcut button and both media players use these colours. Changes also apply to an open player. Text contrast adjusts automatically. Select any theme tile to return to a preset. Open **Settings > Appearance > Customize toolbar** or use **Customize toolbar** in the menu. Drag a button between existing buttons or onto either half of the address bar. Release at the insertion line. Drag the address bar or bookmarks group to move it. Drag a button into the overflow menu or back to the palette to remove it from the toolbar. Click » to hide or show the overflow panel. Press Escape to cancel a drag. Flexible Space expands to fill spare room. Add named website shortcuts, adjust the density, show the title bar or restore the default layout. Undo is available immediately after a reset. The double chevron opens overflow actions while browsing. For inline editing, expand **Drag buttons from this page** in Appearance.

Use the pencil in **Quick settings** to arrange or hide individual items. Click an item to move it between lists. Use **Settings > Shortcuts** to change key combinations.

Use Choose image to pick a JPG, PNG or WebP up to 32 MB and 50 megapixels. Naut saves an optimised JPEG in %LOCALAPPDATA%\Naut\wallpaper.jpg. Fill crops to the window, Fit shows the entire image, and Dim adjusts brightness. Select a built-in background to keep the picture for later or click Remove to delete the local copy. The original file stays untouched.

## Privacy and speed

Use **Settings → Extensions → Measure** for a one-second CPU and memory sample. Total memory includes shared pages and the private memory shown alongside it when available. Shared figures include every frame in that process. An extension with no separate reading can still use resources in a website or a background worker. Naut samples only when you click **Measure**.

Camera and microphone requests appear under the address-bar lock. Check the requesting site, then choose **Block**, **Allow once** or **Always allow** for each device. **Always allow** saves a decision for that HTTPS site and device in your saved profile. In a temporary profile, **Always allow** lasts until the session ends. Incognito and cross-site embedded requests only offer one-time access. The prompt waits for your choice, even if you click elsewhere or switch windows. Changing tabs or navigating away cancels it. To clear an old decision, click the lock, reset that device and reload. **Settings > Privacy > Camera** and **Microphone** enable prompts separately. A switch does not grant access. Turn it off to block new requests for that device. To change a remembered decision, open **Privacy > Saved site permissions**, click **Reset** beside the device for that site, then reload the site and request access again. To stop a live stream immediately, stop sharing on the site or close its tab.

**Settings > Privacy** shows requests that WebView2 reports as blocked and permissions Naut automatically denied in this window. These are event counts. They can include ad blocks or other restrictions and do not identify individual trackers. Refresh to check current cookie totals by domain, saved site permissions and storage for the website that opened Settings. The dashboard excludes Incognito activity and does not read cookie values.

**Settings > General > Session recovery** can restore regular web addresses in tab order after a crash or a clean window close. Enable **Continue where you left off** to automatically reopen your previous regular tabs on startup, or use the restore button on a new tab / choose a previous session in General. Only the selected tab loads immediately. Incognito tabs, Settings, forms, page contents and navigation stacks are excluded. Saved addresses may contain private query strings. Naut encrypts checkpoints with Windows user protection and keeps up to eight previous sessions of up to 500 tabs each. Use Forget to discard a session or turn off both startup options to clear saved checkpoints. Recovery starts off on a fresh installation and follows the saved-profile preference on upgrade.

- Fresh installations start with an empty library and a temporary WebView2 profile per window. This allows the bundled full uBlock Origin extension to filter requests. A normal exit removes the temporary profile. A crash, forced exit or cleanup failure can leave files under %LOCALAPPDATA%\Naut\Session-*. Downloads, library.json and settings.json persist. Saved links and preferences are local, unencrypted files. Use one window when editing the library or settings to avoid conflicting writes.
- Settings → Privacy → Keep me signed in uses a local saved WebView2 profile for new windows. This stores cookies, web storage, cache and browsing history under %LOCALAPPDATA%\Naut\SavedProfile. Existing windows keep their original mode. Turning this off does not erase saved data. Sign in directly on each site and choose its stay-signed-in option where available. Sites may expire sign-ins.
- Strict tracking prevention, disabled password saving and autofill, camera and microphone prompts, automatic denial of other permission requests, DuckDuckGo, Global Privacy Control and Do Not Track are defaults. Sites may disregard signals. WebView2 and uBlock Origin can make their own network requests, including safety checks or filter updates.
- When video follows you to another tab, drag it toward any side of the browser. On release it settles against the nearest edge. A drop near a corner pins it to that corner.
- **Settings → Privacy** offers Cloudflare Secure DNS for encrypted DNS queries and **Strip tracking parameters from links** (on by default) to remove tracking tags (`utm_*`, `fbclid`, `gclid`, `si`, etc.) automatically or via right-click **Copy clean link**.
- **Downloads** shows regular WebView2 downloads in this window with a live circular progress ring directly around the Downloads toolbar icon (plus full progress bar, Pause/Resume, Cancel, and a **Clear** button for finished entries inside the Downloads dropdown). Under **Settings > Downloads**, you can configure IDM integration & minimum file size (from `All downloads` up to `3 GB`), WinRAR / 7-Zip background extraction into a dedicated subfolder (and optional archive deletion), **Clear finished downloads** (`Off`, `1`, `2`, `7`, or `30 days`; downloaded files on disk are always kept), and open the Downloads folder. **Clear old history** lives under **Settings > History**, and the **Developer Tools** switch lives under **Settings > General**. F12 or Ctrl+Shift+I opens a resizable panel at the bottom with an HTML tree, HTML search, Rules, Computed, Layout, and Console.
- **Incognito** opens a labelled tab in your current window. Private tabs share a separate temporary site profile and downloads list. Naut removes that profile when you close the last private tab. A crash or cleanup failure can leave temporary files behind. Saved files, bookmarks and settings persist. Private tabs skip recently closed tabs, IDM and custom extensions. uBlock Origin is available.
- Drag tabs to reorder them. Escape cancels a drag. The active tab stays selected. To find a setting, type in the search box above the Settings categories and choose a result.
- **IDM Integration Module** detects `IDMan.exe` via the Windows registry or Program Files and automatically hands off downloads larger than the configured **IDM minimum file size** (default `500 MB`; configurable under **Settings > Downloads** to `All downloads`, `100 MB`, `250 MB`, `500 MB`, or `1 GB`). If IDM is not installed (or unavailable at download time), Naut falls back seamlessly to its built-in downloader. Smaller files stay in Naut's built-in downloader, and the third-party IDM Chromium extension is kept disabled so it does not intercept smaller files. Use the toggle in Downloads or Settings → Downloads to turn this on or off. Right-click any HTTP or HTTPS link to send it to IDM manually. Because Naut sends the download URL directly to `IDMan.exe`, sites requiring authentication cookies may fail in IDM. The IDM program is not distributed with Naut.
- **Download protection** is on by default. It blocks common executable, script, shortcut, disk image, and macro-enabled formats. Protected transfers stay in Naut, and archives require manual extraction. WebView2 uses Microsoft Defender SmartScreen where supported and enabled in Windows. A download passing these checks may still be unsafe.
- Use the puzzle button beside Downloads to open an extension panel, turn extensions on or off, or manage installations. The panel closes when you switch tabs. Some actions, sign-in popups and Chrome APIs may be unavailable. Downloads are limited to 64 MiB and expanded packages to 192 MiB and 4,000 entries.
- **Settings > Extensions > Chrome Web Store** searches the catalog in a new tab. On a listing, click **Add to Naut** in the address bar. Naut verifies the CRX3 developer signature and listing ID, then installs and enables immediately. Only add extensions you trust with your browsing data. Available panels open automatically on the active listing. Review requested access in Settings > Extensions. Existing pages may need a reload for content scripts. WebView2 support varies, especially for toolbar actions and Chrome-specific APIs. Updates require manual reinstallation.
- [Vencord Web](https://github.com/Vendicated/Vencord) 1.15.22 is included for ordinary profiles under GPLv3 (see Vencord-LICENSE.txt). Its developers warn that Discord prohibits client modifications. Disable or remove it in Settings > Extensions before opening Discord if you prefer.
- **Extensions (Settings → Extensions)**: Install Chromium extensions from unpacked folders or `.crx` / `.zip` packages (for example SponsorBlock, Dark Reader, 7TV, or Return YouTube Dislike). Extensions persist across launches, can be toggled or removed anytime, and open their own options pages inside Naut when available.
- Use the **Extensions** puzzle button or **Settings → Extensions** to turn uBlock Origin on or off across tabs. Reload pages after changing it. WebView2 tracking prevention is separate. Some sites, popup-based logins and permission-dependent features may behave differently. Naut remembers your choice on future launches.
- **Settings → Performance → Music memory saver** is enabled with Memory saver by default. When YouTube Music or Spotify is the active tab and plays audio alone for eight seconds, Naut asks Windows to reclaim resident memory from suspended tabs. The player keeps its renderer, and Naut leaves any renderer shared with an active tab alone. It does this once per listening tab with a five-minute cooldown between tabs. Windows can bring those pages back as needed, so the first interaction may take longer. This lowers physical memory use temporarily and does not reduce the amount of memory reserved by the browser.
- **Prepare tabs while typing** starts a blank WebView after you begin typing in a regular new tab when Windows has enough memory. It never navigates to a partial address. An unused WebView expires after eight seconds. You can turn this off in **Settings > Performance**. **Preload a blank tab** can prepare a renderer before typing. Naut skips this preload when both Memory saver and Prepare tabs while typing are on.
- **Pause offscreen previews** pauses small, muted loops and muted YouTube previews outside the viewport. On YouTube home and feed grids, the first 12 cards keep their original loading behavior. WebView2 can defer eligible thumbnails farther down the page until you scroll closer. YouTube Music, Spotify and the main YouTube player are excluded. Turn this off in **Settings > Performance** and reopen the tab if a site manages its own previews differently.
- Memory saver draws a smaller start page backdrop and keeps its decorative stars still. Memory saver disables unused Edge/Chromium background services and ML models, requests a three-renderer limit, disables BackForwardCache, freezes the hidden extension anchor WebView and suspends eligible silent tabs. Naut only asks Windows to trim a renderer when its frames belong to suspended views. Shared and unidentified renderers are left alone. The memory watchdog runs only while a tab is waiting for an approved idle unload. Turning Memory saver off cancels that timer. Video progress checks skip music-only services and reuse live media lists. Naut saves progress using buffered writes. Websites can also enter true borderless fullscreen for HTML5 videos (exit with Escape, F11, or switching tabs). When **Memory saver** and **Unload untouched tabs** are both on, links opened in the background from bookmarks or history wait until you select them to load. Website popups and download requests keep their existing handling. Naut checks eligible silent pages without edits or navigation history after about 8–11 seconds. Select the dimmed tab to reload its URL and restore the scroll position. This can require a connection and reset dynamic page state. Turn off this option to keep pages loaded. Naut can still suspend other silent background tabs until selected. Active playback and pop-outs stay awake. Memory saver requests smaller page caches and smaller streaming buffers when Reduce video memory is enabled. Restart Naut after changing buffer settings. **Steadier playback** is optional and off by default. When saving video or music memory, it keeps the browser controls at normal memory priority during playback. This can reduce sudden changes in resident RAM, but typically keeps more RAM in use. For supported captured tracks, Memory saver limits the pop-out video copy to its display size and the resolution chosen in Settings → Playback → Pop-out resolution limit.
- Settings → Appearance includes themes, backgrounds, interface animations, site shortcuts and the clock. Find default page zoom in General and keyboard controls in Shortcuts. Under Sounds, choose a PCM WAV clip up to five seconds and preview it at the current volume.

## Import

Open **Settings → Import** to detect browser profiles on this PC. Select the profiles and categories you want and click **Import selected**. **Refresh** repeats detection. Use **Scan folder** to check a portable installation, a parent folder with several profiles or a custom location. Use **Choose file** for compatible browser exports.

Detection uses local file names and profile metadata. Windows App-Bound Encryption no longer hides an entire profile. Naut lists the available browsing data and skips Windows-protected cookies and logins. A profile with only protected data is visible but cannot be selected.

Close the source browser first to include recent database changes. Naut only saves the categories you confirm. The library stores titles, HTTP(S) addresses and supported bookmark folder paths. Links in history and saved tabs are a searchable snapshot. Imported tabs do not open automatically.

- Chromium profiles including Chrome, Edge, Brave, Opera, Opera GX, Vivaldi and compatible forks can supply bookmarks, history and saved tabs when the corresponding files are present.
- Firefox, LibreWolf, Zen, Waterfox, Floorp and compatible profiles support places.sqlite and supported sessionstore JSONLZ4 files.
- Other formats include bookmarks HTML, browser bookmarks JSON, Firefox JSONLZ4 backups, history CSV with a URL column and optional title, Google Takeout Browser History JSON and plain text tab lists with one address per line.
- Imports skip duplicate addresses within the same folder and unsupported schemes. Empty imported folders may be omitted. Database history imports include up to 100,000 recent addresses. Non-database exports are limited to 64 MB.

Naut reads cached icons for bookmarked sites from favicons.sqlite when you import Firefox or LibreWolf bookmarks. It also learns icons from pages you open and keeps only bookmarked origins in bookmark-icons.json. Sites without an icon use a letter tile. No external icon service is used.

## Importing saved logins

Export a password CSV from your browser with URL, username and password columns. Open **Settings → Import**. Naut lists likely CSV exports from Downloads, Desktop and Documents, newest first. Check the folder, filename and date, then choose **Import logins**. Use **Refresh** after exporting or **Choose CSV** for an unlisted file. The scan uses filenames and file metadata. Naut reads the CSV only after you select it for import.

Keep the file private and delete it after verifying the import. The file contains readable passwords. Duplicates with the same origin and username are skipped. Naut stores the imported entries using [Windows Data Protection](https://learn.microsoft.com/en-us/windows/win32/api/dpapi/nf-dpapi-cryptprotectdata) in logins.dpapi. Software running under your Windows account can also access that data. Temporary browsing does not clear it.

Open the saved site, then use Settings → Import → Show login to see one matching username and password for 20 seconds. The scheme, host and port must match. Avoid revealing passwords while sharing a screen. You sign in directly with the site. Active sessions, passkeys and two-factor codes are not imported. Remove all deletes only Naut’s imported logins.

## Build and verification

Use Rust stable with the Windows MSVC toolchain, Visual Studio C++ build tools and the Windows SDK. Build with `cargo build --release --locked`. The executable is written to `target/release/naut.exe`. Run `cargo test --release --locked` with WebView2 installed for the interface test. The import and volume tests use synthetic data.

The original [uBlock Origin 1.77.4 Chromium release](https://github.com/gorhill/uBlock/releases/tag/1.77.4) by Raymond Hill and contributors is bundled from vendor/uBlock0_1.77.4.chromium.zip. [Corresponding source](https://github.com/gorhill/uBlock/tree/1.77.4) and the included GNU GPL v3 license are available. The verified archive SHA-256 is fe5c6ed9c6edfaf0dce1cff875b2629f647be40b8ac571c1a5f8fece8d22e5c4. The bundled archive and saved-profile extension are unchanged. For temporary profiles only, Naut adjusts the extracted storage.js and cachestorage.js to skip writing the next-launch filtering snapshot and store large text caches without compression. Temporary files can take more disk space until Naut closes. The source lists, active filters and compilation logic stay in place. See [the cache changes](../src/ublock.rs). Support for this Manifest V2 extension depends on WebView2. Check Settings → Extensions after runtime upgrades.
