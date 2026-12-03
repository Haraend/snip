# Snip

![Snip with a clip loaded](docs/screenshot.png)

A video player that trims and compresses clips: open a clip, set in and out, Export, paste the file.

- **Sidebar**: pinned folders (the OS Videos folder by default), the folder of a file you opened (pin it with one click), and **Exports**.
- **Clip list**: the video files in a folder (not recursive), newest first, with thumbnail, duration, size and age, plus a filter box. Thumbnails and durations are made in the background (a few at a time) and cached by path + modified time + size, so reopening a folder is instant. The list is virtualised.
- **Player**: play/pause, scrubbing, volume, a filmstrip timeline with a frame preview on hover, in/out handles, and "play selection" on a loop. Times are shown to 0.1 s.
- **Export**: a strip under the timeline with preset, goal, format, resolution, frame rate and audio tracks, a gear button for all export settings, and a live summary (`1280×720 · 60 fps · 3.8 Mbps · ≈ 9.6 MB`).
- **After an export** the file is copied to the clipboard unless that is turned off in Settings (CF_HDROP on Windows, file URL on macOS, `text/uri-list` + `x-special/gnome-copied-files` on X11). The result row has Copy file, Show in folder and Open.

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

- **Under 10 / 50 / 500 MB, or a custom size** (MB = 10^6 bytes). The video bitrate comes from the selection length minus the audio, with a 4% margin. CPU x264, x265 and VP9 run two passes by default. The result is then measured: if it is over the limit it is re-encoded at a proportionally lower bitrate (up to 4 more tries; GIFs step down width and fps instead). A file over the target is never delivered. The bitrate never goes above the source's. The preset list is `SIZE_PRESETS` in `src-tauri/src/plan.rs`.
- **High / medium / low quality**: constant quality (CRF/CQ). The size shown is a rough estimate. The settings dialog takes an exact CRF/CQ number.
- **Average bitrate** (settings dialog): a video bitrate in kbps; the size is bitrate × length.
- **Original quality**: stream copy. The cut starts at the keyframe before the in point. When the selection already fits a size goal, the bar shows **Export without re-encoding**, which runs the copy with one click.
- **Resolution** Auto / Source / 1440p…360p or a custom width × height (aspect lock, even numbers), and **frame rate** Auto / Source / 60…15 fps or a custom value. Frame rate never goes above the source. For a size goal, Auto walks a ladder (source@60 → 1440p60 → 1080p60 → 720p60 → 720p30 → 480p30 → 360p30) and stops at the first step with enough bits per pixel for the codec. The step it picks is shown before you export.
- **Formats**: MP4 H.264 (default), MP4 H.265, MP4 AV1 (SVT-AV1), WebM VP9, GIF (palette per clip, 480 px / 15 fps by default), MP3, M4A. A format whose encoder is missing from the ffmpeg build is disabled.
- **Audio tracks**: one checkbox per track in the bar and in the dialog; the menu stays open until you click outside it or press Escape. Default is all tracks. Two or more are mixed, one is copied when the codec fits the container, none means no audio.
- **GPU**: NVENC, AMF, Quick Sync or VideoToolbox are used for H.264/H.265 when the encoder is in the build *and* a test encode succeeds. If a GPU encode fails mid-job, Snip redoes it on the CPU. GPU encoders run one pass. The GPU can be turned off in Settings.
- Exports go to `<Videos>/Snip` (changeable) as `<name>-clip.<ext>`. The name is editable, and existing files are never overwritten (`-2`, `-3`…). Partial files never appear there: work happens in the cache folder, and cancelling removes everything.

## Export settings

The gear button in the export bar opens a dialog. The bar and the dialog edit the same settings. The dialog shows the summary and the exact ffmpeg command (with a copy button) for the current settings.

| Tab | Options |
| --- | --- |
| Video | codec; encoder (Auto, a working GPU encoder, CPU); rate control (target size, quality with a CRF/CQ number, bitrate, stream copy); speed; passes; resolution presets or custom width × height; frame rate presets or custom; rotate 0/90/180/270; flip; crop in pixels |
| Audio | tracks; codec (Auto, AAC, Opus, MP3, Copy); bitrate; channels (Auto, Stereo, Mono); gain in dB; loudness normalisation (loudnorm, −16 LUFS) |
| Output | container (MP4, MKV, WebM, MOV, limited to what the codecs allow); file name; export folder |
| Presets | Under 10 / 50 / 500 MB, plus your own: save the current settings under a name, apply, delete |

- **Speed** picks the encoder preset. Balanced: x264 `medium`, x265 `fast`, SVT-AV1 `8`, VP9 `cpu-used 4`, NVENC `p5`, AMF `balanced`, Quick Sync `medium`. Fastest and Smallest move one step either way.
- **Passes**: 2 for CPU x264, x265 and VP9 with a size or bitrate goal. Other combinations run one pass, and the option is disabled with the reason.
- Options that don't apply are disabled with the reason: stream copy, GIF and audio-only formats ignore most video options.
- Crop is applied first, then rotate and flip, then frame rate and scale. Audio gain and loudness normalisation apply to the mixed audio.
- Settings and your presets are saved in `settings.json`; the selection and audio tracks are per file and are not.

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

If none is found, the first-run screen offers **Download** (with progress and Cancel) or **Locate…**. The download sources are in one table (`ROWS` in `src-tauri/src/fetch.rs`):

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

- Folders are listed non-recursively.
- No timeline zoom and no audio waveform. On long recordings, use the hover preview and the frame-step keys.
- Dragging the exported file out of the window into another app isn't supported (`tauri-plugin-drag` needs an older Tauri). Use Copy file and paste instead.
- Stream copy cuts start at a keyframe, so they can begin a little before the in point.
- Only the first video stream is exported; subtitles and data streams are dropped.
- The Linux clipboard support is X11 only. Pasting into native Wayland apps depends on XWayland clipboard sync.
- On macOS, the downloaded ffmpeg is run as is. Whether Gatekeeper accepts it depends on how the builds are signed (untested).
- A Matroska file with a non-zero start time shows a list duration that includes the offset. The player uses the real length.
