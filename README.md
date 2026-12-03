# Snip

![Snip with a clip loaded](docs/screenshot.png)

A video player that trims and compresses clips, so a game or screen recording can go from your clips folder to a Discord message in a few steps:
double-click a clip → set in and out → Export → Ctrl+V in Discord.

- **Sidebar**: pinned folders (the OS Videos folder by default), the folder of a file you opened (pin it with one click), and **Exports**.
- **Clip list**: a folder tree for the selected location. Subfolders come first and expand in place, to any depth; each shows how many clips it holds, and expanded folders are remembered per location. Clips show thumbnail, duration, size and date. Sort by date modified (default), date created, name (natural, case-insensitive), size or length, ascending or descending; the choice is saved. The filter box searches the whole location (up to 8 levels deep, 500 matches) and lists matches with their folder. Up/Down move, Right/Left expand and collapse, Enter opens. Thumbnails and durations are made in the background (a few at a time) for expanded folders only and cached by path + modified time + size. The list is virtualised. Hidden folders and symlinked or junctioned folders are skipped.
- **Player**: play/pause, scrubbing, volume, a filmstrip timeline with a frame preview on hover, in/out handles, and "play selection" on a loop. Times are shown to 0.1 s.
- **Export**: one strip under the timeline with a live estimate of what you'll get (resolution, fps, bitrate, size).
- **After an export** the file is on the clipboard (CF_HDROP on Windows, file URL on macOS, `text/uri-list` + `x-special/gnome-copied-files` on X11), so Ctrl+V in Discord attaches it. The result row also has Copy file, Show in folder and Open.

Files open from a command-line argument (which is what a double-click does), a second launch (forwarded to the running window), macOS "Open with", drag and drop, Ctrl/Cmd+O or the Open button. The installers register Snip as an "Open with" handler for mp4, m4v, mkv, mov, webm, avi, ts/mts/m2ts, flv and wmv.

## Shortcuts

| Keys | Action |
| --- | --- |
| Space, K | Play / pause |
| J / L | Back / forward 5 s |
| ← / → | Back / forward 1 s (Shift: 5 s) |
| , / . | Previous / next frame |
| I / O | Set in / out at the playhead |
| Shift+I / Shift+O | Jump to in / out |
| P | Play the selection on a loop |
| M | Mute |
| Ctrl/Cmd+O | Open a file |
| Ctrl/Cmd+E | Export |
| ? | Shortcut list |

Shortcuts are ignored while a text field has focus.

## Export goals

- **Under 10 / 50 / 500 MB, or a custom size** (MB = 10^6 bytes, as Discord counts). The video bitrate comes from the selection length minus the audio, with a 4% margin. Software encoders run two passes (x264, VP9, x265). The result is then measured: if it is over the limit it is re-encoded at a proportionally lower bitrate (up to 4 more tries; GIFs step down width and fps instead). A file over the target is never delivered. The bitrate never goes above the source's. The preset list and its Discord notes are in one place: `SIZE_PRESETS` in `src-tauri/src/plan.rs`.
- **High / medium / low quality**: constant quality (CRF/CQ). The size shown is a rough estimate.
- **Original quality**: stream copy. Instant and lossless, but the cut starts at the keyframe before the in point. Several audio tracks are mixed and encoded to AAC; the video is still copied.
- **Resolution** Auto / Source / 1440p…360p and **frame rate** Auto / Source / 60…15 fps. Neither ever goes above the source; aspect is kept and sizes are even. For a size goal, Auto walks a ladder (source@60 → 1440p60 → 1080p60 → 720p60 → 720p30 → 480p30 → 360p30) and stops at the first step with enough bits per pixel for the codec. The step it picks is shown before you export.
- **Formats**: MP4 H.264 (default), MP4 H.265, MP4 AV1 (SVT-AV1), WebM VP9, GIF (palette per clip, 480 px / 15 fps by default), MP3, M4A. A format whose encoder is missing from the ffmpeg build is disabled, with the reason.
- **Audio**: keep, mute, or (when the clip has several tracks, as OBS and GeForce recordings often do) mix all tracks (the default) or pick one.
- **GPU**: NVENC, AMF, Quick Sync or VideoToolbox are used for H.264/H.265 when the encoder is in the build *and* a test encode succeeds. If a GPU encode fails mid-job, Snip redoes it on the CPU. You can turn the GPU off in Settings.
- Exports go to `<Videos>/Snip` (changeable) as `<name>-clip.<ext>`. The name is editable, and existing files are never overwritten (`-2`, `-3`…). Partial files never appear there: work happens in the cache folder, and cancelling removes everything.

## Playback

The webview decodes the video: WebView2 on Windows, WKWebView on macOS, WebKitGTK + GStreamer on Linux. Windows and macOS load files through Tauri's asset protocol, with each file or folder allowed at runtime. GStreamer can't read that scheme reliably, so on Linux media is served from a loopback HTTP server: 127.0.0.1, a random port, a random token in every URL, Range requests, and only files Snip opened.

When a file is unlikely to play (MKV on Windows/macOS, HEVC on Windows, ProRes, MPEG-TS, 10-bit H.264, a non-zero start time…) or the player reports an error, Snip makes a **preview copy** in its cache:
- **H.264**: remuxed to MP4, which takes about a second.
- **Anything else**: a fast 720p H.264 transcode, with progress shown.

Preview copies start at 0 and export times are relative to the source's start, so the timeline lines up with the original. Exports always read the original file. Preview copies are capped at 8 GB, oldest removed first.

## ffmpeg

Snip uses `ffmpeg` and `ffprobe`, and looks for them in this order:
1. the path set in Settings;
2. a copy Snip downloaded into its data folder;
3. `PATH`, plus the usual Homebrew/MacPorts/`/usr/local` folders.

If none is found, the first-run screen offers **Download ffmpeg** (with progress and Cancel) or **Locate…**. The download sources are in one table (`ROWS` in `src-tauri/src/fetch.rs`):

| Platform | Source |
| --- | --- |
| Windows x64 (also used on Windows on ARM) | gyan.dev `ffmpeg-release-essentials.zip` |
| macOS arm64 / x86_64 | martin-riedl.de latest release, ffmpeg + ffprobe zips |
| Linux x86_64 / arm64 | johnvansickle.com release static `.tar.xz` |

## Build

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
- Stream copy cuts start at a keyframe, so they can begin a little before the in point.
- Only the first video stream is exported; subtitles and data streams are dropped.
- The Linux clipboard support is X11 only. Pasting into native Wayland apps depends on XWayland clipboard sync.
- On macOS, the downloaded ffmpeg is run as is. Whether Gatekeeper accepts it depends on how the builds are signed (untested).
- A Matroska file with a non-zero start time shows a list duration that includes the offset. The player uses the real length.
