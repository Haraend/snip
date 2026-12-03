//! `ffprobe` JSON -> the media facts the planner, the proxy logic and the UI need.

use serde::Serialize;
use serde_json::Value;
use std::path::Path;
use std::time::Duration;

use crate::proc::command;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct VideoInfo {
    pub codec: String,
    /// Coded size, before rotation.
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub pix_fmt: String,
    /// Degrees, normalised to 0/90/180/270.
    pub rotation: u32,
    pub bitrate: Option<u64>,
}

impl VideoInfo {
    /// Size as displayed (ffmpeg auto-rotates, so filters see this).
    pub fn display_size(&self) -> (u32, u32) {
        if self.rotation % 180 == 90 {
            (self.height, self.width)
        } else {
            (self.width, self.height)
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AudioTrack {
    pub codec: String,
    pub channels: u32,
    pub sample_rate: u32,
    pub bitrate: Option<u64>,
    /// Track title (OBS writes the track names here), else the language tag.
    pub title: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Probe {
    /// Seconds; 0 when unknown.
    pub duration: f64,
    /// Timestamp of the first packet. Input `-ss` is relative to this.
    pub start_time: f64,
    /// ffprobe `format_name`, e.g. "mov,mp4,m4a,3gp,3g2,mj2" or "matroska,webm".
    pub format: String,
    pub size: u64,
    pub bitrate: Option<u64>,
    pub video: Option<VideoInfo>,
    pub audio: Vec<AudioTrack>,
}

impl Probe {
    pub fn is_format(&self, name: &str) -> bool {
        self.format.split(',').any(|f| f == name)
    }
}

/// Numbers in ffprobe JSON come as strings ("5.000000") or numbers.
fn num(v: &Value) -> Option<f64> {
    match v {
        Value::String(s) => s.trim().parse().ok(),
        Value::Number(n) => n.as_f64(),
        _ => None,
    }
    .filter(|x: &f64| x.is_finite())
}

fn uint(v: &Value) -> Option<u64> {
    num(v).filter(|x| *x >= 0.0).map(|x| x as u64)
}

/// "30000/1001" -> 29.97; "0/0" -> None.
fn rate(v: &Value) -> Option<f64> {
    let s = v.as_str()?;
    let (a, b) = s.split_once('/')?;
    let (a, b): (f64, f64) = (a.parse().ok()?, b.parse().ok()?);
    (a > 0.0 && b > 0.0).then(|| a / b)
}

fn rotation(s: &Value) -> u32 {
    let from_side = s["side_data_list"].as_array().and_then(|l| l.iter().find_map(|d| num(&d["rotation"])));
    let deg = from_side.or_else(|| num(&s["tags"]["rotate"])).unwrap_or(0.0);
    (deg.round() as i64).rem_euclid(360) as u32 / 90 * 90
}

fn tag(s: &Value, key: &str) -> Option<String> {
    let tags = s["tags"].as_object()?;
    tags.iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .and_then(|(_, v)| v.as_str())
        .map(str::trim)
        .filter(|v| !v.is_empty() && *v != "und")
        .map(str::to_string)
}

pub fn parse(json: &str) -> Result<Probe, String> {
    let raw: Value = serde_json::from_str(json).map_err(|e| format!("Unreadable ffprobe output: {e}"))?;
    let empty = Vec::new();
    let streams = raw["streams"].as_array().unwrap_or(&empty);
    let is_type = |s: &&Value, t: &str| s["codec_type"].as_str() == Some(t);

    let video = streams
        .iter()
        .filter(|s| is_type(s, "video"))
        // Cover art in audio files is a "video" stream; it is not the content.
        .find(|s| s["disposition"]["attached_pic"].as_i64() != Some(1))
        .and_then(|s| {
            // Some muxers report avg_frame_rate as a huge number for VFR captures; r_frame_rate is the
            // container's base rate. Prefer avg when it is sane.
            let avg = rate(&s["avg_frame_rate"]).filter(|f| *f <= 240.0);
            Some(VideoInfo {
                codec: s["codec_name"].as_str().unwrap_or("unknown").to_string(),
                width: uint(&s["width"])? as u32,
                height: uint(&s["height"])? as u32,
                fps: avg.or_else(|| rate(&s["r_frame_rate"]).filter(|f| *f <= 240.0)).unwrap_or(30.0),
                pix_fmt: s["pix_fmt"].as_str().unwrap_or("").to_string(),
                rotation: rotation(s),
                bitrate: uint(&s["bit_rate"]),
            })
        });

    let audio: Vec<AudioTrack> = streams
        .iter()
        .filter(|s| is_type(s, "audio"))
        .map(|s| AudioTrack {
            codec: s["codec_name"].as_str().unwrap_or("unknown").to_string(),
            channels: uint(&s["channels"]).unwrap_or(2) as u32,
            sample_rate: uint(&s["sample_rate"]).unwrap_or(0) as u32,
            bitrate: uint(&s["bit_rate"]),
            title: tag(s, "title").or_else(|| tag(s, "handler_name").filter(|h| !h.ends_with("Handler"))).or_else(|| tag(s, "language")),
        })
        .collect();

    let f = &raw["format"];
    let duration = num(&f["duration"])
        .or_else(|| streams.iter().filter_map(|s| num(&s["duration"])).reduce(f64::max))
        .unwrap_or(0.0)
        .max(0.0);
    if video.is_none() && audio.is_empty() {
        return Err("No audio or video stream found".into());
    }
    Ok(Probe {
        duration,
        start_time: num(&f["start_time"]).unwrap_or(0.0),
        format: f["format_name"].as_str().unwrap_or("").to_string(),
        size: uint(&f["size"]).unwrap_or(0),
        bitrate: uint(&f["bit_rate"]),
        video,
        audio,
    })
}

pub async fn probe(ffprobe: &Path, input: &Path) -> Result<Probe, String> {
    let fut = command(ffprobe)
        .args(["-v", "error", "-print_format", "json", "-show_format", "-show_streams"])
        .arg(input)
        .output();
    let out = tokio::time::timeout(Duration::from_secs(60), fut)
        .await
        .map_err(|_| "ffprobe timed out".to_string())?
        .map_err(|e| format!("Could not run ffprobe: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let msg = err.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
        return Err(if msg.is_empty() { "Not a media file".into() } else { msg.to_string() });
    }
    let mut p = parse(&String::from_utf8_lossy(&out.stdout))?;
    if p.size == 0 {
        p.size = std::fs::metadata(input).map(|m| m.len()).unwrap_or(0);
    }
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn video_fixture() {
        let p = parse(include_str!("fixtures/h264_720p.json")).unwrap();
        assert!(p.is_format("mp4") && p.is_format("mov") && !p.is_format("matroska"));
        assert!((p.duration - 5.0).abs() < 0.1);
        assert_eq!(p.start_time, 0.0);
        let v = p.video.unwrap();
        assert_eq!((v.codec.as_str(), v.width, v.height, v.rotation), ("h264", 1280, 720, 0));
        assert!((v.fps - 30.0).abs() < 0.01);
        assert_eq!(v.pix_fmt, "yuv420p");
        assert_eq!(p.audio.len(), 1);
        assert_eq!((p.audio[0].codec.as_str(), p.audio[0].channels, p.audio[0].sample_rate), ("aac", 1, 48000));
        assert!(p.size > 0);
    }

    #[test]
    fn obs_style_mkv_with_two_named_tracks_and_offset() {
        let p = parse(include_str!("fixtures/obs_two_tracks.json")).unwrap();
        assert!(p.is_format("matroska"));
        assert_eq!(p.start_time, 1.5);
        let v = p.video.unwrap();
        assert_eq!((v.codec.as_str(), v.width, v.height), ("h264", 640, 360));
        assert!((v.fps - 60.0).abs() < 0.01);
        let titles: Vec<_> = p.audio.iter().map(|a| a.title.as_deref()).collect();
        assert_eq!(titles, [Some("Game"), Some("Mic")]);
    }

    #[test]
    fn audio_only_fixture() {
        let p = parse(include_str!("fixtures/mp3.json")).unwrap();
        assert!(p.video.is_none());
        assert_eq!(p.audio[0].codec, "mp3");
        assert!(p.is_format("mp3"));
        assert_eq!(p.bitrate, Some(65054));
    }

    #[test]
    fn rotated_phone_clip_with_cover_and_missing_fields() {
        let json = r#"{"streams":[
          {"codec_type":"video","codec_name":"mjpeg","width":600,"height":600,"disposition":{"attached_pic":1}},
          {"codec_type":"video","codec_name":"hevc","width":1920,"height":1080,"r_frame_rate":"30000/1001",
           "avg_frame_rate":"0/0","side_data_list":[{"side_data_type":"Display Matrix","rotation":-90}]},
          {"codec_type":"audio","codec_name":"aac","duration":"12.5","tags":{"language":"eng"}}],
          "format":{"format_name":"mov,mp4,m4a,3gp,3g2,mj2"}}"#;
        let p = parse(json).unwrap();
        let v = p.video.unwrap();
        assert_eq!(v.codec, "hevc");
        assert_eq!(v.rotation, 270);
        assert_eq!(v.display_size(), (1080, 1920));
        assert!((v.fps - 29.97).abs() < 0.01);
        assert_eq!(p.duration, 12.5);
        assert_eq!(p.audio[0].channels, 2);
        assert_eq!(p.audio[0].title.as_deref(), Some("eng"));
        assert_eq!(p.size, 0);
    }

    #[test]
    fn vfr_rate_garbage_and_legacy_rotate() {
        let json = r#"{"streams":[{"codec_type":"video","codec_name":"h264","width":640,"height":480,
            "avg_frame_rate":"90000/1","r_frame_rate":"60/1","tags":{"rotate":"90"}}],"format":{}}"#;
        let v = parse(json).unwrap().video.unwrap();
        assert_eq!(v.rotation, 90);
        assert_eq!(v.fps, 60.0);
        assert!(parse("{}").is_err());
        assert!(parse("not json").is_err());
    }
}
