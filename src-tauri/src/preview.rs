//! Preview proxies: when the webview is unlikely to play a file (or it failed to), a playable MP4
//! is made in the cache. H.264 is remuxed (about a second); everything else gets a fast 720p
//! transcode. Proxies always start at timestamp 0, and export times are relative to the source's
//! start, so a time on the proxy's timeline is the same time for an export of the original.

use serde::Serialize;
use std::ffi::OsString;
use std::path::Path;

use crate::osargs;
use crate::probe::Probe;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ProxyMode {
    Remux,
    Transcode,
}

/// Whether the webview on `os` should play this file as is. Conservative: a wrong "yes" only
/// costs a failed load (the frontend then asks for a proxy), a wrong "no" costs a remux.
pub fn direct_playable(p: &Probe, ext: &str, os: &str) -> bool {
    let Some(v) = &p.video else { return false };
    // Players disagree on how a non-zero start is shown; a proxy starts at 0.
    if p.start_time.abs() > 0.05 {
        return false;
    }
    let ext = ext.to_ascii_lowercase();
    let mp4ish = p.is_format("mp4") || p.is_format("mov");
    let webm = p.is_format("webm") && ext == "webm";
    let mkv = p.is_format("matroska") && !webm;
    let container_ok = mp4ish || (webm && os != "macos") || (mkv && os == "linux");
    let eight_bit = matches!(v.pix_fmt.as_str(), "yuv420p" | "yuvj420p" | "nv12" | "");
    let video_ok = match v.codec.as_str() {
        "h264" => eight_bit,
        "hevc" => os == "macos" || os == "linux",
        "vp8" | "vp9" => os != "macos",
        "av1" => os == "windows",
        _ => false,
    };
    let audio_ok = p.audio.first().is_none_or(|a| match a.codec.as_str() {
        "aac" | "mp3" => true,
        "opus" | "vorbis" | "flac" => os != "macos" || (mp4ish && a.codec == "flac"),
        _ => false,
    });
    container_ok && video_ok && audio_ok
}

/// Remux when the video stream can go into MP4 as is, else transcode.
pub fn proxy_mode(p: &Probe, force_transcode: bool) -> ProxyMode {
    let remuxable = p.video.as_ref().is_some_and(|v| v.codec == "h264" && matches!(v.pix_fmt.as_str(), "yuv420p" | "yuvj420p" | ""));
    if remuxable && !force_transcode {
        ProxyMode::Remux
    } else {
        ProxyMode::Transcode
    }
}

/// ffmpeg args making the proxy (with `-progress pipe:1`).
pub fn proxy_args(p: &Probe, mode: ProxyMode, input: &Path, output: &Path) -> Vec<OsString> {
    let mut a = osargs!["-hide_banner", "-nostdin", "-y", "-v", "error", "-progress", "pipe:1", "-nostats", "-i", input];
    a.extend(osargs!["-map", "0:v:0", "-map", "0:a:0?", "-sn", "-dn"]);
    let audio_copy = p.audio.first().is_some_and(|t| matches!(t.codec.as_str(), "aac" | "mp3"));
    match mode {
        ProxyMode::Remux => a.extend(osargs!["-c:v", "copy"]),
        ProxyMode::Transcode => {
            if let Some(v) = &p.video {
                let (w, h) = v.display_size();
                if w.min(h) > 720 {
                    a.extend(osargs!["-vf", if w >= h { "scale=-2:720" } else { "scale=720:-2" }]);
                } else if w % 2 == 1 || h % 2 == 1 {
                    a.extend(osargs!["-vf", "scale=trunc(iw/2)*2:trunc(ih/2)*2"]);
                }
            }
            // Short GOP: the proxy exists for scrubbing.
            a.extend(osargs!["-c:v", "libx264", "-preset", "veryfast", "-crf", "23", "-pix_fmt", "yuv420p", "-g", "30"]);
        }
    }
    if audio_copy && mode == ProxyMode::Remux {
        a.extend(osargs!["-c:a", "copy"]);
    } else {
        a.extend(osargs!["-c:a", "aac", "-b:a", "160k", "-ac", "2"]);
    }
    a.extend(osargs!["-movflags", "+faststart", "-f", "mp4", output]);
    a
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::probe::{AudioTrack, VideoInfo};

    fn probe(format: &str, vcodec: &str, pix: &str, acodec: Option<&str>, start: f64) -> Probe {
        Probe {
            duration: 10.0,
            start_time: start,
            format: format.into(),
            size: 1,
            bitrate: None,
            video: Some(VideoInfo { codec: vcodec.into(), width: 1920, height: 1080, fps: 60.0, pix_fmt: pix.into(), rotation: 0, bitrate: None }),
            audio: acodec.map(|c| vec![AudioTrack { codec: c.into(), channels: 2, sample_rate: 48000, bitrate: None, title: None }]).unwrap_or_default(),
        }
    }
    const MP4: &str = "mov,mp4,m4a,3gp,3g2,mj2";
    const MKV: &str = "matroska,webm";

    #[test]
    fn playability_rules() {
        let all = ["windows", "macos", "linux"];
        for os in all {
            assert!(direct_playable(&probe(MP4, "h264", "yuv420p", Some("aac"), 0.0), "mp4", os));
            assert!(!direct_playable(&probe(MP4, "h264", "yuv420p", Some("aac"), 1.4), "mp4", os), "offset start");
            assert!(!direct_playable(&probe(MP4, "h264", "yuv420p10le", Some("aac"), 0.0), "mp4", os), "10-bit");
            assert!(!direct_playable(&probe("mpegts", "h264", "yuv420p", Some("aac"), 0.0), "ts", os));
            assert!(!direct_playable(&probe(MP4, "prores", "yuv422p10le", Some("pcm_s16le"), 0.0), "mov", os));
        }
        // OBS MKV: only GStreamer plays Matroska as is.
        let obs = probe(MKV, "h264", "yuv420p", Some("aac"), 0.0);
        assert_eq!(all.map(|os| direct_playable(&obs, "mkv", os)), [false, false, true]);
        let hevc = probe(MP4, "hevc", "yuv420p", Some("aac"), 0.0);
        assert_eq!(all.map(|os| direct_playable(&hevc, "mp4", os)), [false, true, true]);
        let webm = probe(MKV, "vp9", "yuv420p", Some("opus"), 0.0);
        assert_eq!(all.map(|os| direct_playable(&webm, "webm", os)), [true, false, true]);
    }

    #[test]
    fn proxy_modes_and_args() {
        let obs = probe(MKV, "h264", "yuv420p", Some("aac"), 0.0);
        assert_eq!(proxy_mode(&obs, false), ProxyMode::Remux);
        assert_eq!(proxy_mode(&obs, true), ProxyMode::Transcode);
        assert_eq!(proxy_mode(&probe(MKV, "hevc", "yuv420p10le", None, 0.0), false), ProxyMode::Transcode);
        let w = |a: Vec<OsString>| a.iter().map(|x| x.to_string_lossy().into_owned()).collect::<Vec<_>>().join(" ");
        assert_eq!(
            w(proxy_args(&obs, ProxyMode::Remux, Path::new("/v/a b.mkv"), Path::new("/c/p.mp4.part"))),
            "-hide_banner -nostdin -y -v error -progress pipe:1 -nostats -i /v/a b.mkv -map 0:v:0 -map 0:a:0? -sn -dn -c:v copy -c:a copy -movflags +faststart -f mp4 /c/p.mp4.part"
        );
        let opus = probe(MKV, "h264", "yuv420p", Some("opus"), 0.0);
        assert!(w(proxy_args(&opus, ProxyMode::Remux, Path::new("i"), Path::new("o"))).contains("-c:v copy -c:a aac -b:a 160k -ac 2"));
        let t = w(proxy_args(&probe(MKV, "hevc", "yuv420p10le", None, 0.0), ProxyMode::Transcode, Path::new("i"), Path::new("o")));
        assert!(t.contains("-vf scale=-2:720 -c:v libx264 -preset veryfast -crf 23 -pix_fmt yuv420p -g 30"), "{t}");
    }
}
