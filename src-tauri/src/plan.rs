//! Pure export planner: (probe, selection, options, capabilities) -> ffmpeg argv + a summary for the UI.
//! No I/O. Adapted from morph's planner (size budget, ladder, argv building).

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::probe::Probe;

// ---------- options ----------

#[derive(Debug, Serialize)]
pub struct SizePreset {
    /// MB = 10^6 bytes, which is how Discord counts.
    pub mb: f64,
    pub note: &'static str,
}

/// Size presets offered in the UI. The only place these live, because Discord changes its upload
/// limits; the frontend reads this list. The first one is the default goal.
pub const SIZE_PRESETS: &[SizePreset] = &[
    SizePreset { mb: 10.0, note: "Discord's upload limit for free accounts" },
    SizePreset { mb: 50.0, note: "Discord's upload limit with Nitro Basic" },
    SizePreset { mb: 500.0, note: "Discord's upload limit with Nitro" },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    High,
    #[default]
    Medium,
    Low,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Goal {
    /// Fit under this many MB (10^6 bytes).
    Size { mb: f64 },
    /// Constant quality.
    Quality { level: Level },
    /// Stream copy; cuts snap to keyframes.
    Copy,
}

impl Default for Goal {
    fn default() -> Self {
        Goal::Size { mb: SIZE_PRESETS[0].mb }
    }
}

/// Resolution (short side) or frame-rate choice: "auto", "source" or a number.
#[derive(Debug, Clone, Copy, PartialEq, Default, Deserialize, Serialize)]
#[serde(try_from = "String", into = "String")]
pub enum Pick {
    #[default]
    Auto,
    Source,
    Value(u32),
}

impl TryFrom<String> for Pick {
    type Error = String;
    fn try_from(s: String) -> Result<Self, String> {
        match s.as_str() {
            "auto" => Ok(Pick::Auto),
            "source" => Ok(Pick::Source),
            n => n.parse().ok().filter(|v| *v > 0).map(Pick::Value).ok_or_else(|| format!("Invalid choice \"{s}\"")),
        }
    }
}

impl From<Pick> for String {
    fn from(p: Pick) -> String {
        match p {
            Pick::Auto => "auto".into(),
            Pick::Source => "source".into(),
            Pick::Value(v) => v.to_string(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Format {
    #[default]
    Mp4H264,
    Mp4H265,
    Mp4Av1,
    WebmVp9,
    Gif,
    Mp3,
    M4a,
}

pub const ALL_FORMATS: [Format; 7] =
    [Format::Mp4H264, Format::Mp4H265, Format::Mp4Av1, Format::WebmVp9, Format::Gif, Format::Mp3, Format::M4a];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, Default)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum AudioSel {
    /// All tracks mixed into one (a single track is kept as is).
    #[default]
    Mix,
    Mute,
    /// One track, 0-based among the audio streams.
    Track { index: usize },
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ExportOptions {
    /// Selection in seconds, relative to the start of the file (what input `-ss` means).
    pub start: f64,
    pub end: f64,
    pub goal: Goal,
    pub resolution: Pick,
    pub fps: Pick,
    pub format: Format,
    pub audio: AudioSel,
    /// Use a verified hardware encoder when one exists.
    pub gpu: bool,
    /// Internal: GIF size-goal retries step the size down.
    #[serde(skip)]
    pub gif_step: u32,
}

impl Default for ExportOptions {
    fn default() -> Self {
        ExportOptions {
            start: 0.0,
            end: 0.0,
            goal: Goal::default(),
            resolution: Pick::Auto,
            fps: Pick::Auto,
            format: Format::Mp4H264,
            audio: AudioSel::Mix,
            gpu: true,
            gif_step: 0,
        }
    }
}

/// What this ffmpeg build can do.
#[derive(Debug, Clone, Default)]
pub struct Caps {
    pub encoders: BTreeSet<String>,
    /// Hardware encoders whose test encode succeeded.
    pub hw: Vec<String>,
}

impl Caps {
    pub fn has(&self, e: &str) -> bool {
        self.encoders.contains(e)
    }
}

// ---------- codecs and encoders ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Codec {
    H264,
    H265,
    Av1,
    Vp9,
}

impl Codec {
    fn software(self) -> &'static str {
        match self {
            Codec::H264 => "libx264",
            Codec::H265 => "libx265",
            Codec::Av1 => "libsvtav1",
            Codec::Vp9 => "libvpx-vp9",
        }
    }
    fn hardware(self) -> &'static [&'static str] {
        match self {
            Codec::H264 => &["h264_nvenc", "h264_amf", "h264_qsv", "h264_videotoolbox"],
            Codec::H265 => &["hevc_nvenc", "hevc_amf", "hevc_qsv", "hevc_videotoolbox"],
            _ => &[],
        }
    }
    fn label(self) -> &'static str {
        match self {
            Codec::H264 => "H.264",
            Codec::H265 => "H.265",
            Codec::Av1 => "AV1",
            Codec::Vp9 => "VP9",
        }
    }
    /// Below this bits-per-pixel the codec falls apart; Auto steps down the ladder.
    fn min_bpp(self) -> f64 {
        match self {
            Codec::H264 => 0.05,
            Codec::H265 | Codec::Vp9 => 0.035,
            Codec::Av1 => 0.028,
        }
    }
    /// Rough bits-per-pixel at each quality level, for size estimates only.
    fn quality_bpp(self, l: Level) -> f64 {
        let base = [0.10, 0.065, 0.04][l as usize];
        base * match self {
            Codec::H264 => 1.0,
            Codec::H265 | Codec::Vp9 => 0.65,
            Codec::Av1 => 0.5,
        }
    }
}

fn format_codec(f: Format) -> Option<Codec> {
    match f {
        Format::Mp4H264 => Some(Codec::H264),
        Format::Mp4H265 => Some(Codec::H265),
        Format::Mp4Av1 => Some(Codec::Av1),
        Format::WebmVp9 => Some(Codec::Vp9),
        _ => None,
    }
}

/// All hardware encoder names worth a test encode.
pub fn hardware_candidates() -> Vec<&'static str> {
    [Codec::H264, Codec::H265].iter().flat_map(|c| c.hardware().iter().copied()).collect()
}

pub fn encoder_label(enc: &str) -> &'static str {
    match enc.rsplit('_').next() {
        Some("nvenc") => "NVIDIA",
        Some("amf") => "AMD",
        Some("qsv") => "Intel Quick Sync",
        Some("videotoolbox") => "VideoToolbox",
        _ => "CPU",
    }
}

fn is_hw(enc: &str) -> bool {
    encoder_label(enc) != "CPU"
}

/// Encoder for `codec`: a verified hardware one when allowed, else software.
fn pick_encoder(codec: Codec, gpu: bool, caps: &Caps) -> Option<String> {
    if gpu {
        if let Some(hw) = codec.hardware().iter().find(|h| caps.hw.iter().any(|x| x == *h)) {
            return Some(hw.to_string());
        }
    }
    caps.has(codec.software()).then(|| codec.software().to_string())
}

/// Why a format can't be used with this ffmpeg build, if it can't.
pub fn format_unavailable(f: Format, caps: &Caps) -> Option<String> {
    let need: &[(&str, &str)] = match f {
        Format::Mp4H264 => &[("libx264", "x264")],
        Format::Mp4H265 => &[("libx265", "x265")],
        Format::Mp4Av1 => &[("libsvtav1", "SVT-AV1")],
        Format::WebmVp9 => &[("libvpx-vp9", "libvpx VP9"), ("libopus", "Opus")],
        Format::Gif => &[("gif", "GIF")],
        Format::Mp3 => &[("libmp3lame", "LAME MP3")],
        Format::M4a => &[("aac", "AAC")],
    };
    need.iter()
        .find(|(e, _)| !caps.has(e) && !(f == Format::Mp4H264 && *e == "libx264" && caps.hw.iter().any(|h| h.starts_with("h264_"))))
        .map(|(e, name)| format!("This ffmpeg build has no {name} encoder ({e})"))
}

fn encoder_base(enc: &str) -> Vec<String> {
    let mut v = s(&["-c:v", enc]);
    v.extend(s(match enc {
        "libx264" => &["-preset", "medium", "-pix_fmt", "yuv420p"],
        "libx265" => &["-preset", "fast", "-pix_fmt", "yuv420p", "-tag:v", "hvc1"],
        "libsvtav1" => &["-preset", "8", "-pix_fmt", "yuv420p"],
        "libvpx-vp9" => &["-deadline", "good", "-cpu-used", "4", "-row-mt", "1", "-pix_fmt", "yuv420p"],
        e if e.ends_with("_nvenc") => &["-preset", "p5", "-pix_fmt", "yuv420p"],
        e if e.ends_with("_amf") => &["-quality", "balanced", "-pix_fmt", "yuv420p"],
        e if e.ends_with("_qsv") => &["-preset", "medium", "-pix_fmt", "nv12"],
        e if e.ends_with("_videotoolbox") => &["-allow_sw", "1", "-pix_fmt", "yuv420p"],
        _ => &[],
    }));
    if enc.starts_with("hevc_") {
        v.extend(s(&["-tag:v", "hvc1"]));
    }
    v
}

/// Bitrate-targeted rate control for `enc`.
fn bitrate_args(enc: &str, bps: u64) -> Vec<String> {
    let k = |x: f64| format!("{}k", (x / 1000.0).round() as u64);
    let b = bps as f64;
    match enc {
        e if e.ends_with("_nvenc") => vec!["-rc".into(), "vbr".into(), "-b:v".into(), k(b), "-maxrate".into(), k(b * 1.5), "-bufsize".into(), k(b * 2.0)],
        e if e.ends_with("_amf") => vec!["-rc".into(), "vbr_peak".into(), "-b:v".into(), k(b), "-maxrate".into(), k(b * 1.5), "-bufsize".into(), k(b * 2.0)],
        e if e.ends_with("_qsv") => vec!["-b:v".into(), k(b), "-maxrate".into(), k(b * 1.5), "-bufsize".into(), k(b * 2.0)],
        _ => vec!["-b:v".into(), k(b)],
    }
}

/// Constant-quality rate control; None when the encoder has no reliable CQ mode.
fn quality_args(enc: &str, l: Level) -> Option<Vec<String>> {
    let i = l as usize;
    let q = |v: [u32; 3]| v[i].to_string();
    Some(match enc {
        "libx264" => vec!["-crf".into(), q([20, 23, 28])],
        "libx265" => vec!["-crf".into(), q([22, 26, 30])],
        "libsvtav1" => vec!["-crf".into(), q([28, 35, 42])],
        "libvpx-vp9" => vec!["-crf".into(), q([28, 33, 38]), "-b:v".into(), "0".into()],
        e if e.ends_with("_nvenc") => vec!["-rc".into(), "vbr".into(), "-cq".into(), q([19, 23, 28]), "-b:v".into(), "0".into()],
        e if e.ends_with("_amf") => {
            let n = q([20, 24, 29]);
            vec!["-rc".into(), "cqp".into(), "-qp_i".into(), n.clone(), "-qp_p".into(), n.clone(), "-qp_b".into(), n]
        }
        e if e.ends_with("_qsv") => vec!["-global_quality".into(), q([20, 24, 29])],
        _ => return None,
    })
}

/// Args for a hardware test encode, using the same rate-control flags as a real export.
pub fn hw_test_args(enc: &str) -> Vec<OsString> {
    let mut a = s(&["-hide_banner", "-nostdin", "-v", "error", "-f", "lavfi", "-i", "testsrc2=size=320x240:rate=30", "-t", "0.5"]);
    a.extend(encoder_base(enc));
    a.extend(bitrate_args(enc, 1_000_000));
    a.extend(s(&["-f", "null", "-"]));
    a.into_iter().map(OsString::from).collect()
}

// ---------- size maths ----------

/// Fraction of the target the encoder aims for (container overhead, rate-control slack).
pub const SAFETY: f64 = 0.96;
const MIN_VIDEO_BPS: f64 = 64_000.0;
const MAX_VIDEO_BPS: f64 = 80_000_000.0;

pub fn audio_bps_for(total_bps: f64) -> u64 {
    match total_bps {
        t if t >= 1_000_000.0 => 128_000,
        t if t >= 400_000.0 => 96_000,
        t if t >= 200_000.0 => 64_000,
        _ => 32_000,
    }
}

/// Scaled display size for a short-side target, keeping the aspect (even numbers).
pub fn scaled((w, h): (u32, u32), short: u32) -> (u32, u32) {
    let even = |x: f64| ((x / 2.0).round() as u32).max(1) * 2;
    if w >= h {
        (even(w as f64 * short as f64 / h as f64), even(short as f64))
    } else {
        (even(short as f64), even(h as f64 * short as f64 / w as f64))
    }
}

fn fmt_time(x: f64) -> String {
    let t = x.max(0.0).round() as u64;
    format!("{}:{:02}", t / 60, t % 60)
}

/// (video bps, audio bps) for `target_bytes` over `length` seconds.
pub fn split_budget(target_bytes: u64, length: f64, has_audio: bool) -> Result<(f64, u64), String> {
    if length <= 0.0 {
        return Err("Select a range first".into());
    }
    let total = target_bytes as f64 * 8.0 * SAFETY / length;
    let audio = if has_audio { audio_bps_for(total) } else { 0 };
    let video = total - audio as f64;
    if video < MIN_VIDEO_BPS {
        let need = (MIN_VIDEO_BPS + audio as f64) * length / 8.0 / SAFETY / 1e6;
        return Err(format!("{} MB is too small for {} of video; it needs at least {:.1} MB", fmt_mb(target_bytes as f64 / 1e6), fmt_time(length), need));
    }
    Ok((video, audio))
}

/// Resolution/frame-rate steps tried in order: (short side, fps). Never above the source.
pub fn ladder(src_short: u32, src_fps: f64, res: Pick, fps: Pick) -> Vec<(u32, f64)> {
    let tiers: [(u32, f64); 7] = [(src_short, 60.0), (1440, 60.0), (1080, 60.0), (720, 60.0), (720, 30.0), (480, 30.0), (360, 30.0)];
    let fix_short = match res {
        Pick::Auto => None,
        Pick::Source => Some(src_short),
        Pick::Value(v) => Some(v.min(src_short)),
    };
    let fix_fps = match fps {
        Pick::Auto => None,
        Pick::Source => Some(src_fps),
        Pick::Value(v) => Some((v as f64).min(src_fps)),
    };
    let mut out: Vec<(u32, f64)> = Vec::new();
    for (sh, f) in tiers {
        let t = (fix_short.unwrap_or(sh.min(src_short)), fix_fps.unwrap_or(f.min(src_fps)));
        if !out.contains(&t) {
            out.push(t);
        }
    }
    out
}

fn bpp(bps: f64, (w, h): (u32, u32), fps: f64) -> f64 {
    bps / (w as f64 * h as f64 * fps.max(1.0))
}

// ---------- plan ----------

/// What the export will do, for the UI before running.
#[derive(Debug, Clone, Serialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub action: String,
    pub encoder: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub fps: Option<f64>,
    pub video_kbps: Option<u32>,
    pub audio_kbps: Option<u32>,
    pub length: f64,
    /// Expected output size; for quality goals a rough estimate.
    pub estimated_bytes: Option<u64>,
    pub estimate_exact: bool,
    /// Stream-copying the selection would already fit the size goal.
    pub copy_fits: bool,
    pub copy_bytes: Option<u64>,
}

#[derive(Debug, Clone, PartialEq)]
enum Rate {
    None,
    Bitrate(u64),
    Fixed(Vec<String>),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum TwoPass {
    No,
    /// ffmpeg's `-pass`/`-passlogfile` (x264, VP9).
    Ffmpeg,
    /// x265's own stats file via `-x265-params`.
    X265,
}

/// Relative names inside the job's working directory (ffmpeg runs with it as cwd, which keeps
/// drive letters and colons out of option strings such as `-x265-params`).
pub const PASSLOG: &str = "snip-pass";
const X265_STATS: &str = "snip-x265.log";

#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub ext: &'static str,
    pub length: f64,
    pub summary: Summary,
    /// Size goal: the byte limit the result must respect.
    pub target_bytes: Option<u64>,
    /// Video encoder in use (None for copy / audio-only / GIF).
    pub encoder: Option<String>,
    start: f64,
    video_graph: Option<String>,
    audio_graph: Option<String>,
    vmap: Option<String>,
    amap: Option<String>,
    video: Vec<String>,
    rate: Rate,
    audio: Vec<String>,
    muxer: Vec<String>,
    two_pass: TwoPass,
}

fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}

fn fmt_mb(mb: f64) -> String {
    let t = format!("{mb:.2}");
    t.trim_end_matches('0').trim_end_matches('.').to_string()
}

impl Plan {
    pub fn is_hardware(&self) -> bool {
        self.encoder.as_deref().is_some_and(is_hw)
    }

    pub fn video_bps(&self) -> Option<u64> {
        match self.rate {
            Rate::Bitrate(b) => Some(b),
            _ => None,
        }
    }

    pub fn audio_bps(&self) -> u64 {
        self.summary.audio_kbps.map(|k| k as u64 * 1000).unwrap_or(0)
    }

    /// The same plan at a different video bitrate (size-goal retries).
    pub fn with_video_bps(&self, bps: u64) -> Plan {
        let mut p = self.clone();
        p.rate = Rate::Bitrate(bps);
        p.summary.video_kbps = Some((bps / 1000) as u32);
        p
    }

    pub fn passes(&self) -> usize {
        if self.two_pass == TwoPass::No { 1 } else { 2 }
    }

    /// One argv per ffmpeg invocation (two for two-pass). Run with the job's work dir as cwd.
    pub fn argv(&self, input: &Path, output: &Path) -> Vec<Vec<OsString>> {
        let head = || {
            let mut a: Vec<OsString> = s(&["-hide_banner", "-nostdin", "-y", "-v", "error", "-progress", "pipe:1", "-nostats"])
                .into_iter()
                .map(OsString::from)
                .collect();
            if self.start > 0.0005 {
                a.extend(["-ss".into(), format!("{:.3}", self.start).into()]);
            }
            a.extend(["-i".into(), input.as_os_str().to_owned()]);
            a.extend(["-t".into(), format!("{:.3}", self.length).into()]);
            a
        };
        let push = |a: &mut Vec<OsString>, v: &[String]| a.extend(v.iter().map(OsString::from));
        let graph = |with_audio: bool| {
            let parts: Vec<&str> =
                [self.video_graph.as_deref(), if with_audio { self.audio_graph.as_deref() } else { None }].into_iter().flatten().collect();
            (!parts.is_empty()).then(|| parts.join(";"))
        };
        let video = |pass: Option<u8>| {
            let mut v = self.video.clone();
            match &self.rate {
                Rate::Bitrate(b) => v.extend(bitrate_args(self.encoder.as_deref().unwrap_or(""), *b)),
                Rate::Fixed(f) => v.extend(f.iter().cloned()),
                Rate::None => {}
            }
            match (self.two_pass, pass) {
                (TwoPass::Ffmpeg, Some(n)) => v.extend(["-pass".into(), n.to_string(), "-passlogfile".into(), PASSLOG.into()]),
                (TwoPass::X265, Some(n)) => v.extend(["-x265-params".into(), format!("log-level=error:pass={n}:stats={X265_STATS}")]),
                _ => {
                    if self.encoder.as_deref() == Some("libx265") {
                        v.extend(s(&["-x265-params", "log-level=error"]));
                    }
                }
            }
            v
        };

        let mut runs = Vec::new();
        let two = self.two_pass != TwoPass::No;
        if two {
            let mut p1 = head();
            if let Some(g) = graph(false) {
                push(&mut p1, &["-filter_complex".into(), g]);
            }
            if let Some(m) = &self.vmap {
                push(&mut p1, &["-map".into(), m.clone()]);
            }
            push(&mut p1, &video(Some(1)));
            push(&mut p1, &s(&["-an", "-f", "null", "-"]));
            runs.push(p1);
        }
        let mut a = head();
        if let Some(g) = graph(true) {
            push(&mut a, &["-filter_complex".into(), g]);
        }
        for m in [&self.vmap, &self.amap].into_iter().flatten() {
            push(&mut a, &["-map".into(), m.clone()]);
        }
        push(&mut a, &video(two.then_some(2)));
        push(&mut a, &self.audio);
        push(&mut a, &self.muxer);
        a.push(output.as_os_str().to_owned());
        runs.push(a);
        runs
    }
}

/// Audio streams mapped for the selection: (map, filter graph, max channels).
fn audio_mapping(p: &Probe, sel: AudioSel) -> Result<Option<(String, Option<String>, u32)>, String> {
    let n = p.audio.len();
    match sel {
        AudioSel::Mute => Ok(None),
        _ if n == 0 => Ok(None),
        AudioSel::Track { index } => {
            let t = p.audio.get(index).ok_or_else(|| format!("Audio track {} does not exist", index + 1))?;
            Ok(Some((format!("0:a:{index}"), None, t.channels)))
        }
        AudioSel::Mix if n == 1 => Ok(Some(("0:a:0".into(), None, p.audio[0].channels))),
        AudioSel::Mix => {
            let inputs: String = (0..n).map(|i| format!("[0:a:{i}]")).collect();
            let g = format!("{inputs}amix=inputs={n}:duration=longest:normalize=0[a]");
            Ok(Some(("[a]".into(), Some(g), p.audio.iter().map(|a| a.channels).max().unwrap_or(2))))
        }
    }
}

fn audio_encode(codec: &str, kbps: u32, channels: u32) -> Vec<String> {
    let mut v = vec!["-c:a".into(), codec.into(), "-b:a".into(), format!("{kbps}k")];
    if channels > 2 {
        v.extend(s(&["-ac", "2"]));
    }
    v
}

const MP3_RATES: [u32; 14] = [32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320];

/// Containers a stream copy can go into, by codec.
fn copy_container(p: &Probe, audio_codecs: &[&str]) -> &'static str {
    let v = p.video.as_ref().map(|v| v.codec.as_str());
    let webm_v = v.is_none_or(|c| matches!(c, "vp8" | "vp9" | "av1"));
    let webm_a = audio_codecs.iter().all(|c| matches!(*c, "opus" | "vorbis"));
    if p.is_format("webm") && p.is_format("matroska") && webm_v && webm_a && v.is_some_and(|c| c != "av1") {
        return "webm";
    }
    let mp4_v = v.is_none_or(|c| matches!(c, "h264" | "hevc" | "av1" | "mpeg4"));
    let mp4_a = audio_codecs.iter().all(|c| matches!(*c, "aac" | "mp3" | "opus" | "alac" | "ac3" | "eac3" | "flac"));
    if mp4_v && mp4_a {
        "mp4"
    } else {
        "mkv"
    }
}

/// Build the plan for `opts` on the file described by `p`.
pub fn build(p: &Probe, o: &ExportOptions, caps: &Caps) -> Result<Plan, String> {
    if !(o.start.is_finite() && o.end.is_finite()) || o.start < 0.0 {
        return Err("Invalid selection".into());
    }
    if p.duration > 0.0 && o.start >= p.duration {
        return Err("The selection starts after the end of the clip".into());
    }
    let length = o.end - o.start;
    if length < 0.04 {
        return Err("Select a longer range".into());
    }
    let amap = audio_mapping(p, o.audio)?;
    let mut plan = Plan {
        ext: "mp4",
        length,
        summary: Summary { length, ..Summary::default() },
        target_bytes: None,
        encoder: None,
        start: o.start,
        video_graph: None,
        audio_graph: None,
        vmap: None,
        amap: None,
        video: vec![],
        rate: Rate::None,
        audio: vec![],
        muxer: vec![],
        two_pass: TwoPass::No,
    };
    let target = match o.goal {
        Goal::Size { mb } => {
            if !mb.is_finite() || mb <= 0.0 {
                return Err("Enter a target size".into());
            }
            Some((mb * 1e6) as u64)
        }
        _ => None,
    };
    plan.target_bytes = target;
    // What the selection weighs if copied as is (proportional to the file's average bitrate).
    let copy_bytes = (p.size > 0 && p.duration > 0.0).then(|| (p.size as f64 * (length / p.duration).min(1.0)) as u64);
    plan.summary.copy_bytes = copy_bytes;

    if o.goal == Goal::Copy {
        let Some(v) = &p.video else { return Err("Keep original quality needs a video stream".into()) };
        let audio_codecs: Vec<&str> = match o.audio {
            AudioSel::Mute => vec![],
            AudioSel::Track { index } => p.audio.get(index).map(|a| vec![a.codec.as_str()]).unwrap_or_default(),
            AudioSel::Mix if p.audio.len() == 1 => vec![p.audio[0].codec.as_str()],
            // Several tracks are mixed and encoded to AAC.
            AudioSel::Mix => vec![],
        };
        plan.ext = copy_container(p, &audio_codecs);
        plan.vmap = Some("0:v:0".into());
        plan.video = s(&["-c:v", "copy"]);
        if v.codec == "hevc" && plan.ext == "mp4" {
            plan.video.extend(s(&["-tag:v", "hvc1"]));
        }
        match amap {
            None => plan.audio = s(&["-an"]),
            Some((m, g, ch)) => {
                plan.amap = Some(m);
                if let Some(g) = g {
                    plan.audio_graph = Some(g);
                    let codec = if plan.ext == "webm" { "libopus" } else { "aac" };
                    plan.audio = audio_encode(codec, 160, ch);
                    plan.summary.audio_kbps = Some(160);
                } else {
                    plan.audio = s(&["-c:a", "copy"]);
                }
            }
        }
        plan.muxer = s(&["-avoid_negative_ts", "make_zero"]);
        if plan.ext == "mp4" {
            plan.muxer.extend(s(&["-movflags", "+faststart"]));
        }
        let (w, h) = v.display_size();
        plan.summary.action = "Stream copy".into();
        plan.summary.encoder = "No re-encode".into();
        (plan.summary.width, plan.summary.height, plan.summary.fps) = (Some(w), Some(h), Some(v.fps));
        plan.summary.estimated_bytes = copy_bytes;
        return Ok(plan);
    }

    match o.format {
        Format::Mp3 | Format::M4a => {
            let (m, g, ch) = match amap {
                Some(x) => x,
                None if p.audio.is_empty() => return Err("This clip has no audio".into()),
                None => return Err("Audio is muted; turn it on to export audio".into()),
            };
            let (ext, codec) = if o.format == Format::Mp3 { ("mp3", "libmp3lame") } else { ("m4a", "aac") };
            if !caps.has(codec) {
                return Err(format_unavailable(o.format, caps).unwrap_or_default());
            }
            let kbps = match o.goal {
                Goal::Size { .. } => {
                    let max = (target.unwrap_or(0) as f64 * 8.0 * SAFETY / length / 1000.0).min(320.0);
                    if max < 32.0 {
                        return Err(format!("Too small for {} of audio", fmt_time(length)));
                    }
                    if codec == "libmp3lame" {
                        MP3_RATES.iter().copied().filter(|r| *r as f64 <= max).max().unwrap_or(32)
                    } else {
                        max.floor() as u32
                    }
                }
                Goal::Quality { level } => [192, 128, 96][level as usize],
                Goal::Copy => unreachable!(),
            };
            plan.ext = ext;
            plan.amap = Some(m);
            plan.audio_graph = g;
            plan.video = s(&["-vn"]);
            plan.audio = audio_encode(codec, kbps, ch);
            if ext == "m4a" {
                plan.muxer = s(&["-movflags", "+faststart"]);
            }
            plan.summary.action = format!("{} audio", ext.to_uppercase());
            plan.summary.encoder = "CPU".into();
            plan.summary.audio_kbps = Some(kbps);
            plan.summary.estimated_bytes = Some((kbps as f64 * 1000.0 * length / 8.0) as u64);
            plan.summary.estimate_exact = true;
            return Ok(plan);
        }
        Format::Gif => {
            let v = p.video.as_ref().ok_or("GIF needs a video stream")?;
            if let Some(why) = format_unavailable(Format::Gif, caps) {
                return Err(why);
            }
            let display = v.display_size();
            let src_fps = v.fps.max(1.0);
            let mut fps = match o.fps {
                Pick::Auto => 15.0,
                Pick::Source => src_fps,
                Pick::Value(f) => f as f64,
            }
            .min(src_fps)
            .min(50.0);
            let mut width = match o.resolution {
                Pick::Auto => 480.min(display.0),
                Pick::Source => display.0,
                Pick::Value(h) => scaled(display, h.min(display.0.min(display.1))).0,
            };
            // Size-goal retries: 80% of the width per step, and fewer frames from the second step.
            for k in 0..o.gif_step {
                width = ((width as f64 * 0.8 / 2.0).round() as u32 * 2).max(64);
                if k >= 1 {
                    fps = (fps - 3.0).max(6.0);
                }
            }
            let fps = fps.round().max(1.0);
            let height = ((display.1 as f64 * width as f64 / display.0 as f64 / 2.0).round() as u32 * 2).max(2);
            let scale = if width < display.0 { format!(",scale={width}:-2:flags=lanczos") } else { String::new() };
            plan.ext = "gif";
            plan.vmap = Some("[v]".into());
            plan.video_graph = Some(format!(
                "[0:v:0]fps={fps}{scale},split[s0][s1];[s0]palettegen=stats_mode=diff[p];[s1][p]paletteuse=dither=bayer:bayer_scale=5:diff_mode=rectangle[v]"
            ));
            plan.video = s(&["-c:v", "gif"]);
            plan.audio = s(&["-an"]);
            plan.muxer = s(&["-loop", "0"]);
            plan.summary.action = "GIF".into();
            plan.summary.encoder = "CPU".into();
            (plan.summary.width, plan.summary.height, plan.summary.fps) = (Some(width), Some(height), Some(fps));
            return Ok(plan);
        }
        _ => {}
    }

    // Video formats.
    let codec = format_codec(o.format).ok_or("Unknown format")?;
    let v = p.video.as_ref().ok_or("This file has no video; pick MP3 or M4A")?;
    if format_unavailable(o.format, caps).is_some() && !(codec == Codec::H264 && o.gpu && pick_encoder(codec, true, caps).is_some()) {
        return Err(format_unavailable(o.format, caps).unwrap_or_default());
    }
    let enc = pick_encoder(codec, o.gpu, caps).ok_or_else(|| format!("No {} encoder available", codec.label()))?;
    let webm = o.format == Format::WebmVp9;
    let acodec = if webm { "libopus" } else { "aac" };
    if amap.is_some() && !caps.has(acodec) {
        return Err(format!("This ffmpeg build has no {acodec} encoder"));
    }
    let display = v.display_size();
    let src_short = display.0.min(display.1);
    let src_fps = v.fps.max(1.0);
    let steps = ladder(src_short, src_fps, o.resolution, o.fps);
    let has_audio = amap.is_some();

    let (short, fps) = match o.goal {
        Goal::Size { .. } => {
            let (video_bps, audio_bps) = split_budget(target.unwrap_or(0), length, has_audio)?;
            let src_cap = v.bitrate.or(p.bitrate.map(|b| b.saturating_sub(audio_bps))).map(|b| (b as f64).max(MIN_VIDEO_BPS));
            let video_bps = video_bps.min(src_cap.unwrap_or(f64::MAX)).min(MAX_VIDEO_BPS);
            let pick = steps
                .iter()
                .copied()
                .find(|(sh, f)| bpp(video_bps, scaled(display, *sh), *f) >= codec.min_bpp())
                .unwrap_or_else(|| *steps.last().unwrap_or(&(src_short, src_fps)));
            plan.rate = Rate::Bitrate(video_bps as u64);
            plan.summary.video_kbps = Some((video_bps / 1000.0) as u32);
            if has_audio {
                plan.summary.audio_kbps = Some((audio_bps / 1000) as u32);
            }
            plan.summary.estimated_bytes = Some(((video_bps + audio_bps as f64) * length / 8.0) as u64);
            plan.summary.estimate_exact = true;
            plan.summary.copy_fits = copy_bytes.is_some_and(|b| (b as f64) <= target.unwrap_or(0) as f64 * SAFETY)
                && copy_container(p, &p.audio.iter().take(1).map(|a| a.codec.as_str()).collect::<Vec<_>>()) == "mp4";
            plan.two_pass = match enc.as_str() {
                "libx264" | "libvpx-vp9" => TwoPass::Ffmpeg,
                "libx265" => TwoPass::X265,
                _ => TwoPass::No,
            };
            pick
        }
        Goal::Quality { level } => {
            let pick = steps.first().copied().unwrap_or((src_short, src_fps));
            let out = if pick.0 < src_short { scaled(display, pick.0) } else { display };
            let est_bps = (codec.quality_bpp(level) * out.0 as f64 * out.1 as f64 * pick.1)
                .min(v.bitrate.map(|b| b as f64 * 1.1).unwrap_or(f64::MAX));
            plan.rate = match quality_args(&enc, level) {
                Some(a) => Rate::Fixed(a),
                None => Rate::Bitrate(est_bps.max(MIN_VIDEO_BPS) as u64),
            };
            let akbps = if webm { [128, 112, 96][level as usize] } else { [192, 160, 128][level as usize] };
            if has_audio {
                plan.summary.audio_kbps = Some(akbps);
            }
            plan.summary.estimated_bytes = Some(((est_bps + if has_audio { akbps as f64 * 1000.0 } else { 0.0 }) * length / 8.0) as u64);
            pick
        }
        Goal::Copy => unreachable!(),
    };

    let mut chain: Vec<String> = Vec::new();
    if fps + 0.01 < src_fps {
        chain.push(format!("fps={}", fmt_fps(fps)));
    }
    let out = if short < src_short {
        chain.push(if display.0 >= display.1 { format!("scale=-2:{short}") } else { format!("scale={short}:-2") });
        scaled(display, short)
    } else {
        if display.0 % 2 == 1 || display.1 % 2 == 1 {
            chain.push("scale=trunc(iw/2)*2:trunc(ih/2)*2".into());
        }
        (display.0 / 2 * 2, display.1 / 2 * 2)
    };
    if chain.is_empty() {
        plan.vmap = Some("0:v:0".into());
    } else {
        plan.video_graph = Some(format!("[0:v:0]{}[v]", chain.join(",")));
        plan.vmap = Some("[v]".into());
    }
    plan.video = encoder_base(&enc);
    match amap {
        None => plan.audio = s(&["-an"]),
        Some((m, g, ch)) => {
            plan.amap = Some(m);
            plan.audio_graph = g;
            plan.audio = audio_encode(acodec, plan.summary.audio_kbps.unwrap_or(128), ch);
        }
    }
    plan.ext = if webm { "webm" } else { "mp4" };
    if !webm {
        plan.muxer = s(&["-movflags", "+faststart"]);
    }
    plan.summary.action = match plan.two_pass {
        TwoPass::No => codec.label().to_string(),
        _ => format!("Two-pass {}", codec.label()),
    };
    plan.summary.encoder = encoder_label(&enc).into();
    (plan.summary.width, plan.summary.height, plan.summary.fps) = (Some(out.0), Some(out.1), Some(fps));
    plan.encoder = Some(enc);
    Ok(plan)
}

fn fmt_fps(f: f64) -> String {
    if (f - f.round()).abs() < 0.001 {
        format!("{}", f.round() as u64)
    } else {
        format!("{f:.3}")
    }
}

// ---------- naming ----------

/// "clip.mkv" -> "clip-clip"? No: "<source stem>-clip".
pub fn default_stem(input: &Path) -> String {
    let stem = input.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "clip".into());
    format!("{stem}-clip")
}

/// Make a user-typed name safe as a file stem on every OS.
pub fn sanitize_stem(name: &str, ext: &str) -> String {
    let mut n = name.trim();
    // Drop a typed extension matching the output (or any common video/audio one).
    if let Some((base, e)) = n.rsplit_once('.') {
        if e.eq_ignore_ascii_case(ext) || crate::library::VIDEO_EXTS.contains(&e.to_ascii_lowercase().as_str()) || ["gif", "mp3", "m4a"].contains(&e) {
            n = base;
        }
    }
    let cleaned: String = n
        .chars()
        .map(|c| if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') { '_' } else { c })
        .collect();
    let cleaned = cleaned.trim().trim_end_matches(['.', ' ']).to_string();
    let reserved = ["CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "LPT1", "LPT2", "LPT3"];
    if cleaned.is_empty() || cleaned.chars().all(|c| c == '.') {
        "clip".into()
    } else if reserved.iter().any(|r| r.eq_ignore_ascii_case(&cleaned)) {
        format!("{cleaned}_")
    } else {
        cleaned.chars().take(180).collect()
    }
}

/// `dir/stem.ext`, then `dir/stem-2.ext`, `dir/stem-3.ext` … — never an existing file.
pub fn unique_path(dir: &Path, stem: &str, ext: &str, exists: impl Fn(&Path) -> bool) -> PathBuf {
    let mut candidate = dir.join(format!("{stem}.{ext}"));
    let mut n = 2;
    while exists(&candidate) {
        candidate = dir.join(format!("{stem}-{n}.{ext}"));
        n += 1;
    }
    candidate
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::probe::{AudioTrack, VideoInfo};

    fn track(codec: &str, channels: u32) -> AudioTrack {
        AudioTrack { codec: codec.into(), channels, sample_rate: 48000, bitrate: None, title: None }
    }
    fn clip(dur: f64, w: u32, h: u32, fps: f64, audio: Vec<AudioTrack>) -> Probe {
        Probe {
            duration: dur,
            start_time: 0.0,
            format: "mov,mp4,m4a,3gp,3g2,mj2".into(),
            size: 0,
            bitrate: None,
            video: Some(VideoInfo { codec: "h264".into(), width: w, height: h, fps, pix_fmt: "yuv420p".into(), rotation: 0, bitrate: None }),
            audio,
        }
    }
    fn caps() -> Caps {
        Caps {
            encoders: ["libx264", "libx265", "libsvtav1", "libvpx-vp9", "libopus", "aac", "libmp3lame", "gif"].iter().map(|s| s.to_string()).collect(),
            hw: vec![],
        }
    }
    fn opts(start: f64, end: f64, goal: Goal, format: Format) -> ExportOptions {
        ExportOptions { start, end, goal, format, ..ExportOptions::default() }
    }
    fn words(a: &[OsString]) -> String {
        a.iter().map(|x| x.to_string_lossy().into_owned()).collect::<Vec<_>>().join(" ")
    }
    fn argv(p: &Plan) -> Vec<String> {
        p.argv(Path::new("in put.mkv"), Path::new("out.x")).iter().map(|a| words(a)).collect()
    }
    const HEAD: &str = "-hide_banner -nostdin -y -v error -progress pipe:1 -nostats";

    #[test]
    fn pick_round_trips_through_strings() {
        for (s, p) in [("auto", Pick::Auto), ("source", Pick::Source), ("720", Pick::Value(720))] {
            assert_eq!(Pick::try_from(s.to_string()).unwrap(), p);
            assert_eq!(String::from(p), s);
        }
        assert!(Pick::try_from("0".to_string()).is_err());
        assert!(Pick::try_from("big".to_string()).is_err());
        let o: ExportOptions = serde_json::from_str(
            r#"{"start":1,"end":2,"goal":{"kind":"size","mb":10},"resolution":"720","fps":"auto","format":"webm-vp9","audio":{"kind":"track","index":1},"gpu":false}"#,
        )
        .unwrap();
        assert_eq!((o.resolution, o.format, o.audio, o.goal), (Pick::Value(720), Format::WebmVp9, AudioSel::Track { index: 1 }, Goal::Size { mb: 10.0 }));
    }

    #[test]
    fn budget_maths() {
        // 30 s into 10 MB: 2.56 Mbps total, 128k audio.
        let (v, a) = split_budget(10_000_000, 30.0, true).unwrap();
        assert_eq!(a, 128_000);
        assert!((v + a as f64 - 10_000_000.0 * 8.0 * SAFETY / 30.0).abs() < 1.0);
        // Low budgets get less audio.
        assert_eq!(split_budget(10_000_000, 300.0, true).unwrap().1, 64_000);
        assert_eq!(split_budget(10_000_000, 30.0, false).unwrap().1, 0);
        // Impossible.
        let e = split_budget(1_000_000, 600.0, true).unwrap_err();
        assert!(e.contains("too small for 10:00") && e.contains("needs at least"), "{e}");
        // Total bits always within the safety margin.
        for (mb, len) in [(10.0, 30.0), (10.0, 300.0), (50.0, 61.0), (500.0, 3600.0)] {
            let (v, a) = split_budget((mb * 1e6) as u64, len, true).unwrap();
            assert!((v + a as f64) * len / 8.0 <= mb * 1e6 * SAFETY + 1.0);
        }
    }

    #[test]
    fn ladder_never_upscales_and_respects_overrides() {
        assert_eq!(ladder(1080, 60.0, Pick::Auto, Pick::Auto), vec![(1080, 60.0), (720, 60.0), (720, 30.0), (480, 30.0), (360, 30.0)]);
        assert_eq!(ladder(1440, 144.0, Pick::Auto, Pick::Auto)[0], (1440, 60.0));
        assert_eq!(ladder(1080, 30.0, Pick::Auto, Pick::Auto), vec![(1080, 30.0), (720, 30.0), (480, 30.0), (360, 30.0)]);
        assert_eq!(ladder(480, 24.0, Pick::Auto, Pick::Auto), vec![(480, 24.0), (360, 24.0)]);
        assert_eq!(ladder(1080, 60.0, Pick::Value(1080), Pick::Auto), vec![(1080, 60.0), (1080, 30.0)]);
        assert_eq!(ladder(720, 60.0, Pick::Value(1440), Pick::Value(120)), vec![(720, 60.0)]);
        assert_eq!(ladder(1080, 144.0, Pick::Source, Pick::Source), vec![(1080, 144.0)]);
        assert_eq!(scaled((1920, 1080), 720), (1280, 720));
        assert_eq!(scaled((1080, 1920), 720), (720, 1280));
        assert_eq!(scaled((1366, 768), 360), (640, 360));
    }

    #[test]
    fn auto_steps_down_for_small_targets() {
        let p = clip(120.0, 1920, 1080, 60.0, vec![track("aac", 2)]);
        let at = |len: f64, mb: f64| {
            let plan = build(&p, &opts(0.0, len, Goal::Size { mb }, Format::Mp4H264), &caps()).unwrap();
            (plan.summary.height.unwrap(), plan.summary.fps.unwrap())
        };
        assert_eq!(at(5.0, 10.0), (1080, 60.0));
        assert_eq!(at(20.0, 10.0), (720, 60.0));
        assert_eq!(at(30.0, 10.0), (720, 30.0));
        assert_eq!(at(60.0, 10.0), (480, 30.0));
        assert_eq!(at(120.0, 10.0), (360, 30.0));
        assert_eq!(at(60.0, 50.0), (1080, 60.0));
        // A user-fixed resolution is kept; fps still adapts.
        let mut o = opts(0.0, 30.0, Goal::Size { mb: 10.0 }, Format::Mp4H264);
        o.resolution = Pick::Value(1080);
        let plan = build(&p, &o, &caps()).unwrap();
        assert_eq!((plan.summary.height, plan.summary.fps), (Some(1080), Some(30.0)));
    }

    #[test]
    fn size_goal_h264_two_pass_exact_argv() {
        let p = clip(120.0, 1920, 1080, 60.0, vec![track("aac", 2)]);
        let plan = build(&p, &opts(10.0, 40.0, Goal::Size { mb: 10.0 }, Format::Mp4H264), &caps()).unwrap();
        let (v, _) = split_budget(10_000_000, 30.0, true).unwrap();
        let vk = (v / 1000.0).round() as u64;
        assert_eq!(plan.ext, "mp4");
        assert_eq!(plan.summary.action, "Two-pass H.264");
        assert_eq!(plan.target_bytes, Some(10_000_000));
        let a = argv(&plan);
        assert_eq!(a.len(), 2);
        let head = format!("{HEAD} -ss 10.000 -i in put.mkv -t 30.000 -filter_complex [0:v:0]fps=30,scale=-2:720[v]");
        assert_eq!(a[0], format!("{head} -map [v] -c:v libx264 -preset medium -pix_fmt yuv420p -b:v {vk}k -pass 1 -passlogfile snip-pass -an -f null -"));
        assert_eq!(
            a[1],
            format!("{head} -map [v] -map 0:a:0 -c:v libx264 -preset medium -pix_fmt yuv420p -b:v {vk}k -pass 2 -passlogfile snip-pass -c:a aac -b:a 128k -movflags +faststart out.x")
        );
        // Retry at a lower bitrate changes only -b:v.
        let lower = plan.with_video_bps(1_000_000);
        assert!(argv(&lower)[1].contains("-b:v 1000k"));
    }

    #[test]
    fn mix_two_tracks_and_single_track() {
        let p = clip(60.0, 1280, 720, 30.0, vec![track("aac", 2), track("opus", 6)]);
        let plan = build(&p, &opts(0.0, 10.0, Goal::Quality { level: Level::Medium }, Format::Mp4H264), &caps()).unwrap();
        assert_eq!(
            argv(&plan)[0],
            format!("{HEAD} -i in put.mkv -t 10.000 -filter_complex [0:a:0][0:a:1]amix=inputs=2:duration=longest:normalize=0[a] -map 0:v:0 -map [a] -c:v libx264 -preset medium -pix_fmt yuv420p -crf 23 -c:a aac -b:a 160k -ac 2 -movflags +faststart out.x")
        );
        let mut o = opts(0.0, 10.0, Goal::Quality { level: Level::High }, Format::Mp4H264);
        o.audio = AudioSel::Track { index: 1 };
        let a = &argv(&build(&p, &o, &caps()).unwrap())[0];
        assert!(a.contains("-map 0:v:0 -map 0:a:1") && a.contains("-crf 20") && a.contains("-b:a 192k -ac 2"), "{a}");
        o.audio = AudioSel::Track { index: 2 };
        assert!(build(&p, &o, &caps()).unwrap_err().contains("track 3"));
        o.audio = AudioSel::Mute;
        assert!(argv(&build(&p, &o, &caps()).unwrap())[0].contains(" -an "));
        // Two-pass size goal with mixing: pass 1 has no audio graph.
        let plan = build(&p, &opts(0.0, 10.0, Goal::Size { mb: 10.0 }, Format::Mp4H264), &caps()).unwrap();
        let a = argv(&plan);
        assert!(!a[0].contains("amix") && a[1].contains("amix"));
    }

    #[test]
    fn every_format_builds() {
        let p = clip(60.0, 1920, 1080, 60.0, vec![track("aac", 2)]);
        let q = Goal::Quality { level: Level::Medium };
        let h265 = argv(&build(&p, &opts(0.0, 5.0, Goal::Size { mb: 10.0 }, Format::Mp4H265), &caps()).unwrap());
        assert!(h265[0].contains("-c:v libx265 -preset fast -pix_fmt yuv420p -tag:v hvc1") && h265[0].contains("-x265-params log-level=error:pass=1:stats=snip-x265.log"));
        assert!(h265[1].contains("pass=2") && h265[1].ends_with("-movflags +faststart out.x"));
        let h265q = argv(&build(&p, &opts(0.0, 5.0, q, Format::Mp4H265), &caps()).unwrap());
        assert!(h265q[0].contains("-crf 26 -x265-params log-level=error"));

        let av1 = build(&p, &opts(0.0, 5.0, Goal::Size { mb: 10.0 }, Format::Mp4Av1), &caps()).unwrap();
        assert_eq!(av1.passes(), 1);
        assert!(argv(&av1)[0].contains("-c:v libsvtav1 -preset 8 -pix_fmt yuv420p -b:v"));
        assert!(argv(&build(&p, &opts(0.0, 5.0, q, Format::Mp4Av1), &caps()).unwrap())[0].contains("-crf 35"));

        let vp9 = build(&p, &opts(0.0, 5.0, Goal::Size { mb: 10.0 }, Format::WebmVp9), &caps()).unwrap();
        assert_eq!((vp9.ext, vp9.passes()), ("webm", 2));
        let a = argv(&vp9);
        assert!(a[1].contains("-c:v libvpx-vp9 -deadline good -cpu-used 4 -row-mt 1 -pix_fmt yuv420p") && a[1].contains("-c:a libopus -b:a 128k out.x"));
        assert!(argv(&build(&p, &opts(0.0, 5.0, q, Format::WebmVp9), &caps()).unwrap())[0].contains("-crf 33 -b:v 0"));

        let gif = build(&p, &opts(1.0, 4.0, q, Format::Gif), &caps()).unwrap();
        assert_eq!((gif.ext, gif.summary.width, gif.summary.height, gif.summary.fps), ("gif", Some(480), Some(270), Some(15.0)));
        assert_eq!(
            argv(&gif)[0],
            format!("{HEAD} -ss 1.000 -i in put.mkv -t 3.000 -filter_complex [0:v:0]fps=15,scale=480:-2:flags=lanczos,split[s0][s1];[s0]palettegen=stats_mode=diff[p];[s1][p]paletteuse=dither=bayer:bayer_scale=5:diff_mode=rectangle[v] -map [v] -c:v gif -an -loop 0 out.x")
        );
        let mut o = opts(1.0, 4.0, Goal::Size { mb: 10.0 }, Format::Gif);
        o.gif_step = 2;
        let g2 = build(&p, &o, &caps()).unwrap();
        assert_eq!((g2.summary.width, g2.summary.fps), (Some(308), Some(12.0)));

        let mp3 = build(&p, &opts(0.0, 60.0, Goal::Size { mb: 1.0 }, Format::Mp3), &caps()).unwrap();
        assert_eq!(mp3.ext, "mp3");
        // 1 MB over 60 s = 128 kbps max -> 128k.
        assert_eq!(argv(&mp3)[0], format!("{HEAD} -i in put.mkv -t 60.000 -map 0:a:0 -vn -c:a libmp3lame -b:a 128k out.x"));
        let m4a = build(&p, &opts(0.0, 10.0, Goal::Quality { level: Level::High }, Format::M4a), &caps()).unwrap();
        assert_eq!(argv(&m4a)[0], format!("{HEAD} -i in put.mkv -t 10.000 -map 0:a:0 -vn -c:a aac -b:a 192k -movflags +faststart out.x"));
        let mut muted = opts(0.0, 10.0, q, Format::Mp3);
        muted.audio = AudioSel::Mute;
        assert!(build(&p, &muted, &caps()).unwrap_err().contains("muted"));
    }

    #[test]
    fn copy_goal_picks_container() {
        let p = clip(60.0, 1920, 1080, 60.0, vec![track("aac", 2)]);
        let plan = build(&p, &opts(2.5, 7.5, Goal::Copy, Format::Gif), &caps()).unwrap();
        assert_eq!(plan.ext, "mp4");
        assert_eq!(argv(&plan)[0], format!("{HEAD} -ss 2.500 -i in put.mkv -t 5.000 -map 0:v:0 -map 0:a:0 -c:v copy -c:a copy -avoid_negative_ts make_zero -movflags +faststart out.x"));
        // Two tracks mixed: copy video, encode audio.
        let p2 = clip(60.0, 1920, 1080, 60.0, vec![track("aac", 2), track("aac", 1)]);
        let a = &argv(&build(&p2, &opts(0.0, 5.0, Goal::Copy, Format::Mp4H264), &caps()).unwrap())[0];
        assert!(a.contains("amix=inputs=2") && a.contains("-c:v copy -c:a aac -b:a 160k"), "{a}");
        // Codecs MP4 can't hold go to MKV; HEVC gets the Apple tag in MP4.
        let mut p3 = clip(60.0, 1920, 1080, 30.0, vec![track("pcm_s16le", 2)]);
        assert_eq!(build(&p3, &opts(0.0, 5.0, Goal::Copy, Format::Mp4H264), &caps()).unwrap().ext, "mkv");
        p3.audio = vec![track("aac", 2)];
        p3.video.as_mut().unwrap().codec = "hevc".into();
        assert!(argv(&build(&p3, &opts(0.0, 5.0, Goal::Copy, Format::Mp4H264), &caps()).unwrap())[0].contains("-c:v copy -tag:v hvc1"));
        // WebM stays WebM.
        let mut p4 = clip(60.0, 1280, 720, 30.0, vec![track("opus", 2)]);
        p4.format = "matroska,webm".into();
        p4.video.as_mut().unwrap().codec = "vp9".into();
        assert_eq!(build(&p4, &opts(0.0, 5.0, Goal::Copy, Format::Mp4H264), &caps()).unwrap().ext, "webm");
    }

    #[test]
    fn copy_fits_hint_and_estimates() {
        let mut p = clip(100.0, 1280, 720, 30.0, vec![track("aac", 2)]);
        p.size = 50_000_000;
        // 10 s of a 100 s, 50 MB file is ~5 MB: fits 10 MB as is.
        let plan = build(&p, &opts(0.0, 10.0, Goal::Size { mb: 10.0 }, Format::Mp4H264), &caps()).unwrap();
        assert!(plan.summary.copy_fits);
        assert_eq!(plan.summary.copy_bytes, Some(5_000_000));
        let est = plan.summary.estimated_bytes.unwrap();
        assert!(est <= 10_000_000 && est > 9_000_000, "{est}");
        let plan = build(&p, &opts(0.0, 30.0, Goal::Size { mb: 10.0 }, Format::Mp4H264), &caps()).unwrap();
        assert!(!plan.summary.copy_fits);
    }

    #[test]
    fn source_bitrate_caps_budget() {
        let mut p = clip(60.0, 640, 360, 30.0, vec![]);
        p.video.as_mut().unwrap().bitrate = Some(800_000);
        let plan = build(&p, &opts(0.0, 10.0, Goal::Size { mb: 500.0 }, Format::Mp4H264), &caps()).unwrap();
        assert_eq!(plan.video_bps(), Some(800_000));
        assert!(argv(&plan)[1].contains(" -an "));
    }

    #[test]
    fn odd_sizes_portrait_and_validation() {
        let mut p = clip(10.0, 1081, 1921, 30.0, vec![]);
        let a = &argv(&build(&p, &opts(0.0, 5.0, Goal::Quality { level: Level::Low }, Format::Mp4H264), &caps()).unwrap())[0];
        assert!(a.contains("[0:v:0]scale=trunc(iw/2)*2:trunc(ih/2)*2[v]"), "{a}");
        p.video.as_mut().unwrap().width = 1080;
        let mut o = opts(0.0, 5.0, Goal::Quality { level: Level::Low }, Format::Mp4H264);
        o.resolution = Pick::Value(720);
        let plan = build(&p, &o, &caps()).unwrap();
        assert!(argv(&plan)[0].contains("scale=720:-2"));
        assert_eq!((plan.summary.width, plan.summary.height), (Some(720), Some(1280)));
        assert!(build(&p, &opts(3.0, 3.01, Goal::Copy, Format::Mp4H264), &caps()).is_err());
        assert!(build(&p, &opts(11.0, 12.0, Goal::Copy, Format::Mp4H264), &caps()).is_err());
        assert!(build(&p, &opts(0.0, 5.0, Goal::Size { mb: 0.0 }, Format::Mp4H264), &caps()).is_err());
    }

    #[test]
    fn hardware_encoders_and_missing_ones() {
        let p = clip(60.0, 1920, 1080, 30.0, vec![track("aac", 2)]);
        let mut c = caps();
        c.hw = vec!["h264_nvenc".into(), "hevc_videotoolbox".into()];
        let plan = build(&p, &opts(0.0, 10.0, Goal::Size { mb: 10.0 }, Format::Mp4H264), &c).unwrap();
        assert!(plan.is_hardware());
        assert_eq!((plan.passes(), plan.summary.encoder.as_str(), plan.summary.action.as_str()), (1, "NVIDIA", "H.264"));
        let vb = plan.video_bps().unwrap() / 1000;
        assert!(argv(&plan)[0].contains(&format!("-c:v h264_nvenc -preset p5 -pix_fmt yuv420p -rc vbr -b:v {vb}k -maxrate")));
        let q = build(&p, &opts(0.0, 10.0, Goal::Quality { level: Level::High }, Format::Mp4H264), &c).unwrap();
        assert!(argv(&q)[0].contains("-rc vbr -cq 19 -b:v 0"));
        // VideoToolbox has no CQ mode here: quality goal uses an estimated bitrate.
        let vt = build(&p, &opts(0.0, 10.0, Goal::Quality { level: Level::High }, Format::Mp4H265), &c).unwrap();
        assert!(argv(&vt)[0].contains("-c:v hevc_videotoolbox -allow_sw 1 -pix_fmt yuv420p -tag:v hvc1 -b:v"));
        // GPU off -> software.
        let mut o = opts(0.0, 10.0, Goal::Size { mb: 10.0 }, Format::Mp4H264);
        o.gpu = false;
        assert_eq!(build(&p, &o, &c).unwrap().encoder.as_deref(), Some("libx264"));
        // Missing encoders are reported, with a reason per format.
        let bare = Caps { encoders: ["aac", "gif"].iter().map(|s| s.to_string()).collect(), hw: vec![] };
        assert!(build(&p, &o, &bare).unwrap_err().contains("x264"));
        assert_eq!(format_unavailable(Format::Mp4Av1, &bare).unwrap(), "This ffmpeg build has no SVT-AV1 encoder (libsvtav1)");
        assert!(format_unavailable(Format::Gif, &bare).is_none());
        assert!(hw_test_args("h264_qsv").iter().any(|a| a == "nv12"));
    }

    #[test]
    fn naming() {
        assert_eq!(default_stem(Path::new("/v/Replay 2026-12-01 21-04-11.mkv")), "Replay 2026-12-01 21-04-11-clip");
        assert_eq!(sanitize_stem("  my: clip?.mp4 ", "mp4"), "my_ clip_");
        assert_eq!(sanitize_stem("boss fight.webm", "mp4"), "boss fight");
        assert_eq!(sanitize_stem("v1.2 final", "mp4"), "v1.2 final");
        assert_eq!(sanitize_stem("...", "mp4"), "clip");
        assert_eq!(sanitize_stem("con", "gif"), "con_");
        assert_eq!(sanitize_stem("ünïcødé 名前", "mp4"), "ünïcødé 名前");
        let dir = Path::new("/out");
        let taken = [dir.join("a-clip.mp4"), dir.join("a-clip-2.mp4")];
        assert_eq!(unique_path(dir, "a-clip", "mp4", |p| taken.iter().any(|t| t == p)), dir.join("a-clip-3.mp4"));
        assert_eq!(unique_path(dir, "b", "gif", |_| false), dir.join("b.gif"));
    }
}
