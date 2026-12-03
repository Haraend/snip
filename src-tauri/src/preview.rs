//! Preview playback. The webview always tries the file itself first, from the sources listed by
//! `source_order`. When it cannot play it, ffmpeg streams fragmented MP4 from the requested
//! time (`live_args`, served by `media.rs`). A live stream starts at 0, and ffmpeg's input
//! `-ss` is relative to the source's start time, so a time on the stream's timeline (plus the
//! start offset the player asked for) is the same time for an export of the original.

use std::ffi::OsString;
use std::path::Path;

use crate::osargs;
use crate::probe::Probe;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceKind {
    Http,
    Asset,
}

/// Where the webview should try to load a file from, best first. Windows: real HTTP is the
/// fastest path into WebView2 for multi-GB files. macOS: WKWebView plays the asset scheme
/// well. Linux: GStreamer cannot read the asset scheme.
pub fn source_order(os: &str) -> &'static [SourceKind] {
    match os {
        "windows" => &[SourceKind::Http, SourceKind::Asset],
        "macos" => &[SourceKind::Asset, SourceKind::Http],
        _ => &[SourceKind::Http],
    }
}

/// Encoders to try for the live stream, in order: working GPU H.264 encoders (when allowed),
/// then x264.
pub fn live_encoders(working_hw: &[String], gpu: bool) -> Vec<String> {
    let mut v: Vec<String> = if gpu { working_hw.iter().filter(|e| e.starts_with("h264_")).cloned().collect() } else { Vec::new() };
    v.push("libx264".into());
    v
}

fn encoder_args(encoder: &str, gop: u32) -> Vec<OsString> {
    let mut a = osargs!["-c:v", encoder];
    match encoder.rsplit('_').next() {
        Some("nvenc") => a.extend(osargs!["-preset", "p1", "-tune", "ll", "-b:v", "5M"]),
        Some("amf") => a.extend(osargs!["-usage", "ultralowlatency", "-quality", "speed", "-b:v", "5M"]),
        Some("qsv") => a.extend(osargs!["-preset", "veryfast", "-b:v", "5M"]),
        Some("videotoolbox") => a.extend(osargs!["-realtime", "1", "-b:v", "5M"]),
        _ => a.extend(osargs!["-preset", "ultrafast", "-tune", "zerolatency", "-crf", "26"]),
    }
    a.extend(osargs!["-pix_fmt", "yuv420p", "-g", gop.to_string()]);
    a
}

/// ffmpeg args streaming fragmented MP4 to stdout from `start` seconds (relative to the
/// source's start): accurate seek, at most 720p and 60 fps, AAC stereo, timestamps from zero.
pub fn live_args(p: &Probe, encoder: &str, input: &Path, start: f64) -> Vec<OsString> {
    let mut a = osargs!["-hide_banner", "-nostdin", "-v", "error"];
    if start > 0.0005 {
        a.extend(osargs!["-ss", format!("{start:.3}")]);
    }
    a.extend(osargs!["-i", input, "-map", "0:v:0", "-map", "0:a:0?", "-sn", "-dn"]);
    let mut vf: Vec<&str> = Vec::new();
    let mut fps = 30.0_f64;
    if let Some(v) = &p.video {
        fps = v.fps.clamp(1.0, 60.0);
        let (w, h) = v.display_size();
        if w.min(h) > 720 {
            vf.push(if w >= h { "scale=-2:720" } else { "scale=720:-2" });
        } else if w % 2 == 1 || h % 2 == 1 {
            vf.push("scale=trunc(iw/2)*2:trunc(ih/2)*2");
        }
        if v.fps > 60.5 {
            vf.push("fps=60");
        }
    }
    if !vf.is_empty() {
        a.extend(osargs!["-vf", vf.join(",")]);
    }
    // A keyframe every half second: each one starts a fragment.
    a.extend(encoder_args(encoder, ((fps / 2.0).round() as u32).max(8)));
    a.extend(osargs!["-c:a", "aac", "-b:a", "128k", "-ac", "2"]);
    a.extend(osargs!["-flush_packets", "1", "-f", "mp4", "-movflags", "frag_keyframe+empty_moov+default_base_moof", "pipe:1"]);
    a
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::probe::VideoInfo;

    fn probe(w: u32, h: u32, fps: f64, rotation: u32) -> Probe {
        Probe {
            duration: 10.0,
            start_time: 0.0,
            format: "matroska,webm".into(),
            size: 1,
            bitrate: None,
            video: Some(VideoInfo { codec: "hevc".into(), width: w, height: h, fps, pix_fmt: "yuv420p10le".into(), rotation, bitrate: None }),
            audio: vec![],
        }
    }
    fn words(a: Vec<OsString>) -> String {
        a.iter().map(|x| x.to_string_lossy().into_owned()).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn sources_per_os() {
        use SourceKind::*;
        assert_eq!(source_order("windows"), [Http, Asset]);
        assert_eq!(source_order("macos"), [Asset, Http]);
        assert_eq!(source_order("linux"), [Http]);
    }

    #[test]
    fn live_stream_args() {
        let a = words(live_args(&probe(2560, 1440, 144.0, 0), "libx264", Path::new("/v/a b.mkv"), 12.5));
        assert_eq!(
            a,
            "-hide_banner -nostdin -v error -ss 12.500 -i /v/a b.mkv -map 0:v:0 -map 0:a:0? -sn -dn -vf scale=-2:720,fps=60 \
             -c:v libx264 -preset ultrafast -tune zerolatency -crf 26 -pix_fmt yuv420p -g 30 \
             -c:a aac -b:a 128k -ac 2 -flush_packets 1 -f mp4 -movflags frag_keyframe+empty_moov+default_base_moof pipe:1"
        );
        // From the start: no -ss. Portrait phone video (rotated): scaled on the short side.
        let a = words(live_args(&probe(1920, 1080, 29.97, 90), "libx264", Path::new("i"), 0.0));
        assert!(!a.contains("-ss") && a.contains("-vf scale=720:-2 ") && a.contains("-g 15"), "{a}");
        // Small odd sizes are only made even; slow sources keep a short GOP.
        let a = words(live_args(&probe(641, 361, 5.0, 0), "libx264", Path::new("i"), 0.0));
        assert!(a.contains("-vf scale=trunc(iw/2)*2:trunc(ih/2)*2 ") && a.contains("-g 8"), "{a}");
        let a = words(live_args(&probe(1920, 1080, 60.0, 0), "h264_nvenc", Path::new("i"), 1.0));
        assert!(a.contains("-c:v h264_nvenc -preset p1 -tune ll") && !a.contains("libx264"), "{a}");
    }

    #[test]
    fn encoder_choice() {
        let hw = vec!["h264_nvenc".to_string(), "hevc_nvenc".to_string()];
        assert_eq!(live_encoders(&hw, true), ["h264_nvenc", "libx264"]);
        assert_eq!(live_encoders(&hw, false), ["libx264"]);
        assert_eq!(live_encoders(&[], true), ["libx264"]);
    }
}
