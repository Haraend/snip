//! Real ffmpeg runs against generated clips. Skipped (with a message) when ffmpeg is missing.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use tokio::sync::watch;

use crate::export::{self, ExportProgress, Outcome};
use crate::plan::{self, Caps, ExportOptions, Format, Goal, Level, Pick, Scope, Transition, TransitionStyle};
use crate::probe::{self, Probe};
use crate::proc::{self, RunError};
use crate::tools::{self, Tools};
use crate::library;

struct Fixture {
    dir: PathBuf,
    /// 12 s, 1280x720 @ 60 fps, one audio track, high bitrate.
    clip: PathBuf,
    /// OBS-style: H.264 + two audio tracks in MKV.
    two: PathBuf,
    /// Three audio tracks: sine 440 Hz, 1000 Hz, 2000 Hz.
    three: PathBuf,
    /// HEVC in MKV.
    hevc: PathBuf,
    /// Red for 2 s then blue for 2 s, starting at timestamp ~3 s.
    offset: PathBuf,
}

fn ff(ffmpeg: &Path, args: &[&str], out: &Path) {
    let ok = std::process::Command::new(ffmpeg)
        .args(["-hide_banner", "-v", "error", "-nostdin", "-y"])
        .args(args)
        .arg(out)
        .status()
        .is_ok_and(|s| s.success());
    assert!(ok, "could not generate {}", out.display());
}

fn fixture(t: &Tools) -> &'static Fixture {
    static F: OnceLock<Fixture> = OnceLock::new();
    F.get_or_init(|| {
        let dir = std::env::temp_dir().join(format!("snip-test-e2e-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let f = Fixture {
            clip: dir.join("game clip ü.mp4"),
            two: dir.join("obs two tracks.mkv"),
            three: dir.join("three tracks.mkv"),
            hevc: dir.join("hevc.mkv"),
            offset: dir.join("offset.mp4"),
            dir,
        };
        let src = "testsrc2=size=1280x720:rate=60";
        ff(&t.ffmpeg, &["-f", "lavfi", "-i", src, "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000", "-t", "12", "-c:v", "libx264", "-preset", "ultrafast", "-crf", "12", "-pix_fmt", "yuv420p", "-g", "120", "-c:a", "aac", "-b:a", "192k", "-shortest"], &f.clip);
        ff(&t.ffmpeg, &[
            "-f", "lavfi", "-i", "testsrc2=size=640x360:rate=30", "-f", "lavfi", "-i", "sine=frequency=440", "-f", "lavfi", "-i", "sine=frequency=880",
            "-t", "6", "-map", "0", "-map", "1", "-map", "2", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "aac",
            "-metadata:s:a:0", "title=Game", "-metadata:s:a:1", "title=Mic",
        ], &f.two);
        ff(&t.ffmpeg, &[
            "-f", "lavfi", "-i", "testsrc2=size=640x360:rate=30", "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=16000", "-f", "lavfi", "-i", "sine=frequency=1000:sample_rate=16000",
            "-f", "lavfi", "-i", "sine=frequency=2000:sample_rate=16000", "-t", "4", "-map", "0", "-map", "1", "-map", "2", "-map", "3", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "aac",
        ], &f.three);
        ff(&t.ffmpeg, &["-f", "lavfi", "-i", "testsrc2=size=640x360:rate=30", "-t", "3", "-c:v", "libx265", "-preset", "ultrafast", "-x265-params", "log-level=error"], &f.hevc);
        ff(&t.ffmpeg, &[
            "-f", "lavfi", "-i", "color=red:size=320x240:rate=30:duration=2", "-f", "lavfi", "-i", "color=blue:size=320x240:rate=30:duration=2",
            "-filter_complex", "[0][1]concat=n=2:v=1:a=0", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-output_ts_offset", "3",
        ], &f.offset);
        f
    })
}

async fn setup() -> Option<(Tools, Caps, &'static Fixture)> {
    let none = PathBuf::from("/nonexistent");
    match tools::detect(None, &none).await {
        Ok(t) if t.has("libx264") => {
            let f = fixture(&t);
            let caps = Caps { encoders: t.encoders.clone(), hw: vec![], filters: t.filters.clone(), xfade: t.xfade.clone() };
            Some((t, caps, f))
        }
        _ => {
            eprintln!("ffmpeg/libx264 not available; skipping");
            None
        }
    }
}

fn opts(start: f64, end: f64, goal: Goal, format: Format) -> ExportOptions {
    ExportOptions { start, end, goal, format, gpu: false, ..ExportOptions::default() }
}

async fn export(t: &Tools, caps: &Caps, input: &Path, o: ExportOptions, sub: &str) -> Result<(Outcome, Probe, Vec<ExportProgress>), RunError> {
    let probe = probe::probe(&t.ffprobe, input).await.map_err(RunError::msg)?;
    let out_dir = input.parent().unwrap().join(sub);
    let work = input.parent().unwrap().join(format!("work-{sub}"));
    let (_tx, rx) = watch::channel(false);
    let mut events = Vec::new();
    let stem = crate::plan::default_stem(input);
    let out = export::run(&t.ffmpeg, caps, input, &probe, &o, &out_dir, &stem, &work, rx, &mut |p| events.push(p)).await?;
    assert!(!work.exists(), "work dir left behind");
    assert_eq!(std::fs::metadata(&out.output).unwrap().len(), out.size);
    let result = probe::probe(&t.ffprobe, &out.output).await.map_err(RunError::msg)?;
    Ok((out, result, events))
}

/// RGB of the first frame, averaged to one pixel.
fn first_pixel(ffmpeg: &Path, file: &Path) -> [u8; 3] {
    let out = std::process::Command::new(ffmpeg)
        .args(["-v", "error", "-i"])
        .arg(file)
        .args(["-frames:v", "1", "-vf", "scale=1:1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
        .output()
        .unwrap();
    [out.stdout[0], out.stdout[1], out.stdout[2]]
}

#[tokio::test]
async fn fit_under_size_is_frame_accurate_and_under_target() {
    let Some((t, caps, f)) = setup().await else { return };
    let src_size = std::fs::metadata(&f.clip).unwrap().len();
    let (out, p, events) = export(&t, &caps, &f.clip, opts(2.0, 10.0, Goal::Size { mb: 1.0 }, Format::Mp4H264), "fit").await.unwrap();
    assert!(src_size > 5_000_000, "fixture should be big ({src_size})");
    assert!(out.size <= 1_000_000, "size {}", out.size);
    assert!(out.size > 700_000, "should use most of the budget, got {}", out.size);
    assert!(out.output.ends_with("game clip ü-clip.mp4"));
    assert!((p.duration - 8.0).abs() < 0.1, "duration {}", p.duration);
    let v = p.video.unwrap();
    // 8 s into 1 MB: Auto steps down to 480p30.
    assert_eq!((v.codec.as_str(), v.height, v.fps.round() as u32), ("h264", 480, 30));
    assert_eq!(p.audio[0].codec, "aac");
    assert!(events.iter().any(|e| e.stage == "Analyzing") && events.iter().any(|e| e.stage == "Encoding"));
    // A second export never overwrites the first.
    let (out2, _, _) = export(&t, &caps, &f.clip, opts(0.0, 1.0, Goal::Quality { level: Level::Low }, Format::Mp4H264), "fit").await.unwrap();
    assert!(out2.output.ends_with("game clip ü-clip-2.mp4"));
}

#[tokio::test]
async fn stream_copy_trim() {
    let Some((t, caps, f)) = setup().await else { return };
    let (out, p, _) = export(&t, &caps, &f.clip, opts(4.0, 7.0, Goal::Copy, Format::Mp4H264), "copy").await.unwrap();
    assert_eq!(out.output.extension().unwrap(), "mp4");
    let v = p.video.unwrap();
    assert_eq!((v.codec.as_str(), v.width, v.height), ("h264", 1280, 720));
    // Keyframes every 2 s: the cut snaps back to the keyframe at 4 s at most one GOP early.
    assert!(p.duration >= 2.9 && p.duration <= 5.1, "duration {}", p.duration);
}

#[tokio::test]
async fn every_available_format() {
    let Some((t, caps, f)) = setup().await else { return };
    let q = Goal::Quality { level: Level::Low };
    let cases: Vec<(Format, Goal, &str, &str)> = vec![
        (Format::Mp4H265, q, "hevc", "mp4"),
        (Format::Mp4Av1, Goal::Size { mb: 0.5 }, "av1", "mp4"),
        (Format::WebmVp9, Goal::Size { mb: 0.5 }, "vp9", "webm"),
        (Format::Gif, q, "gif", "gif"),
        (Format::Mp3, Goal::Size { mb: 0.1 }, "mp3", "mp3"),
        (Format::M4a, q, "aac", "m4a"),
    ];
    for (format, goal, codec, ext) in cases {
        if let Some(why) = crate::plan::format_unavailable(format, &caps) {
            eprintln!("skipping {format:?}: {why}");
            continue;
        }
        let (out, p, _) = export(&t, &caps, &f.clip, opts(1.0, 3.0, goal, format), &format!("fmt-{ext}-{codec}")).await.unwrap_or_else(|e| panic!("{format:?}: {e:?}"));
        assert_eq!(out.output.extension().unwrap(), ext, "{format:?}");
        let got = p.video.as_ref().map(|v| v.codec.clone()).unwrap_or_else(|| p.audio[0].codec.clone());
        assert_eq!(got, codec, "{format:?}");
        if let Goal::Size { mb } = goal {
            assert!(out.size as f64 <= mb * 1e6, "{format:?} {}", out.size);
        }
        assert!((p.duration - 2.0).abs() < 0.15, "{format:?} duration {}", p.duration);
        if format == Format::Gif {
            let v = p.video.unwrap();
            assert_eq!((v.width, v.height), (480, 270));
            assert!(std::fs::read(&out.output).unwrap().starts_with(b"GIF89a"));
        }
    }
}

#[tokio::test]
async fn gif_size_goal_steps_down_until_it_fits() {
    let Some((t, caps, f)) = setup().await else { return };
    // testsrc2 is noisy; 6 s at 480 px won't fit in 600 kB on the first try.
    let (out, p, _) = export(&t, &caps, &f.clip, opts(0.0, 6.0, Goal::Size { mb: 0.6 }, Format::Gif), "gif-fit").await.unwrap();
    assert!(out.size <= 600_000, "{}", out.size);
    assert!(out.retries >= 1, "expected at least one retry");
    assert!(p.video.unwrap().width < 480);
}

#[tokio::test]
async fn two_audio_tracks_mix_pick_and_copy() {
    let Some((t, caps, f)) = setup().await else { return };
    let probe = probe::probe(&t.ffprobe, &f.two).await.unwrap();
    assert_eq!(probe.audio.len(), 2);
    let (_, p, _) = export(&t, &caps, &f.two, opts(1.0, 4.0, Goal::Size { mb: 2.0 }, Format::Mp4H264), "mix").await.unwrap();
    assert_eq!(p.audio.len(), 1);
    assert!((p.duration - 3.0).abs() < 0.1);
    let mut o = opts(1.0, 4.0, Goal::Quality { level: Level::Medium }, Format::Mp4H264);
    o.audio = Some(vec![1]);
    let (_, p, _) = export(&t, &caps, &f.two, o, "track").await.unwrap();
    assert_eq!(p.audio.len(), 1);
    // Copy with mixing: video copied, mixed audio encoded, container MP4.
    let (out, p, _) = export(&t, &caps, &f.two, opts(0.0, 6.0, Goal::Copy, Format::Mp4H264), "copymix").await.unwrap();
    assert_eq!(out.output.extension().unwrap(), "mp4");
    assert_eq!((p.video.unwrap().codec.as_str(), p.audio.len(), p.audio[0].codec.as_str()), ("h264", 1, "aac"));
}

/// Power of each of `freqs` in the first audio track of `file` (Goertzel on 16 kHz mono PCM).
fn tone_power(ffmpeg: &Path, file: &Path, freqs: &[f64]) -> Vec<f64> {
    let out = std::process::Command::new(ffmpeg)
        .args(["-v", "error", "-i"])
        .arg(file)
        .args(["-vn", "-ac", "1", "-ar", "16000", "-f", "s16le", "-"])
        .output()
        .unwrap();
    let x: Vec<f64> = out.stdout.as_chunks::<2>().0.iter().map(|c| i16::from_le_bytes(*c) as f64 / 32768.0).collect();
    assert!(x.len() > 16000, "no audio decoded");
    freqs
        .iter()
        .map(|f| {
            let w = 2.0 * std::f64::consts::PI * f / 16000.0;
            let (mut re, mut im) = (0.0, 0.0);
            for (n, v) in x.iter().enumerate() {
                re += v * (w * n as f64).cos();
                im += v * (w * n as f64).sin();
            }
            (re * re + im * im) / (x.len() as f64).powi(2)
        })
        .collect()
}

#[tokio::test]
async fn ticked_tracks_are_mixed_and_the_rest_left_out() {
    let Some((t, caps, f)) = setup().await else { return };
    let probe = probe::probe(&t.ffprobe, &f.three).await.unwrap();
    assert_eq!(probe.audio.len(), 3);
    let freqs = [440.0, 1000.0, 2000.0];
    // Tracks 1 and 3 mixed: 440 Hz and 2000 Hz present, 1000 Hz absent.
    let mut o = opts(0.0, 4.0, Goal::Size { mb: 1.0 }, Format::Mp4H264);
    o.audio = Some(vec![0, 2]);
    let (out, p, _) = export(&t, &caps, &f.three, o, "tracks13").await.unwrap();
    assert_eq!(p.audio.len(), 1);
    let pw = tone_power(&t.ffmpeg, &out.output, &freqs);
    assert!(pw[0] > 0.001 && pw[2] > 0.001 && pw[1] < pw[0] * 0.01, "{pw:?}");
    // Track 2 alone is copied (quality goal) and is the only tone.
    let mut o = opts(0.0, 4.0, Goal::Quality { level: Level::Medium }, Format::Mp4H264);
    o.audio = Some(vec![1]);
    let (out, _, _) = export(&t, &caps, &f.three, o, "track2").await.unwrap();
    let pw = tone_power(&t.ffmpeg, &out.output, &freqs);
    assert!(pw[1] > 0.001 && pw[0] < pw[1] * 0.01 && pw[2] < pw[1] * 0.01, "{pw:?}");
    // No ticks: no audio stream.
    let mut o = opts(0.0, 4.0, Goal::Quality { level: Level::Low }, Format::Mp4H264);
    o.audio = Some(vec![]);
    let (_, p, _) = export(&t, &caps, &f.three, o, "noaudio").await.unwrap();
    assert!(p.audio.is_empty());
}

#[tokio::test]
async fn new_options_run_for_real() {
    let Some((t, caps, f)) = setup().await else { return };
    // Custom size, fps, rotate, MKV, Opus mono with gain and loudness normalisation, one pass.
    let mut o = opts(1.0, 3.0, Goal::Crf { value: 28 }, Format::Mp4H264);
    o.width = Some(320);
    o.fps = Pick::Value(15);
    o.rotate = 90;
    o.container = Some(crate::plan::Container::Mkv);
    o.audio_codec = crate::plan::AudioCodec::Opus;
    o.channels = crate::plan::Channels::Mono;
    o.gain_db = -6.0;
    o.normalize = true;
    o.speed = crate::plan::Speed::Fastest;
    let (out, p, _) = export(&t, &caps, &f.clip, o, "newopts").await.unwrap();
    assert_eq!(out.output.extension().unwrap(), "mkv");
    let v = p.video.unwrap();
    // 1280x720 rotated is 720x1280; width 320 keeps the aspect.
    assert_eq!((v.width, v.height, v.fps.round() as u32), (320, 568, 15));
    assert_eq!((p.audio[0].codec.as_str(), p.audio[0].channels), ("opus", 1));
    // Average bitrate, one pass and two passes.
    for passes in [1, 2] {
        let mut o = opts(0.0, 4.0, Goal::Bitrate { kbps: 800 }, Format::Mp4H264);
        o.passes = passes;
        o.audio = Some(vec![]);
        let (out, _, _) = export(&t, &caps, &f.clip, o, &format!("br{passes}")).await.unwrap();
        let kbps = out.size as f64 * 8.0 / 4.0 / 1000.0;
        assert!((500.0..1100.0).contains(&kbps), "passes {passes}: {kbps} kbps");
    }
}

/// Register `input` for live streaming; returns the server and the `/token/live/id` path.
async fn live_server(t: &Tools, input: &Path, encoders: &[&str]) -> (crate::media::MediaServer, u16, String) {
    let server = crate::media::MediaServer::start().await.unwrap();
    let probe = probe::probe(&t.ffprobe, input).await.unwrap();
    let url = server.live_url(crate::media::LiveSource { ffmpeg: t.ffmpeg.clone(), input: input.to_path_buf(), probe, encoders: encoders.iter().map(|e| e.to_string()).collect() });
    let rest = url.strip_prefix("http://127.0.0.1:").unwrap();
    let (port, path) = rest.split_once('/').unwrap();
    (server, port.parse().unwrap(), format!("/{path}"))
}

async fn open_stream(port: u16, path: &str) -> tokio::net::TcpStream {
    use tokio::io::AsyncWriteExt;
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    s.write_all(format!("GET {path} HTTP/1.1\r\nRange: bytes=0-\r\n\r\n").as_bytes()).await.unwrap();
    s
}

/// The whole live response body for `?t=start`, saved to `out`.
async fn fetch_live(port: u16, path: &str, start: f64, out: &Path) -> Vec<u8> {
    use tokio::io::AsyncReadExt;
    let mut s = open_stream(port, &format!("{path}?t={start}")).await;
    let mut buf = Vec::new();
    s.read_to_end(&mut buf).await.unwrap();
    let split = buf.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
    let head = String::from_utf8_lossy(&buf[..split]).into_owned();
    assert!(head.starts_with("HTTP/1.1 200") && head.contains("Content-Type: video/mp4") && !head.contains("Content-Length"), "{head}");
    std::fs::write(out, &buf[split..]).unwrap();
    buf[split..].to_vec()
}

#[tokio::test]
async fn live_stream_is_playable_fragmented_mp4_for_any_source() {
    let Some((t, _, f)) = setup().await else { return };
    for (input, vcodec_in, audio) in [(&f.two, "h264", 1), (&f.hevc, "hevc", 0), (&f.clip, "h264", 1)] {
        let (_server, port, path) = live_server(&t, input, &["libx264"]).await;
        let out = f.dir.join(format!("live-{}.mp4", input.file_stem().unwrap().to_string_lossy().replace(' ', "_")));
        let body = fetch_live(port, &path, 0.0, &out).await;
        // Fragmented: ftyp, then an (empty) moov before any media data.
        assert_eq!(&body[4..8], b"ftyp");
        assert!(body.windows(4).any(|w| w == b"moof"), "no fragments");
        let p = probe::probe(&t.ffprobe, &out).await.unwrap();
        let v = p.video.unwrap();
        assert_eq!(v.codec, "h264", "{vcodec_in} source");
        assert!(v.height <= 720 && v.fps <= 60.5 && v.pix_fmt == "yuv420p", "{v:?}");
        assert_eq!(p.audio.len(), audio);
        assert!(p.start_time.abs() < 0.1, "stream starts at {}", p.start_time);
    }
}

#[tokio::test]
async fn live_stream_from_an_offset_lines_up_with_export() {
    let Some((t, caps, f)) = setup().await else { return };
    let src = probe::probe(&t.ffprobe, &f.offset).await.unwrap();
    assert!(src.start_time > 2.5, "start {}", src.start_time);
    let (_server, port, path) = live_server(&t, &f.offset, &["libx264"]).await;
    // Red for 2 s, then blue: a stream from 0 / 1.8 s starts red, from 2.2 s blue.
    for (start, red) in [(0.0, true), (1.8, true), (2.2, false)] {
        let out = f.dir.join(format!("offset-live-{start}.mp4"));
        fetch_live(port, &path, start, &out).await;
        let px = first_pixel(&t.ffmpeg, &out);
        let ok = if red { px[0] > 200 && px[2] < 60 } else { px[2] > 200 && px[0] < 60 };
        assert!(ok, "stream from {start}: {px:?}");
        let p = probe::probe(&t.ffprobe, &out).await.unwrap();
        assert!((p.duration - (4.0 - start)).abs() < 0.2, "from {start}: {}", p.duration);
    }
    // An export from the same time shows the same colour.
    let (out, _, _) = export(&t, &caps, &f.offset, opts(2.2, 3.0, Goal::Quality { level: Level::High }, Format::Mp4H264), "offset").await.unwrap();
    let px = first_pixel(&t.ffmpeg, &out.output);
    assert!(px[2] > 200 && px[0] < 60, "expected blue, got {px:?}");
    let (out, _, _) = export(&t, &caps, &f.offset, opts(1.8, 2.0, Goal::Quality { level: Level::High }, Format::Mp4H264), "offset-red").await.unwrap();
    let px = first_pixel(&t.ffmpeg, &out.output);
    assert!(px[0] > 200 && px[2] < 60, "expected red, got {px:?}");
}

#[cfg(target_os = "linux")]
fn ffmpeg_processes_for(marker: &str) -> usize {
    std::fs::read_dir("/proc")
        .unwrap()
        .flatten()
        .filter_map(|e| std::fs::read(e.path().join("cmdline")).ok())
        .filter(|c| String::from_utf8_lossy(c).contains(marker))
        .count()
}

async fn until(mut f: impl FnMut() -> bool) -> bool {
    for _ in 0..100 {
        if f() {
            return true;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    false
}

#[tokio::test]
async fn live_stream_kills_ffmpeg_on_disconnect_and_when_replaced() {
    use tokio::io::AsyncReadExt;
    let Some((t, _, f)) = setup().await else { return };
    // ~8 minutes by looping the clip without re-encoding: ffmpeg cannot finish before we leave.
    let long = f.dir.join("long loop.mp4");
    let ok = std::process::Command::new(&t.ffmpeg)
        .args(["-hide_banner", "-v", "error", "-nostdin", "-y", "-stream_loop", "40", "-i"])
        .arg(&f.clip)
        .args(["-c", "copy"])
        .arg(&long)
        .status()
        .is_ok_and(|s| s.success());
    assert!(ok);
    let (server, port, path) = live_server(&t, &long, &["libx264"]).await;
    #[cfg(target_os = "linux")]
    let marker = long.to_string_lossy().into_owned();

    let mut a = open_stream(port, &format!("{path}?t=0")).await;
    let mut first = vec![0u8; 4096];
    a.read_exact(&mut first).await.unwrap();
    assert!(first.starts_with(b"HTTP/1.1 200"));
    assert_eq!(server.live_active(), 1);
    #[cfg(target_os = "linux")]
    assert!(ffmpeg_processes_for(&marker) >= 1);

    // A newer stream replaces it: the old connection is closed, one ffmpeg remains.
    let mut b = open_stream(port, &format!("{path}?t=5")).await;
    b.read_exact(&mut first).await.unwrap();
    let closed = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let mut chunk = vec![0u8; 1 << 20];
            match a.read(&mut chunk).await {
                Ok(0) | Err(_) => return,
                Ok(_) => {}
            }
        }
    })
    .await;
    assert!(closed.is_ok(), "replaced stream stayed open");
    assert!(until(|| server.live_active() == 1).await, "active {}", server.live_active());

    // Disconnect: no ffmpeg is left, even though the client never read the rest.
    drop(b);
    assert!(until(|| server.live_active() == 0).await, "ffmpeg still running after disconnect");
    #[cfg(target_os = "linux")]
    assert!(until(|| ffmpeg_processes_for(&marker) == 0).await, "orphan ffmpeg process");
}
#[tokio::test]
async fn cancel_removes_partial_output_and_logs() {
    let Some((t, caps, f)) = setup().await else { return };
    let probe = probe::probe(&t.ffprobe, &f.clip).await.unwrap();
    let out_dir = f.dir.join("cancel");
    let work = f.dir.join("work-cancel");
    let (tx, rx) = watch::channel(false);
    let mut o = opts(0.0, 12.0, Goal::Size { mb: 5.0 }, Format::Mp4H264);
    o.resolution = Pick::Source;
    o.fps = Pick::Source;
    let mut first = true;
    let mut on = |_p: ExportProgress| {
        if first {
            first = false;
            let _ = tx.send(true);
        }
    };
    let r = export::run(&t.ffmpeg, &caps, &f.clip, &probe, &o, &out_dir, "x", &work, rx, &mut on).await;
    assert_eq!(r.unwrap_err(), RunError::Cancelled);
    assert!(!work.exists(), "work dir (pass logs, partial output) left behind");
    assert!(std::fs::read_dir(&out_dir).map(|d| d.count()).unwrap_or(0) == 0, "partial output left behind");
}

#[tokio::test]
async fn failing_gpu_encoder_falls_back_to_cpu() {
    let Some((t, mut caps, f)) = setup().await else { return };
    if !t.has("h264_nvenc") {
        eprintln!("no h264_nvenc wrapper in this build; skipping");
        return;
    }
    // Pretend NVENC passed its test. Without an NVIDIA GPU it fails at run time.
    caps.hw = vec!["h264_nvenc".into()];
    let mut o = opts(0.0, 2.0, Goal::Size { mb: 1.0 }, Format::Mp4H264);
    o.gpu = true;
    let (out, p, _) = export(&t, &caps, &f.clip, o, "gpu").await.unwrap();
    assert_eq!(p.video.unwrap().codec, "h264");
    assert!(out.size <= 1_000_000);
    if out.encoder.starts_with("libx264") {
        assert!(out.note.as_deref().unwrap_or("").contains("GPU encoder failed"), "{:?}", out.note);
    }
}

#[tokio::test]
async fn thumbnails_and_hw_probe() {
    let Some((t, _, f)) = setup().await else { return };
    let thumb = f.dir.join("thumb.jpg");
    // Sparse keyframes (one at 0 s): the keyframe-only pass finds nothing at 2 s, the fallback does.
    let fast = library::frame_args(&f.two, 2.0, 128, 72, &thumb, true);
    let _ = proc::run_quiet(&t.ffmpeg, &fast, std::time::Duration::from_secs(30)).await;
    assert!(crate::grab_frame(&t.ffmpeg, &f.two, 2.0, (128, 72), &thumb, true).await);
    let p = probe::probe(&t.ffprobe, &thumb).await.unwrap();
    let v = p.video.unwrap();
    assert_eq!((v.width, v.height), (128, 72));
    // Test encodes must not hang; on a machine without GPUs none pass.
    let hw = tools::working_hw_encoders(&t).await;
    eprintln!("working hardware encoders: {hw:?}");
}

// ---------- segments and joins ----------

struct JoinFixture {
    dir: PathBuf,
    /// 12 s, 640x360 @ 30 fps, a keyframe every second: red, green, blue for 4 s each; tones
    /// 440, 880, 1760 Hz; stereo.
    colors: PathBuf,
    /// 3 s, 320x240 @ 15 fps, yellow, no audio.
    yellow: PathBuf,
}

fn join_fixture(t: &Tools) -> &'static JoinFixture {
    static F: OnceLock<JoinFixture> = OnceLock::new();
    F.get_or_init(|| {
        let dir = std::env::temp_dir().join(format!("snip-test-join-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let f = JoinFixture { colors: dir.join("colors.mp4"), yellow: dir.join("yellow.mkv"), dir };
        let mut args: Vec<String> = Vec::new();
        for c in ["red", "green", "blue"] {
            args.extend(["-f", "lavfi", "-i"].map(String::from));
            args.push(format!("color={c}:size=640x360:rate=30:duration=4"));
        }
        for hz in [440, 880, 1760] {
            args.extend(["-f", "lavfi", "-i"].map(String::from));
            args.push(format!("sine=frequency={hz}:sample_rate=48000:duration=4"));
        }
        args.extend(["-filter_complex", "[0:v][3:a][1:v][4:a][2:v][5:a]concat=n=3:v=1:a=1[v][a]", "-map", "[v]", "-map", "[a]"].map(String::from));
        args.extend(["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-g", "30", "-keyint_min", "30", "-sc_threshold", "0", "-c:a", "aac", "-ac", "2"].map(String::from));
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        ff(&t.ffmpeg, &refs, &f.colors);
        ff(&t.ffmpeg, &["-f", "lavfi", "-i", "color=yellow:size=320x240:rate=15:duration=3", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p"], &f.yellow);
        f
    })
}

/// RGB of the centre of the frame at `t`, or of a spot on the left edge.
fn pixel_at(ffmpeg: &Path, file: &Path, t: f64, edge: bool) -> [u8; 3] {
    let crop = if edge { "crop=4:4:0:(ih-4)/2" } else { "crop=16:16:(iw-16)/2:(ih-16)/2" };
    let out = std::process::Command::new(ffmpeg)
        .args(["-v", "error", "-ss", &t.to_string(), "-i"])
        .arg(file)
        .args(["-frames:v", "1", "-vf", &format!("{crop},scale=1:1"), "-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
        .output()
        .unwrap();
    assert!(out.stdout.len() >= 3, "no frame at {t} s in {}", file.display());
    [out.stdout[0], out.stdout[1], out.stdout[2]]
}

/// The dominant channel: 0 red, 1 green, 2 blue; yellow is 3.
fn hue(p: [u8; 3]) -> usize {
    let [r, g, b] = p.map(|x| x as i32);
    match (r > 150, g > 150, b > 150) {
        (true, true, false) => 3,
        _ if r > g + 80 && r > b + 80 => 0,
        _ if g > r + 80 && g > b + 80 => 1,
        _ if b > r + 80 && b > g + 80 => 2,
        _ => 9,
    }
}

async fn join_setup() -> Option<(Tools, Caps, &'static JoinFixture)> {
    let (t, caps, _) = setup().await?;
    let f = join_fixture(&t);
    Some((t, caps, f))
}

fn piece(input: &Path, start: f64, end: f64) -> plan::Piece {
    plan::Piece { input: input.to_path_buf(), start, end, speed: None, volume: None }
}


#[tokio::test]
async fn three_segments_make_three_files_each_under_the_goal() {
    let Some((t, caps, f)) = join_setup().await else { return };
    let probe = probe::probe(&t.ffprobe, &f.colors).await.unwrap();
    let out_dir = f.dir.join("each");
    let work = f.dir.join("work-each");
    let o = opts(0.0, 0.0, Goal::Size { mb: 0.15 }, Format::Mp4H264);
    let ranges = [(0.5, 3.5), (4.5, 7.5), (8.5, 11.5)];
    let (_tx, rx) = watch::channel(false);
    let mut events: Vec<ExportProgress> = Vec::new();
    // A file from an earlier run is never overwritten.
    std::fs::create_dir_all(&out_dir).unwrap();
    std::fs::write(out_dir.join("take-2.mp4"), b"old").unwrap();
    let r = export::run_batch(&t.ffmpeg, &caps, &f.colors, &probe, &o, &ranges, &out_dir, "take", &work, rx, &mut |p| events.push(p)).await;
    assert!(r.stopped.is_none());
    assert_eq!(r.outcomes.len(), 3);
    assert!(!work.exists(), "work dir left behind");
    let names: Vec<String> = r.outcomes.iter().map(|o| o.output.file_name().unwrap().to_string_lossy().into_owned()).collect();
    assert_eq!(names, ["take-1.mp4", "take-2-2.mp4", "take-3.mp4"]);
    assert_eq!(std::fs::read(out_dir.join("take-2.mp4")).unwrap(), b"old");
    for (i, out) in r.outcomes.iter().enumerate() {
        assert!(out.size <= 150_000, "file {} is {} bytes", i + 1, out.size);
        let p = probe::probe(&t.ffprobe, &out.output).await.unwrap();
        assert!((p.duration - 3.0).abs() < 0.15, "file {}: {}", i + 1, p.duration);
        assert_eq!(hue(pixel_at(&t.ffmpeg, &out.output, 1.0, false)), i, "file {} has the wrong colour", i + 1);
    }
    assert!(events.iter().all(|e| e.items == 3) && events.iter().map(|e| e.item).max() == Some(3));
    assert!(events.windows(2).all(|w| w[0].item <= w[1].item));
}

#[tokio::test]
async fn a_failing_segment_keeps_the_files_before_it() {
    let Some((t, caps, f)) = join_setup().await else { return };
    let probe = probe::probe(&t.ffprobe, &f.colors).await.unwrap();
    let out_dir = f.dir.join("fail");
    let work = f.dir.join("work-fail");
    let o = opts(0.0, 0.0, Goal::Quality { level: Level::Low }, Format::Mp4H264);
    let (_tx, rx) = watch::channel(false);
    let r = export::run_batch(&t.ffmpeg, &caps, &f.colors, &probe, &o, &[(0.0, 2.0), (30.0, 32.0), (3.0, 4.0)], &out_dir, "x", &work, rx, &mut |_| {}).await;
    assert_eq!(r.outcomes.len(), 1);
    let (i, e) = r.stopped.unwrap();
    assert_eq!(i, 1);
    assert!(matches!(e, RunError::Failed { .. }));
    assert!(r.outcomes[0].output.is_file() && !work.exists());
}

#[tokio::test]
async fn joined_segments_are_one_file_in_order() {
    let Some((t, caps, f)) = join_setup().await else { return };
    let probes = vec![probe::probe(&t.ffprobe, &f.colors).await.unwrap(); 3];
    let out_dir = f.dir.join("one");
    let work = f.dir.join("work-one");
    // Time order is the list order: blue comes last because it is last in the recording.
    let pieces = [piece(&f.colors, 1.0, 3.0), piece(&f.colors, 5.0, 7.0), piece(&f.colors, 9.0, 11.0)];
    let o = opts(0.0, 0.0, Goal::Size { mb: 0.3 }, Format::Mp4H264);
    let (_tx, rx) = watch::channel(false);
    let mut events = Vec::new();
    let out = export::run_join(&t.ffmpeg, &caps, &pieces, &probes, &o, &out_dir, "joined", &work, rx, &mut |p| events.push(p)).await.unwrap();
    assert!(!work.exists());
    assert!(out.size <= 300_000, "{}", out.size);
    let p = probe::probe(&t.ffprobe, &out.output).await.unwrap();
    assert!((p.duration - 6.0).abs() < 0.2, "{}", p.duration);
    assert_eq!(p.audio.len(), 1);
    let v = p.video.unwrap();
    assert_eq!((v.width, v.height), (640, 360));
    for (t_at, want) in [(0.5, 0), (1.5, 0), (2.5, 1), (3.5, 1), (4.5, 2), (5.5, 2)] {
        assert_eq!(hue(pixel_at(&t.ffmpeg, &out.output, t_at, false)), want, "at {t_at} s");
    }
    assert!(events.iter().any(|e| e.stage == "Analyzing") && events.iter().any(|e| e.stage == "Encoding"));
    // The tones follow the same order: 440 Hz has more zero crossings per second than 0 but fewer than 1760 Hz.
    let tone = |from: f64| {
        let o = std::process::Command::new(&t.ffmpeg)
            .args(["-v", "error", "-ss", &from.to_string(), "-t", "1", "-i"])
            .arg(&out.output)
            .args(["-vn", "-ac", "1", "-ar", "8000", "-f", "s16le", "-"])
            .output()
            .unwrap();
        let s: Vec<i16> = o.stdout.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b)).collect();
        s.windows(2).filter(|w| (w[0] < 0) != (w[1] < 0)).count()
    };
    let (a, b, c) = (tone(0.5), tone(2.5), tone(4.5));
    assert!(a < b && b < c, "tone order {a} {b} {c}");
}

#[tokio::test]
async fn joining_pieces_of_two_files_with_different_size_and_fps() {
    let Some((t, caps, f)) = join_setup().await else { return };
    let (colors, yellow) = (probe::probe(&t.ffprobe, &f.colors).await.unwrap(), probe::probe(&t.ffprobe, &f.yellow).await.unwrap());
    let out_dir = f.dir.join("mixed");
    let work = f.dir.join("work-mixed");
    let pieces = [piece(&f.colors, 4.5, 6.5), piece(&f.yellow, 0.5, 2.5), piece(&f.colors, 8.5, 9.5)];
    let probes = [colors.clone(), yellow, colors];
    let o = opts(0.0, 0.0, Goal::Quality { level: Level::Medium }, Format::Mp4H264);
    let (_tx, rx) = watch::channel(false);
    let out = export::run_join(&t.ffmpeg, &caps, &pieces, &probes, &o, &out_dir, "mix", &work, rx, &mut |_| {}).await.unwrap();
    let p = probe::probe(&t.ffprobe, &out.output).await.unwrap();
    let v = p.video.unwrap();
    assert_eq!((v.width, v.height), (640, 360), "the first piece sets the size");
    assert!((v.fps - 30.0).abs() < 0.01, "{}", v.fps);
    assert!((p.duration - 5.0).abs() < 0.25, "{}", p.duration);
    assert_eq!(p.audio.len(), 1, "silence stands in for the piece without audio");
    assert_eq!(hue(pixel_at(&t.ffmpeg, &out.output, 1.0, false)), 1);
    assert_eq!(hue(pixel_at(&t.ffmpeg, &out.output, 3.0, false)), 3);
    assert_eq!(hue(pixel_at(&t.ffmpeg, &out.output, 4.5, false)), 2);
    // 320x240 in 640x360 keeps its 4:3 shape: black bars at the sides, not a stretch.
    let bar = pixel_at(&t.ffmpeg, &out.output, 3.0, true);
    assert!(bar.iter().all(|c| *c < 40), "left edge should be black: {bar:?}");
}

#[tokio::test]
async fn stream_copy_join_concatenates_without_reencoding() {
    let Some((t, caps, f)) = join_setup().await else { return };
    let probes = vec![probe::probe(&t.ffprobe, &f.colors).await.unwrap(); 2];
    let out_dir = f.dir.join("copyjoin");
    let work = f.dir.join("work-copyjoin");
    let pieces = [piece(&f.colors, 1.0, 3.0), piece(&f.colors, 9.0, 11.0)];
    let o = opts(0.0, 0.0, Goal::Copy, Format::Mp4H264);
    let (_tx, rx) = watch::channel(false);
    let mut events = Vec::new();
    let out = export::run_join(&t.ffmpeg, &caps, &pieces, &probes, &o, &out_dir, "copyjoin", &work, rx, &mut |p| events.push(p)).await.unwrap();
    assert!(!work.exists(), "temp cuts left behind");
    assert!(out.output.extension().is_some_and(|e| e == "mp4"));
    let p = probe::probe(&t.ffprobe, &out.output).await.unwrap();
    assert_eq!(p.video.as_ref().unwrap().codec, "h264");
    assert!((p.duration - 4.0).abs() < 0.6, "{}", p.duration);
    assert_eq!(p.audio.len(), 1);
    assert_eq!(hue(pixel_at(&t.ffmpeg, &out.output, 0.5, false)), 0);
    assert_eq!(hue(pixel_at(&t.ffmpeg, &out.output, 3.5, false)), 2);
    assert!(events.iter().any(|e| e.stage == "Copying") && events.iter().any(|e| e.stage == "Joining"));
    assert!(events.windows(2).all(|w| w[0].percent <= w[1].percent + 1e-9), "progress went backwards");
    // Pieces that can't be concatenated as they are are refused up front.
    let probes = vec![probes[0].clone(), probe::probe(&t.ffprobe, &f.yellow).await.unwrap()];
    let (_tx, rx) = watch::channel(false);
    let r = export::run_join(&t.ffmpeg, &caps, &[piece(&f.colors, 0.0, 1.0), piece(&f.yellow, 0.0, 1.0)], &probes, &o, &out_dir, "no", &work, rx, &mut |_| {}).await;
    assert!(matches!(r, Err(RunError::Failed { .. })));
}

#[tokio::test]
async fn cancelling_a_join_or_a_batch_cleans_up() {
    let Some((t, caps, f)) = join_setup().await else { return };
    let probe = probe::probe(&t.ffprobe, &f.colors).await.unwrap();
    let probes = vec![probe.clone(); 2];
    let pieces = [piece(&f.colors, 0.0, 5.0), piece(&f.colors, 6.0, 11.0)];
    for (name, goal) in [("join", Goal::Size { mb: 0.5 }), ("copyjoin", Goal::Copy)] {
        let out_dir = f.dir.join(format!("cancel-{name}"));
        let work = f.dir.join(format!("work-cancel-{name}"));
        let (tx, rx) = watch::channel(false);
        let mut o = opts(0.0, 0.0, goal, Format::Mp4H264);
        o.resolution = Pick::Source;
        o.fps = Pick::Source;
        let mut first = true;
        let r = export::run_join(&t.ffmpeg, &caps, &pieces, &probes, &o, &out_dir, "x", &work, rx, &mut |_| {
            if first {
                first = false;
                let _ = tx.send(true);
            }
        })
        .await;
        assert_eq!(r.unwrap_err(), RunError::Cancelled, "{name}");
        assert!(!work.exists(), "{name}: temp files left behind");
        assert!(std::fs::read_dir(&out_dir).map(|d| d.count()).unwrap_or(0) == 0, "{name}: partial output left behind");
    }
    // A batch cancelled in its second file keeps the first and leaves nothing partial.
    let out_dir = f.dir.join("cancel-batch");
    let work = f.dir.join("work-cancel-batch");
    let (tx, rx) = watch::channel(false);
    let o = opts(0.0, 0.0, Goal::Quality { level: Level::Medium }, Format::Mp4H264);
    let r = export::run_batch(&t.ffmpeg, &caps, &f.colors, &probe, &o, &[(0.0, 1.0), (2.0, 11.0), (4.0, 5.0)], &out_dir, "b", &work, rx, &mut |p| {
        if p.item == 2 {
            let _ = tx.send(true);
        }
    })
    .await;
    assert_eq!(r.outcomes.len(), 1);
    assert!(matches!(r.stopped, Some((1, RunError::Cancelled))));
    assert!(!work.exists());
    assert_eq!(std::fs::read_dir(&out_dir).unwrap().count(), 1);
}

// ---------- batch of files, frame grab, thumbnails ----------

#[tokio::test]
async fn batch_of_files_under_a_size_goal_reports_the_unreadable_one_and_goes_on() {
    let Some((t, caps, f)) = join_setup().await else { return };
    let bad = f.dir.join("broken.mp4");
    std::fs::write(&bad, b"not a video at all").unwrap();
    let paths = [f.colors.clone(), bad.clone(), f.yellow.clone()];
    let mut probes = Vec::new();
    for p in &paths {
        probes.push(probe::probe(&t.ffprobe, p).await);
    }
    assert!(probes[1].is_err());
    let out_dir = f.dir.join("files");
    let work = f.dir.join("work-files");
    let o = opts(0.0, 0.0, Goal::Size { mb: 0.15 }, Format::Mp4H264);
    let items: Vec<export::BatchItem> = paths
        .iter()
        .zip(&probes)
        .map(|(p, r)| export::BatchItem {
            input: p,
            probe: r.as_ref().map_err(|e| e.clone()),
            start: 0.0,
            end: r.as_ref().map_or(0.0, |x| x.duration),
            stem: plan::default_stem(p),
            speed: None,
            volume: None,
        })
        .collect();
    let (_tx, rx) = watch::channel(false);
    let mut events: Vec<ExportProgress> = Vec::new();
    let r = export::run_items(&t.ffmpeg, &caps, &items, &o, &out_dir, &work, true, rx, &mut |p| events.push(p)).await;
    assert!(r.stopped.is_none());
    assert_eq!(r.failed.len(), 1);
    assert_eq!(r.failed[0].0, 1);
    assert_eq!(r.outcomes.len(), 2);
    let names: Vec<String> = r.outcomes.iter().map(|o| o.output.file_name().unwrap().to_string_lossy().into_owned()).collect();
    assert_eq!(names, ["colors-clip.mp4", "yellow-clip.mp4"]);
    for out in &r.outcomes {
        assert!(out.size <= 150_000, "{} is {} bytes", out.output.display(), out.size);
    }
    let whole = probe::probe(&t.ffprobe, &r.outcomes[0].output).await.unwrap();
    assert!((whole.duration - 12.0).abs() < 0.3, "{}", whole.duration);
    assert!(events.iter().all(|e| e.items == 3) && events.iter().any(|e| e.item == 3));
    assert!(!work.exists());
}

#[tokio::test]
async fn cancelling_a_batch_of_files_keeps_the_finished_ones_only() {
    let Some((t, caps, f)) = join_setup().await else { return };
    let paths = [f.yellow.clone(), f.colors.clone(), f.yellow.clone()];
    let mut probes = Vec::new();
    for p in &paths {
        probes.push(probe::probe(&t.ffprobe, p).await.unwrap());
    }
    let items: Vec<export::BatchItem> = paths
        .iter()
        .zip(&probes)
        .map(|(p, r)| export::BatchItem { input: p, probe: Ok(r), start: 0.0, end: r.duration, stem: plan::default_stem(p), speed: None, volume: None })
        .collect();
    let out_dir = f.dir.join("files-cancel");
    let work = f.dir.join("work-files-cancel");
    let (tx, rx) = watch::channel(false);
    let o = opts(0.0, 0.0, Goal::Quality { level: Level::Medium }, Format::Mp4H264);
    let r = export::run_items(&t.ffmpeg, &caps, &items, &o, &out_dir, &work, true, rx, &mut |p| {
        if p.item == 2 {
            let _ = tx.send(true);
        }
    })
    .await;
    assert_eq!(r.outcomes.len(), 1);
    assert!(matches!(r.stopped, Some((1, RunError::Cancelled))));
    assert!(!work.exists());
    assert_eq!(std::fs::read_dir(&out_dir).unwrap().count(), 1);
}

#[tokio::test]
async fn frame_grab_is_a_png_at_source_size_with_the_colour_of_that_time() {
    let Some((t, _, f)) = join_setup().await else { return };
    for (time, want) in [(1.0, 0), (5.5, 1), (9.0, 2)] {
        let out = f.dir.join(format!("grab-{time}.png"));
        let args = crate::grab::grab_args(&f.colors, time, &out);
        proc::run_quiet(&t.ffmpeg, &args, std::time::Duration::from_secs(30)).await.unwrap();
        let p = probe::probe(&t.ffprobe, &out).await.unwrap();
        let v = p.video.unwrap();
        assert_eq!((v.width, v.height, v.codec.as_str()), (640, 360, "png"));
        assert_eq!(hue(first_pixel(&t.ffmpeg, &out)), want, "frame at {time} s");
    }
}

/// Samples of the first audio stream decoded to 8 kHz mono.
fn audio_samples(ffmpeg: &Path, file: &Path) -> Vec<i16> {
    let o = std::process::Command::new(ffmpeg).args(["-v", "error", "-i"]).arg(file).args(["-vn", "-ac", "1", "-ar", "8000", "-f", "s16le", "-"]).output().unwrap();
    o.stdout.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b)).collect()
}

#[tokio::test]
async fn crossfaded_reel_of_two_files_blends_and_is_shorter_by_the_overlaps() {
    let Some((t, caps, f)) = join_setup().await else { return };
    let (colors, yellow) = (probe::probe(&t.ffprobe, &f.colors).await.unwrap(), probe::probe(&t.ffprobe, &f.yellow).await.unwrap());
    // Red (3 s) -> yellow (3 s, 320x240, no audio) -> blue (3 s), 1 s fades: 9 - 2 = 7 s.
    let pieces = [piece(&f.colors, 0.5, 3.5), piece(&f.yellow, 0.0, 3.0), piece(&f.colors, 8.5, 11.5)];
    let probes = [colors.clone(), yellow, colors];
    for (name, goal, limit) in [("fade", Goal::Quality { level: Level::Medium }, None), ("fade-small", Goal::Size { mb: 0.4 }, Some(400_000))] {
        let out_dir = f.dir.join(name);
        let work = f.dir.join(format!("work-{name}"));
        let mut o = opts(0.0, 0.0, goal, Format::Mp4H264);
        o.transition = Some(Transition { style: TransitionStyle::Crossfade, seconds: 1.0, scope: Scope::All });
        let plan = plan::build_join(&pieces, &probes.iter().collect::<Vec<_>>(), &o, &caps).unwrap();
        assert!((plan.length - 7.0).abs() < 1e-9);
        let (_tx, rx) = watch::channel(false);
        let out = export::run_join(&t.ffmpeg, &caps, &pieces, &probes, &o, &out_dir, "reel", &work, rx, &mut |_| {}).await.unwrap();
        assert!(!work.exists(), "{name}: work dir left behind");
        if let Some(l) = limit {
            assert!(out.size <= l, "{name}: {} bytes", out.size);
        }
        let p = probe::probe(&t.ffprobe, &out.output).await.unwrap();
        assert!((p.duration - 7.0).abs() < 0.25, "{name}: {}", p.duration);
        assert_eq!(p.audio.len(), 1);
        let samples = audio_samples(&t.ffmpeg, &out.output);
        assert!((samples.len() as f64 / 8000.0 - 7.0).abs() < 0.3, "{name}: audio {} s", samples.len() as f64 / 8000.0);
        // Away from the fades the pieces are themselves; in the middle of a fade both show.
        assert_eq!(hue(pixel_at(&t.ffmpeg, &out.output, 1.0, false)), 0, "{name}");
        assert_eq!(hue(pixel_at(&t.ffmpeg, &out.output, 3.5, false)), 3, "{name}");
        assert_eq!(hue(pixel_at(&t.ffmpeg, &out.output, 6.0, false)), 2, "{name}");
        let [r, g, b] = pixel_at(&t.ffmpeg, &out.output, 2.5, false).map(|x| x as i32);
        assert!(r > 180 && (70..200).contains(&g) && b < 70, "{name}: red/yellow blend expected, got {r} {g} {b}");
        let [r, g, b] = pixel_at(&t.ffmpeg, &out.output, 4.5, false).map(|x| x as i32);
        assert!([r, g, b].iter().all(|c| (70..190).contains(c)), "{name}: yellow/blue blend expected, got {r} {g} {b}");
        // The first piece's tone (440 Hz) is audible at the start, the last (1760 Hz) at the end.
        let crossings = |from: usize| samples[from..from + 4000].windows(2).filter(|w| (w[0] < 0) != (w[1] < 0)).count();
        assert!(crossings(4000) < crossings(samples.len() - 4400), "{name}: tone order");
    }
}

#[tokio::test]
async fn thumbnail_comes_from_inside_the_clip_not_its_black_first_frame() {
    let Some((t, _, f)) = join_setup().await else { return };
    // One keyframe at 0 s: black for 0.5 s, then red for 9.5 s.
    let clip = f.dir.join("black start.mp4");
    ff(&t.ffmpeg, &["-f", "lavfi", "-i", "color=black:size=320x240:rate=30:duration=0.5", "-f", "lavfi", "-i", "color=red:size=320x240:rate=30:duration=9.5",
        "-filter_complex", "[0][1]concat=n=2:v=1:a=0", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-g", "1000", "-sc_threshold", "0"], &clip);
    let duration = probe::probe(&t.ffprobe, &clip).await.unwrap().duration;
    let at = library::thumb_time(duration);
    assert!((at - 1.0).abs() < 0.05, "{at}");
    let thumb = f.dir.join("black-start.jpg");
    assert!(crate::grab_frame(&t.ffmpeg, &clip, at, (128, 72), &thumb, false).await);
    assert_eq!(hue(first_pixel(&t.ffmpeg, &thumb)), 0, "thumbnail is not red");
}

#[tokio::test]
async fn crossfade_is_refused_for_stream_copy_and_short_pieces() {
    let Some((t, caps, f)) = join_setup().await else { return };
    let probes = vec![probe::probe(&t.ffprobe, &f.colors).await.unwrap(); 2];
    let refs: Vec<&Probe> = probes.iter().collect();
    let mut o = opts(0.0, 0.0, Goal::Copy, Format::Mp4H264);
    o.transition = Some(Transition { style: TransitionStyle::Crossfade, seconds: 0.5, scope: Scope::All });
    let pieces = [piece(&f.colors, 0.0, 3.0), piece(&f.colors, 5.0, 8.0)];
    assert!(plan::build_join(&pieces, &refs, &o, &caps).unwrap_err().contains("re-encoding"));
    o.goal = Goal::Quality { level: Level::Low };
    assert!(plan::build_join(&[piece(&f.colors, 0.0, 3.0), piece(&f.colors, 5.0, 5.8)], &refs, &o, &caps).unwrap_err().contains("Piece 2"));
}

// ---------- effects: speed, volume, transitions, picture effects ----------

struct FxFixture {
    /// 4 s, 640x360 @ 30 fps: a test pattern with a 330 Hz tone.
    a: PathBuf,
    /// 4 s, 640x360 @ 30 fps: RGB bars with a 550 Hz tone.
    b: PathBuf,
}

fn fx_fixture(t: &Tools, dir: &Path) -> &'static FxFixture {
    static F: OnceLock<FxFixture> = OnceLock::new();
    F.get_or_init(|| {
        let f = FxFixture { a: dir.join("fx-a.mp4"), b: dir.join("fx-b.mp4") };
        for (out, src, hz) in [(&f.a, "testsrc2=size=640x360:rate=30", 330), (&f.b, "rgbtestsrc=size=640x360:rate=30", 550)] {
            ff(&t.ffmpeg, &["-f", "lavfi", "-i", src, "-f", "lavfi", "-i", &format!("sine=frequency={hz}:sample_rate=48000"), "-t", "4", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "aac"], out);
        }
        f
    })
}

fn shots_dir() -> PathBuf {
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../.shots/fx");
    let _ = std::fs::create_dir_all(&d);
    d
}

/// Average RGB of the region `crop` ("w:h:x:y", default the whole frame) of the frame at `t`.
fn region_at(ffmpeg: &Path, file: &Path, t: f64, crop: &str) -> [u8; 3] {
    let out = std::process::Command::new(ffmpeg)
        .args(["-v", "error", "-ss", &t.to_string(), "-i"])
        .arg(file)
        .args(["-frames:v", "1", "-vf", &format!("crop={crop},scale=1:1:flags=area"), "-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
        .output()
        .unwrap();
    assert!(out.stdout.len() >= 3, "no frame at {t} s in {}", file.display());
    [out.stdout[0], out.stdout[1], out.stdout[2]]
}

fn whole_at(ffmpeg: &Path, file: &Path, t: f64) -> [u8; 3] {
    region_at(ffmpeg, file, t, "iw:ih:0:0")
}

/// A 64x36 grey picture of the frame at `t`.
fn small_at(ffmpeg: &Path, file: &Path, t: f64) -> Vec<u8> {
    let out = std::process::Command::new(ffmpeg)
        .args(["-v", "error", "-ss", &t.to_string(), "-i"])
        .arg(file)
        .args(["-frames:v", "1", "-vf", "scale=64:36", "-f", "rawvideo", "-pix_fmt", "gray", "-"])
        .output()
        .unwrap();
    out.stdout
}

fn mean_diff(a: &[u8], b: &[u8]) -> f64 {
    a.iter().zip(b).map(|(x, y)| (*x as f64 - *y as f64).abs()).sum::<f64>() / a.len().max(1) as f64
}

/// 8 frames from `from` to `to` as one sheet, for looking at.
fn sheet(ffmpeg: &Path, file: &Path, from: f64, to: f64, out: &Path) {
    let ok = std::process::Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-ss", &from.to_string(), "-t", &(to - from).to_string(), "-i"])
        .arg(file)
        .args(["-vf", &format!("fps=8/{},scale=320:-2,tile=4x2", to - from), "-frames:v", "1"])
        .arg(out)
        .status()
        .unwrap();
    assert!(ok.success());
}

fn rms(s: &[i16]) -> f64 {
    (s.iter().map(|x| (*x as f64).powi(2)).sum::<f64>() / s.len().max(1) as f64).sqrt()
}

fn tr(style: TransitionStyle, seconds: f64, scope: Scope) -> Option<Transition> {
    Some(Transition { style, seconds, scope })
}

async fn fx_setup() -> Option<(Tools, Caps, &'static JoinFixture, &'static FxFixture)> {
    let (t, caps, j) = join_setup().await?;
    let fx = fx_fixture(&t, &j.dir);
    Some((t, caps, j, fx))
}

async fn run_pieces(t: &Tools, caps: &Caps, dir: &Path, pieces: &[plan::Piece], o: &ExportOptions, name: &str) -> (Outcome, Probe) {
    let mut probes = Vec::new();
    for p in pieces {
        probes.push(probe::probe(&t.ffprobe, &p.input).await.unwrap());
    }
    let work = dir.join(format!("work-{name}"));
    let (_tx, rx) = watch::channel(false);
    let out = export::run_join(&t.ffmpeg, caps, pieces, &probes, o, &dir.join(name), "fx", &work, rx, &mut |_| {}).await.unwrap();
    let p = probe::probe(&t.ffprobe, &out.output).await.unwrap();
    (out, p)
}

#[tokio::test]
async fn speed_changes_length_picture_and_sound_together() {
    let Some((t, caps, f, _)) = fx_setup().await else { return };
    for (speed, want) in [(0.5, 8.0), (2.0, 2.0), (0.25, 16.0), (3.0, 4.0 / 3.0)] {
        let mut o = opts(0.0, 4.0, Goal::Quality { level: Level::Low }, Format::Mp4H264);
        o.playback_speed = Some(speed);
        let (out, p, _) = export(&t, &caps, &f.colors, o, &format!("speed{speed}")).await.unwrap();
        assert!((out.length - want).abs() < 1e-6, "{speed}: plan length {}", out.length);
        assert!((p.duration - want).abs() < 0.15, "{speed}: file {} s, want {want}", p.duration);
        let a = audio_samples(&t.ffmpeg, &out.output).len() as f64 / 8000.0;
        assert!((a - want).abs() < 0.2, "{speed}: audio {a} s, want {want}");
        assert!((p.video.unwrap().fps - 30.0).abs() < 0.5, "frame rate stays");
    }
    // A size goal is met at the output length; progress is measured against it.
    let mut o = opts(0.0, 8.0, Goal::Size { mb: 0.3 }, Format::Mp4H264);
    o.playback_speed = Some(2.0);
    let (out, p, events) = export(&t, &caps, &f.colors, o, "speed-size").await.unwrap();
    assert!(out.size <= 300_000, "{}", out.size);
    assert!((p.duration - 4.0).abs() < 0.15);
    assert!(events.iter().all(|e| e.percent <= 1.0));
    // Not with stream copy.
    let probe = probe::probe(&t.ffprobe, &f.colors).await.unwrap();
    let mut o = opts(0.0, 4.0, Goal::Copy, Format::Mp4H264);
    o.playback_speed = Some(2.0);
    assert!(plan::build(&probe, &o, &caps).unwrap_err().contains("re-encoding"));
}

#[tokio::test]
async fn volume_silences_one_piece_only() {
    let Some((t, caps, f, _)) = fx_setup().await else { return };
    let mut p1 = piece(&f.colors, 0.5, 3.5);
    p1.volume = Some(0.0);
    let p2 = piece(&f.colors, 4.5, 7.5);
    let o = opts(0.0, 0.0, Goal::Quality { level: Level::Low }, Format::Mp4H264);
    let (out, p) = run_pieces(&t, &caps, &f.dir, &[p1, p2], &o, "vol").await;
    assert!((p.duration - 6.0).abs() < 0.2 && p.audio.len() == 1);
    let s = audio_samples(&t.ffmpeg, &out.output);
    let (first, second) = (rms(&s[8000..8000 * 2]), rms(&s[8000 * 4..8000 * 5]));
    assert!(first < 5.0, "first piece should be silent: {first}");
    assert!(second > 2000.0, "second piece should sound: {second}");
    // Single export at half volume is about half as loud.
    let loud = {
        let (o, _, _) = export(&t, &caps, &f.colors, opts(0.0, 3.0, Goal::Quality { level: Level::Low }, Format::Mp4H264), "vol-1").await.unwrap();
        rms(&audio_samples(&t.ffmpeg, &o.output))
    };
    let mut o = opts(0.0, 3.0, Goal::Quality { level: Level::Low }, Format::Mp4H264);
    o.volume = Some(0.5);
    let (half, _, _) = export(&t, &caps, &f.colors, o, "vol-half").await.unwrap();
    let ratio = rms(&audio_samples(&t.ffmpeg, &half.output)) / loud;
    assert!((ratio - 0.5).abs() < 0.08, "ratio {ratio}");
}

const STYLES: [TransitionStyle; 6] = [
    TransitionStyle::Crossfade,
    TransitionStyle::Black,
    TransitionStyle::Flash,
    TransitionStyle::Whip,
    TransitionStyle::Zoom,
    TransitionStyle::Glitch,
];

#[tokio::test]
async fn every_transition_renders_with_the_right_length_and_looks_the_part() {
    let Some((t, caps, f, fx)) = fx_setup().await else { return };
    let shots = shots_dir();
    let d = 0.6;
    for style in STYLES {
        let overlap = style.name() != "glitch";
        let want = if overlap { 6.0 - d } else { 6.0 };
        // Flat colours for measuring: red then blue, one file, scope all.
        let o = ExportOptions { transition: tr(style, d, Scope::All), ..opts(0.0, 0.0, Goal::Quality { level: Level::Medium }, Format::Mp4H264) };
        let flat = [piece(&f.colors, 0.5, 3.5), piece(&f.colors, 8.5, 11.5)];
        let (out, p) = run_pieces(&t, &caps, &f.dir, &flat, &o, &format!("tr-{}", style.name())).await;
        assert!((p.duration - want).abs() < 0.2, "{}: {} s, want {want}", style.name(), p.duration);
        let a = audio_samples(&t.ffmpeg, &out.output).len() as f64 / 8000.0;
        assert!((a - want).abs() < 0.25, "{}: audio {a} s, want {want}", style.name());
        let start = if overlap { 3.0 - d } else { 3.0 - d / 2.0 };
        let end = if overlap { 3.0 } else { 3.0 + d / 2.0 };
        assert_eq!(hue(whole_at(&t.ffmpeg, &out.output, start - 0.15)), 0, "{}: before is the first clip", style.name());
        assert_eq!(hue(whole_at(&t.ffmpeg, &out.output, end + 0.15)), 2, "{}: after is the second clip", style.name());
        let mid = whole_at(&t.ffmpeg, &out.output, (start + end) / 2.0);
        match style {
            TransitionStyle::Flash => assert!(mid.iter().all(|c| *c > 215), "flash middle should be white: {mid:?}"),
            TransitionStyle::Black => assert!(mid.iter().all(|c| *c < 40), "black middle should be dark: {mid:?}"),
            TransitionStyle::Whip | TransitionStyle::Zoom => {
                assert!(mid[0] > 60 && mid[2] > 60, "{}: middle shows both clips: {mid:?}", style.name());
            }
            _ => {}
        }
        // Real pictures, for looking at: the pair of test patterns.
        let o = ExportOptions { transition: tr(style, d, Scope::All), ..opts(0.0, 0.0, Goal::Quality { level: Level::High }, Format::Mp4H264) };
        let pic = [piece(&fx.a, 0.0, 3.0), piece(&fx.b, 0.0, 3.0)];
        let (real, _) = run_pieces(&t, &caps, &f.dir, &pic, &o, &format!("pic-{}", style.name())).await;
        sheet(&t.ffmpeg, &real.output, start - 0.1, end + 0.1, &shots.join(format!("{}.png", style.name())));
        if style == TransitionStyle::Glitch {
            // Against a plain cut of the same pieces, the frames at the cut are disturbed and the rest is not.
            let cut = ExportOptions { transition: None, ..o.clone() };
            let (plain, _) = run_pieces(&t, &caps, &f.dir, &pic, &cut, "pic-cut").await;
            let at_cut = mean_diff(&small_at(&t.ffmpeg, &real.output, 3.0), &small_at(&t.ffmpeg, &plain.output, 3.0));
            let away = mean_diff(&small_at(&t.ffmpeg, &real.output, 1.5), &small_at(&t.ffmpeg, &plain.output, 1.5));
            assert!(at_cut > 6.0 && away < 3.0, "glitch disturbs the cut only: {at_cut} vs {away}");
        }
    }
}

#[tokio::test]
async fn scope_videos_leaves_same_file_boundaries_as_hard_cuts() {
    let Some((t, caps, f, _)) = fx_setup().await else { return };
    let o = ExportOptions { transition: tr(TransitionStyle::Flash, 1.0, Scope::Videos), ..opts(0.0, 0.0, Goal::Quality { level: Level::Low }, Format::Mp4H264) };
    // Same file twice: red then blue with no overlap; then a second file: one overlap.
    let pieces = [piece(&f.colors, 0.5, 3.5), piece(&f.colors, 8.5, 11.5), piece(&f.yellow, 0.0, 3.0)];
    let (out, p) = run_pieces(&t, &caps, &f.dir, &pieces, &o, "scope").await;
    assert!((p.duration - 8.0).abs() < 0.25, "{}", p.duration);
    assert_eq!(hue(whole_at(&t.ffmpeg, &out.output, 2.9)), 0);
    assert_eq!(hue(whole_at(&t.ffmpeg, &out.output, 3.1)), 2, "hard cut: no flash after 3 s");
    let flash = whole_at(&t.ffmpeg, &out.output, 5.5);
    assert!(flash.iter().all(|c| *c > 200), "flash into the other file: {flash:?}");
    // All: every boundary overlaps.
    let all = ExportOptions { transition: tr(TransitionStyle::Flash, 1.0, Scope::All), ..o.clone() };
    assert!((plan::build_join(&pieces, &[&probe::probe(&t.ffprobe, &f.colors).await.unwrap(), &probe::probe(&t.ffprobe, &f.colors).await.unwrap(), &probe::probe(&t.ffprobe, &f.yellow).await.unwrap()], &all, &caps).unwrap().length - 7.0).abs() < 1e-9);
}

#[tokio::test]
async fn fades_bars_and_pop_change_the_picture_where_they_should() {
    let Some((t, caps, f, _)) = fx_setup().await else { return };
    let mut o = opts(0.0, 4.0, Goal::Quality { level: Level::Medium }, Format::Mp4H264);
    o.effects = plan::Effects { fade_in: 1.0, fade_out: 1.0, bars: true, ..plan::Effects::default() };
    let (out, p, _) = export(&t, &caps, &f.colors, o, "fx-fades").await.unwrap();
    assert!((p.duration - 4.0).abs() < 0.15);
    let first = whole_at(&t.ffmpeg, &out.output, 0.0);
    let last = whole_at(&t.ffmpeg, &out.output, p.duration - 0.06);
    assert!(first.iter().all(|c| *c < 40) && last.iter().all(|c| *c < 60), "{first:?} {last:?}");
    // Bars: the top and bottom rows are black, the centre is the picture.
    let mid = 2.0;
    assert!(region_at(&t.ffmpeg, &out.output, mid, "640:30:0:0").iter().all(|c| *c < 30), "top bar");
    assert!(region_at(&t.ffmpeg, &out.output, mid, "640:30:0:330").iter().all(|c| *c < 30), "bottom bar");
    assert_eq!(hue(region_at(&t.ffmpeg, &out.output, mid, "64:64:288:148")), 0, "centre still red");
    // Sound fades too: quiet at the very start, loud in the middle.
    let s = audio_samples(&t.ffmpeg, &out.output);
    assert!(rms(&s[..400]) < rms(&s[8000..16000]) / 4.0, "audio fades in");
    assert!(rms(&s[s.len() - 400..]) < rms(&s[8000..16000]) / 4.0, "audio fades out");
    // Pop: a muted colour gets stronger.
    let plain = opts(1.0, 3.0, Goal::Quality { level: Level::Medium }, Format::Mp4H264);
    let mut pop = plain.clone();
    pop.effects.pop = true;
    let (a, _, _) = export(&t, &caps, &f.dir.join("fx-b.mp4"), plain, "fx-plain").await.unwrap();
    let (b, _, _) = export(&t, &caps, &f.dir.join("fx-b.mp4"), pop, "fx-pop").await.unwrap();
    let sat = |c: [u8; 3]| *c.iter().max().unwrap() as i32 - *c.iter().min().unwrap() as i32;
    assert!(sat(whole_at(&t.ffmpeg, &b.output, 1.0)) > sat(whole_at(&t.ffmpeg, &a.output, 1.0)), "pop adds saturation");
}

#[tokio::test]
async fn aspect_crop_and_blur_make_a_9_16_picture() {
    let Some((t, caps, f, fx)) = fx_setup().await else { return };
    let shots = shots_dir();
    for mode in [plan::Fill::Crop, plan::Fill::Blur] {
        let mut o = opts(0.5, 3.5, Goal::Quality { level: Level::Medium }, Format::Mp4H264);
        o.effects = plan::Effects { aspect: plan::Aspect::parse("9:16").ok(), fill: mode, ..plan::Effects::default() };
        let (out, p, _) = export(&t, &caps, &f.colors, o, &format!("vert-{mode:?}")).await.unwrap();
        let v = p.video.unwrap();
        assert!(v.width % 2 == 0 && v.height % 2 == 0, "{mode:?}");
        assert!((v.width as f64 / v.height as f64 - 9.0 / 16.0).abs() < 0.01, "{mode:?}: {}x{}", v.width, v.height);
        assert_eq!(hue(pixel_at(&t.ffmpeg, &out.output, 1.0, false)), 0, "{mode:?}: centre is the picture");
        if mode == plan::Fill::Blur {
            assert_eq!(hue(region_at(&t.ffmpeg, &out.output, 1.0, "64:64:0:0")), 0, "blur fills the top with the picture, not black");
        }
        // A detailed picture, for looking at; the resolution choice is the short side.
        let mut o = opts(0.5, 2.5, Goal::Quality { level: Level::Medium }, Format::Mp4H264);
        o.effects = plan::Effects { aspect: plan::Aspect::parse("9:16").ok(), fill: mode, ..plan::Effects::default() };
        o.resolution = Pick::Value(180);
        let (real, p, _) = export(&t, &caps, &fx.a, o, &format!("vert-pic-{mode:?}")).await.unwrap();
        let v = p.video.unwrap();
        assert_eq!(v.width, 180, "short side is 180");
        let out = shots.join(format!("vertical-{}.png", format!("{mode:?}").to_lowercase()));
        let _ = std::process::Command::new(&t.ffmpeg).args(["-v", "error", "-y", "-ss", "1", "-i"]).arg(&real.output).args(["-frames:v", "1"]).arg(&out).status();
    }
    // GIF takes the cheap ones.
    let mut o = opts(0.0, 2.0, Goal::Quality { level: Level::Medium }, Format::Gif);
    o.effects = plan::Effects { fade_in: 0.5, bars: true, ..plan::Effects::default() };
    export(&t, &caps, &f.colors, o, "gif-fx").await.unwrap();
    let mut o = opts(0.0, 2.0, Goal::Quality { level: Level::Medium }, Format::Gif);
    o.effects.aspect = plan::Aspect::parse("9:16").ok();
    let (_, p, _) = export(&t, &caps, &f.colors, o, "gif-vert").await.unwrap();
    let v = p.video.unwrap();
    assert!((v.width as f64 / v.height as f64 - 9.0 / 16.0).abs() < 0.02, "{}x{}", v.width, v.height);
}

#[tokio::test]
async fn size_goal_holds_with_speed_transition_and_effects() {
    let Some((t, caps, f, fx)) = fx_setup().await else { return };
    let mut a = piece(&fx.a, 0.0, 4.0);
    a.speed = Some(2.0);
    let b = piece(&fx.b, 0.0, 4.0);
    let mut c = piece(&f.colors, 0.0, 4.0);
    c.speed = Some(0.5);
    c.volume = Some(1.5);
    for style in [TransitionStyle::Flash, TransitionStyle::Whip, TransitionStyle::Glitch] {
        let mut o = opts(0.0, 0.0, Goal::Size { mb: 0.5 }, Format::Mp4H264);
        o.transition = tr(style, 0.5, Scope::All);
        o.effects = plan::Effects { fade_in: 0.5, fade_out: 0.5, pop: true, sharpen: true, aspect: plan::Aspect::parse("9:16").ok(), fill: plan::Fill::Blur, ..plan::Effects::default() };
        let (out, p) = run_pieces(&t, &caps, &f.dir, &[a.clone(), b.clone(), c.clone()], &o, &format!("big-{}", style.name())).await;
        let overlap = if style == TransitionStyle::Glitch { 0.0 } else { 1.0 };
        let want = 2.0 + 4.0 + 8.0 - overlap;
        assert!(out.size <= 500_000, "{}: {} bytes", style.name(), out.size);
        assert!((p.duration - want).abs() < 0.3, "{}: {} s, want {want}", style.name(), p.duration);
        let v = p.video.unwrap();
        assert!((v.width as f64 / v.height as f64 - 9.0 / 16.0).abs() < 0.01);
    }
}

/// The `default` flag of each audio stream, in order.
fn audio_defaults(t: &Tools, file: &Path) -> Vec<u8> {
    let out = std::process::Command::new(&t.ffprobe)
        .args(["-v", "error", "-select_streams", "a", "-show_entries", "stream_disposition=default", "-of", "csv=p=0"])
        .arg(file)
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).lines().map(|l| l.trim().parse().unwrap()).collect()
}

#[tokio::test]
async fn separate_tracks_and_an_aspect_crop_under_a_size_limit() {
    let Some((t, caps, f)) = setup().await else { return };
    let limit = 250_000u64;
    for (aspect, fill, want) in [("1:1", plan::Fill::Crop, (360, 360)), ("9:16", plan::Fill::Crop, (202, 360)), ("21:9", plan::Fill::Blur, (640, 274))] {
        let mut o = opts(0.0, 6.0, Goal::Size { mb: limit as f64 / 1e6 }, Format::Mp4H264);
        o.audio_mode = plan::AudioMode::Separate;
        o.effects = plan::Effects { aspect: plan::Aspect::parse(aspect).ok(), fill, ..plan::Effects::default() };
        let (out, p, _) = export(&t, &caps, &f.two, o, &format!("sep-{}", aspect.replace(':', "x"))).await.unwrap();
        assert!(out.size <= limit, "{aspect}: {} bytes", out.size);
        assert_eq!(p.audio.len(), 2, "{aspect}");
        let v = p.video.unwrap();
        assert_eq!((v.width, v.height), want, "{aspect}");
        assert_eq!(audio_defaults(&t, &out.output), [1, 0], "{aspect}");
    }
    // The same without the shape: both tracks still there, mixed on request.
    let mut o = opts(0.0, 6.0, Goal::Size { mb: 0.25 }, Format::Mp4H264);
    o.audio_mode = plan::AudioMode::Separate;
    let (out, p, _) = export(&t, &caps, &f.two, o.clone(), "sep-plain").await.unwrap();
    assert!(out.size <= limit && p.audio.len() == 2);
    o.audio_mode = plan::AudioMode::Mix;
    let (_, p, _) = export(&t, &caps, &f.two, o, "sep-mix").await.unwrap();
    assert_eq!(p.audio.len(), 1);
}

#[tokio::test]
async fn separate_tracks_keep_their_own_sound() {
    let Some((t, caps, f)) = setup().await else { return };
    let freqs = [440.0, 1000.0, 2000.0];
    let mut o = opts(0.0, 4.0, Goal::Size { mb: 1.0 }, Format::Mp4H264);
    o.audio_mode = plan::AudioMode::Separate;
    o.audio = Some(vec![2, 0]);
    let (out, p, _) = export(&t, &caps, &f.three, o.clone(), "sep-tones").await.unwrap();
    assert_eq!(p.audio.len(), 2);
    let tone = |stream: usize| {
        let o = std::process::Command::new(&t.ffmpeg)
            .args(["-v", "error", "-nostdin", "-i"])
            .arg(&out.output)
            .args(["-map", &format!("0:a:{stream}"), "-ac", "1", "-ar", "16000", "-f", "s16le", "-"])
            .output()
            .unwrap();
        let x: Vec<f64> = o.stdout.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b) as f64 / 32768.0).collect();
        freqs.map(|fr| {
            let w = 2.0 * std::f64::consts::PI * fr / 16000.0;
            let (re, im) = x.iter().enumerate().fold((0.0, 0.0), |(r, i), (n, v)| (r + v * (w * n as f64).cos(), i + v * (w * n as f64).sin()));
            (re * re + im * im) / (x.len() as f64).powi(2)
        })
    };
    // Ticked order is the file's order: track 1 (440 Hz) first, then track 3 (2000 Hz).
    let (a, b) = (tone(0), tone(1));
    assert!(a[0] > 0.001 && a[2] < a[0] * 0.01, "{a:?}");
    assert!(b[2] > 0.001 && b[0] < b[2] * 0.01, "{b:?}");
    // A join of the same file keeps both tracks, with a transition.
    let ps = [piece(&f.two, 0.0, 3.0), piece(&f.two, 3.0, 6.0)];
    let mut j = opts(0.0, 0.0, Goal::Size { mb: 0.4 }, Format::Mp4H264);
    j.audio_mode = plan::AudioMode::Separate;
    j.transition = tr(TransitionStyle::Crossfade, 0.5, Scope::All);
    let (out, p) = run_pieces(&t, &caps, &f.dir, &ps, &j, "sep-join").await;
    assert_eq!(p.audio.len(), 2);
    assert!(out.size <= 400_000, "{}", out.size);
    assert!((p.duration - 5.5).abs() < 0.3, "{}", p.duration);
    assert_eq!(audio_defaults(&t, &out.output), [1, 0]);
}

#[tokio::test]
async fn aspect_frame_position_picks_the_part_that_is_kept() {
    let Some((t, caps, f)) = setup().await else { return };
    // Left half red, right half blue: a 1:1 box is one colour at either end.
    let halves = f.dir.join("halves.mp4");
    ff(&t.ffmpeg, &[
        "-f", "lavfi", "-i", "color=red:size=240x240:rate=30:duration=2", "-f", "lavfi", "-i", "color=blue:size=240x240:rate=30:duration=2",
        "-filter_complex", "[0][1]hstack", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p",
    ], &halves);
    for (x, want) in [(0.0, 0), (1.0, 2)] {
        let mut o = opts(0.0, 1.0, Goal::Quality { level: Level::Medium }, Format::Mp4H264);
        o.effects = plan::Effects { aspect: plan::Aspect::parse("1:1").ok(), frame: plan::Frame { x, ..plan::Frame::default() }, ..plan::Effects::default() };
        let (out, p, _) = export(&t, &caps, &halves, o, &format!("frame-x{x}")).await.unwrap();
        let v = p.video.unwrap();
        assert_eq!((v.width, v.height), (240, 240));
        assert_eq!(hue(whole_at(&t.ffmpeg, &out.output, 0.5)), want, "x {x}");
    }
    // Zoomed to half, in the right corner: still blue, 120 px.
    let mut o = opts(0.0, 1.0, Goal::Quality { level: Level::Medium }, Format::Mp4H264);
    o.effects = plan::Effects { aspect: plan::Aspect::parse("1:1").ok(), frame: plan::Frame { x: 1.0, y: 1.0, zoom: 2.0 }, ..plan::Effects::default() };
    let (out, p, _) = export(&t, &caps, &halves, o, "frame-zoom").await.unwrap();
    assert_eq!((p.video.as_ref().unwrap().width, p.video.unwrap().height), (120, 120));
    assert_eq!(hue(whole_at(&t.ffmpeg, &out.output, 0.5)), 2);
}
