//! Real ffmpeg runs against generated clips. Skipped (with a message) when ffmpeg is missing.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use tokio::sync::watch;

use crate::export::{self, ExportProgress, Outcome};
use crate::plan::{Caps, ExportOptions, Format, Goal, Level, Pick};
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
            let caps = Caps { encoders: t.encoders.clone(), hw: vec![] };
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
    assert!(crate::grab_frame(&t.ffmpeg, &f.two, 2.0, (128, 72), &thumb).await);
    let p = probe::probe(&t.ffprobe, &thumb).await.unwrap();
    let v = p.video.unwrap();
    assert_eq!((v.width, v.height), (128, 72));
    // Test encodes must not hang; on a machine without GPUs none pass.
    let hw = tools::working_hw_encoders(&t).await;
    eprintln!("working hardware encoders: {hw:?}");
}
