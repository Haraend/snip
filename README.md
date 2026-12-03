# Snip

A video player that trims and compresses clips. Small download, keyboard-driven, for Windows, macOS and Linux.

![Snip with a clip open and a range selected](docs/screenshot.png)

## Download

Get the latest build from [Releases](https://github.com/Haraend/snip/releases/latest).

| System | File | Notes |
| --- | --- | --- |
| Windows 10/11 | `Snip_<version>_x64-setup.exe` | Installer, per user, no admin rights. Registers Snip under "Open with" for video files. |
| Windows 10/11 | `Snip_<version>_x64-portable.exe` | Single file, nothing installed. Needs the WebView2 runtime, which Windows 10 and 11 include. |
| macOS (Apple Silicon) | `Snip_<version>_aarch64.dmg` | Compiles in CI; not yet run on a Mac. |
| Linux | `.deb`, `.rpm`, `.AppImage` | Needs WebKitGTK 4.1 and GStreamer plugins for playback. |

The builds are not code-signed. On Windows, SmartScreen shows a warning: choose "More info", then "Run anyway". To update, run a newer installer over the old one; settings are kept.

Snip needs ffmpeg and can download it on first run (see [ffmpeg](#ffmpeg)).

## Screenshots

| Segments and reel | Export settings | Batch export |
| --- | --- | --- |
| ![Two segments on the timeline and a reel of three pieces](docs/segments-reel.png) | ![The export settings dialog](docs/export-settings.png) | ![Three clips selected in the folder tree](docs/batch.png) |

| Crop frame, 9:16 | Crop frame, zoomed |
| --- | --- |
| ![A 9:16 crop frame snapped to the centre with its guide line](docs/crop-frame.png) | ![A zoomed 1:1 crop frame snapped to the centre on both axes](docs/crop-frame-zoom.png) |

## What it does

A video player that trims and compresses clips: open a clip, set in and out, Export, paste the file.

- **Sidebar**: pinned folders (the OS Videos folder by default), the folder of a file you opened (pin it with one click), **Exports**, then **Guide**, **Queue** (with the count of unfinished jobs) and **Settings**. The header has a theme button that cycles System, Light and Dark (`Ctrl+Shift+T`); Settings has the same choice as a three-way control.
- **Clip list**: a folder tree for the selected location. Subfolders come first and expand in place, to any depth; each shows how many clips it holds, and expanded folders are remembered per location. Clips show thumbnail, duration, size and date. Sort by date modified (default), date created, name (natural, case-insensitive), size or length, ascending or descending; the choice is saved. The filter box searches the whole location (up to 8 levels deep, 500 matches) and lists matches with their folder. Up/Down move, Right/Left expand and collapse, Enter opens. Thumbnails and durations are made in the background (a few at a time) for expanded folders only and cached by path + modified time + size + a cache version. A thumbnail is the frame about 10% into the clip (at most 5 s), decoded exactly, so clips that start black still show something; it falls back to the first frame. The list is virtualised. Hidden folders and symlinked or junctioned folders are skipped.
- **Selecting clips**: Ctrl/Cmd+click toggles a clip, Shift+click adds the visible clips between the last clicked one and this one, `X` toggles the focused row, Ctrl+A selects every visible clip, Esc clears. A plain click opens the clip and leaves the selection alone. The selection survives expanding, collapsing, sorting and hiding the list, and clears when the location changes. A bar at the bottom of the list shows `N selected · total size`, a summary of what an export would make (file count and the size goal per file, or the estimate), **Clear**, **More actions** (the clip menu for the whole selection) and **Add to queue** (Ctrl+Shift+B).
- **Clip menu**: right-click a clip, click its three dots or press Shift+F10. For one clip it has Open, Open in default player, Add to reel, Add to queue, Rename (F2), Copy file, Copy path, Show in folder, Move to folder… and Move to trash. For several selected clips it has Add to reel, Add to queue, Copy files, Copy paths, Move to folder… and Move to trash, under a line with the count and total size. Rename edits the name in place (Enter saves, Esc cancels). Move to folder lists the pinned folders, Exports and the subfolders the list has read; a clip whose name is already taken in the target stays where it is and the result says so. Move to trash (Ctrl+Delete) works in any folder; plain Delete does it only in Exports. Several clips are trashed only after a question. Renaming or moving the open clip keeps it open and updates the reel. Items that cannot act are greyed with the reason (`ffmpeg isn't ready`, `Already in the reel`, `Already in this folder`).
- **Player**: play/pause, scrubbing, volume, a filmstrip timeline with a frame preview on hover, in/out handles, and "play selection" on a loop. Times are shown to 0.1 s. **Save frame** (camera button, Ctrl+Shift+S) writes the frame at the playhead as a PNG at source resolution to the export folder as `<name>-<time>.png` (for example `clip-1m23.4s.png`; never overwrites). It is extracted by ffmpeg in the background, then a toast names the file, and the file is copied to the clipboard like an export when that setting is on.
- **Segments**: a video holds a list of segments (ranges, in time order, never overlapping), one of them active. The timeline draws all of them; the active one has the handles. With two or more, a strip under the timeline lists them (number, start–end, length, remove). Add one at the playhead (inside a segment it splits that one), delete the active one (never the last), step to the previous or next, or click one on the timeline. Every segment has a grip on its top edge: drag it to move the whole segment, keeping its length (it stops at the video's ends and at its neighbours, shows its start–end while dragging, and the player shows the frame at its start). `Ctrl/Cmd+←/→` move the active segment by 1 s (with Shift, one frame), and the Length field takes a new length (`10`, `10.5` or `1:30`, Enter) keeping the start, moving it back when the segment would run into the next one; `D` focuses the field, Esc restores it. Segments are remembered per video until Snip closes (nothing is saved to disk): opening a video again brings its segments back, and a video seen for the first time starts as one full-length segment. Each segment also has a **speed** (0.25×, 0.5×, 0.75×, 1×, 1.5×, 2×, 4×) and an export **volume** (0–200%), both 1 by default, set for the active segment with the `1×` button and the volume button in the player controls (`Shift+,` and `Shift+.` step the speed down and up, `Shift+M` mutes or unmutes the segment). They move with the segment when it is split, moved or resized, and are exported by every path (one clip, separate files, join, reel). Segments that are not at 1 show `0.5×`, a muted icon or the percentage on the timeline and on their chip. While the playhead is inside a segment the preview plays at its speed and scales the player volume by its volume (up to the player's maximum; the export applies the full boost). The Length field shows `0:10.0 → 0:20.0` (source length → output length) when the speed is not 1; typing a length still sets the source length.
- **Export**: a bar under the timeline with a preset picker (shown only once you have saved a preset of your own; the built-in ones are in the goal select), goal, format, resolution, aspect ratio, frame rate and audio tracks (each with a small icon; Auto shows what it resolved to, e.g. `Auto · 720p`), an **Export settings** button (sliders icon, `Ctrl+,`) for all export settings, and a live summary (`1280×720 · 60 fps · 3.8 Mbps · ≈ 9.6 MB`).
- **Queue**: every export is a job in the queue, and one job runs at a time, in order. Export, Export reel and Add to queue (selection bar, clip menu, Ctrl+Shift+B) all add jobs; you can keep editing and add more while one runs. The **Queue** page (`Ctrl+Shift+Q`, or the sidebar item, which shows the count and the running job's percent) lists each job with its settings summary and state: Waiting, Running, Done, Failed or Cancelled. **Pause** holds the waiting jobs. Waiting jobs move up and down (Shift+↑ / Shift+↓); a running or waiting job is cancelled with Delete and a finished one removed; a failed or cancelled job is retried with R; **Clear finished** removes the finished jobs. A finished job has Copy, Show in folder and Open. The queue is in memory only: closing Snip clears it, and closing the window while jobs run or wait asks first (**Keep exporting** or **Quit**).
- **Add to queue** (selection): adds one job per selected clip, each whole, with the current export settings. Each output is `<source name>-clip` and the size goal applies to each file. A job that fails (unreadable file, or settings that don't fit it) shows the reason and the other jobs continue; cancelling keeps the finished files and removes the partial one. With the clipboard setting on, each job's outputs are copied when it finishes. All audio tracks are used.
- **Reel**: videos that export as one. `R` adds the open video to the reel, and takes it out again when it is already there (the button next to the segment controls is lit while the open video is in the reel). A reel item is the video itself, not a range: the export plays each reel video's segments, in time order, as they are when you export. Trim or add segments before or after adding the video, in any order, and come back to a video later; the reel follows. A video with one full-length segment exports whole. Once the reel has a video, a strip above the timeline shows the counts (`3 videos · 7 segments · 1:42`), the live summary of the reel export (`1280×720 · 30 fps · 3.8 Mbps · ≈ 9.6 MB · 0:42`, updated while a segment is dragged), a **Transition** menu (style, length, scope), **Clear** and **Export reel**. Each chip shows a frame, the video's name, and its segment count and length (just the length for one segment). Clicking a chip opens that video with its segments and selects the chip; drag chips or use `Alt+←/→` to reorder; `Alt+Delete` removes the selected video and `Alt+Shift+Delete` clears the reel. The reel lives in memory: closing Snip or **Clear** discards it. The main button reads **Export clip** while the reel has videos and still exports the open video; **Export reel** (`Ctrl/Cmd+Shift+R`) adds a job that uses the same export settings as a join, the size goal covers the whole reel, and the file is named `reel` (numbered when taken). A video whose file is gone is flagged and blocks the export.
- **Undo and redo**: `Ctrl+Z` undoes and `Ctrl+Y` or `Ctrl+Shift+Z` redoes the last edit of segments, the reel or the crop frame; see [Export settings](#export-settings).
- **Guide**: `F1` (or Settings, About, Guide) opens an in-app guide to the features above.
- **After an export** the file is copied to the clipboard unless that is turned off in Settings (CF_HDROP on Windows, file URL on macOS, `text/uri-list` + `x-special/gnome-copied-files` on X11). A finished job in the Queue page has Copy file, Show in folder and Open.

Files open from a command-line argument (which is what a double-click does), a second launch (forwarded to the running window), macOS "Open with", drag and drop, Ctrl/Cmd+O or the Open button. The installers register Snip as an "Open with" handler for mp4, m4v, mkv, mov, webm, avi, ts/mts/m2ts, flv and wmv.

## Shortcuts

Ctrl is Cmd on macOS. The same list is in the app under `?`, and the Guide (`F1`) explains each feature.

| Keys | Action |
| --- | --- |
| **Playback** | |
| Space, K | Play / pause |
| J / L | Back / forward 5 s |
| ← / → | Back / forward 1 s (Shift: 5 s) |
| , / . | Previous / next frame |
| Home / End | Jump to start / end |
| ↑ / ↓ | Volume up / down |
| M | Mute |
| Ctrl+Shift+S | Save the frame as PNG |
| **Trim** | |
| I / O | Set in / out |
| Shift+I / Shift+O | Jump to in / out |
| P | Play the selection on a loop |
| **Segments** | |
| Ctrl+Z | Undo (segments, reel, crop frame) |
| Ctrl+Y, Ctrl+Shift+Z | Redo |
| N | Add a segment at the playhead |
| Delete, Backspace | Delete the active segment |
| [ / ] | Previous / next segment |
| Ctrl+← / Ctrl+→ | Move the segment 1 s (Shift: 1 frame) |
| D | Type the segment length |
| Shift+, / Shift+. | Segment speed down / up |
| Shift+M | Mute / unmute the segment's export audio |
| Ctrl+J | Separate files / one file |
| **Export** | |
| Ctrl+E | Export |
| Ctrl+Shift+E | Export without re-encoding |
| Ctrl+, | Export settings |
| T | Audio tracks |
| Shift+T | Mix tracks into one / keep them separate |
| A / Shift+A | Next / previous aspect ratio |
| B | Aspect fill: crop / blur |
| C | Show / hide the crop frame |
| Alt+Shift+← / Alt+Shift+→ | Move the crop frame left / right |
| Alt+Shift+↑ / Alt+Shift+↓ | Move the crop frame up / down |
| + / - | Zoom the crop frame in / out |
| 0 | Centre the crop frame |
| Ctrl (Cmd) held while dragging | Crop frame: no snapping |
| F2 | File name |
| Ctrl+Shift+O | Open the export folder |
| Ctrl+Shift+C | Copy all exported files |
| Ctrl+Shift+X | Cancel the running export |
| **Queue** | |
| Ctrl+Shift+Q | Open / close the queue |
| ↑ / ↓ | Previous / next job |
| Shift+↑ / Shift+↓ | Move the job up / down |
| Delete, Backspace | Cancel the job, or remove it when finished |
| Shift+Delete | Clear finished jobs |
| R | Retry a failed or cancelled job |
| P | Pause / resume the queue |
| Enter | Open the file |
| Ctrl+C | Copy the file(s) |
| Ctrl+Shift+Enter | Show in folder |
| **Reel** | |
| R | Add the open video, or remove it |
| Ctrl+Shift+R | Export the reel |
| Alt+← / Alt+→ | Move the video earlier / later |
| Alt+[ / Alt+] | Previous / next video |
| Alt+C / Alt+Shift+C | Next / previous transition |
| Alt+Delete | Remove the video |
| Alt+Shift+Delete | Clear the reel |
| **Clip list** | |
| Ctrl+B | Show / hide the list |
| Ctrl+F | Filter (Esc: back to the player) |
| Ctrl+↓ / Ctrl+↑ | Open next / previous clip |
| ↑ / ↓ | Move in the list (focused) |
| ← / → | Collapse / expand a folder (on a clip: seek) |
| Enter | Open the clip |
| Ctrl+Enter | Open in the default player |
| Shift+click | Select the clips from the last one clicked |
| Ctrl+click, X | Select / deselect the clip |
| Ctrl+A | Select every clip in the list |
| Esc | Clear the selection |
| Shift+F10, Menu | Clip menu |
| F2 | Rename the clip (Enter: save, Esc: cancel) |
| Shift+R | Add the clip(s) to the reel |
| Ctrl+Shift+B | Add the clip(s) to the queue |
| Ctrl+C | Copy the file(s) |
| Ctrl+Alt+C | Copy the path(s) |
| Ctrl+Shift+Enter | Show in folder |
| Ctrl+Shift+M | Move to a folder |
| Ctrl+Delete | Move to the trash |
| Delete | Move to the trash (in Exports) |
| Ctrl+Shift+L | Sort by |
| Ctrl+Shift+D | Ascending / descending |
| F5 | Refresh |
| **App** | |
| Ctrl+O | Open a file |
| Ctrl+Shift+N | Add a folder |
| Ctrl+1…9 | Go to a pinned folder |
| Ctrl+0 | Go to Exports |
| Ctrl+Shift+, | Settings |
| F1 | Guide |
| Ctrl+Shift+P | Pin / unpin the folder |
| Ctrl+Shift+T | Theme: system / light / dark |
| ? | This list |

The goal, format, resolution and frame rate selects and the audio tracks menu are reached with Tab; Space, Enter or ↓ opens them.

Single-key shortcuts are ignored while a text field has focus.

## Export goals

- **Under 8 / 10 / 20 / 50 / 500 MB, or a custom size** (MB = 10^6 bytes). The video bitrate comes from the selection length minus the audio, with a 4% margin. CPU x264, x265 and VP9 run two passes by default. The result is then measured: if it is over the limit it is re-encoded at a proportionally lower bitrate (up to 4 more tries; GIFs step down width and fps instead). A file over the target is never delivered. The bitrate never goes above the source's. The preset list is `SIZE_PRESETS` in `src-tauri/src/plan.rs`.
- **High / medium / low quality**: constant quality (CRF/CQ). The size shown is a rough estimate. The settings dialog takes an exact CRF/CQ number.
- **Visually lossless**: constant quality at CRF 16 with resolution and frame rate set to Source. It is also a built-in preset. On GPU encoders the same number is the CQ/QP value.
- **Average bitrate** (settings dialog): a video bitrate in kbps; the size is bitrate × length.
- **Original quality**: stream copy. The cut starts at the keyframe before the in point. When the selection already fits a size goal, the bar shows **No re-encode**, which runs the copy with one click.
- **Resolution** Auto / Source / 1440p…360p or a custom width × height (aspect lock, even numbers), and **frame rate** Auto / Source / 60…15 fps or a custom value. Fixed values above the source are disabled with the source's own value as the reason. Frame rate never goes above the source. For a size goal, Auto walks a ladder (source@60 → 1440p60 → 1080p60 → 720p60 → 720p30 → 480p30 → 360p30) and stops at the first step with enough bits per pixel for the codec. The step it picks is shown before you export, in the bar (`Auto · 720p`, `Auto · 30 fps`).
- **Aspect ratio**: Source, 16:9, 21:9, 4:3, 1:1, 4:5, 9:16 or a custom W:H (decimals allowed, 4:1 to 1:4). **Crop** cuts the picture to the largest even box of that shape, divided by a zoom (1× to 8×, never under 16 px a side) and placed by X and Y (centred by default); **Blur** keeps the whole picture over a blurred, enlarged copy of itself: the short side stays the source's and the long side is capped at the source's long side (1920×1080 → 9:16 is 1080×1920, → 1:1 is 1080×1080, → 21:9 is 1920×822). It is applied after crop and rotation and before the resolution, and disabled for stream copy and audio-only formats. While Crop is the fill, the player draws the box over the picture and dims what is cut (also what a manual crop removes; rotate and flip are followed). Drag the box to move it, drag a corner to zoom, double-click to centre; the box snaps to the centre on each axis while dragged, and holding Ctrl (Cmd on macOS) turns that off; a click without movement still plays or pauses. `C` hides and shows it. The settings dialog has X, Y and Zoom fields in percent and a reset button, and shows the resulting size. The frame is centred at 1× when Snip starts and when the aspect ratio changes; within a session it keeps its place across clips and reel pieces. Absent from stream copy, audio-only formats, Blur and Source. The settings dialog shows the resulting size. An old saved 9:16 vertical setting is read as 9:16 with the same fill.
- **Formats**: MP4 H.264 (default), MP4 H.265, MP4 AV1 (SVT-AV1), WebM VP9, GIF (palette per clip, 480 px / 15 fps by default), MP3, M4A. A format whose encoder is missing from the ffmpeg build is disabled.
- **Audio tracks**: one checkbox per track in the bar and in the dialog; the menu stays open until you click outside it or press Escape. Default is all tracks; with several, **All tracks** on top ticks or clears them all. Two or more ticked tracks show a choice at the bottom of the menu (and under the tracks in the dialog): **Mix into one** (default) or **Separate tracks**, which keeps each as its own track in the file. MP3 and M4A files always mix and say so. One track is copied when the codec fits the container, none means no audio. The trigger reads `Tracks 1+2 · mixed` or `· separate`.
- **GPU**: NVENC, AMF, Quick Sync or VideoToolbox are used for H.264/H.265 when the encoder is in the build *and* a test encode succeeds. If a GPU encode fails mid-job, Snip redoes it on the CPU. GPU encoders run one pass. The GPU can be turned off in Settings.
- **Several segments**: *Separate files* (default) makes one output per segment, one after another as a single cancellable job (`2 / 5` and the current file's percent). They are named `<name>-1`, `<name>-2`, … and never overwrite; the size goal applies to each file. A failure names the file and keeps the ones already made; cancelling keeps the finished ones and removes the partial one. The result lists every file and **Copy all** puts them all on the clipboard (done automatically when the clipboard setting is on). *One file* joins the segments back to back in time order and encodes once; the size goal applies to the whole. The summary shows each file's estimate (the count and the largest when there are more than three) or the total.
- **Joins** (pieces from one or more files): every piece is brought to one size, frame rate, pixel format and audio layout (the export settings, or the first piece's when they say Source or Auto); a piece of another aspect ratio is letterboxed, not stretched; a piece without audio is silent; then the concat filter joins them and the result is encoded once. Formats, rate modes, passes, speed, audio tracks, rotate, flip, crop and GPU with CPU fallback work as for one clip. GIF and copying the audio codec are disabled for joins, and crop needs pieces of one size. With *Original quality*, each piece is stream-copied to a temp file and the files are concatenated without re-encoding (the pieces need the same codecs, size and audio); cuts start at the keyframe before each in point.
- Exports go to `<Videos>/Snip` (changeable) as `<name>-clip.<ext>`. The name is editable, and existing files are never overwritten (`-2`, `-3`…). Partial files never appear there: work happens in the cache folder, and cancelling removes everything.

## Transitions

How pieces of a join meet. The style, length and scope are in the **Transition** menu of the reel strip, and, for the segments of one video exported as one file, next to the Split / Join switch. They are saved with the export settings. The old Crossfade switch is read once: on becomes Crossfade with its length, off becomes Cut.

- **Style**: Cut (default, no transition), Crossfade, Dip to black, Flash, Whip, Zoom, Glitch. `Alt+C` steps through them (Shift: backwards). A style the ffmpeg build cannot make is disabled with *Your ffmpeg build doesn't support this*. Under Original quality the whole menu is greyed and says so once.
- **Length** in seconds, 0.5 by default. Crossfade, Dip to black, Flash, Whip and Zoom overlap the two neighbouring pieces by the length, so the output lasts the sum of the pieces minus one length per transition. Cut and Glitch do not overlap; the shown length comes from the plan when there is one, else from an estimate.
- **Scope**: *Between videos* (default) applies the transition only where the reel changes video; *Every segment* also applies it between segments of one video. Joining one video's segments always goes between every segment, so the choice is not shown there.
- Not available with *Original quality* (it needs re-encoding).
- Each piece must last at least twice the length; otherwise the strip names the video and segment.
- A piece without audio goes through silence.

## Export settings

The **Export settings** button (sliders icon) in the export bar opens a dialog. The bar and the dialog edit the same settings. The dialog shows the summary and the exact ffmpeg command (with a copy button) for the current settings.

| Tab | Options |
| --- | --- |
| Video | codec; encoder (Auto, a working GPU encoder, CPU); rate control (target size, quality with a CRF/CQ number, bitrate, stream copy); speed; passes; resolution presets or custom width × height; frame rate presets or custom; rotate 0/90/180/270; flip; crop in pixels; aspect ratio with its Crop / Blur fill and the crop frame (X, Y, zoom) |
| Audio | tracks, and mix or separate for several; codec (Auto, AAC, Opus, MP3, Copy); bitrate; channels (Auto, Stereo, Mono); gain in dB; loudness normalisation (loudnorm, −16 LUFS) |
| Effects | fade in and fade out in seconds (0 is off); cinematic 2.35:1 bars; colour boost; sharpen |
| Output | container (MP4, MKV, WebM, MOV, limited to what the codecs allow); file name; export folder |
| Presets | Under 8 / 10 / 20 / 50 / 500 MB and Visually lossless, plus your own: save the current settings under a name, apply, delete |

- **Speed** picks the encoder preset. Balanced: x264 `medium`, x265 `fast`, SVT-AV1 `8`, VP9 `cpu-used 4`, NVENC `p5`, AMF `balanced`, Quick Sync `medium`. Fastest and Smallest move one step either way.
- **Passes**: 2 for CPU x264, x265 and VP9 with a size or bitrate goal. Other combinations run one pass, and the option is disabled with the reason.
- Options that don't apply are disabled, and hovering or focusing one shows why (`Not available with Original quality`, `Not available for audio-only formats`, `Not available for GIF`, `GIF has no sound`, `No audio in this file`, `Higher than the source (1080p)`, `Higher than the source (60 fps)`, `Not available when joining clips`, `MP3 can only hold one track`, `No aspect ratio set`, `Not available with Blur fill`, `Your ffmpeg build doesn't support this`). In the dialog the reason is also the row's hint; a disabled item in a list shows it beside its label (cut short, in full on hover).
- Crop is applied first, then rotate and flip, then the aspect ratio, then frame rate and scale. Audio gain and loudness normalisation apply to the mixed audio.
- **Undo and redo** (`Ctrl+Z`, `Ctrl+Y` / `Ctrl+Shift+Z`, or the buttons by the segment controls) cover segment edits, reel changes and the crop frame, up to 100 steps, kept in memory until you quit. A drag is one step; repeated nudges within about 0.6 s are one. Segment steps belong to their video: undo applies the latest step that is global or of the open video. Text fields keep their own undo.
- Effects are part of the export settings, so presets keep them. They are disabled with the reason for stream copy, for a style the ffmpeg build cannot make, and (the picture ones) for audio-only formats. While any effect is applied, the Export settings button shows `FX` and the count; the aspect ratio is a Video setting and is not counted.
- Settings and your presets are saved in `settings.json`; the selection and audio tracks are per file and are not.

## Playback

The webview decodes the video: WebView2 on Windows, WKWebView on macOS, WebKitGTK + GStreamer on Linux. Opening a file starts loading it at once; nothing waits for the probe, thumbnails or filmstrip (they follow, the filmstrip coarse frames first). Sources are tried in this order:

| Platform | Order |
| --- | --- |
| Windows | loopback HTTP, asset protocol |
| macOS | asset protocol, loopback HTTP |
| Linux | loopback HTTP |

The loopback server is on 127.0.0.1 with a random port and a random token in every URL. It serves only files Snip opened, with Range requests, HEAD, a `Content-Type` per extension (`video/x-matroska` for .mkv) and the current size of a file that is still being written.

If a source fails (`error` event, audio decodes but the video track does not, or no data within 3 s), Snip falls back to a **live stream**: ffmpeg starts at the requested time and streams fragmented MP4 (720p at most, source fps up to 60, AAC stereo) to the player. Video uses a GPU H.264 encoder when a test encode succeeded and GPU use is on in Settings, else x264 ultrafast. Playback starts in about a second whatever the file size. The stream is not seekable, so the timeline is virtual: position = stream start + element time. A seek inside the buffered part is instant; outside it, the stream restarts at the new time (while dragging, after 200 ms of rest, showing the nearest filmstrip frame meanwhile). The player shows "Preview transcoded · 720p". ffmpeg is killed when the player disconnects or a newer stream replaces it.

Times are relative to the file's start time, as exports are. Exports always read the original file. `SNIP_PREVIEW=live` forces the live stream.

## ffmpeg

Snip uses `ffmpeg` and `ffprobe`, and looks for them in this order:
1. the path set in Settings;
2. a copy Snip downloaded into its data folder;
3. `PATH`, plus the usual Homebrew/MacPorts/`/usr/local` folders.

If none is found, the first-run screen offers **Download** (with progress and Cancel) or **Locate…**. The download sources are in one table (`ROWS` in `src-tauri/src/fetch.rs`):

| Platform | Source |
| --- | --- |
| Windows x64 (also used on Windows on ARM) | gyan.dev `ffmpeg-release-essentials.zip` |
| macOS arm64 / x86_64 | martin-riedl.de latest release, ffmpeg + ffprobe zips |
| Linux x86_64 / arm64 | johnvansickle.com release static `.tar.xz` |

These are third-party builds fetched over HTTPS. Snip does not check them against a pinned checksum; to use a build you trust, install ffmpeg yourself or point Snip at it with **Locate…**.

## Network

Snip connects to the internet in two cases, both started by a click, plus one you can switch on:

- **Download** (ffmpeg): fetches the archive from the source in the table above.
- **Check for updates** (Settings, About): one HTTPS request to `api.github.com/repos/Haraend/snip/releases/latest`, sending only `User-Agent: Snip/<version>` and `Accept`. The release page opens in your browser on request. Nothing is downloaded or installed.

- **Check for updates on start** (Settings, About; off by default): the same single request, once, at launch. If a newer release exists, a notice with a link to the release page appears; otherwise nothing is shown.

Nothing else runs in the background: no telemetry, no analytics. Fonts and all other assets are bundled, and the window's content security policy allows no remote origins. Video is served to the player from a local port on 127.0.0.1. On Windows, the installer fetches the WebView2 runtime only if the system does not have it; that is the installer, not the app.

## Build

Needs Rust, Node, pnpm and the [Tauri prerequisites](https://tauri.app/start/prerequisites/) for your system.

```sh
pnpm install
pnpm tauri build                       # release bundles
pnpm tauri build --debug --no-bundle   # debug binary
cargo test --manifest-path src-tauri/Cargo.toml   # unit tests + end-to-end tests with the real ffmpeg (skipped without it)
cargo test --manifest-path src-tauri/Cargo.toml -- --ignored download_every_platform --nocapture   # downloads every ffmpeg row (network, ~300 MB)
```

## Limitations

- Clips sorted by length keep unknown durations last until the background probe finishes.
- No timeline zoom and no audio waveform. On long recordings, use the hover preview and the frame-step keys.
- Dragging the exported file out of the window into another app isn't supported (`tauri-plugin-drag` needs an older Tauri). Use Copy file and paste instead.
- A reel exports every audio track of each piece's file, mixed; the audio track choice in the bar applies to the open video only.
- Stream copy cuts start at a keyframe, so they can begin a little before the in point. This applies to every piece of a stream-copy join.
- Only the first video stream is exported; subtitles and data streams are dropped.
- The Linux clipboard support is X11 only. Pasting into native Wayland apps depends on XWayland clipboard sync.
- On macOS, the downloaded ffmpeg is run as is. Whether Gatekeeper accepts it depends on how the builds are signed (untested).
- A Matroska file with a non-zero start time shows a list duration that includes the offset. The player uses the real length.
- A file that is still being recorded plays up to its size at the time it was opened.

## Platform status

Built and tested on Linux. Windows is the main target. The macOS build compiles in CI and has not been run.

## Credits

- Media work is done by [ffmpeg](https://ffmpeg.org/).
- The screenshots use NASA footage, which is in the public domain: "Earth in 4K – Space Station Expedition 67-68 Edition" (NASA Johnson Space Center) and "Artemis I Launch" (NASA Marshall Space Flight Center).
- The screenshot in versions 0.1 and 0.2 (still in the git history) showed a frame from "Sintel", © Blender Foundation, [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/).

## Licence

[MIT](LICENSE)
