//! Pure export planner: (probe, selection, options, capabilities) -> ffmpeg argv + a summary for the UI.
//! No I/O. Adapted from morph's planner (size budget, ladder, argv building).

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::probe::{AudioTrack, Probe};

// ---------- options ----------

#[derive(Debug, Serialize)]
pub struct SizePreset {
    /// MB = 10^6 bytes, which is how Discord counts.
    pub mb: f64,
}

/// Size presets offered in the UI. The only place these live; the frontend reads this list.
pub const SIZE_PRESETS: &[SizePreset] = &[SizePreset { mb: 8.0 }, SizePreset { mb: 10.0 }, SizePreset { mb: 20.0 }, SizePreset { mb: 50.0 }, SizePreset { mb: 500.0 }];

/// The size goal when none is chosen.
pub const DEFAULT_MB: f64 = 10.0;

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
    /// Constant quality with an explicit CRF/CQ number.
    Crf { value: u32 },
    /// Average video bitrate.
    Bitrate { kbps: u32 },
    /// Stream copy; cuts snap to keyframes.
    Copy,
}

impl Default for Goal {
    fn default() -> Self {
        Goal::Size { mb: DEFAULT_MB }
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

/// Speed against size: one preset per encoder. Balanced is the default and the quality baseline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Speed {
    Fastest,
    #[default]
    Balanced,
    Smallest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum AudioCodec {
    #[default]
    Auto,
    Aac,
    Opus,
    Mp3,
    Copy,
}

/// What several ticked audio tracks become.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum AudioMode {
    /// One mixed track.
    #[default]
    Mix,
    /// One output track per ticked track.
    Separate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Channels {
    #[default]
    Auto,
    Mono,
    Stereo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Container {
    Mp4,
    Mkv,
    Webm,
    Mov,
}

impl Container {
    fn ext(self) -> &'static str {
        match self {
            Container::Mp4 => "mp4",
            Container::Mkv => "mkv",
            Container::Webm => "webm",
            Container::Mov => "mov",
        }
    }
    fn label(self) -> &'static str {
        match self {
            Container::Mp4 => "MP4",
            Container::Mkv => "MKV",
            Container::Webm => "WebM",
            Container::Mov => "MOV",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct Crop {
    pub left: u32,
    pub top: u32,
    pub right: u32,
    pub bottom: u32,
}

/// How two joined pieces meet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum TransitionStyle {
    Cut,
    #[default]
    Crossfade,
    Black,
    Flash,
    Whip,
    Zoom,
    Glitch,
}

pub const ALL_TRANSITIONS: [TransitionStyle; 7] = [
    TransitionStyle::Cut,
    TransitionStyle::Crossfade,
    TransitionStyle::Black,
    TransitionStyle::Flash,
    TransitionStyle::Whip,
    TransitionStyle::Zoom,
    TransitionStyle::Glitch,
];

impl TransitionStyle {
    pub fn name(self) -> &'static str {
        match self {
            TransitionStyle::Cut => "cut",
            TransitionStyle::Crossfade => "crossfade",
            TransitionStyle::Black => "black",
            TransitionStyle::Flash => "flash",
            TransitionStyle::Whip => "whip",
            TransitionStyle::Zoom => "zoom",
            TransitionStyle::Glitch => "glitch",
        }
    }

    fn label(self) -> &'static str {
        match self {
            TransitionStyle::Cut => "Cut",
            TransitionStyle::Crossfade => "Crossfade",
            TransitionStyle::Black => "Dip to black",
            TransitionStyle::Flash => "Flash",
            TransitionStyle::Whip => "Whip",
            TransitionStyle::Zoom => "Zoom",
            TransitionStyle::Glitch => "Glitch",
        }
    }

    /// The two pieces overlap by the transition's length (the others hard-cut).
    fn overlaps(self) -> bool {
        !matches!(self, TransitionStyle::Cut | TransitionStyle::Glitch)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    /// Only where the next piece comes from another file.
    #[default]
    Videos,
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Transition {
    pub style: TransitionStyle,
    pub seconds: f64,
    #[serde(default)]
    pub scope: Scope,
}

/// A picture shape "W:H" (two positive numbers, at most 4:1 or 1:4).
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(try_from = "String", into = "String")]
pub struct Aspect {
    w: f64,
    h: f64,
}

impl Aspect {
    pub fn parse(t: &str) -> Result<Aspect, String> {
        let bad = || "Aspect ratio must be like 16:9".to_string();
        let (w, h) = t.split_once(':').ok_or_else(bad)?;
        let (w, h) = (w.trim().parse::<f64>().map_err(|_| bad())?, h.trim().parse::<f64>().map_err(|_| bad())?);
        if !(w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0 && (0.25 - 1e-9..=4.0 + 1e-9).contains(&(w / h))) {
            return Err(bad());
        }
        Ok(Aspect { w, h })
    }

    fn ratio(self) -> f64 {
        self.w / self.h
    }
}

impl TryFrom<String> for Aspect {
    type Error = String;
    fn try_from(s: String) -> Result<Self, String> {
        Aspect::parse(&s)
    }
}

impl From<Aspect> for String {
    fn from(a: Aspect) -> String {
        format!("{}:{}", num(a.w), num(a.h))
    }
}

/// How a picture is made to fit an aspect ratio.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Fill {
    /// Cut the picture to the shape, placed by the frame.
    #[default]
    Crop,
    /// The whole picture over a blurred copy that fills the frame.
    Blur,
}

/// Where an aspect crop sits in the picture: the box is the largest box of the shape divided by `zoom`;
/// `x` and `y` (0..1) place it from the top-left (0.5 is centred).
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    pub zoom: f64,
}

impl Default for Frame {
    fn default() -> Self {
        Frame { x: 0.5, y: 0.5, zoom: 1.0 }
    }
}

/// Finishing touches on the final picture and sound.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize, Default)]
#[serde(rename_all = "camelCase", try_from = "EffectsWire")]
pub struct Effects {
    pub fade_in: f64,
    pub fade_out: f64,
    pub bars: bool,
    pub pop: bool,
    pub sharpen: bool,
    /// Output shape; `None` keeps the source's.
    pub aspect: Option<Aspect>,
    pub fill: Fill,
    /// Only for an aspect crop.
    pub frame: Frame,
}

/// `Effects` as received: also the old `vertical: "crop" | "blur"`, read as 9:16 with that fill.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct EffectsWire {
    fade_in: f64,
    fade_out: f64,
    bars: bool,
    pop: bool,
    sharpen: bool,
    aspect: Option<Aspect>,
    fill: Option<Fill>,
    frame: Frame,
    vertical: Option<String>,
}

impl TryFrom<EffectsWire> for Effects {
    type Error = String;
    fn try_from(w: EffectsWire) -> Result<Self, String> {
        let (mut aspect, mut fill) = (w.aspect, w.fill);
        match w.vertical.as_deref() {
            None | Some("off") => {}
            Some(v @ ("crop" | "blur")) if aspect.is_none() => {
                aspect = Some(Aspect { w: 9.0, h: 16.0 });
                fill = fill.or(Some(if v == "blur" { Fill::Blur } else { Fill::Crop }));
            }
            Some("crop" | "blur") => {}
            Some(v) => return Err(format!("Invalid vertical mode \"{v}\"")),
        }
        Ok(Effects { fade_in: w.fade_in, fade_out: w.fade_out, bars: w.bars, pop: w.pop, sharpen: w.sharpen, aspect, fill: fill.unwrap_or_default(), frame: w.frame })
    }
}

impl Effects {
    pub fn any(&self) -> bool {
        let (fill, frame) = if self.aspect.is_some() { (self.fill, self.frame) } else { Default::default() };
        Effects { fill, frame, ..*self } != Effects::default()
    }
}

fn nullable<'de, D: serde::Deserializer<'de>, T: Deserialize<'de> + Default>(d: D) -> Result<T, D::Error> {
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(remote = "Self", rename_all = "camelCase", default)]
pub struct ExportOptions {
    /// Selection in seconds, relative to the start of the file (what input `-ss` means).
    pub start: f64,
    pub end: f64,
    pub goal: Goal,
    pub resolution: Pick,
    pub fps: Pick,
    pub format: Format,
    /// Audio tracks to include (0-based among the audio streams); `None` is all, empty is none.
    pub audio: Option<Vec<usize>>,
    /// Several ticked tracks: mixed into one, or each kept as its own track.
    pub audio_mode: AudioMode,
    /// Use a verified hardware encoder when one exists (the Settings switch).
    pub gpu: bool,
    pub speed: Speed,
    /// "auto", "cpu", or an encoder name such as "h264_nvenc".
    pub encoder: String,
    /// 2 = two-pass where the encoder supports it (CPU x264, x265, VP9); anything else is one pass.
    pub passes: u32,
    /// Custom output size; one side alone keeps the aspect.
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// 0, 90, 180 or 270 degrees clockwise.
    pub rotate: u32,
    pub flip_h: bool,
    pub flip_v: bool,
    pub crop: Option<Crop>,
    pub audio_codec: AudioCodec,
    pub audio_kbps: Option<u32>,
    pub channels: Channels,
    pub gain_db: f64,
    pub normalize: bool,
    /// Overrides the format's container.
    pub container: Option<Container>,
    /// Joins only: how consecutive pieces meet.
    pub transition: Option<Transition>,
    /// Playback speed of a single export (0.25-4); `None` is 1. Read from `speed` when that is a
    /// number (as a string, `speed` is the encoder preset).
    pub playback_speed: Option<f64>,
    /// Gain of the mixed audio (0-2); `None` is 1.
    pub volume: Option<f64>,
    #[serde(deserialize_with = "nullable")]
    pub effects: Effects,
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
            audio: None,
            audio_mode: AudioMode::Mix,
            gpu: true,
            speed: Speed::Balanced,
            encoder: "auto".into(),
            passes: 2,
            width: None,
            height: None,
            rotate: 0,
            flip_h: false,
            flip_v: false,
            crop: None,
            audio_codec: AudioCodec::Auto,
            audio_kbps: None,
            channels: Channels::Auto,
            gain_db: 0.0,
            normalize: false,
            container: None,
            transition: None,
            playback_speed: None,
            volume: None,
            effects: Effects::default(),
            gif_step: 0,
        }
    }
}

impl<'de> Deserialize<'de> for ExportOptions {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let mut v = serde_json::Value::deserialize(d)?;
        if let Some(m) = v.as_object_mut() {
            if m.get("speed").is_some_and(|x| x.is_number() || x.is_null()) {
                if let Some(n) = m.remove("speed").filter(|x| x.is_number()) {
                    m.entry("playbackSpeed").or_insert(n);
                }
            }
        }
        ExportOptions::deserialize(v).map_err(serde::de::Error::custom)
    }
}

impl Serialize for ExportOptions {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        ExportOptions::serialize(self, s)
    }
}

/// One range of one input file. A join concatenates a list of these, in order; the pieces may
/// come from different files.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Piece {
    pub input: PathBuf,
    /// Seconds from the start of `input`, as for `ExportOptions::start`.
    pub start: f64,
    pub end: f64,
    /// Playback speed of this piece (0.25-4); absent is 1.
    #[serde(default)]
    pub speed: Option<f64>,
    /// Gain of this piece's audio (0-2); absent is 1.
    #[serde(default)]
    pub volume: Option<f64>,
}

impl Piece {
    /// Length in the source.
    pub fn length(&self) -> f64 {
        self.end - self.start
    }
}

/// What this ffmpeg build can do.
#[derive(Debug, Clone, Default)]
pub struct Caps {
    pub encoders: BTreeSet<String>,
    /// Hardware encoders whose test encode succeeded.
    pub hw: Vec<String>,
    /// Filters of this build; empty means not checked (everything is assumed to exist).
    pub filters: BTreeSet<String>,
    /// Transitions of the `xfade` filter.
    pub xfade: BTreeSet<String>,
}

impl Caps {
    pub fn has(&self, e: &str) -> bool {
        self.encoders.contains(e)
    }

    fn filter(&self, f: &str) -> bool {
        self.filters.is_empty() || self.filters.contains(f)
    }

    fn xfade_has(&self, t: &str) -> bool {
        self.filters.is_empty() || self.xfade.contains(t)
    }
}

fn transition_ok(style: TransitionStyle, caps: &Caps) -> bool {
    let all = |f: &[&str]| f.iter().all(|x| caps.filter(x));
    match style {
        TransitionStyle::Cut => true,
        TransitionStyle::Crossfade => all(&["xfade", "acrossfade"]) && caps.xfade_has("fade"),
        TransitionStyle::Black | TransitionStyle::Flash => all(&["xfade", "acrossfade"]) && caps.xfade_has("custom"),
        TransitionStyle::Whip | TransitionStyle::Zoom => all(&["xfade", "acrossfade", "gblur"]) && caps.xfade_has("custom"),
        TransitionStyle::Glitch => all(&["rgbashift", "noise", "concat"]),
    }
}

/// The `Effects` field names this build cannot do.
fn effects_ok(name: &str, caps: &Caps) -> bool {
    let all = |f: &[&str]| f.iter().all(|x| caps.filter(x));
    match name {
        "fadeIn" | "fadeOut" => all(&["fade", "afade"]),
        "bars" => all(&["drawbox"]),
        "pop" => all(&["eq"]),
        "sharpen" => all(&["unsharp"]),
        _ => all(&["crop", "scale", "split", "gblur", "overlay"]),
    }
}

pub fn unavailable_transitions(caps: &Caps) -> Vec<String> {
    ALL_TRANSITIONS.iter().filter(|s| !transition_ok(**s, caps)).map(|s| s.name().to_string()).collect()
}

pub fn unavailable_effects(caps: &Caps) -> Vec<String> {
    ["fadeIn", "fadeOut", "bars", "pop", "sharpen", "aspect"].into_iter().filter(|n| !effects_ok(n, caps)).map(String::from).collect()
}

/// The first effect that is on but missing from this build.
fn missing_effect(e: &Effects, caps: &Caps) -> Option<&'static str> {
    [(e.fade_in > 0.0, "fadeIn"), (e.fade_out > 0.0, "fadeOut"), (e.bars, "bars"), (e.pop, "pop"), (e.sharpen, "sharpen"), (e.aspect.is_some(), "aspect")]
        .into_iter()
        .find(|(on, n)| *on && !effects_ok(n, caps))
        .map(|(_, n)| n)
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

/// Encoder for `codec`: the one asked for if it works, else a verified hardware one when
/// allowed, else software.
fn pick_encoder(codec: Codec, choice: &str, gpu: bool, caps: &Caps) -> Option<String> {
    let software = || caps.has(codec.software()).then(|| codec.software().to_string());
    match choice {
        "cpu" => return software(),
        "" | "auto" => {}
        name => {
            if codec.hardware().contains(&name) && caps.hw.iter().any(|x| x == name) {
                return Some(name.to_string());
            }
        }
    }
    let wants_gpu = gpu || !matches!(choice, "" | "auto");
    if wants_gpu {
        if let Some(hw) = codec.hardware().iter().find(|h| caps.hw.iter().any(|x| x == *h)) {
            return Some(hw.to_string());
        }
    }
    software()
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

/// Encoder name plus its preset for `speed` (Balanced is the quality baseline).
fn encoder_base(enc: &str, speed: Speed, apple_tag: bool) -> Vec<String> {
    let i = speed as usize;
    let pick = |t: [&str; 3]| t[i].to_string();
    let mut v = s(&["-c:v", enc]);
    match enc {
        "libx264" => v.extend(["-preset".into(), pick(["veryfast", "medium", "slow"]), "-pix_fmt".into(), "yuv420p".into()]),
        "libx265" => v.extend(["-preset".into(), pick(["veryfast", "fast", "medium"]), "-pix_fmt".into(), "yuv420p".into()]),
        "libsvtav1" => v.extend(["-preset".into(), pick(["10", "8", "5"]), "-pix_fmt".into(), "yuv420p".into()]),
        "libvpx-vp9" => v.extend(
            ["-deadline".into(), "good".into(), "-cpu-used".into(), pick(["5", "4", "2"]), "-row-mt".into(), "1".into(), "-pix_fmt".into(), "yuv420p".into()],
        ),
        e if e.ends_with("_nvenc") => v.extend(["-preset".into(), pick(["p3", "p5", "p7"]), "-pix_fmt".into(), "yuv420p".into()]),
        e if e.ends_with("_amf") => v.extend(["-quality".into(), pick(["speed", "balanced", "quality"]), "-pix_fmt".into(), "yuv420p".into()]),
        e if e.ends_with("_qsv") => v.extend(["-preset".into(), pick(["veryfast", "medium", "slow"]), "-pix_fmt".into(), "nv12".into()]),
        e if e.ends_with("_videotoolbox") => v.extend(s(&["-allow_sw", "1", "-pix_fmt", "yuv420p"])),
        _ => {}
    }
    if apple_tag && matches!(enc, "libx265") || apple_tag && enc.starts_with("hevc_") {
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

/// The CRF/CQ number behind a quality level, per encoder.
fn level_crf(enc: &str, l: Level) -> u32 {
    let t = match enc {
        "libx264" => [20, 23, 28],
        "libx265" => [22, 26, 30],
        "libsvtav1" => [28, 35, 42],
        "libvpx-vp9" => [28, 33, 38],
        e if e.ends_with("_nvenc") => [19, 23, 28],
        _ => [20, 24, 29],
    };
    t[l as usize]
}

/// Constant-quality rate control at CRF/CQ `v` (clamped to the encoder's range); None when the
/// encoder has no reliable CQ mode.
fn crf_args(enc: &str, v: u32) -> Option<Vec<String>> {
    Some(match enc {
        "libx264" | "libx265" => vec!["-crf".into(), v.min(51).to_string()],
        "libsvtav1" => vec!["-crf".into(), v.min(63).to_string()],
        "libvpx-vp9" => vec!["-crf".into(), v.min(63).to_string(), "-b:v".into(), "0".into()],
        e if e.ends_with("_nvenc") => vec!["-rc".into(), "vbr".into(), "-cq".into(), v.min(51).to_string(), "-b:v".into(), "0".into()],
        e if e.ends_with("_amf") => {
            let n = v.min(51).to_string();
            vec!["-rc".into(), "cqp".into(), "-qp_i".into(), n.clone(), "-qp_p".into(), n.clone(), "-qp_b".into(), n]
        }
        e if e.ends_with("_qsv") => vec!["-global_quality".into(), v.clamp(1, 51).to_string()],
        _ => return None,
    })
}

/// Args for a hardware test encode, using the same rate-control flags as a real export.
pub fn hw_test_args(enc: &str) -> Vec<OsString> {
    let mut a = s(&["-hide_banner", "-nostdin", "-v", "error", "-f", "lavfi", "-i", "testsrc2=size=320x240:rate=30", "-t", "0.5"]);
    a.extend(encoder_base(enc, Speed::Balanced, true));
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

/// (video bps, audio bps) for `target_bytes` over `length` seconds. `audio_kbps` is the total
/// across the `tracks` audio tracks; without it every track gets the bitrate one would.
pub fn split_budget(target_bytes: u64, length: f64, has_audio: bool, audio_kbps: Option<u32>, tracks: u32) -> Result<(f64, u64), String> {
    if length <= 0.0 {
        return Err("Select a range first".into());
    }
    let total = target_bytes as f64 * 8.0 * SAFETY / length;
    let audio = if has_audio { audio_kbps.map(|k| k as u64 * 1000).unwrap_or_else(|| audio_bps_for(total) * tracks.max(1) as u64) } else { 0 };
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
    /// Total across the output's audio tracks.
    pub audio_kbps: Option<u32>,
    /// Audio tracks the output will have.
    pub audio_tracks: usize,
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
    amap: Vec<String>,
    video: Vec<String>,
    rate: Rate,
    audio: Vec<String>,
    muxer: Vec<String>,
    two_pass: TwoPass,
    /// A join: the inputs in order (empty for a single selection).
    pieces: Vec<Piece>,
    /// Stream-copy join: one copy plan per piece (cut to temp files, then concatenated).
    cuts: Vec<Plan>,
}

/// Work-folder names of a stream-copy join (relative: ffmpeg runs with the work folder as cwd).
pub const CONCAT_LIST: &str = "snip-cuts.txt";

fn cut_name(i: usize, ext: &str) -> String {
    format!("snip-cut-{i}.{ext}")
}

fn base_flags() -> Vec<OsString> {
    s(&["-hide_banner", "-nostdin", "-y", "-v", "error", "-progress", "pipe:1", "-nostats"]).into_iter().map(OsString::from).collect()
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

    /// The ffmpeg command(s) as typed in a shell, for display.
    pub fn command_line(&self, input: &Path, output: &Path) -> String {
        let quote = |a: &OsString| {
            let t = a.to_string_lossy();
            if !t.is_empty() && t.chars().all(|c| c.is_alphanumeric() || "-_./:=,+@%".contains(c)) {
                t.into_owned()
            } else {
                format!("\"{}\"", t.replace('"', "\\\""))
            }
        };
        let runs: Vec<String> = self.argv(input, output).iter().map(|a| format!("ffmpeg {}", a.iter().map(quote).collect::<Vec<_>>().join(" "))).collect();
        runs.join(" && ")
    }

    /// A stream-copy join: cut every piece to a temp file, then concatenate (see `argv`).
    pub fn is_copy_join(&self) -> bool {
        !self.cuts.is_empty()
    }

    /// Length of the piece cut by run `i` of a stream-copy join.
    pub fn cut_length(&self, i: usize) -> f64 {
        self.cuts.get(i).map_or(self.length, |c| c.length)
    }

    /// The concat demuxer's list file for a stream-copy join.
    pub fn concat_list(&self) -> String {
        (0..self.cuts.len()).map(|i| format!("file '{}'\n", cut_name(i, self.ext))).collect()
    }

    pub fn passes(&self) -> usize {
        if self.two_pass == TwoPass::No { 1 } else { 2 }
    }

    /// One argv per ffmpeg invocation (two for two-pass). Run with the job's work dir as cwd.
    /// For a join `input` is unused: the plan carries its pieces. A stream-copy join is one cut
    /// per piece followed by the concatenation.
    pub fn argv(&self, input: &Path, output: &Path) -> Vec<Vec<OsString>> {
        if self.is_copy_join() {
            let mut runs: Vec<Vec<OsString>> = Vec::new();
            for (i, (cut, piece)) in self.cuts.iter().zip(&self.pieces).enumerate() {
                runs.extend(cut.argv(&piece.input, Path::new(&cut_name(i, self.ext))));
            }
            let mut a = base_flags();
            a.extend(s(&["-f", "concat", "-safe", "0", "-i", CONCAT_LIST, "-c", "copy"]).into_iter().map(OsString::from));
            if self.ext == "mp4" {
                a.extend(s(&["-movflags", "+faststart"]).into_iter().map(OsString::from));
            }
            a.push(output.as_os_str().to_owned());
            runs.push(a);
            return runs;
        }
        let head = || {
            let mut a = base_flags();
            if self.pieces.is_empty() {
                if self.start > 0.0005 {
                    a.extend(["-ss".into(), format!("{:.3}", self.start).into()]);
                }
                a.extend(["-i".into(), input.as_os_str().to_owned()]);
                a.extend(["-t".into(), format!("{:.3}", self.length).into()]);
            } else {
                for pc in &self.pieces {
                    if pc.start > 0.0005 {
                        a.extend(["-ss".into(), format!("{:.3}", pc.start).into()]);
                    }
                    a.extend(["-t".into(), format!("{:.3}", pc.length()).into(), "-i".into(), pc.input.as_os_str().to_owned()]);
                }
            }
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
        for m in self.vmap.iter().chain(&self.amap) {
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

/// Audio streams the export includes, sorted and unique.
fn selected_tracks(p: &Probe, o: &ExportOptions) -> Result<Vec<usize>, String> {
    let n = p.audio.len();
    let Some(list) = &o.audio else { return Ok((0..n).collect()) };
    let mut v = list.clone();
    v.sort_unstable();
    v.dedup();
    if n == 0 {
        return Ok(vec![]);
    }
    if let Some(i) = v.iter().find(|i| **i >= n) {
        return Err(format!("Audio track {} does not exist", i + 1));
    }
    Ok(v)
}

/// The selected audio: what to `-map` (one per output track), the filter graph that makes it, the
/// widest source layout.
struct AudioMap {
    maps: Vec<String>,
    graph: Option<String>,
    channels: u32,
    tracks: Vec<usize>,
}

/// A number for a filter option: up to four decimals, no trailing zeros.
fn num(x: f64) -> String {
    let t = format!("{x:.4}");
    t.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn is_one(x: f64) -> bool {
    (x - 1.0).abs() < 1e-6
}

fn speed_of(v: Option<f64>) -> Result<f64, String> {
    match v {
        None => Ok(1.0),
        Some(x) if x.is_finite() && (0.25..=4.0).contains(&x) => Ok(x),
        _ => Err("Speed must be between 0.25 and 4".into()),
    }
}

fn volume_of(v: Option<f64>) -> Result<f64, String> {
    match v {
        None => Ok(1.0),
        Some(x) if x.is_finite() && (0.0..=2.0).contains(&x) => Ok(x),
        _ => Err("Volume must be between 0 and 2".into()),
    }
}

/// `atempo` steps for `speed` (one filter covers 0.5-2).
fn atempo(speed: f64) -> Vec<String> {
    if is_one(speed) {
        vec![]
    } else if speed < 0.5 {
        vec!["atempo=0.5".into(), format!("atempo={}", num(speed / 0.5))]
    } else if speed > 2.0 {
        vec!["atempo=2".into(), format!("atempo={}", num(speed / 2.0))]
    } else {
        vec![format!("atempo={}", num(speed))]
    }
}

/// Speed and gain of one piece or selection.
fn piece_audio(speed: f64, volume: f64) -> Vec<String> {
    let mut af = atempo(speed);
    if !is_one(volume) {
        af.push(format!("volume={}", num(volume)));
    }
    af
}

/// Fade lengths clamped to the output: (in, out).
fn fades(o: &ExportOptions, length: f64) -> (f64, f64) {
    let clean = |x: f64| if x.is_finite() { x.clamp(0.0, length) } else { 0.0 };
    let (a, b) = (clean(o.effects.fade_in), clean(o.effects.fade_out));
    if a + b > length && a + b > 0.0 {
        (a * length / (a + b), b * length / (a + b))
    } else {
        (a, b)
    }
}

/// Gain, loudness normalisation and fades, applied to the mixed audio (`speed` and `volume` come
/// first: the selection's own).
fn audio_filters(o: &ExportOptions, speed: f64, volume: f64, length: f64) -> Vec<String> {
    let mut af = piece_audio(speed, volume);
    if o.gain_db.is_finite() && o.gain_db.abs() >= 0.005 {
        af.push(format!("volume={}dB", fmt_mb(o.gain_db)));
    }
    if o.normalize {
        af.push("loudnorm=I=-16:TP=-1.5:LRA=11".into());
        af.push("aresample=48000".into());
    }
    let (fi, fo) = fades(o, length);
    if fi > 0.0 {
        af.push(format!("afade=t=in:st=0:d={}", num(fi)));
    }
    if fo > 0.0 {
        af.push(format!("afade=t=out:st={}:d={}", num(length - fo), num(fo)));
    }
    af
}

/// Whether several ticked tracks stay separate: asked for, and the output can hold them (MP3 and
/// M4A are made of one mix; a GIF has no audio).
fn keeps_separate(o: &ExportOptions) -> bool {
    o.audio_mode == AudioMode::Separate && (o.goal == Goal::Copy || !matches!(o.format, Format::Mp3 | Format::M4a | Format::Gif))
}

/// `-disposition` arguments making the first of `n` audio tracks the default.
fn default_track(n: usize) -> Vec<String> {
    if n < 2 {
        return vec![];
    }
    let mut v = s(&["-disposition:a:0", "default"]);
    for k in 1..n {
        v.extend([format!("-disposition:a:{k}"), "0".into()]);
    }
    v
}

fn audio_mapping(p: &Probe, o: &ExportOptions, af: Vec<String>) -> Result<Option<AudioMap>, String> {
    let tracks = selected_tracks(p, o)?;
    if tracks.is_empty() {
        return Ok(None);
    }
    let channels = tracks.iter().map(|i| p.audio[*i].channels).max().unwrap_or(2);
    if tracks.len() > 1 && keeps_separate(o) {
        let mut maps = Vec::new();
        let mut parts = Vec::new();
        for (k, i) in tracks.iter().enumerate() {
            if af.is_empty() {
                maps.push(format!("0:a:{i}"));
            } else {
                maps.push(format!("[a{k}]"));
                parts.push(format!("[0:a:{i}]{}[a{k}]", af.join(",")));
            }
        }
        return Ok(Some(AudioMap { maps, graph: (!parts.is_empty()).then(|| parts.join(";")), channels, tracks }));
    }
    let (map, graph) = match tracks.len() {
        1 if af.is_empty() => (format!("0:a:{}", tracks[0]), None),
        1 => ("[a]".into(), Some(format!("[0:a:{}]{}[a]", tracks[0], af.join(",")))),
        n => {
            let inputs: String = tracks.iter().map(|i| format!("[0:a:{i}]")).collect();
            let mut g = format!("{inputs}amix=inputs={n}:duration=longest:normalize=0");
            for f in &af {
                g.push(',');
                g.push_str(f);
            }
            g.push_str("[a]");
            ("[a]".into(), Some(g))
        }
    };
    Ok(Some(AudioMap { maps: vec![map], graph, channels, tracks }))
}

fn audio_encode(codec: &str, kbps: u32, src_channels: u32, ch: Channels) -> Vec<String> {
    let mut v = vec!["-c:a".into(), codec.into(), "-b:a".into(), format!("{kbps}k")];
    match ch {
        Channels::Mono => v.extend(s(&["-ac", "1"])),
        Channels::Stereo => v.extend(s(&["-ac", "2"])),
        Channels::Auto if src_channels > 2 => v.extend(s(&["-ac", "2"])),
        Channels::Auto => {}
    }
    v
}

const MP3_RATES: [u32; 14] = [32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320];

fn snap_mp3(kbps: u32) -> u32 {
    MP3_RATES.iter().copied().filter(|r| *r <= kbps).max().unwrap_or(32)
}

/// Whether an audio stream of `codec` can be copied into `c`.
fn audio_copy_fits(c: Container, codec: &str) -> bool {
    match c {
        Container::Webm => matches!(codec, "opus" | "vorbis"),
        Container::Mp4 => matches!(codec, "aac" | "mp3" | "opus" | "alac" | "ac3" | "eac3" | "flac"),
        Container::Mov => matches!(codec, "aac" | "mp3" | "alac" | "ac3" | "eac3" | "pcm_s16le" | "pcm_s24le"),
        Container::Mkv => true,
    }
}

/// Containers a format can be put in, the format's own first.
pub fn containers_for(f: Format) -> &'static [Container] {
    match f {
        Format::Mp4H264 | Format::Mp4H265 => &[Container::Mp4, Container::Mkv, Container::Mov],
        Format::Mp4Av1 => &[Container::Mp4, Container::Mkv, Container::Webm],
        Format::WebmVp9 => &[Container::Webm, Container::Mkv, Container::Mp4],
        _ => &[],
    }
}

fn container_for(f: Format, over: Option<Container>) -> Result<Container, String> {
    let allowed = containers_for(f);
    let first = *allowed.first().ok_or("This format has no container choice")?;
    match over {
        None => Ok(first),
        Some(c) if allowed.contains(&c) => Ok(c),
        Some(c) => Err(format!("{} can't go in {}", format_codec(f).map(Codec::label).unwrap_or("This format"), c.label())),
    }
}

/// `-c:a` arguments for a video export and the total bitrate to show (None when copied);
/// `auto_kbps` is for one track. Every output track is encoded like a single one.
fn audio_out(p: &Probe, o: &ExportOptions, am: &AudioMap, c: Container, auto_kbps: u32, size_goal: bool, caps: &Caps) -> Result<(Vec<String>, Option<u32>), String> {
    let n = am.maps.len();
    let filtered = am.graph.is_some() || o.channels != Channels::Auto;
    let srcs: Vec<&AudioTrack> = am.tracks.iter().map(|i| &p.audio[*i]).collect();
    let fit = srcs.iter().find(|t| !audio_copy_fits(c, &t.codec));
    let copy = match o.audio_codec {
        AudioCodec::Copy => {
            if filtered || srcs.is_empty() {
                return Err("Copying audio needs one track and no gain, normalising or channel change".into());
            }
            if let Some(t) = fit {
                return Err(format!("{} audio can't be copied into {}", t.codec.to_uppercase(), c.label()));
            }
            true
        }
        AudioCodec::Auto => !filtered && !size_goal && o.audio_kbps.is_none() && !srcs.is_empty() && fit.is_none(),
        _ => false,
    };
    if copy {
        let mut args = s(&["-c:a", "copy"]);
        args.extend(default_track(n));
        return Ok((args, srcs.iter().map(|t| t.bitrate).sum::<Option<u64>>().map(|b| (b / 1000) as u32)));
    }
    let (codec, name) = match o.audio_codec {
        AudioCodec::Aac => ("aac", "AAC"),
        AudioCodec::Opus => ("libopus", "Opus"),
        AudioCodec::Mp3 => ("libmp3lame", "MP3"),
        _ if c == Container::Webm => ("libopus", "Opus"),
        _ => ("aac", "AAC"),
    };
    let ok = match codec {
        "libopus" => c != Container::Mov,
        _ => c != Container::Webm,
    };
    if !ok {
        return Err(format!("{} can't hold {name} audio", c.label()));
    }
    if !caps.has(codec) {
        return Err(format!("This ffmpeg build has no {codec} encoder"));
    }
    let mut kbps = o.audio_kbps.map(|k| k.clamp(32, 320)).unwrap_or(auto_kbps);
    if codec == "libmp3lame" {
        kbps = snap_mp3(kbps);
    }
    let mut args = audio_encode(codec, kbps, am.channels, o.channels);
    args.extend(default_track(n));
    Ok((args, Some(kbps * n as u32)))
}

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

fn even(x: f64) -> u32 {
    ((x / 2.0).round() as u32).max(1) * 2
}

/// Several pieces being joined: the pieces and what each file contains.
struct Join<'a> {
    pieces: &'a [Piece],
    probes: &'a [&'a Probe],
}

/// Build the plan for `opts` on the file described by `p`.
pub fn build(p: &Probe, o: &ExportOptions, caps: &Caps) -> Result<Plan, String> {
    build_inner(p, o, caps, None)
}

/// Build the plan that joins `pieces` (probed as `probes`, same order) into one output, encoded
/// once. The selection fields of `o` are ignored; every other option applies to the whole.
/// Picture and audio are normalised to one size, frame rate and layout (those of the first
/// piece unless `o` says otherwise); pieces of another shape are letterboxed, never stretched,
/// and a piece without audio is silent. With the original-quality goal the pieces are cut with
/// stream copy and concatenated without re-encoding (`Plan::is_copy_join`).
pub fn build_join(pieces: &[Piece], probes: &[&Probe], o: &ExportOptions, caps: &Caps) -> Result<Plan, String> {
    if pieces.is_empty() || pieces.len() != probes.len() {
        return Err("Add at least one piece".into());
    }
    let first = ExportOptions { start: pieces[0].start, end: pieces[0].end, ..o.clone() };
    if pieces.len() == 1 {
        return build(probes[0], &first, caps);
    }
    build_inner(probes[0], &first, caps, Some(Join { pieces, probes }))
}

/// The tracks of each piece that the export includes (ticked and present in that piece).
fn join_tracks(j: &Join, o: &ExportOptions) -> Vec<Vec<usize>> {
    j.probes
        .iter()
        .map(|p| {
            let mut v: Vec<usize> = match &o.audio {
                None => (0..p.audio.len()).collect(),
                Some(l) => l.iter().copied().filter(|i| *i < p.audio.len()).collect(),
            };
            v.sort_unstable();
            v.dedup();
            v
        })
        .collect()
}

/// The tracks a join keeps separate: how many each piece supplies, when they all supply the same
/// number (at least two) and the output can hold them.
fn join_separate(tracks: &[Vec<usize>], o: &ExportOptions) -> Option<usize> {
    let n = tracks.first()?.len();
    (n >= 2 && keeps_separate(o) && tracks.iter().all(|t| t.len() == n)).then_some(n)
}

/// Audio of a join: present when any piece has a ticked track. The graph is filled in later.
fn join_audio_map(j: &Join, o: &ExportOptions) -> Option<AudioMap> {
    let tracks = join_tracks(j, o);
    let (i, t) = tracks.iter().enumerate().find(|(_, t)| !t.is_empty())?;
    let channels = t.iter().map(|k| j.probes[i].audio[*k].channels).max().unwrap_or(2);
    let maps = match join_separate(&tracks, o) {
        Some(n) => (0..n).map(|k| format!("[o{k}]")).collect(),
        None => vec!["[a]".into()],
    };
    Some(AudioMap { maps, graph: Some(String::new()), channels, tracks: vec![] })
}

/// How one boundary between two joined pieces is made.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Hard,
    /// The pieces overlap by this many seconds.
    Overlap(TransitionStyle, f64),
    /// A hard cut with a glitch window of this many seconds around it.
    Glitch(f64),
}

impl Kind {
    fn overlap(self) -> f64 {
        match self {
            Kind::Overlap(_, d) => d,
            _ => 0.0,
        }
    }
}

/// The boundary kinds of a join (one per gap): the transition applies where its scope says.
fn boundary_kinds(pieces: &[Piece], t: Option<Transition>) -> Vec<Kind> {
    (1..pieces.len())
        .map(|i| match t {
            Some(t) if t.seconds.is_finite() && t.seconds > 0.0 && t.style != TransitionStyle::Cut => {
                if t.scope == Scope::Videos && pieces[i - 1].input == pieces[i].input {
                    Kind::Hard
                } else if t.style.overlaps() {
                    Kind::Overlap(t.style, t.seconds)
                } else {
                    Kind::Glitch(t.seconds)
                }
            }
            _ => Kind::Hard,
        })
        .collect()
}

/// The pixel of plane `PLANE` of input `f` ("a" or "b") at (x, y), for an `xfade` expression.
fn plane_at(f: &str, x: &str, y: &str) -> String {
    format!("if(eq(PLANE,0),{f}0({x},{y}),if(eq(PLANE,1),{f}1({x},{y}),{f}2({x},{y})))")
}

/// Whip pan: both pictures slide left, eased, so the swipe is fast in the middle.
fn whip_expr() -> String {
    let q = "(1-P)";
    let off = format!("(({q}*{q}*(3-2*{q}))*W)");
    format!("if(lt(X+{off},W),{},{})", plane_at("a", &format!("X+{off}"), "Y"), plane_at("b", &format!("X+{off}-W"), "Y"))
}

/// Punch-in: the outgoing picture zooms in, the next one starts zoomed and settles; the cut is
/// hidden at the deepest zoom.
fn zoom_expr() -> String {
    let z = "(1+1.2*(1-abs(1-2*P))*(1-abs(1-2*P)))";
    let (cx, cy) = (format!("(W/2+(X-W/2)/{z})"), format!("(H/2+(Y-H/2)/{z})"));
    let k = "clip((0.55-P)/0.1,0,1)";
    format!("{}*(1-{k})+{}*{k}", plane_at("a", &cx, &cy), plane_at("b", &cx, &cy))
}

/// Dip: the outgoing picture goes to black (or white, faster and punchier), the next one comes
/// back from it; exactly black or white in the middle.
fn dip_expr(white: bool) -> String {
    let m = "(1-abs(1-2*P))";
    let e = if white { format!("pow({m},0.7)") } else { format!("({m}*{m}*(3-2*{m}))") };
    let c = if white { "if(eq(PLANE,0),235,128)" } else { "if(eq(PLANE,0),16,128)" };
    format!("if(gt(P,0.5),A,B)*(1-{e})+{c}*{e}")
}

fn xfade_of(style: TransitionStyle, d: f64, offset: f64) -> String {
    let expr = match style {
        TransitionStyle::Black => dip_expr(false),
        TransitionStyle::Flash => dip_expr(true),
        TransitionStyle::Whip => whip_expr(),
        TransitionStyle::Zoom => zoom_expr(),
        _ => return format!("xfade=transition=fade:duration={d:.3}:offset={offset:.3}"),
    };
    format!("xfade=transition=custom:duration={d:.3}:offset={offset:.3}:expr='{expr}'")
}

/// Filters that act only for a stretch of the output: `parts` are (from, to, option) fractions of
/// `[t0, t0 + d]`.
fn windows(filter: &str, t0: f64, d: f64, parts: &[(f64, f64, String)]) -> Vec<String> {
    parts.iter().map(|(a, b, opt)| format!("{filter}={opt}:enable='between(t,{:.3},{:.3})'", t0 + a * d, t0 + b * d)).collect()
}

/// Motion blur and glitch windows for the boundary that starts at `t0` (output time).
fn boundary_effects(kind: Kind, t0: f64, frame_w: u32) -> Vec<String> {
    match kind {
        Kind::Overlap(TransitionStyle::Whip, d) => {
            windows("gblur", t0, d, &[(0.0, 0.25, "sigma=6:sigmaV=0:steps=2".into()), (0.25, 0.75, "sigma=30:sigmaV=0:steps=2".into()), (0.75, 1.0, "sigma=6:sigmaV=0:steps=2".into())])
        }
        Kind::Overlap(TransitionStyle::Zoom, d) => {
            windows("gblur", t0, d, &[(0.2, 0.4, "sigma=3:steps=2".into()), (0.4, 0.6, "sigma=10:steps=2".into()), (0.6, 0.8, "sigma=3:steps=2".into())])
        }
        // t0 is the cut: the window runs half before it and half after.
        Kind::Glitch(w) => {
            let u = (frame_w / 60).clamp(3, 40) as i32;
            let start = t0 - w / 2.0;
            let mut v = windows(
                "rgbashift",
                start,
                w,
                &[
                    (0.0, 0.3, format!("rh={}:bh={}:gv={}", -u, u, u / 2)),
                    (0.3, 0.6, format!("rh={}:bh={}:gv={}:rv={}", -3 * u, 3 * u, -u, u / 2)),
                    (0.6, 1.0, format!("rh={}:bh={}", u, -u)),
                ],
            );
            v.extend(windows("noise", start, w, &[(0.3, 0.6, "alls=60:allf=t".into())]));
            v
        }
        _ => vec![],
    }
}

/// Per-piece picture chains (`pre` first, then speed, the common frame rate and size with
/// letterboxing) and the join of them into `out`: a concat, or the boundaries one by one. Also
/// the filters to run on the joined picture (motion blur, glitch). `lens` are output lengths.
#[allow(clippy::too_many_arguments)]
fn join_video_graph(pieces: &[Piece], speeds: &[f64], lens: &[f64], pre: &[String], fps: f64, (w, h): (u32, u32), kinds: &[Kind], out: &str) -> (String, Vec<String>) {
    let n = pieces.len();
    let pre = if pre.is_empty() { String::new() } else { format!("{},", pre.join(",")) };
    let timebase = if kinds.iter().all(|k| *k == Kind::Hard) { "" } else { ",settb=AVTB" };
    let mut g: Vec<String> = (0..n)
        .map(|i| {
            let speed = if is_one(speeds[i]) { String::new() } else { format!("setpts=(PTS-STARTPTS)/{},", num(speeds[i])) };
            format!(
                "[{i}:v:0]{pre}{speed}fps={},scale={w}:{h}:force_original_aspect_ratio=decrease:force_divisible_by=2,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2,setsar=1,format=yuv420p,setpts=PTS-STARTPTS{timebase}[v{i}]",
                fmt_fps(fps)
            )
        })
        .collect();
    let mut post: Vec<String> = Vec::new();
    if kinds.iter().all(|k| *k == Kind::Hard) {
        let ins: String = (0..n).map(|i| format!("[v{i}]")).collect();
        g.push(format!("{ins}concat=n={n}:v=1:a=0{out}"));
    } else {
        // Each boundary starts at the length of what has been joined so far (minus the overlap).
        let mut joined = lens[0];
        for i in 1..n {
            let from = if i == 1 { "[v0]".to_string() } else { format!("[x{}]", i - 1) };
            let to = if i == n - 1 { out.to_string() } else { format!("[x{i}]") };
            let kind = kinds[i - 1];
            match kind {
                Kind::Overlap(style, d) => {
                    g.push(format!("{from}[v{i}]{}{to}", xfade_of(style, d, joined - d)));
                    post.extend(boundary_effects(kind, joined - d, w));
                }
                Kind::Hard | Kind::Glitch(_) => {
                    g.push(format!("{from}[v{i}]concat=n=2:v=1:a=0{to}"));
                    post.extend(boundary_effects(kind, joined, w));
                }
            }
            joined += lens[i] - kind.overlap();
        }
    }
    (g.join(";"), post)
}

/// Per-piece audio (the ticked tracks mixed, 48 kHz, one layout, exactly the piece's length,
/// then its speed and volume; silence when the piece has none), joined, then the whole's
/// gain/normalisation/fades `af`, into `[a]`. Overlapping boundaries crossfade; the others cut.
/// With `sep` = k, each piece supplies only its k-th ticked track, and the result is `[o<k>]`.
#[allow(clippy::too_many_arguments)]
fn join_audio_graph(pieces: &[Piece], speeds: &[f64], vols: &[f64], lens: &[f64], tracks: &[Vec<usize>], sep: Option<usize>, mono: bool, af: &[String], kinds: &[Kind]) -> String {
    let sfx = sep.map(|k| format!("t{k}")).unwrap_or_default();
    let layout = if mono { "mono" } else { "stereo" };
    let fmt = format!("aformat=sample_fmts=fltp:sample_rates=48000:channel_layouts={layout}");
    let mut g: Vec<String> = pieces
        .iter()
        .zip(tracks)
        .enumerate()
        .map(|(i, (pc, t))| {
            let t = &match sep {
                Some(k) => vec![t[k]],
                None => t.clone(),
            };
            let len = format!("{:.3}", pc.length());
            let own = piece_audio(speeds[i], vols[i]);
            let own = if own.is_empty() { String::new() } else { format!(",{}", own.join(",")) };
            let tail = format!("{fmt},apad=whole_dur={len},atrim=duration={len},asetpts=PTS-STARTPTS{own}[a{i}{sfx}]");
            match t.len() {
                0 => format!("anullsrc=r=48000:cl={layout},atrim=duration={:.3},asetpts=PTS-STARTPTS[a{i}{sfx}]", lens[i]),
                1 => format!("[{i}:a:{}]{tail}", t[0]),
                n => {
                    let ins: String = t.iter().map(|k| format!("[{i}:a:{k}]")).collect();
                    format!("{ins}amix=inputs={n}:duration=longest:normalize=0,{tail}")
                }
            }
        })
        .collect();
    let n = pieces.len();
    let fin = sep.map_or_else(|| "[a]".to_string(), |k| format!("[o{k}]"));
    let ac = format!("[ac{sfx}]");
    let last = if af.is_empty() { fin.clone() } else { ac.clone() };
    if kinds.iter().all(|k| *k == Kind::Hard) {
        let ins: String = (0..n).map(|i| format!("[a{i}{sfx}]")).collect();
        g.push(format!("{ins}concat=n={n}:v=0:a=1{last}"));
    } else {
        for i in 1..n {
            let from = if i == 1 { format!("[a0{sfx}]") } else { format!("[y{}{sfx}]", i - 1) };
            let to = if i == n - 1 { last.clone() } else { format!("[y{i}{sfx}]") };
            match kinds[i - 1] {
                Kind::Overlap(_, d) => g.push(format!("{from}[a{i}{sfx}]acrossfade=d={d:.3}:c1=tri:c2=tri{to}")),
                _ => g.push(format!("{from}[a{i}{sfx}]concat=n=2:v=0:a=1{to}")),
            }
        }
    }
    if !af.is_empty() {
        g.push(format!("{ac}{}{fin}", af.join(",")));
    }
    g.join(";")
}

/// A picture made to another shape: how, the frame it has before any scaling, and for a crop off
/// the centre the top-left corner of the box.
type Shape = (Fill, (u32, u32), Option<(u32, u32)>);

/// The frame a source frame becomes at the effects' aspect ratio, `None` when that is the frame
/// itself. Crop: the largest even box of the shape inside it, divided by the frame's zoom (at least
/// 16 px a side), placed by the frame's x and y. Blur: as short as the source, scaled down when
/// that is longer than the source's long side.
fn reframe(e: &Effects, (w, h): (u32, u32)) -> Option<Shape> {
    let a = e.aspect?;
    let mut at = None;
    let frame = match e.fill {
        Fill::Crop => {
            let fit = |side: u32, num: f64, den: f64| (((side as f64 * num / den + 1e-6).floor() as u32) & !1).max(2);
            let (bw, bh) = if w as f64 / h as f64 > a.ratio() { (fit(h, a.w, a.h), h) } else { (w, fit(w, a.h, a.w)) };
            if e.frame == Frame::default() {
                (bw, bh)
            } else {
                let k = (1.0 / e.frame.zoom.clamp(1.0, 8.0)).max(16.0 / bw.min(bh) as f64).min(1.0);
                let (zw, zh) = (fit(bw, k, 1.0), fit(bh, k, 1.0));
                let place = |room: u32, t: f64| (room as f64 * t.clamp(0.0, 1.0) / 2.0).round() as u32 * 2;
                at = Some((place(w - zw, e.frame.x), place(h - zh, e.frame.y)));
                (zw, zh)
            }
        }
        Fill::Blur => {
            let short = w.min(h) as f64;
            let (bw, bh) = if a.ratio() >= 1.0 { (short * a.ratio(), short) } else { (short, short / a.ratio()) };
            let k = (w.max(h) as f64 / bw.max(bh)).min(1.0);
            (even(bw * k), even(bh * k))
        }
    };
    (frame != (w, h)).then_some((e.fill, frame, at))
}

/// Picture effects after the pieces are one: `head` filters, then (when reframed) the new shape at
/// `out`, then `tail`, as one graph from `inl` to `outl`. A tail ending in its own labels (the GIF
/// split) passes `""`.
fn fx_graph(inl: &str, head: &[String], shape: Option<Shape>, out: (u32, u32), tail: &[String], outl: &str) -> String {
    let mut f: Vec<String> = head.to_vec();
    match shape {
        None => {}
        Some((Fill::Crop, c, at)) => {
            f.push(match at {
                Some((x, y)) => format!("crop={}:{}:{x}:{y}", c.0, c.1),
                None => format!("crop={}:{}", c.0, c.1),
            });
            if c != out {
                f.push(format!("scale={}:{}", out.0, out.1));
            }
            f.push("setsar=1".into());
        }
        Some((Fill::Blur, ..)) => {
            let (ow, oh) = out;
            let (sw, sh) = (even(ow as f64 / 4.0), even(oh as f64 / 4.0));
            let mut g = if f.is_empty() { String::new() } else { format!("{},", f.join(",")) };
            g = format!(
                "{g}split[b0][b1];[b0]scale={sw}:{sh}:force_original_aspect_ratio=increase,crop={sw}:{sh},gblur=sigma=6:steps=2,scale={ow}:{oh}[bg];[b1]scale={ow}:{oh}:force_original_aspect_ratio=decrease:force_divisible_by=2[fg];[bg][fg]overlay=(W-w)/2:(H-h)/2,setsar=1"
            );
            let t = if tail.is_empty() { String::new() } else { format!(",{}", tail.join(",")) };
            return format!("{inl}{g}{t}{outl}");
        }
    }
    f.extend(tail.iter().cloned());
    if f.is_empty() {
        f.push("null".into());
    }
    format!("{inl}{}{outl}", f.join(","))
}

/// The filters after the picture is final: colour, sharpness, letterbox bars (not on a reframed picture), fades.
fn picture_tail(o: &ExportOptions, out: (u32, u32), reframed: bool, length: f64) -> Vec<String> {
    let e = &o.effects;
    let mut t: Vec<String> = Vec::new();
    if e.pop {
        t.push("eq=contrast=1.08:saturation=1.25".into());
    }
    if e.sharpen {
        t.push("unsharp=5:5:0.8:5:5:0".into());
    }
    if e.bars && !reframed {
        let bar = (((out.1 as f64 - out.0 as f64 / 2.35) / 2.0) as i64).max(0) as u32 & !1;
        if bar > 0 {
            t.push(format!("drawbox=x=0:y=0:w={}:h={bar}:color=black:t=fill", out.0));
            t.push(format!("drawbox=x=0:y={}:w={}:h={bar}:color=black:t=fill", out.1 - bar, out.0));
        }
    }
    let (fi, fo) = fades(o, length);
    if fi > 0.0 {
        t.push(format!("fade=t=in:st=0:d={}", num(fi)));
    }
    if fo > 0.0 {
        t.push(format!("fade=t=out:st={}:d={}", num(length - fo), num(fo)));
    }
    t
}

/// What decides whether pieces can be stream-copied into one file.
type CopySig = (Option<(String, u32, u32)>, Vec<(String, u32, u32)>);

/// Of the audio, the first ticked track (the others are mixed in), or all of them when separate.
fn copy_sig(p: &Probe, tracks: &[usize], separate: bool) -> CopySig {
    let v = p.video.as_ref().map(|v| (v.codec.clone(), v.width, v.height));
    let n = if separate { tracks.len() } else { tracks.len().min(1) };
    let a = tracks[..n].iter().map(|i| (p.audio[*i].codec.clone(), p.audio[*i].channels, p.audio[*i].sample_rate)).collect();
    (v, a)
}

/// Stream-copy join: each piece is cut (keyframe before its in point), then the cuts are
/// concatenated without re-encoding. All pieces need the same codecs and picture size.
fn build_copy_join(j: &Join, o: &ExportOptions, caps: &Caps, length: f64) -> Result<Plan, String> {
    let tracks = join_tracks(j, o);
    let mut cuts: Vec<Plan> = Vec::new();
    for (i, (pc, pr)) in j.pieces.iter().zip(j.probes).enumerate() {
        let c = ExportOptions { start: pc.start, end: pc.end, playback_speed: None, volume: None, ..o.clone() };
        let cut = build(pr, &c, caps).map_err(|e| format!("Piece {}: {e}", i + 1))?;
        if cut.ext != cuts.first().map_or(cut.ext, |f| f.ext) {
            return Err("Stream copy needs pieces that fit the same container".into());
        }
        if copy_sig(pr, &tracks[i], keeps_separate(o)) != copy_sig(j.probes[0], &tracks[0], keeps_separate(o)) {
            return Err("Stream copy needs pieces with the same codecs, size and audio".into());
        }
        cuts.push(cut);
    }
    let mut plan = cuts[0].clone();
    plan.length = length;
    plan.summary.length = length;
    let sum = |f: fn(&Summary) -> Option<u64>| cuts.iter().map(|c| f(&c.summary)).sum::<Option<u64>>();
    plan.summary.estimated_bytes = sum(|s| s.estimated_bytes);
    plan.summary.copy_bytes = sum(|s| s.copy_bytes);
    plan.pieces = j.pieces.to_vec();
    plan.cuts = cuts;
    Ok(plan)
}

/// The transition of a join, checked, as the boundary kinds and their total overlap.
fn join_kinds(j: &Join, o: &ExportOptions, caps: &Caps) -> Result<Vec<Kind>, String> {
    if let Some(t) = o.transition {
        if !t.seconds.is_finite() || t.seconds < 0.0 {
            return Err("Transition length must be 0 or more".into());
        }
        if !transition_ok(t.style, caps) {
            return Err(format!("{} isn't available in this ffmpeg build", t.style.label()));
        }
    }
    Ok(boundary_kinds(j.pieces, o.transition))
}

fn build_inner(p: &Probe, o: &ExportOptions, caps: &Caps, join: Option<Join>) -> Result<Plan, String> {
    // Speed and volume: the selection's, or per piece in a join.
    let (speeds, vols): (Vec<f64>, Vec<f64>) = match &join {
        Some(j) => {
            let mut s = Vec::new();
            let mut v = Vec::new();
            for (i, pc) in j.pieces.iter().enumerate() {
                s.push(speed_of(pc.speed).map_err(|e| format!("Piece {}: {e}", i + 1))?);
                v.push(volume_of(pc.volume).map_err(|e| format!("Piece {}: {e}", i + 1))?);
            }
            (s, v)
        }
        None => (vec![speed_of(o.playback_speed)?], vec![volume_of(o.volume)?]),
    };
    let kinds = match &join {
        Some(j) => join_kinds(j, o, caps)?,
        None => vec![],
    };
    if let Some(n) = missing_effect(&o.effects, caps) {
        return Err(format!("{} isn't available in this ffmpeg build", if n == "aspect" { "Aspect ratio" } else { n }));
    }
    let all_one = speeds.iter().all(|s| is_one(*s));
    let mut src_length = o.end - o.start;
    let (length, lens): (f64, Vec<f64>) = match &join {
        Some(j) => {
            if o.goal == Goal::Copy {
                if let Some(k) = kinds.iter().find_map(|k| match k {
                    Kind::Overlap(s, _) => Some(s.label()),
                    Kind::Glitch(_) => Some(TransitionStyle::Glitch.label()),
                    Kind::Hard => None,
                }) {
                    return Err(format!("{k} needs re-encoding"));
                }
            }
            let mut lens = Vec::new();
            for (i, (pc, pr)) in j.pieces.iter().zip(j.probes).enumerate() {
                if !(pc.start.is_finite() && pc.end.is_finite()) || pc.start < 0.0 {
                    return Err(format!("Piece {}: invalid selection", i + 1));
                }
                if pr.duration > 0.0 && pc.start >= pr.duration {
                    return Err(format!("Piece {} starts after the end of its clip", i + 1));
                }
                if pc.length() < 0.04 {
                    return Err(format!("Piece {} is too short", i + 1));
                }
                lens.push(pc.length() / speeds[i]);
            }
            if let Some(t) = o.transition {
                for (i, l) in lens.iter().enumerate() {
                    let touched = (i > 0 && kinds[i - 1] != Kind::Hard) || kinds.get(i).is_some_and(|k| *k != Kind::Hard);
                    if touched && *l < 2.0 * t.seconds {
                        return Err(format!("Piece {} is shorter than 2 × {} s", i + 1, t.seconds));
                    }
                }
            }
            (lens.iter().sum::<f64>() - kinds.iter().map(|k| k.overlap()).sum::<f64>(), lens)
        }
        None => {
            if !(o.start.is_finite() && o.end.is_finite()) || o.start < 0.0 {
                return Err("Invalid selection".into());
            }
            if p.duration > 0.0 && o.start >= p.duration {
                return Err("The selection starts after the end of the clip".into());
            }
            if src_length < 0.04 {
                return Err("Select a longer range".into());
            }
            (src_length / speeds[0], vec![])
        }
    };
    if join.is_some() {
        src_length = length;
    }
    if o.goal == Goal::Copy {
        let vol_off = vols.iter().all(|v| is_one(*v));
        if !all_one {
            return Err("Speed needs re-encoding".into());
        }
        if !vol_off {
            return Err("Volume needs re-encoding".into());
        }
        if o.effects.any() {
            return Err("Effects need re-encoding".into());
        }
    }
    let (speed, volume) = (speeds[0], vols[0]);
    let amap = match &join {
        Some(j) => join_audio_map(j, o),
        None => audio_mapping(p, o, audio_filters(o, speed, volume, length))?,
    };
    let join_ag = match (&join, &amap) {
        (Some(j), Some(a)) => {
            let mono = o.channels == Channels::Mono || (o.channels == Channels::Auto && a.channels == 1);
            let (tracks, af) = (join_tracks(j, o), audio_filters(o, 1.0, 1.0, length));
            let graph = |sep| join_audio_graph(j.pieces, &speeds, &vols, &lens, &tracks, sep, mono, &af, &kinds);
            Some(match a.maps.len() {
                1 => graph(None),
                n => (0..n).map(|k| graph(Some(k))).collect::<Vec<_>>().join(";"),
            })
        }
        _ => None,
    };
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
        amap: vec![],
        video: vec![],
        rate: Rate::None,
        audio: vec![],
        muxer: vec![],
        two_pass: TwoPass::No,
        pieces: join.as_ref().map_or_else(Vec::new, |j| j.pieces.to_vec()),
        cuts: vec![],
    };
    let target = match o.goal {
        Goal::Size { mb } => {
            if !mb.is_finite() || mb <= 0.0 {
                return Err("Enter a target size".into());
            }
            Some((mb * 1e6) as u64)
        }
        Goal::Bitrate { kbps: 0 } => return Err("Enter a bitrate".into()),
        _ => None,
    };
    plan.target_bytes = target;
    // What the selection weighs if copied as is (proportional to the file's average bitrate).
    let share = |pr: &Probe, len: f64| (pr.size > 0 && pr.duration > 0.0).then(|| (pr.size as f64 * (len / pr.duration).min(1.0)) as u64);
    let copy_bytes = match &join {
        Some(j) => j.pieces.iter().zip(j.probes).map(|(pc, pr)| share(pr, pc.length())).sum::<Option<u64>>(),
        None => share(p, src_length),
    };
    plan.summary.copy_bytes = copy_bytes;

    if o.goal == Goal::Copy {
        if let Some(j) = &join {
            return build_copy_join(j, o, caps, length);
        }
        let Some(v) = &p.video else { return Err("Keep original quality needs a video stream".into()) };
        let reencode_audio = amap.as_ref().is_some_and(|a| a.graph.is_some() || o.channels != Channels::Auto);
        let audio_codecs: Vec<&str> = match &amap {
            Some(a) if !reencode_audio => a.tracks.iter().map(|i| p.audio[*i].codec.as_str()).collect(),
            _ => vec![],
        };
        plan.ext = copy_container(p, &audio_codecs);
        plan.vmap = Some("0:v:0".into());
        plan.video = s(&["-c:v", "copy"]);
        if v.codec == "hevc" && plan.ext == "mp4" {
            plan.video.extend(s(&["-tag:v", "hvc1"]));
        }
        match amap {
            None => plan.audio = s(&["-an"]),
            Some(a) => {
                let n = a.maps.len();
                plan.summary.audio_tracks = n;
                plan.amap = a.maps;
                if reencode_audio {
                    plan.audio_graph = a.graph;
                    let codec = if plan.ext == "webm" { "libopus" } else { "aac" };
                    plan.audio = audio_encode(codec, 160, a.channels, o.channels);
                    plan.summary.audio_kbps = Some(160 * n as u32);
                } else {
                    plan.audio = s(&["-c:a", "copy"]);
                }
                plan.audio.extend(default_track(n));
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
            let a = match amap {
                Some(x) => x,
                None if p.audio.is_empty() => return Err("This clip has no audio".into()),
                None => return Err("No audio track is selected".into()),
            };
            let (ext, codec) = if o.format == Format::Mp3 { ("mp3", "libmp3lame") } else { ("m4a", "aac") };
            if !caps.has(codec) {
                return Err(format_unavailable(o.format, caps).unwrap_or_default());
            }
            let user = o.audio_kbps.map(|k| k.clamp(32, 320));
            let mut kbps = match o.goal {
                Goal::Size { .. } => {
                    let max = (target.unwrap_or(0) as f64 * 8.0 * SAFETY / length / 1000.0).min(320.0);
                    if max < 32.0 {
                        return Err(format!("Too small for {} of audio", fmt_time(length)));
                    }
                    let max = user.map(|u| (u as f64).min(max)).unwrap_or(max);
                    if codec == "libmp3lame" {
                        snap_mp3(max as u32)
                    } else {
                        max.floor() as u32
                    }
                }
                Goal::Quality { level } => user.unwrap_or([192, 128, 96][level as usize]),
                Goal::Crf { .. } => user.unwrap_or(128),
                Goal::Bitrate { kbps } => kbps.clamp(32, 320),
                Goal::Copy => unreachable!(),
            };
            if codec == "libmp3lame" {
                kbps = snap_mp3(kbps);
            }
            plan.ext = ext;
            plan.summary.audio_tracks = 1;
            plan.amap = a.maps;
            plan.audio_graph = join_ag.or(a.graph);
            plan.video = s(&["-vn"]);
            plan.audio = audio_encode(codec, kbps, a.channels, o.channels);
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
            if join.is_some() {
                return Err("GIF can't join pieces".into());
            }
            let v = p.video.as_ref().ok_or("GIF needs a video stream")?;
            if let Some(why) = format_unavailable(Format::Gif, caps) {
                return Err(why);
            }
            let mut display = v.display_size();
            let shape = reframe(&o.effects, (display.0 / 2 * 2, display.1 / 2 * 2));
            if let Some((_, f, _)) = shape {
                display = f;
            }
            let src_fps = v.fps.max(1.0);
            let mut fps = match o.fps {
                Pick::Auto => 15.0,
                Pick::Source => src_fps,
                Pick::Value(f) => f as f64,
            }
            .min(src_fps)
            .min(50.0);
            let mut width = match (o.width.filter(|w| *w > 0), o.resolution) {
                (Some(w), _) => even(w as f64).min(display.0),
                (None, Pick::Auto) => 480.min(display.0),
                (None, Pick::Source) => display.0,
                (None, Pick::Value(h)) => scaled(display, h.min(display.0.min(display.1))).0,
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
            let mut head: Vec<String> = Vec::new();
            if !is_one(speed) {
                head.push(format!("setpts=(PTS-STARTPTS)/{}", num(speed)));
            }
            head.push(format!("fps={fps}"));
            if shape.is_none() && width < display.0 {
                head.push(format!("scale={width}:-2:flags=lanczos"));
            }
            let mut tail = picture_tail(o, (width, height), shape.is_some(), length);
            tail.push("split[s0][s1]".into());
            plan.ext = "gif";
            plan.vmap = Some("[v]".into());
            plan.video_graph = Some(format!(
                "{};[s0]palettegen=stats_mode=diff[p];[s1][p]paletteuse=dither=bayer:bayer_scale=5:diff_mode=rectangle[v]",
                fx_graph("[0:v:0]", &head, shape, (width, height), &tail, "")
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
    let picked = pick_encoder(codec, &o.encoder, o.gpu, caps);
    if format_unavailable(o.format, caps).is_some() && !(codec == Codec::H264 && picked.as_deref().is_some_and(is_hw)) {
        return Err(format_unavailable(o.format, caps).unwrap_or_default());
    }
    let enc = picked.ok_or_else(|| format!("No {} encoder available", codec.label()))?;
    if let Some(j) = &join {
        if let Some(i) = j.probes.iter().position(|pr| pr.video.is_none()) {
            return Err(format!("Piece {} has no video", i + 1));
        }
        if o.audio_codec == AudioCodec::Copy {
            return Err("Audio can't be copied when joining pieces".into());
        }
        if o.crop.is_some_and(|c| c != Crop::default()) && j.probes.iter().any(|pr| pr.video.as_ref().is_some_and(|x| x.display_size() != v.display_size())) {
            return Err("Crop needs pieces of the same size".into());
        }
    }
    let container = container_for(o.format, o.container)?;
    let webm = container == Container::Webm;
    let has_audio = amap.is_some();
    let size_goal = matches!(o.goal, Goal::Size { .. });
    let src_fps = v.fps.max(1.0);

    // Picture: crop, then rotate/flip, then (below) frame rate and scale.
    let mut chain: Vec<String> = Vec::new();
    let mut disp = v.display_size();
    if let Some(c) = o.crop.filter(|c| *c != Crop::default()) {
        if c.left + c.right + 16 > disp.0 || c.top + c.bottom + 16 > disp.1 {
            return Err("The crop leaves less than 16 px".into());
        }
        let (w, h) = ((disp.0 - c.left - c.right) & !1, (disp.1 - c.top - c.bottom) & !1);
        chain.push(format!("crop={w}:{h}:{}:{}", c.left, c.top));
        disp = (w, h);
    }
    match o.rotate % 360 {
        0 => {}
        90 => {
            chain.push("transpose=1".into());
            disp = (disp.1, disp.0);
        }
        180 => chain.extend(s(&["hflip", "vflip"])),
        270 => {
            chain.push("transpose=2".into());
            disp = (disp.1, disp.0);
        }
        _ => return Err("Rotation must be 0, 90, 180 or 270".into()),
    }
    if o.flip_h {
        chain.push("hflip".into());
    }
    if o.flip_v {
        chain.push("vflip".into());
    }
    let pre = chain.clone();
    // A reframed picture: the new frame is the picture's size from here on.
    let src_frame = (disp.0 / 2 * 2, disp.1 / 2 * 2);
    let shape = reframe(&o.effects, src_frame);
    if let Some((_, f, _)) = shape {
        disp = f;
    }
    let src_short = disp.0.min(disp.1);
    let custom: Option<(u32, u32)> = match (o.width.filter(|x| *x > 0), o.height.filter(|x| *x > 0)) {
        (None, None) => None,
        (Some(w), Some(h)) => Some((even(w as f64), even(h as f64))),
        (Some(w), None) => Some((even(w as f64), even(w as f64 * disp.1 as f64 / disp.0 as f64))),
        (None, Some(h)) => Some((even(h as f64 * disp.0 as f64 / disp.1 as f64), even(h as f64))),
    };
    if custom.is_some_and(|(w, h)| w > 8192 || h > 8192) {
        return Err("The size is limited to 8192 px a side".into());
    }
    let steps = match custom {
        Some((w, h)) => ladder(w.min(h), src_fps, Pick::Value(w.min(h)), o.fps),
        None => ladder(src_short, src_fps, o.resolution, o.fps),
    };
    let size_at = |short: u32| custom.unwrap_or_else(|| scaled(disp, short));
    let user_akbps = o.audio_kbps.map(|k| k.clamp(32, 320));
    let akbps_table = |l: usize| user_akbps.unwrap_or(if webm { [128, 112, 96][l] } else { [192, 160, 128][l] });
    let two_pass = |enc: &str| {
        if o.passes < 2 {
            return TwoPass::No;
        }
        match enc {
            "libx264" | "libvpx-vp9" => TwoPass::Ffmpeg,
            "libx265" => TwoPass::X265,
            _ => TwoPass::No,
        }
    };

    let n_audio = amap.as_ref().map_or(0, |a| a.maps.len()) as u32;
    let (short, fps) = match o.goal {
        Goal::Size { .. } => {
            let override_kbps = match (o.audio_codec, &amap) {
                (AudioCodec::Copy, Some(a)) if !a.tracks.is_empty() => Some(a.tracks.iter().map(|i| p.audio[*i].bitrate.map(|b| (b / 1000) as u32).unwrap_or(128)).sum()),
                _ => user_akbps.map(|k| k * n_audio),
            };
            let (video_bps, audio_bps) = split_budget(target.unwrap_or(0), length, has_audio, override_kbps, n_audio)?;
            let src_cap = v.bitrate.or(p.bitrate.map(|b| b.saturating_sub(audio_bps))).map(|b| (b as f64).max(MIN_VIDEO_BPS));
            let video_bps = video_bps.min(src_cap.unwrap_or(f64::MAX)).min(MAX_VIDEO_BPS);
            let pick = steps
                .iter()
                .copied()
                .find(|(sh, f)| bpp(video_bps, size_at(*sh), *f) >= codec.min_bpp())
                .unwrap_or_else(|| *steps.last().unwrap_or(&(src_short, src_fps)));
            plan.rate = Rate::Bitrate(video_bps as u64);
            plan.summary.video_kbps = Some((video_bps / 1000.0) as u32);
            if has_audio {
                plan.summary.audio_kbps = Some((audio_bps / 1000) as u32);
            }
            plan.summary.estimated_bytes = Some(((video_bps + audio_bps as f64) * length / 8.0) as u64);
            plan.summary.estimate_exact = true;
            let copied_audio: Vec<&str> = match &amap {
                Some(a) if a.maps.len() == a.tracks.len() => a.tracks.iter().map(|i| p.audio[*i].codec.as_str()).collect(),
                _ => vec![],
            };
            plan.summary.copy_fits = copy_bytes.is_some_and(|b| (b as f64) <= target.unwrap_or(0) as f64 * SAFETY) && copy_container(p, &copied_audio) == "mp4";
            plan.two_pass = two_pass(&enc);
            pick
        }
        Goal::Bitrate { kbps } => {
            let video_bps = (kbps as f64 * 1000.0).clamp(MIN_VIDEO_BPS, MAX_VIDEO_BPS);
            let pick = steps
                .iter()
                .copied()
                .find(|(sh, f)| bpp(video_bps, size_at(*sh), *f) >= codec.min_bpp())
                .unwrap_or_else(|| *steps.last().unwrap_or(&(src_short, src_fps)));
            let akbps = akbps_table(1) * n_audio;
            plan.rate = Rate::Bitrate(video_bps as u64);
            plan.summary.video_kbps = Some((video_bps / 1000.0) as u32);
            if has_audio {
                plan.summary.audio_kbps = Some(akbps);
            }
            plan.summary.estimated_bytes = Some(((video_bps + if has_audio { akbps as f64 * 1000.0 } else { 0.0 }) * length / 8.0) as u64);
            plan.summary.estimate_exact = true;
            plan.two_pass = two_pass(&enc);
            pick
        }
        Goal::Quality { .. } | Goal::Crf { .. } => {
            let (crf, level_idx, est_scale) = match o.goal {
                Goal::Quality { level } => (level_crf(&enc, level), level as usize, 1.0),
                Goal::Crf { value } => {
                    // Roughly 2x the bits for every 6 CRF steps below the medium level.
                    (value, 1, 2f64.powf((level_crf(&enc, Level::Medium) as f64 - value as f64) / 6.0))
                }
                _ => unreachable!(),
            };
            let level = [Level::High, Level::Medium, Level::Low][level_idx];
            let pick = steps.first().copied().unwrap_or((src_short, src_fps));
            let out = if custom.is_some() || pick.0 < src_short { size_at(pick.0) } else { disp };
            let est_bps = (codec.quality_bpp(level) * est_scale * out.0 as f64 * out.1 as f64 * pick.1)
                .min(v.bitrate.map(|b| b as f64 * 1.1).unwrap_or(f64::MAX));
            plan.rate = match crf_args(&enc, crf) {
                Some(a) => Rate::Fixed(a),
                None => Rate::Bitrate(est_bps.max(MIN_VIDEO_BPS) as u64),
            };
            let akbps = akbps_table(level_idx) * n_audio;
            if has_audio {
                plan.summary.audio_kbps = Some(akbps);
            }
            plan.summary.estimated_bytes = Some(((est_bps + if has_audio { akbps as f64 * 1000.0 } else { 0.0 }) * length / 8.0) as u64);
            pick
        }
        Goal::Copy => unreachable!(),
    };

    // A join scales every piece to `out` itself (letterboxed), so the chain stops at `pre`.
    let joined = join.is_some();
    if !joined && !is_one(speed) {
        chain.push(format!("setpts=(PTS-STARTPTS)/{}", num(speed)));
    }
    if !joined && (fps + 0.01 < src_fps || !is_one(speed)) {
        chain.push(format!("fps={}", fmt_fps(fps)));
    }
    let scaling = !joined && shape.is_none();
    let out = if let Some(c) = custom {
        if c != disp && scaling {
            chain.push(format!("scale={}:{}", c.0, c.1));
        }
        c
    } else if short < src_short {
        if scaling {
            chain.push(if disp.0 >= disp.1 { format!("scale=-2:{short}") } else { format!("scale={short}:-2") });
        }
        scaled(disp, short)
    } else {
        if scaling && (disp.0 % 2 == 1 || disp.1 % 2 == 1) {
            chain.push("scale=trunc(iw/2)*2:trunc(ih/2)*2".into());
        }
        (disp.0 / 2 * 2, disp.1 / 2 * 2)
    };
    let tail = picture_tail(o, out, shape.is_some(), length);
    if let Some(j) = &join {
        // The pieces are joined at the source frame size when the output is reframed.
        let size = if shape.is_none() { out } else { src_frame };
        let (g, post) = join_video_graph(j.pieces, &speeds, &lens, &pre, fps, size, &kinds, "[j]");
        let staged = shape.is_some() || !tail.is_empty() || !post.is_empty();
        plan.video_graph = Some(if staged { format!("{g};{}", fx_graph("[j]", &post, shape, out, &tail, "[v]")) } else { g.replace("[j]", "[v]") });
        plan.vmap = Some("[v]".into());
    } else if chain.is_empty() && tail.is_empty() && shape.is_none() {
        plan.vmap = Some("0:v:0".into());
    } else {
        plan.video_graph = Some(fx_graph("[0:v:0]", &chain, shape, out, &tail, "[v]"));
        plan.vmap = Some("[v]".into());
    }
    plan.video = encoder_base(&enc, o.speed, matches!(container, Container::Mp4 | Container::Mov));
    match amap {
        None => plan.audio = s(&["-an"]),
        Some(a) => {
            let (args, kbps) = audio_out(p, o, &a, container, plan.summary.audio_kbps.unwrap_or(128) / n_audio, size_goal, caps)?;
            plan.summary.audio_kbps = kbps.or(plan.summary.audio_kbps.filter(|_| size_goal));
            plan.summary.audio_tracks = a.maps.len();
            plan.amap = a.maps;
            plan.audio_graph = join_ag.or(a.graph);
            plan.audio = args;
        }
    }
    plan.ext = container.ext();
    if matches!(container, Container::Mp4 | Container::Mov) {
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
    use crate::probe::VideoInfo;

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
            ..Caps::default()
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
            r#"{"start":1,"end":2,"goal":{"kind":"size","mb":10},"resolution":"720","fps":"auto","format":"webm-vp9","audio":[1],"gpu":false}"#,
        )
        .unwrap();
        assert_eq!((o.resolution, o.format, o.audio, o.goal), (Pick::Value(720), Format::WebmVp9, Some(vec![1]), Goal::Size { mb: 10.0 }));
    }

    #[test]
    fn budget_maths() {
        // 30 s into 10 MB: 2.56 Mbps total, 128k audio.
        let (v, a) = split_budget(10_000_000, 30.0, true, None, 1).unwrap();
        assert_eq!(a, 128_000);
        assert!((v + a as f64 - 10_000_000.0 * 8.0 * SAFETY / 30.0).abs() < 1.0);
        // Low budgets get less audio.
        assert_eq!(split_budget(10_000_000, 300.0, true, None, 1).unwrap().1, 64_000);
        assert_eq!(split_budget(10_000_000, 30.0, false, None, 1).unwrap().1, 0);
        // Impossible.
        let e = split_budget(1_000_000, 600.0, true, None, 1).unwrap_err();
        assert!(e.contains("too small for 10:00") && e.contains("needs at least"), "{e}");
        // Total bits always within the safety margin.
        for (mb, len) in [(10.0, 30.0), (10.0, 300.0), (50.0, 61.0), (500.0, 3600.0)] {
            let (v, a) = split_budget((mb * 1e6) as u64, len, true, None, 1).unwrap();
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
        let (v, _) = split_budget(10_000_000, 30.0, true, None, 1).unwrap();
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
        o.audio = Some(vec![1]);
        let a = &argv(&build(&p, &o, &caps()).unwrap())[0];
        assert!(a.contains("-map 0:v:0 -map 0:a:1") && a.contains("-crf 20") && a.contains("-c:a copy"), "{a}");
        o.audio = Some(vec![2]);
        assert!(build(&p, &o, &caps()).unwrap_err().contains("track 3"));
        o.audio = Some(vec![]);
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
        muted.audio = Some(vec![]);
        assert!(build(&p, &muted, &caps()).unwrap_err().contains("No audio"));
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
        let bare = Caps { encoders: ["aac", "gif"].iter().map(|s| s.to_string()).collect(), hw: vec![], ..Caps::default() };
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

    fn q(l: Level) -> Goal {
        Goal::Quality { level: l }
    }

    #[test]
    fn track_lists_mix_only_the_ticked_tracks() {
        let p = clip(60.0, 1280, 720, 30.0, vec![track("aac", 2), track("aac", 2), track("aac", 2)]);
        let mut o = opts(0.0, 10.0, q(Level::Medium), Format::Mp4H264);
        o.audio = Some(vec![2, 0, 2]);
        let a = &argv(&build(&p, &o, &caps()).unwrap())[0];
        assert!(a.contains("[0:a:0][0:a:2]amix=inputs=2:duration=longest:normalize=0[a]") && !a.contains("0:a:1"), "{a}");
        o.audio = None;
        assert!(argv(&build(&p, &o, &caps()).unwrap())[0].contains("amix=inputs=3"));
        o.audio = Some(vec![1]);
        let a = &argv(&build(&p, &o, &caps()).unwrap())[0];
        assert!(a.contains("-map 0:a:1") && a.contains("-c:a copy") && !a.contains("amix"), "{a}");
        o.audio = Some(vec![]);
        assert!(argv(&build(&p, &o, &caps()).unwrap())[0].contains(" -an "));
        o.audio = Some(vec![3]);
        assert!(build(&p, &o, &caps()).unwrap_err().contains("track 4"));
        // Copy goal: a mix of two tracks is re-encoded, one track is copied.
        o.goal = Goal::Copy;
        o.audio = Some(vec![0, 2]);
        let a = &argv(&build(&p, &o, &caps()).unwrap())[0];
        assert!(a.contains("[0:a:0][0:a:2]amix") && a.contains("-c:v copy -c:a aac -b:a 160k"), "{a}");
    }

    #[test]
    fn custom_size_fps_rotate_flip_and_crop() {
        let p = clip(60.0, 1920, 1080, 60.0, vec![]);
        let g = |o: &ExportOptions| argv(&build(&p, o, &caps()).unwrap())[0].clone();
        let mut o = opts(0.0, 10.0, q(Level::Medium), Format::Mp4H264);
        o.width = Some(853);
        o.height = Some(479);
        o.fps = Pick::Value(24);
        let plan = build(&p, &o, &caps()).unwrap();
        assert_eq!((plan.summary.width, plan.summary.height, plan.summary.fps), (Some(854), Some(480), Some(24.0)));
        assert!(g(&o).contains("-filter_complex [0:v:0]fps=24,scale=854:480[v]"));
        // One side keeps the aspect; custom fps never goes above the source.
        o.height = None;
        o.width = Some(640);
        o.fps = Pick::Value(120);
        let plan = build(&p, &o, &caps()).unwrap();
        assert_eq!((plan.summary.width, plan.summary.height, plan.summary.fps), (Some(640), Some(360), Some(60.0)));
        o.width = Some(9000);
        assert!(build(&p, &o, &caps()).is_err());
        // Rotate 90: portrait output, short side scales.
        let mut o = opts(0.0, 10.0, q(Level::Medium), Format::Mp4H264);
        o.rotate = 90;
        o.resolution = Pick::Value(720);
        let plan = build(&p, &o, &caps()).unwrap();
        assert_eq!((plan.summary.width, plan.summary.height), (Some(720), Some(1280)));
        assert!(g(&o).contains("[0:v:0]transpose=1,scale=720:-2[v]"), "{}", g(&o));
        o.rotate = 270;
        assert!(g(&o).contains("transpose=2"));
        o.rotate = 180;
        o.flip_h = true;
        assert!(g(&o).contains("hflip,vflip,hflip"));
        o.rotate = 45;
        assert!(build(&p, &o, &caps()).is_err());
        // Crop first, then everything else sees the cropped size.
        let mut o = opts(0.0, 10.0, q(Level::Medium), Format::Mp4H264);
        o.crop = Some(Crop { left: 100, top: 0, right: 101, bottom: 80 });
        let plan = build(&p, &o, &caps()).unwrap();
        assert_eq!((plan.summary.width, plan.summary.height), (Some(1718), Some(1000)));
        assert!(g(&o).contains("[0:v:0]crop=1718:1000:100:0[v]"));
        o.crop = Some(Crop { left: 1910, ..Crop::default() });
        assert!(build(&p, &o, &caps()).unwrap_err().contains("crop"));
    }

    #[test]
    fn crf_bitrate_speed_and_passes() {
        let p = clip(60.0, 1280, 720, 30.0, vec![]);
        let g = |o: &ExportOptions| argv(&build(&p, o, &caps()).unwrap());
        let mut o = opts(0.0, 10.0, Goal::Crf { value: 31 }, Format::Mp4H264);
        assert!(g(&o)[0].contains("-preset medium -pix_fmt yuv420p -crf 31"));
        o.speed = Speed::Fastest;
        assert!(g(&o)[0].contains("-preset veryfast"));
        o.speed = Speed::Smallest;
        assert!(g(&o)[0].contains("-preset slow"));
        // Higher CRF estimates fewer bytes.
        let mut est = |v: u32| {
            o.goal = Goal::Crf { value: v };
            build(&p, &o, &caps()).unwrap().summary.estimated_bytes.unwrap()
        };
        assert!(est(18) > est(23) && est(23) > est(32));
        o.goal = Goal::Crf { value: 99 };
        assert!(g(&o)[0].contains("-crf 51"));
        // Average bitrate: two passes by default, one when asked.
        o.goal = Goal::Bitrate { kbps: 2500 };
        let a = g(&o);
        assert_eq!(a.len(), 2);
        assert!(a[1].contains("-b:v 2500k -pass 2"), "{}", a[1]);
        let plan = build(&p, &o, &caps()).unwrap();
        assert_eq!((plan.summary.video_kbps, plan.target_bytes), (Some(2500), None));
        o.passes = 1;
        let a = g(&o);
        assert_eq!(a.len(), 1);
        assert!(a[0].contains("-b:v 2500k") && !a[0].contains("-pass"));
        o.goal = Goal::Bitrate { kbps: 0 };
        assert!(build(&p, &o, &caps()).is_err());
        // Size goals: two passes by default, one on request; x265 and VP9 follow the same switch.
        for f in [Format::Mp4H264, Format::Mp4H265, Format::WebmVp9] {
            let mut o = opts(0.0, 10.0, Goal::Size { mb: 5.0 }, f);
            assert_eq!(g(&o).len(), 2, "{f:?}");
            o.passes = 1;
            assert_eq!(g(&o).len(), 1, "{f:?}");
        }
        let mut o = opts(0.0, 10.0, Goal::Size { mb: 5.0 }, Format::Mp4Av1);
        o.speed = Speed::Fastest;
        assert!(g(&o)[0].contains("-preset 10"));
    }

    #[test]
    fn encoder_choice() {
        let p = clip(60.0, 1280, 720, 30.0, vec![]);
        let mut c = caps();
        c.hw = vec!["h264_nvenc".into(), "h264_qsv".into()];
        let mut o = opts(0.0, 10.0, Goal::Size { mb: 5.0 }, Format::Mp4H264);
        let enc = |o: &ExportOptions| build(&p, o, &c).unwrap().encoder.unwrap();
        assert_eq!(enc(&o), "h264_nvenc");
        o.encoder = "h264_qsv".into();
        assert_eq!(enc(&o), "h264_qsv");
        o.encoder = "cpu".into();
        assert_eq!(enc(&o), "libx264");
        o.encoder = "h264_amf".into();
        assert_eq!(enc(&o), "h264_nvenc");
        // Hardware encoders take one pass whatever the setting says.
        o.encoder = "auto".into();
        assert_eq!(argv(&build(&p, &o, &c).unwrap()).len(), 1);
        o.speed = Speed::Fastest;
        assert!(argv(&build(&p, &o, &c).unwrap())[0].contains("-preset p3"));
    }

    #[test]
    fn audio_options() {
        let p = clip(60.0, 1280, 720, 30.0, vec![track("aac", 2), track("aac", 2)]);
        let g = |o: &ExportOptions| argv(&build(&p, o, &caps()).unwrap())[0].clone();
        let mut o = opts(0.0, 10.0, q(Level::Medium), Format::Mp4H264);
        o.audio = Some(vec![0]);
        o.gain_db = -3.5;
        assert!(g(&o).contains("-filter_complex [0:a:0]volume=-3.5dB[a] -map 0:v:0 -map [a] "), "{}", g(&o));
        assert!(g(&o).contains("-c:a aac -b:a 160k"));
        o.gain_db = 0.0;
        o.normalize = true;
        assert!(g(&o).contains("[0:a:0]loudnorm=I=-16:TP=-1.5:LRA=11,aresample=48000[a]"));
        o.audio = None;
        o.gain_db = 6.0;
        assert!(g(&o).contains("amix=inputs=2:duration=longest:normalize=0,volume=6dB,loudnorm"));
        // Codec, bitrate and channels.
        let mut o = opts(0.0, 10.0, q(Level::Medium), Format::Mp4H264);
        o.audio = Some(vec![0]);
        o.audio_codec = AudioCodec::Opus;
        o.audio_kbps = Some(96);
        o.channels = Channels::Mono;
        assert!(g(&o).contains("-c:a libopus -b:a 96k -ac 1 -movflags"), "{}", g(&o));
        o.audio_codec = AudioCodec::Mp3;
        o.audio_kbps = Some(150);
        o.channels = Channels::Stereo;
        assert!(g(&o).contains("-c:a libmp3lame -b:a 128k -ac 2"));
        // Copy needs one track and no processing.
        o.audio_codec = AudioCodec::Copy;
        o.channels = Channels::Auto;
        assert!(g(&o).contains("-c:a copy"));
        o.normalize = true;
        assert!(build(&p, &o, &caps()).unwrap_err().contains("Copying audio"));
        o.normalize = false;
        o.audio = None;
        assert!(build(&p, &o, &caps()).is_err());
        // A size goal uses the chosen audio bitrate in its budget.
        let mut o = opts(0.0, 30.0, Goal::Size { mb: 10.0 }, Format::Mp4H264);
        o.audio_kbps = Some(64);
        let plan = build(&p, &o, &caps()).unwrap();
        assert_eq!(plan.summary.audio_kbps, Some(64));
        assert!(argv(&plan)[1].contains("-b:a 64k"));
        // Audio-only formats take the same track, gain and bitrate options.
        let mut o = opts(0.0, 10.0, q(Level::Medium), Format::M4a);
        o.audio = Some(vec![1]);
        o.gain_db = 2.0;
        o.audio_kbps = Some(256);
        assert!(g(&o).contains("[0:a:1]volume=2dB[a] -map [a] -vn -c:a aac -b:a 256k"), "{}", g(&o));
    }

    #[test]
    fn container_rules() {
        let p = clip(60.0, 1280, 720, 30.0, vec![track("aac", 2)]);
        let g = |o: &ExportOptions| build(&p, o, &caps());
        let mut o = opts(0.0, 10.0, q(Level::Medium), Format::Mp4H264);
        for (c, ext) in [(Container::Mkv, "mkv"), (Container::Mov, "mov"), (Container::Mp4, "mp4")] {
            o.container = Some(c);
            assert_eq!(g(&o).unwrap().ext, ext);
        }
        o.container = Some(Container::Mkv);
        assert!(!argv(&g(&o).unwrap())[0].contains("faststart"));
        o.container = Some(Container::Webm);
        assert_eq!(g(&o).unwrap_err(), "H.264 can't go in WebM");
        // WebM takes Opus only; MP4 and MOV differ on Opus.
        let mut o = opts(0.0, 10.0, q(Level::Medium), Format::WebmVp9);
        assert!(argv(&g(&o).unwrap())[0].contains("-c:a libopus"));
        o.audio_codec = AudioCodec::Aac;
        assert_eq!(g(&o).unwrap_err(), "WebM can't hold AAC audio");
        o.audio_codec = AudioCodec::Auto;
        o.container = Some(Container::Mp4);
        assert_eq!(g(&o).unwrap().ext, "mp4");
        let mut o = opts(0.0, 10.0, q(Level::Medium), Format::Mp4H265);
        o.container = Some(Container::Mov);
        assert!(argv(&g(&o).unwrap())[0].contains("-tag:v hvc1"));
        o.container = Some(Container::Mkv);
        assert!(!argv(&g(&o).unwrap())[0].contains("hvc1"));
        o.container = Some(Container::Mov);
        o.audio_codec = AudioCodec::Opus;
        assert_eq!(g(&o).unwrap_err(), "MOV can't hold Opus audio");
        assert_eq!(containers_for(Format::Mp4Av1), &[Container::Mp4, Container::Mkv, Container::Webm]);
    }

    #[test]
    fn obs_clip_under_10_mb_picks_720p60() {
        // 2560x1440 @ 60, 165 Mbps, 21 s: 10 MB is about 3.6 Mbps in all.
        let mut p = clip(21.0, 2560, 1440, 60.0, vec![track("aac", 2)]);
        p.size = 434_000_000;
        p.video.as_mut().unwrap().bitrate = Some(165_000_000);
        let plan = build(&p, &opts(0.0, 21.0, Goal::Size { mb: 10.0 }, Format::Mp4H264), &caps()).unwrap();
        let s = &plan.summary;
        assert_eq!((s.width, s.height, s.fps), (Some(1280), Some(720), Some(60.0)));
        let total = (s.video_kbps.unwrap() + s.audio_kbps.unwrap()) as f64;
        assert!((3400.0..3700.0).contains(&total), "{total}");
        assert!(s.estimated_bytes.unwrap() <= 10_000_000);
        assert!(!s.copy_fits);
    }

    #[test]
    fn command_line_is_quoted() {
        let p = clip(60.0, 1280, 720, 30.0, vec![]);
        let plan = build(&p, &opts(0.0, 10.0, q(Level::Medium), Format::Mp4H264), &caps()).unwrap();
        let c = plan.command_line(Path::new("/v/my clip.mkv"), Path::new("output.mp4"));
        assert!(c.starts_with("ffmpeg -hide_banner") && c.contains("-i \"/v/my clip.mkv\"") && c.ends_with("output.mp4"), "{c}");
        let two = build(&p, &opts(0.0, 10.0, Goal::Size { mb: 5.0 }, Format::Mp4H264), &caps()).unwrap();
        assert_eq!(two.command_line(Path::new("a.mp4"), Path::new("o.mp4")).matches("ffmpeg ").count(), 2);
    }

    // ---------- joins ----------

    fn piece(input: &str, start: f64, end: f64) -> Piece {
        Piece { input: PathBuf::from(input), start, end, speed: None, volume: None }
    }
    fn join(pieces: &[Piece], probes: &[&Probe], o: &ExportOptions) -> Result<Plan, String> {
        build_join(pieces, probes, o, &caps())
    }
    fn jargv(plan: &Plan) -> Vec<String> {
        plan.argv(Path::new("ignored"), Path::new("out.mp4")).iter().map(|a| words(a)).collect()
    }
    fn graph_of(run: &str) -> &str {
        run.split(" -filter_complex ").nth(1).and_then(|r| r.split(' ').next()).unwrap_or("")
    }

    #[test]
    fn join_of_one_file_two_pass() {
        let p = clip(60.0, 1920, 1080, 30.0, vec![track("aac", 2)]);
        let pieces = [piece("a.mp4", 1.0, 5.0), piece("a.mp4", 10.0, 15.0)];
        let o = opts(0.0, 0.0, Goal::Size { mb: 10.0 }, Format::Mp4H264);
        let plan = join(&pieces, &[&p, &p], &o).unwrap();
        assert_eq!(plan.length, 9.0);
        assert_eq!(plan.summary.length, 9.0);
        assert!(plan.summary.estimated_bytes.unwrap() <= 10_000_000);
        let runs = jargv(&plan);
        assert_eq!(runs.len(), 2);
        assert!(runs[0].contains("-ss 1.000 -t 4.000 -i a.mp4 -ss 10.000 -t 5.000 -i a.mp4 -filter_complex"), "{}", runs[0]);
        assert!(!runs[0].contains("-t 9.000"), "no output length: the concat decides it");
        let g1 = graph_of(&runs[0]);
        assert!(g1.contains("concat=n=2:v=1:a=0[v]") && !g1.contains("concat=n=2:v=0"), "pass 1 has no audio: {g1}");
        let g2 = graph_of(&runs[1]);
        assert!(g2.contains("[0:v:0]fps=30,scale=1920:1080:force_original_aspect_ratio=decrease:force_divisible_by=2,pad=1920:1080:(ow-iw)/2:(oh-ih)/2,setsar=1,format=yuv420p"), "{g2}");
        assert!(g2.contains("[v0][v1]concat=n=2:v=1:a=0[v]") && g2.contains("[a0][a1]concat=n=2:v=0:a=1[a]"), "{g2}");
        assert!(g2.contains("[0:a:0]aformat=sample_fmts=fltp:sample_rates=48000:channel_layouts=stereo,apad=whole_dur=4.000,atrim=duration=4.000"), "{g2}");
        assert!(runs[1].contains("-map [v] -map [a]") && runs[1].contains("-pass 2") && runs[1].ends_with("out.mp4"), "{}", runs[1]);
        // The goal covers the whole: the same range as one clip gets the same bitrate.
        let single = build(&p, &opts(0.0, 9.0, Goal::Size { mb: 10.0 }, Format::Mp4H264), &caps()).unwrap();
        assert_eq!(plan.summary.video_kbps, single.summary.video_kbps);
        assert_eq!(plan.command_line(Path::new("x"), Path::new("out.mp4")).matches("ffmpeg ").count(), 2);
    }

    #[test]
    fn crossfade_of_two_pieces_and_its_length() {
        let p = clip(60.0, 1920, 1080, 30.0, vec![track("aac", 2)]);
        let pieces = [piece("a.mp4", 1.0, 5.0), piece("b.mp4", 10.0, 15.0)];
        let mut o = opts(0.0, 0.0, Goal::Size { mb: 10.0 }, Format::Mp4H264);
        let hard = join(&pieces, &[&p, &p], &o).unwrap();
        o.transition = Some(Transition { style: TransitionStyle::Crossfade, seconds: 0.5, scope: Scope::All });
        let plan = join(&pieces, &[&p, &p], &o).unwrap();
        assert_eq!((hard.length, plan.length, plan.summary.length), (9.0, 8.5, 8.5));
        let runs = jargv(&plan);
        // Two-pass: the first pass is the picture only, with the same fade.
        assert_eq!(runs.len(), 2);
        let g1 = graph_of(&runs[0]);
        assert!(g1.contains("[v0][v1]xfade=transition=fade:duration=0.500:offset=3.500[v]") && !g1.contains("acrossfade") && !g1.contains("concat"), "{g1}");
        let g2 = graph_of(&runs[1]);
        assert!(g2.contains("[v0][v1]xfade=transition=fade:duration=0.500:offset=3.500[v]"), "{g2}");
        assert!(g2.contains("[a0][a1]acrossfade=d=0.500:c1=tri:c2=tri[a]") && !g2.contains("concat"), "{g2}");
        // Inputs are still cut to their own lengths.
        assert!(runs[0].contains("-ss 1.000 -t 4.000 -i a.mp4 -ss 10.000 -t 5.000 -i b.mp4"), "{}", runs[0]);
        // The size goal covers the shorter result: same bitrate as one clip of that length.
        let single = build(&p, &opts(0.0, 8.5, Goal::Size { mb: 10.0 }, Format::Mp4H264), &caps()).unwrap();
        assert_eq!(plan.summary.video_kbps, single.summary.video_kbps);
        assert!(plan.summary.estimated_bytes.unwrap() <= 10_000_000);
    }

    #[test]
    fn crossfade_of_three_mixed_pieces_chains_the_offsets() {
        let a = clip(60.0, 1920, 1080, 60.0, vec![track("aac", 2)]);
        let b = clip(30.0, 1280, 720, 24.0, vec![]);
        let c = clip(20.0, 1080, 1920, 30.0, vec![track("opus", 1)]);
        let pieces = [piece("a.mp4", 0.0, 5.0), piece("b.mkv", 2.0, 6.0), piece("c.mp4", 0.0, 3.0)];
        let mut o = opts(0.0, 0.0, Goal::Quality { level: Level::High }, Format::Mp4H264);
        o.transition = Some(Transition { style: TransitionStyle::Crossfade, seconds: 1.0, scope: Scope::All });
        let plan = join(&pieces, &[&a, &b, &c], &o).unwrap();
        assert_eq!(plan.length, 10.0);
        let runs = jargv(&plan);
        assert_eq!(runs.len(), 1);
        let g = graph_of(&runs[0]);
        // First fade 1 s before the end of piece 1; the second 1 s before the end of the 8 s joined so far.
        assert!(g.contains("[v0][v1]xfade=transition=fade:duration=1.000:offset=4.000[x1];[x1][v2]xfade=transition=fade:duration=1.000:offset=7.000[v]"), "{g}");
        assert!(g.contains("[a0][a1]acrossfade=d=1.000:c1=tri:c2=tri[y1];[y1][a2]acrossfade=d=1.000:c1=tri:c2=tri[a]"), "{g}");
        // Every piece is still brought to one size and rate first; the silent piece is silent.
        assert!(g.contains("[2:v:0]fps=60,scale=1920:1080") && g.contains("anullsrc=r=48000:cl=stereo,atrim=duration=4.000"), "{g}");
        // Gain goes after the last fade.
        o.gain_db = 3.0;
        let g = jargv(&join(&pieces, &[&a, &b, &c], &o).unwrap()).remove(0);
        assert!(graph_of(&g).contains("[y1][a2]acrossfade=d=1.000:c1=tri:c2=tri[ac];[ac]volume=3dB[a]"), "{g}");
    }

    #[test]
    fn crossfade_without_any_audio_has_no_audio_graph() {
        let v = clip(30.0, 1280, 720, 30.0, vec![]);
        let mut o = opts(0.0, 0.0, Goal::Quality { level: Level::Low }, Format::Mp4H264);
        o.transition = Some(Transition { style: TransitionStyle::Crossfade, seconds: 0.5, scope: Scope::All });
        let plan = join(&[piece("a.mp4", 0.0, 3.0), piece("b.mp4", 0.0, 3.0)], &[&v, &v], &o).unwrap();
        let g = jargv(&plan).remove(0);
        assert!(g.contains("xfade") && !g.contains("acrossfade") && g.contains("-an"), "{g}");
        assert_eq!(plan.length, 5.5);
    }

    #[test]
    fn crossfade_rejections() {
        let p = clip(60.0, 1920, 1080, 30.0, vec![track("aac", 2)]);
        let mut o = opts(0.0, 0.0, Goal::Copy, Format::Mp4H264);
        o.transition = Some(Transition { style: TransitionStyle::Crossfade, seconds: 0.5, scope: Scope::All });
        let two = [piece("a.mp4", 0.0, 4.0), piece("b.mp4", 0.0, 4.0)];
        assert_eq!(join(&two, &[&p, &p], &o).unwrap_err(), "Crossfade needs re-encoding");
        o.goal = Goal::Size { mb: 10.0 };
        // A piece shorter than twice the fade names itself.
        let short = [piece("a.mp4", 0.0, 4.0), piece("b.mp4", 0.0, 0.9), piece("c.mp4", 0.0, 4.0)];
        let e = join(&short, &[&p, &p, &p], &o).unwrap_err();
        assert!(e.starts_with("Piece 2 is shorter than 2 × 0.5"), "{e}");
        // Exactly twice the fade is fine.
        assert!(join(&[piece("a.mp4", 0.0, 1.0), piece("b.mp4", 0.0, 1.0)], &[&p, &p], &o).is_ok());
        // One piece has nothing to fade into: no limit and no change.
        let one = join(&[piece("a.mp4", 0.0, 0.5)], &[&p], &o).unwrap();
        assert_eq!(one.length, 0.5);
        // Off means a hard cut, whatever the length.
        o.transition = Some(Transition { style: TransitionStyle::Crossfade, seconds: 0.0, scope: Scope::All });
        assert_eq!(join(&short, &[&p, &p, &p], &o).unwrap().length, 8.9);
    }

    #[test]
    fn join_of_pieces_with_other_properties() {
        let a = clip(60.0, 1920, 1080, 60.0, vec![track("aac", 2)]);
        let mut b = clip(30.0, 1280, 720, 24.0, vec![]);
        b.video.as_mut().unwrap().codec = "hevc".into();
        let c = clip(20.0, 1080, 1920, 30.0, vec![track("opus", 1), track("aac", 6)]);
        let pieces = [piece("a.mp4", 0.0, 5.0), piece("b.mkv", 2.0, 6.0), piece("c.mp4", 0.0, 3.0)];
        let mut o = opts(0.0, 0.0, Goal::Quality { level: Level::High }, Format::Mp4H264);
        o.resolution = Pick::Value(720);
        let plan = join(&pieces, &[&a, &b, &c], &o).unwrap();
        assert_eq!((plan.summary.width, plan.summary.height, plan.summary.fps), (Some(1280), Some(720), Some(60.0)));
        let runs = jargv(&plan);
        assert_eq!(runs.len(), 1);
        let g = graph_of(&runs[0]);
        // Every piece is brought to 1280x720 at 60 fps, letterboxed rather than stretched.
        for i in 0..3 {
            assert!(g.contains(&format!("[{i}:v:0]fps=60,scale=1280:720:force_original_aspect_ratio=decrease")), "{g}");
        }
        assert!(g.contains("[v0][v1][v2]concat=n=3:v=1:a=0[v]"), "{g}");
        // The piece without audio is silent; the one with two tracks is mixed.
        assert!(g.contains("anullsrc=r=48000:cl=stereo,atrim=duration=4.000,asetpts=PTS-STARTPTS[a1]"), "{g}");
        assert!(g.contains("[2:a:0][2:a:1]amix=inputs=2:duration=longest:normalize=0,aformat"), "{g}");
        assert!(g.contains("[a0][a1][a2]concat=n=3:v=0:a=1[a]"), "{g}");
        assert!(runs[0].contains("-ss 2.000 -t 4.000 -i b.mkv"));
        assert!(runs[0].contains("-crf 20"));
        // Source resolution takes the first piece's size.
        o.resolution = Pick::Source;
        let src = join(&pieces, &[&a, &b, &c], &o).unwrap();
        assert_eq!((src.summary.width, src.summary.height), (Some(1920), Some(1080)));
    }

    #[test]
    fn join_audio_options() {
        let a = clip(60.0, 1280, 720, 30.0, vec![track("aac", 2)]);
        let none = clip(60.0, 1280, 720, 30.0, vec![]);
        let pieces = [piece("a.mp4", 0.0, 5.0), piece("n.mp4", 0.0, 5.0)];
        let mut o = opts(0.0, 0.0, Goal::Quality { level: Level::Medium }, Format::Mp4H264);
        // No piece has audio: none in the output.
        let silent = join(&pieces, &[&none, &none], &o).unwrap();
        let r = jargv(&silent);
        assert!(!r[0].contains("[a]") && r[0].contains("-an"), "{}", r[0]);
        // The first piece has none but the second does: its audio is kept, the first is silent.
        let late = join(&pieces, &[&none, &a], &o).unwrap();
        assert!(graph_of(&jargv(&late)[0]).contains("anullsrc"));
        // Nothing ticked: no audio.
        o.audio = Some(vec![]);
        assert!(jargv(&join(&pieces, &[&a, &a], &o).unwrap())[0].contains("-an"));
        // Gain and loudness apply once, to the joined audio. Mono sources stay mono.
        o.audio = None;
        o.gain_db = 3.0;
        o.normalize = true;
        let g = jargv(&join(&pieces, &[&a, &a], &o).unwrap())[0].clone();
        assert!(g.contains("concat=n=2:v=0:a=1[ac];[ac]volume=3dB,loudnorm=I=-16:TP=-1.5:LRA=11,aresample=48000[a]"), "{g}");
        let mono = clip(60.0, 1280, 720, 30.0, vec![track("aac", 1)]);
        let g = jargv(&join(&pieces, &[&mono, &a], &opts(0.0, 0.0, Goal::Quality { level: Level::Low }, Format::Mp4H264)).unwrap())[0].clone();
        assert!(g.contains("channel_layouts=mono"), "{g}");
        // What cannot be joined says why.
        o = opts(0.0, 0.0, Goal::Quality { level: Level::Low }, Format::Mp4H264);
        o.audio_codec = AudioCodec::Copy;
        assert_eq!(join(&pieces, &[&a, &a], &o).unwrap_err(), "Audio can't be copied when joining pieces");
        o = opts(0.0, 0.0, Goal::Quality { level: Level::Low }, Format::Gif);
        assert_eq!(join(&pieces, &[&a, &a], &o).unwrap_err(), "GIF can't join pieces");
        // Audio only.
        o = opts(0.0, 0.0, Goal::Size { mb: 2.0 }, Format::Mp3);
        let m = join(&pieces, &[&a, &a], &o).unwrap();
        let r = jargv(&m);
        assert_eq!((m.ext, r.len()), ("mp3", 1));
        assert!(r[0].contains("-vn") && !r[0].contains("[v]") && r[0].contains("concat=n=2:v=0:a=1[a]"), "{}", r[0]);
    }

    #[test]
    fn join_rate_modes() {
        let p = clip(60.0, 1920, 1080, 30.0, vec![track("aac", 2)]);
        let pieces = [piece("a.mp4", 0.0, 5.0), piece("a.mp4", 20.0, 25.0)];
        let run = |goal: Goal, f: Format| jargv(&join(&pieces, &[&p, &p], &opts(0.0, 0.0, goal, f)).unwrap());
        assert!(run(Goal::Quality { level: Level::Medium }, Format::Mp4H264)[0].contains("-crf 23"));
        assert!(run(Goal::Crf { value: 18 }, Format::Mp4H265)[0].contains("-crf 18"));
        assert!(run(Goal::Bitrate { kbps: 4000 }, Format::Mp4H264).len() == 2);
        assert!(run(Goal::Bitrate { kbps: 4000 }, Format::Mp4H264)[1].contains("-b:v 4000k"));
        let vp9 = run(Goal::Size { mb: 5.0 }, Format::WebmVp9);
        assert_eq!(vp9.len(), 2);
        assert!(vp9[1].contains("libvpx-vp9") && vp9[1].contains("libopus"), "{}", vp9[1]);
        let one = run(Goal::Size { mb: 5.0 }, Format::Mp4Av1);
        assert_eq!(one.len(), 1);
        // A target that cannot hold the whole length is refused.
        let e = join(&pieces, &[&p, &p], &opts(0.0, 0.0, Goal::Size { mb: 0.05 }, Format::Mp4H264)).unwrap_err();
        assert!(e.contains("too small for 0:10"), "{e}");
        // Crop applies to each piece; pieces of another size can't share it.
        let mut o = opts(0.0, 0.0, Goal::Quality { level: Level::Medium }, Format::Mp4H264);
        o.crop = Some(Crop { left: 100, ..Crop::default() });
        assert!(graph_of(&jargv(&join(&pieces, &[&p, &p], &o).unwrap())[0]).contains("[1:v:0]crop=1820:1080:100:0,fps=30"));
        let small = clip(60.0, 640, 360, 30.0, vec![]);
        assert_eq!(join(&pieces, &[&p, &small], &o).unwrap_err(), "Crop needs pieces of the same size");
    }

    #[test]
    fn join_checks_every_piece() {
        let p = clip(10.0, 1280, 720, 30.0, vec![]);
        let o = opts(0.0, 0.0, Goal::Quality { level: Level::Medium }, Format::Mp4H264);
        assert!(join(&[], &[], &o).is_err());
        let e = join(&[piece("a", 0.0, 2.0), piece("b", 12.0, 15.0)], &[&p, &p], &o).unwrap_err();
        assert_eq!(e, "Piece 2 starts after the end of its clip");
        let e = join(&[piece("a", 0.0, 2.0), piece("b", 3.0, 3.01)], &[&p, &p], &o).unwrap_err();
        assert_eq!(e, "Piece 2 is too short");
        // One piece is a plain export.
        let one = join(&[piece("a", 1.0, 4.0)], &[&p], &o).unwrap();
        assert_eq!(one, build(&p, &opts(1.0, 4.0, o.goal, o.format), &caps()).unwrap());
    }

    #[test]
    fn copy_join_cuts_then_concatenates() {
        let p = clip(60.0, 1920, 1080, 30.0, vec![track("aac", 2)]);
        let pieces = [piece("a.mp4", 1.0, 5.0), piece("a.mp4", 10.0, 15.0), piece("b.mp4", 0.0, 2.0)];
        let o = opts(0.0, 0.0, Goal::Copy, Format::Mp4H264);
        let plan = join(&pieces, &[&p, &p, &p], &o).unwrap();
        assert!(plan.is_copy_join());
        assert_eq!((plan.length, plan.ext, plan.cut_length(1)), (11.0, "mp4", 5.0));
        assert_eq!(plan.summary.action, "Stream copy");
        assert_eq!(plan.concat_list(), "file 'snip-cut-0.mp4'\nfile 'snip-cut-1.mp4'\nfile 'snip-cut-2.mp4'\n");
        let runs = jargv(&plan);
        assert_eq!(runs.len(), 4);
        assert!(runs[0].contains("-ss 1.000 -i a.mp4 -t 4.000") && runs[0].contains("-c:v copy") && runs[0].ends_with("snip-cut-0.mp4"), "{}", runs[0]);
        assert!(runs[2].contains("-i b.mp4") && !runs[2].contains("-ss"));
        assert!(runs[3].contains("-f concat -safe 0 -i snip-cuts.txt -c copy -movflags +faststart") && runs[3].ends_with("out.mp4"), "{}", runs[3]);
        // Different codecs or sizes can't be concatenated without re-encoding.
        let other = clip(60.0, 1280, 720, 30.0, vec![track("aac", 2)]);
        let e = join(&pieces, &[&p, &other, &p], &o).unwrap_err();
        assert_eq!(e, "Stream copy needs pieces with the same codecs, size and audio");
        let mut hevc = p.clone();
        hevc.video.as_mut().unwrap().codec = "hevc".into();
        assert!(join(&pieces, &[&p, &hevc, &p], &o).is_err());
    }

    #[test]
    fn numbered_outputs_never_overwrite() {
        use std::collections::HashSet;
        assert_eq!(crate::export::numbered_stem("clip", 3), "clip-3");
        let taken: HashSet<PathBuf> = [PathBuf::from("/o/clip-1.mp4"), PathBuf::from("/o/clip-2.mp4"), PathBuf::from("/o/clip-2-2.mp4")].into();
        let name = |n| unique_path(Path::new("/o"), &crate::export::numbered_stem("clip", n), "mp4", |p| taken.contains(p));
        assert_eq!(name(1), PathBuf::from("/o/clip-1-2.mp4"));
        assert_eq!(name(2), PathBuf::from("/o/clip-2-3.mp4"));
        assert_eq!(name(3), PathBuf::from("/o/clip-3.mp4"));
    }

    // ---------- speed, volume, transitions, effects ----------

    fn tr(style: TransitionStyle, seconds: f64, scope: Scope) -> Option<Transition> {
        Some(Transition { style, seconds, scope })
    }
    fn src() -> Probe {
        clip(60.0, 1920, 1080, 60.0, vec![track("aac", 2)])
    }

    #[test]
    fn defaults_reproduce_todays_command_lines() {
        let p = src();
        let base = opts(2.0, 10.0, Goal::Quality { level: Level::Medium }, Format::Mp4H264);
        let explicit = ExportOptions { playback_speed: Some(1.0), volume: Some(1.0), effects: Effects::default(), transition: None, ..base.clone() };
        assert_eq!(argv(&build(&p, &base, &caps()).unwrap()), argv(&build(&p, &explicit, &caps()).unwrap()));
        let a = argv(&build(&p, &base, &caps()).unwrap()).remove(0);
        assert!(a.contains("-ss 2.000 -i in put.mkv -t 8.000 -map 0:v:0 -map 0:a:0") && !a.contains("filter_complex"), "{a}");
        // A one-piece join with a transition set is the plain clip.
        let ps = [piece("a.mp4", 0.0, 3.0), piece("b.mp4", 0.0, 3.0)];
        let mut o = base.clone();
        let plain = jargv(&join(&ps, &[&p, &p], &o).unwrap());
        o.transition = tr(TransitionStyle::Cut, 1.0, Scope::All);
        assert_eq!(jargv(&join(&ps, &[&p, &p], &o).unwrap()), plain);
        o.transition = tr(TransitionStyle::Whip, 1.0, Scope::Videos);
        assert_eq!(jargv(&join(&[piece("a.mp4", 0.0, 3.0), piece("a.mp4", 4.0, 7.0)], &[&p, &p], &o).unwrap()).len(), 1);
    }

    #[test]
    fn speed_is_setpts_atempo_and_the_output_length() {
        let p = src();
        let mut o = opts(2.0, 10.0, Goal::Size { mb: 10.0 }, Format::Mp4H264);
        o.playback_speed = Some(2.0);
        let plan = build(&p, &o, &caps()).unwrap();
        assert_eq!((plan.length, plan.summary.length), (4.0, 4.0));
        let runs = argv(&plan);
        // Two-pass: both passes read the same 4 s of output from 8 s of source.
        assert_eq!(runs.len(), 2);
        assert!(runs[0].contains("-ss 2.000 -i in put.mkv -t 4.000 -filter_complex [0:v:0]setpts=(PTS-STARTPTS)/2,fps=60[v] -map [v]") && !runs[0].contains("atempo"), "{}", runs[0]);
        assert!(runs[1].contains("[0:v:0]setpts=(PTS-STARTPTS)/2,fps=60[v];[0:a:0]atempo=2[a]"), "{}", runs[1]);
        // The goal is spent on the output length: same bitrate as a 4 s clip.
        let same = build(&p, &opts(0.0, 4.0, Goal::Size { mb: 10.0 }, Format::Mp4H264), &caps()).unwrap();
        assert_eq!(plan.summary.video_kbps, same.summary.video_kbps);
        // Slow motion keeps the frame rate and chains atempo outside 0.5-2.
        for (s, a) in [(0.5, "atempo=0.5"), (0.25, "atempo=0.5,atempo=0.5"), (4.0, "atempo=2,atempo=2"), (3.0, "atempo=2,atempo=1.5"), (0.4, "atempo=0.5,atempo=0.8")] {
            o.playback_speed = Some(s);
            let plan = build(&p, &o, &caps()).unwrap();
            assert!((plan.length - 8.0 / s).abs() < 1e-9);
            assert!(argv(&plan)[1].contains(&format!("[0:a:0]{a}[a]")), "{s}: {}", argv(&plan)[1]);
        }
        // With a lower output frame rate, fps is set once.
        o.playback_speed = Some(0.5);
        o.fps = Pick::Value(30);
        assert!(argv(&build(&p, &o, &caps()).unwrap())[1].contains("setpts=(PTS-STARTPTS)/0.5,fps=30[v]"), "{}", argv(&build(&p, &o, &caps()).unwrap())[1]);
        // Audio formats and GIF follow the output length too.
        let mut m = opts(0.0, 10.0, Goal::Quality { level: Level::Medium }, Format::Mp3);
        m.playback_speed = Some(2.0);
        let plan = build(&p, &m, &caps()).unwrap();
        assert_eq!(plan.length, 5.0);
        assert!(argv(&plan)[0].contains("atempo=2"));
        let mut g = opts(0.0, 10.0, Goal::Quality { level: Level::Medium }, Format::Gif);
        g.playback_speed = Some(2.0);
        let plan = build(&p, &g, &caps()).unwrap();
        assert_eq!(plan.length, 5.0);
        assert!(argv(&plan)[0].contains("[0:v:0]setpts=(PTS-STARTPTS)/2,fps=15,scale=480:-2:flags=lanczos,split"), "{}", argv(&plan)[0]);
    }

    #[test]
    fn speed_and_volume_rejections_and_ranges() {
        let p = src();
        let mut o = opts(0.0, 10.0, Goal::Copy, Format::Mp4H264);
        o.playback_speed = Some(2.0);
        assert_eq!(build(&p, &o, &caps()).unwrap_err(), "Speed needs re-encoding");
        o.playback_speed = None;
        o.volume = Some(0.5);
        assert_eq!(build(&p, &o, &caps()).unwrap_err(), "Volume needs re-encoding");
        o.volume = Some(1.0);
        assert!(build(&p, &o, &caps()).is_ok(), "speed 1 and volume 1 are no-ops");
        o.effects.pop = true;
        assert_eq!(build(&p, &o, &caps()).unwrap_err(), "Effects need re-encoding");
        let mut o = opts(0.0, 10.0, Goal::Quality { level: Level::Low }, Format::Mp4H264);
        for bad in [0.1, 5.0, f64::NAN] {
            o.playback_speed = Some(bad);
            assert_eq!(build(&p, &o, &caps()).unwrap_err(), "Speed must be between 0.25 and 4");
        }
        o.playback_speed = None;
        o.volume = Some(2.5);
        assert_eq!(build(&p, &o, &caps()).unwrap_err(), "Volume must be between 0 and 2");
        // Stream-copy joins refuse per-piece speed, and name the piece.
        let mut fast = piece("b.mp4", 0.0, 4.0);
        fast.speed = Some(2.0);
        let c = opts(0.0, 0.0, Goal::Copy, Format::Mp4H264);
        assert_eq!(join(&[piece("a.mp4", 0.0, 4.0), fast.clone()], &[&p, &p], &c).unwrap_err(), "Speed needs re-encoding");
        fast.speed = Some(9.0);
        let e = join(&[piece("a.mp4", 0.0, 4.0), fast], &[&p, &p], &o).unwrap_err();
        assert_eq!(e, "Piece 2: Speed must be between 0.25 and 4");
    }

    #[test]
    fn volume_is_a_gain_before_the_other_audio_filters() {
        let p = src();
        let mut o = opts(0.0, 10.0, Goal::Quality { level: Level::Medium }, Format::Mp4H264);
        o.volume = Some(0.5);
        o.gain_db = 3.0;
        let a = argv(&build(&p, &o, &caps()).unwrap()).remove(0);
        assert!(a.contains("[0:a:0]volume=0.5,volume=3dB[a]"), "{a}");
        o.volume = Some(0.0);
        o.gain_db = 0.0;
        assert!(argv(&build(&p, &o, &caps()).unwrap())[0].contains("[0:a:0]volume=0[a]"));
        // No audio at all: nothing to filter.
        let v = clip(60.0, 1920, 1080, 30.0, vec![]);
        o.volume = Some(0.5);
        assert!(!argv(&build(&v, &o, &caps()).unwrap())[0].contains("volume"));
    }

    #[test]
    fn pieces_have_their_own_speed_volume_and_the_join_adds_up_lengths() {
        let p = src();
        let mut a = piece("a.mp4", 0.0, 4.0);
        a.speed = Some(2.0);
        let mut b = piece("b.mp4", 10.0, 14.0);
        b.speed = Some(0.5);
        b.volume = Some(0.0);
        let c = piece("c.mp4", 0.0, 3.0);
        let mut o = opts(0.0, 0.0, Goal::Quality { level: Level::Medium }, Format::Mp4H264);
        let plan = join(&[a.clone(), b.clone(), c.clone()], &[&p, &p, &p], &o).unwrap();
        assert_eq!(plan.length, 2.0 + 8.0 + 3.0);
        let g = jargv(&plan).remove(0);
        let g = graph_of(&g);
        assert!(g.contains("[0:v:0]setpts=(PTS-STARTPTS)/2,fps=60,scale") && g.contains("[1:v:0]setpts=(PTS-STARTPTS)/0.5,fps=60,scale") && g.contains("[2:v:0]fps=60,scale"), "{g}");
        assert!(g.contains("atrim=duration=4.000,asetpts=PTS-STARTPTS,atempo=2[a0]") && g.contains("asetpts=PTS-STARTPTS,atempo=0.5,volume=0[a1]"), "{g}");
        assert!(g.contains("[v0][v1][v2]concat=n=3:v=1:a=0[v]"), "{g}");
        // The options' own speed/volume do not apply to a join.
        o.playback_speed = Some(4.0);
        assert_eq!(join(&[a.clone(), b.clone(), c.clone()], &[&p, &p, &p], &o).unwrap().length, 13.0);
        // Overlaps come off the output lengths: 2 + 8 + 3 - 0.5 - 0.5.
        o.transition = tr(TransitionStyle::Flash, 0.5, Scope::All);
        let plan = join(&[a, b, c], &[&p, &p, &p], &o).unwrap();
        assert_eq!(plan.length, 12.0);
        // A silent piece (no track) is as long as its output.
        let n = clip(30.0, 1280, 720, 30.0, vec![]);
        let mut s = piece("n.mp4", 0.0, 4.0);
        s.speed = Some(2.0);
        let g = jargv(&join(&[piece("a.mp4", 0.0, 2.0), s], &[&p, &n], &o).unwrap()).remove(0);
        assert!(graph_of(&g).contains("anullsrc=r=48000:cl=stereo,atrim=duration=2.000"), "{g}");
    }

    #[test]
    fn every_transition_style_builds_its_graph() {
        let p = src();
        let ps = [piece("a.mp4", 0.0, 5.0), piece("b.mp4", 0.0, 5.0)];
        let mut o = opts(0.0, 0.0, Goal::Quality { level: Level::Medium }, Format::Mp4H264);
        let mk = |o: &ExportOptions| {
            let plan = join(&ps, &[&p, &p], o).unwrap();
            (plan.length, graph_of(&jargv(&plan).remove(0)).to_string())
        };
        o.transition = tr(TransitionStyle::Crossfade, 0.5, Scope::All);
        let (len, g) = mk(&o);
        assert!(len == 9.5 && g.contains("xfade=transition=fade:duration=0.500:offset=4.500[v]") && g.contains("[a0][a1]acrossfade=d=0.500:c1=tri:c2=tri[a]"), "{g}");
        for style in [TransitionStyle::Black, TransitionStyle::Flash] {
            o.transition = tr(style, 0.4, Scope::All);
            let (len, g) = mk(&o);
            assert!(len == 9.6 && g.contains("xfade=transition=custom:duration=0.400:offset=4.600:expr='if(gt(P,0.5),A,B)*(1-") && g.contains("[a0][a1]acrossfade=d=0.400"), "{g}");
            assert!(g.contains(if style == TransitionStyle::Flash { "pow((1-abs(1-2*P)),0.7)" } else { "(1-abs(1-2*P))*(1-abs(1-2*P))" }), "{g}");
            assert!(g.contains(if style == TransitionStyle::Flash { "if(eq(PLANE,0),235,128)" } else { "if(eq(PLANE,0),16,128)" }));
            assert!(g.contains("settb=AVTB[v0]"), "xfade needs one timebase: {g}");
        }
        o.transition = tr(TransitionStyle::Whip, 0.3, Scope::All);
        let (len, g) = mk(&o);
        assert!(len == 9.7 && g.contains("xfade=transition=custom:duration=0.300:offset=4.700:expr='if(lt(X+") && g.contains("[v0][v1]xfade") && g.contains("[j];[j]gblur=sigma=6:sigmaV=0:steps=2:enable='between(t,4.700,4.775)',gblur=sigma=30:sigmaV=0:steps=2:enable='between(t,4.775,4.925)'"), "{g}");
        assert!(g.contains("acrossfade=d=0.300"), "{g}");
        o.transition = tr(TransitionStyle::Zoom, 0.5, Scope::All);
        let (len, g) = mk(&o);
        assert!(len == 9.5 && g.contains("a0(") && g.contains("b0(") && g.contains("clip((0.55-P)/0.1,0,1)") && g.contains("gblur=sigma=10:steps=2:enable='between(t,4.700,4.800)'"), "{g}");
        // Glitch: a hard cut underneath, audio concatenated, effects in a window around the cut.
        o.transition = tr(TransitionStyle::Glitch, 0.2, Scope::All);
        let (len, g) = mk(&o);
        assert!(len == 10.0 && g.contains("[v0][v1]concat=n=2:v=1:a=0[j]") && g.contains("[a0][a1]concat=n=2:v=0:a=1[a]") && !g.contains("xfade") && !g.contains("acrossfade"), "{g}");
        assert!(g.contains("rgbashift=rh=-") && g.contains("enable='between(t,4.900,4.960)'") && g.contains("noise=alls=60:allf=t:enable='between(t,4.960,5.020)'"), "{g}");
        // Cut: nothing at all.
        o.transition = tr(TransitionStyle::Cut, 0.5, Scope::All);
        let (len, g) = mk(&o);
        assert!(len == 10.0 && g.contains("[v0][v1]concat=n=2:v=1:a=0[v]") && !g.contains("xfade"), "{g}");
        // Zero seconds is no transition.
        o.transition = tr(TransitionStyle::Flash, 0.0, Scope::All);
        assert_eq!(mk(&o).0, 10.0);
    }

    #[test]
    fn scope_decides_which_boundaries_get_the_transition() {
        let p = src();
        let ps = [piece("a.mp4", 0.0, 4.0), piece("a.mp4", 10.0, 14.0), piece("b.mp4", 0.0, 4.0), piece("b.mp4", 8.0, 12.0)];
        let mut o = opts(0.0, 0.0, Goal::Quality { level: Level::Medium }, Format::Mp4H264);
        o.transition = tr(TransitionStyle::Crossfade, 1.0, Scope::Videos);
        let plan = join(&ps, &[&p, &p, &p, &p], &o).unwrap();
        assert_eq!(plan.length, 15.0, "only the a -> b boundary overlaps");
        let g = jargv(&plan).remove(0);
        let g = graph_of(&g);
        // Hard cuts are concats, in order, around the single xfade.
        assert!(g.contains("[v0][v1]concat=n=2:v=1:a=0[x1];[x1][v2]xfade=transition=fade:duration=1.000:offset=7.000[x2];[x2][v3]concat=n=2:v=1:a=0[v]"), "{g}");
        assert!(g.contains("[a0][a1]concat=n=2:v=0:a=1[y1];[y1][a2]acrossfade=d=1.000:c1=tri:c2=tri[y2];[y2][a3]concat=n=2:v=0:a=1[a]"), "{g}");
        o.transition = tr(TransitionStyle::Crossfade, 1.0, Scope::All);
        assert_eq!(join(&ps, &[&p, &p, &p, &p], &o).unwrap().length, 13.0);
        // The same file twice in a row with `videos`: a plain concat, byte for byte.
        let same = [piece("a.mp4", 0.0, 4.0), piece("a.mp4", 10.0, 14.0)];
        o.transition = tr(TransitionStyle::Crossfade, 1.0, Scope::Videos);
        let with = jargv(&join(&same, &[&p, &p], &o).unwrap());
        o.transition = None;
        assert_eq!(with, jargv(&join(&same, &[&p, &p], &o).unwrap()));
    }

    #[test]
    fn transition_rejections_and_piece_length() {
        let p = src();
        let mut o = opts(0.0, 0.0, Goal::Copy, Format::Mp4H264);
        let two = [piece("a.mp4", 0.0, 4.0), piece("b.mp4", 0.0, 4.0)];
        for (style, msg) in [
            (TransitionStyle::Crossfade, "Crossfade needs re-encoding"),
            (TransitionStyle::Whip, "Whip needs re-encoding"),
            (TransitionStyle::Glitch, "Glitch needs re-encoding"),
        ] {
            o.transition = tr(style, 0.5, Scope::All);
            assert_eq!(join(&two, &[&p, &p], &o).unwrap_err(), msg);
        }
        // A copy join whose boundaries are all hard cuts under `videos` is still a copy.
        o.transition = tr(TransitionStyle::Zoom, 0.5, Scope::Videos);
        assert!(join(&[piece("a.mp4", 0.0, 4.0), piece("a.mp4", 5.0, 9.0)], &[&p, &p], &o).unwrap().is_copy_join());
        o.goal = Goal::Quality { level: Level::Low };
        // The piece is named (1-based); a piece next to no applied boundary is not checked.
        o.transition = tr(TransitionStyle::Whip, 0.5, Scope::Videos);
        let ps = [piece("a.mp4", 0.0, 4.0), piece("a.mp4", 5.0, 5.6), piece("b.mp4", 0.0, 4.0)];
        assert!(join(&ps, &[&p, &p, &p], &o).unwrap_err().starts_with("Piece 2 is shorter than 2 × 0.5"));
        let ps = [piece("a.mp4", 0.0, 0.6), piece("a.mp4", 5.0, 9.0), piece("b.mp4", 0.0, 4.0)];
        assert_eq!(join(&ps, &[&p, &p, &p], &o).unwrap().length, 8.6 + 0.0 - 0.0 + 0.0 - 0.5 + 0.0 - 0.0 + 0.0 + 0.0 + 0.0 + 0.0 + 0.0 + 0.0 - 0.0 + 0.0 + 0.0 + 0.0 + 0.0, "unchecked piece 1 and a 0.5 s overlap");
        // Speed counts: 4 s of source at 4x is 1 s, too short for a 1 s transition.
        let mut fast = piece("b.mp4", 0.0, 4.0);
        fast.speed = Some(4.0);
        o.transition = tr(TransitionStyle::Flash, 1.0, Scope::All);
        assert!(join(&[piece("a.mp4", 0.0, 4.0), fast], &[&p, &p], &o).unwrap_err().starts_with("Piece 2 is shorter than 2 × 1"));
        // A build without the filter says so.
        let bare = Caps { filters: ["concat".to_string()].into(), ..caps() };
        o.transition = tr(TransitionStyle::Crossfade, 0.5, Scope::All);
        let e = build_join(&two, &[&p, &p], &o, &bare).unwrap_err();
        assert_eq!(e, "Crossfade isn't available in this ffmpeg build");
        assert_eq!(unavailable_transitions(&bare), ["crossfade", "black", "flash", "whip", "zoom", "glitch"]);
        assert!(unavailable_transitions(&caps()).is_empty());
        let some = Caps { filters: ["xfade", "acrossfade", "gblur", "concat", "rgbashift", "noise"].map(String::from).into(), xfade: ["fade", "custom"].map(String::from).into(), ..caps() };
        assert!(unavailable_transitions(&some).is_empty());
        let old = Caps { xfade: ["fade"].map(String::from).into(), ..some };
        assert_eq!(unavailable_transitions(&old), ["black", "flash", "whip", "zoom"]);
    }

    #[test]
    fn effect_filters_in_order() {
        let p = src();
        let mut o = opts(0.0, 10.0, Goal::Quality { level: Level::Medium }, Format::Mp4H264);
        o.effects = Effects { fade_in: 1.0, fade_out: 2.0, bars: true, pop: true, sharpen: true, aspect: None, fill: Fill::Crop, frame: Frame::default() };
        let a = argv(&build(&p, &o, &caps()).unwrap()).remove(0);
        // 1920x1080: bars of (1080 - 1920/2.35) / 2 = 131 -> 130 px, after the colour work, fades last.
        assert!(
            a.contains("[0:v:0]eq=contrast=1.08:saturation=1.25,unsharp=5:5:0.8:5:5:0,drawbox=x=0:y=0:w=1920:h=130:color=black:t=fill,drawbox=x=0:y=950:w=1920:h=130:color=black:t=fill,fade=t=in:st=0:d=1,fade=t=out:st=8:d=2[v]"),
            "{a}"
        );
        assert!(a.contains("[0:a:0]afade=t=in:st=0:d=1,afade=t=out:st=8:d=2[a]"), "{a}");
        // Fades follow the output length (speed), and never exceed it.
        o.playback_speed = Some(2.0);
        o.effects = Effects { fade_in: 3.0, fade_out: 3.0, ..Effects::default() };
        let a = argv(&build(&p, &o, &caps()).unwrap()).remove(0);
        assert!(a.contains("fade=t=in:st=0:d=2.5,fade=t=out:st=2.5:d=2.5"), "{a}");
        // Bars on a frame wider than 2.35:1 do nothing.
        let wide = clip(60.0, 2560, 1080, 60.0, vec![]);
        let mut b = opts(0.0, 10.0, Goal::Quality { level: Level::Medium }, Format::Mp4H264);
        b.effects.bars = true;
        assert!(!argv(&build(&wide, &b, &caps()).unwrap())[0].contains("drawbox"));
        // Joins: effects come after the join, at the output size and length.
        let ps = [piece("a.mp4", 0.0, 4.0), piece("b.mp4", 0.0, 4.0)];
        let mut j = opts(0.0, 0.0, Goal::Quality { level: Level::Medium }, Format::Mp4H264);
        j.effects = Effects { fade_out: 1.0, pop: true, ..Effects::default() };
        let g = jargv(&join(&ps, &[&p, &p], &j).unwrap()).remove(0);
        assert!(graph_of(&g).contains("[v0][v1]concat=n=2:v=1:a=0[j];[j]eq=contrast=1.08:saturation=1.25,fade=t=out:st=7:d=1[v]"), "{g}");
        assert!(graph_of(&g).contains("[a0][a1]concat=n=2:v=0:a=1[ac];[ac]afade=t=out:st=7:d=1[a]"), "{g}");
        // A build without the filters refuses what is on, and only that.
        let bare = Caps { filters: ["fade", "afade"].map(String::from).into(), ..caps() };
        assert_eq!(unavailable_effects(&bare), ["bars", "pop", "sharpen", "aspect"]);
        assert!(unavailable_effects(&caps()).is_empty());
        let mut e = opts(0.0, 10.0, Goal::Quality { level: Level::Medium }, Format::Mp4H264);
        e.effects.fade_in = 1.0;
        assert!(build(&p, &e, &bare).is_ok());
        e.effects.sharpen = true;
        assert_eq!(build(&p, &e, &bare).unwrap_err(), "sharpen isn't available in this ffmpeg build");
    }

    #[test]
    fn aspect_9_16_dimensions_and_graphs() {
        let p = src();
        let mut o = opts(0.0, 10.0, Goal::Quality { level: Level::Medium }, Format::Mp4H264);
        o.effects.aspect = Aspect::parse("9:16").ok();
        let plan = build(&p, &o, &caps()).unwrap();
        // 1920x1080 -> the centre 606x1080 (even, 9:16 to within a pixel), no scaling at source size.
        assert_eq!((plan.summary.width, plan.summary.height), (Some(606), Some(1080)));
        assert!(argv(&plan)[0].contains("[0:v:0]crop=606:1080,setsar=1[v]"), "{}", argv(&plan)[0]);
        // The resolution is the short side of the vertical frame; never above the source's.
        o.resolution = Pick::Value(540);
        let plan = build(&p, &o, &caps()).unwrap();
        assert_eq!((plan.summary.width, plan.summary.height), (Some(540), Some(962)));
        assert!(argv(&plan)[0].contains("crop=606:1080,scale=540:962,setsar=1[v]"), "{}", argv(&plan)[0]);
        o.resolution = Pick::Value(1080);
        assert_eq!(build(&p, &o, &caps()).unwrap().summary.width, Some(606));
        // Blur: the whole picture over a blurred, zoomed copy, at 1080 x 1920.
        o.effects.fill = Fill::Blur;
        o.resolution = Pick::Auto;
        let plan = build(&p, &o, &caps()).unwrap();
        assert_eq!((plan.summary.width, plan.summary.height), (Some(1080), Some(1920)));
        let a = argv(&plan).remove(0);
        assert!(
            a.contains("[0:v:0]split[b0][b1];[b0]scale=270:480:force_original_aspect_ratio=increase,crop=270:480,gblur=sigma=6:steps=2,scale=1080:1920[bg];[b1]scale=1080:1920:force_original_aspect_ratio=decrease:force_divisible_by=2[fg];[bg][fg]overlay=(W-w)/2:(H-h)/2,setsar=1[v]"),
            "{a}"
        );
        // Bars are ignored when vertical; fades still apply after.
        o.effects.bars = true;
        o.effects.fade_in = 1.0;
        let a = argv(&build(&p, &o, &caps()).unwrap()).remove(0);
        assert!(!a.contains("drawbox") && a.contains("setsar=1,fade=t=in:st=0:d=1[v]"), "{a}");
        // A portrait source: crop takes the middle band of its height.
        let tall = clip(60.0, 1080, 2400, 30.0, vec![]);
        let mut c = opts(0.0, 10.0, Goal::Quality { level: Level::Medium }, Format::Mp4H264);
        c.effects.aspect = Aspect::parse("9:16").ok();
        assert_eq!(build(&tall, &c, &caps()).unwrap().summary.height, Some(1920));
        // Auto's ladder works on the vertical pixel count: 10 MB / 60 s fits 720p30 as 1280x720
        // but only the smaller vertical frame is chosen from the same bits.
        let mut s = opts(0.0, 60.0, Goal::Size { mb: 10.0 }, Format::Mp4H264);
        let flat = build(&p, &s, &caps()).unwrap();
        s.effects.aspect = Aspect::parse("9:16").ok();
        let vert = build(&p, &s, &caps()).unwrap();
        let px = |x: &Plan| x.summary.width.unwrap() as f64 * x.summary.height.unwrap() as f64 * x.summary.fps.unwrap();
        assert!(px(&vert) < px(&flat) || vert.summary.height >= flat.summary.height, "{:?} {:?}", vert.summary, flat.summary);
        let bpp_of = |x: &Plan| x.video_bps().unwrap() as f64 / px(x);
        assert!(bpp_of(&vert) >= 0.04, "bits per pixel use the real vertical frame: {}", bpp_of(&vert));
        // Joined pieces are joined at the source frame, then made vertical; GIF too.
        let ps = [piece("a.mp4", 0.0, 4.0), piece("b.mp4", 0.0, 4.0)];
        let mut j = opts(0.0, 0.0, Goal::Quality { level: Level::Medium }, Format::Mp4H264);
        j.effects.aspect = Aspect::parse("9:16").ok();
        let g = jargv(&join(&ps, &[&p, &p], &j).unwrap()).remove(0);
        assert!(graph_of(&g).contains("scale=1920:1080:force_original_aspect_ratio") && graph_of(&g).contains("[j];[j]crop=606:1080,setsar=1[v]"), "{g}");
        let mut gif = opts(0.0, 4.0, Goal::Quality { level: Level::Medium }, Format::Gif);
        gif.effects = Effects { aspect: Aspect::parse("9:16").ok(), fade_in: 0.5, ..Effects::default() };
        let plan = build(&p, &gif, &caps()).unwrap();
        assert_eq!((plan.summary.width, plan.summary.height), (Some(480), Some(856)));
        assert!(argv(&plan)[0].contains("[0:v:0]fps=15,crop=606:1080,scale=480:856,setsar=1,fade=t=in:st=0:d=0.5,split[s0][s1];[s0]palettegen"), "{}", argv(&plan)[0]);
    }

    #[test]
    fn options_arrive_as_the_frontend_sends_them() {
        let o: ExportOptions = serde_json::from_str(
            r#"{"speed":2,"volume":0.5,"transition":{"style":"whip","seconds":0.3,"scope":"all"},"effects":{"fadeIn":1,"fadeOut":0,"bars":true,"pop":false,"sharpen":false,"vertical":"blur"}}"#,
        )
        .unwrap();
        assert_eq!((o.playback_speed, o.volume, o.speed), (Some(2.0), Some(0.5), Speed::Balanced));
        assert_eq!(o.transition, tr(TransitionStyle::Whip, 0.3, Scope::All));
        assert_eq!(o.effects, Effects { fade_in: 1.0, bars: true, aspect: Aspect::parse("9:16").ok(), fill: Fill::Blur, ..Effects::default() });
        // The encoder preset is still the string `speed`; null effects and speed are off.
        let o: ExportOptions = serde_json::from_str(r#"{"speed":"smallest","playbackSpeed":1.5,"effects":null,"transition":null}"#).unwrap();
        assert_eq!((o.speed, o.playback_speed, o.effects.any(), o.transition), (Speed::Smallest, Some(1.5), false, None));
        let o: ExportOptions = serde_json::from_str(r#"{"speed":null,"crossfade":1}"#).unwrap();
        assert_eq!((o.speed, o.playback_speed), (Speed::Balanced, None));
        // Missing everything: today's defaults. Pieces take optional speed/volume.
        assert_eq!(serde_json::from_str::<ExportOptions>("{}").unwrap(), ExportOptions::default());
        let pc: Piece = serde_json::from_str(r#"{"input":"a.mp4","start":1,"end":2,"speed":2,"volume":0}"#).unwrap();
        assert_eq!((pc.speed, pc.volume), (Some(2.0), Some(0.0)));
        assert_eq!(serde_json::from_str::<Piece>(r#"{"input":"a.mp4","start":1,"end":2}"#).unwrap().speed, None);
        let back: ExportOptions = serde_json::from_str(&serde_json::to_string(&ExportOptions::default()).unwrap()).unwrap();
        assert_eq!(back, ExportOptions::default());
    }

    // ---------- aspect ratio ----------

    fn aspect(t: &str) -> Option<Aspect> {
        Some(Aspect::parse(t).unwrap())
    }
    fn shaped(t: &str, fill: Fill) -> Effects {
        Effects { aspect: aspect(t), fill, ..Effects::default() }
    }
    fn frame_of(t: &str, fill: Fill, src: (u32, u32)) -> Option<(u32, u32)> {
        reframe(&shaped(t, fill), src).map(|s| s.1)
    }

    #[test]
    fn aspect_strings() {
        for ok in ["16:9", "21:9", "2.39:1", "9:16", "4:1", "1:4", " 3 : 2 ", "1.5:1"] {
            assert!(Aspect::parse(ok).is_ok(), "{ok}");
        }
        for bad in ["", "16", "0:9", "-1:2", "a:b", "5:1", "1:5", "16:0", "nan:1", "inf:1", "16:9:1", ":9", "16:"] {
            assert_eq!(Aspect::parse(bad).unwrap_err(), "Aspect ratio must be like 16:9", "{bad}");
        }
        let e: Effects = serde_json::from_str(r#"{"aspect":"2.39:1","fill":"blur"}"#).unwrap();
        assert_eq!((e.aspect, e.fill), (aspect("2.39:1"), Fill::Blur));
        assert_eq!(serde_json::to_value(e).unwrap()["aspect"], "2.39:1");
        let err = serde_json::from_str::<ExportOptions>(r#"{"effects":{"aspect":"7:1"}}"#).unwrap_err().to_string();
        assert!(err.contains("Aspect ratio must be like 16:9"), "{err}");
        let e: Effects = serde_json::from_str(r#"{"aspect":null}"#).unwrap();
        assert_eq!((e.aspect, e.fill, e.any()), (None, Fill::Crop, false));
        // Blur without a shape is still no effect.
        let e: Effects = serde_json::from_str(r#"{"fill":"blur"}"#).unwrap();
        assert!(!e.any());
    }

    #[test]
    fn the_old_vertical_field_is_still_read() {
        let e: Effects = serde_json::from_str(r#"{"vertical":"crop"}"#).unwrap();
        assert_eq!((e.aspect, e.fill), (aspect("9:16"), Fill::Crop));
        let e: Effects = serde_json::from_str(r#"{"vertical":"blur","pop":true}"#).unwrap();
        assert_eq!((e.aspect, e.fill, e.pop), (aspect("9:16"), Fill::Blur, true));
        let e: Effects = serde_json::from_str(r#"{"vertical":"off"}"#).unwrap();
        assert_eq!(e, Effects::default());
        // The new field wins when both arrive.
        let e: Effects = serde_json::from_str(r#"{"vertical":"blur","aspect":"1:1"}"#).unwrap();
        assert_eq!((e.aspect, e.fill), (aspect("1:1"), Fill::Crop));
        assert!(serde_json::from_str::<Effects>(r#"{"vertical":"sideways"}"#).is_err());
        let o: ExportOptions = serde_json::from_str(r#"{"effects":{"vertical":"crop"}}"#).unwrap();
        assert_eq!(o.effects.aspect, aspect("9:16"));
    }

    #[test]
    fn frames_for_each_shape_and_fill() {
        let hd = (1920, 1080);
        // Crop: the largest even box of the shape inside the picture.
        assert_eq!(frame_of("9:16", Fill::Crop, hd), Some((606, 1080)));
        assert_eq!(frame_of("1:1", Fill::Crop, hd), Some((1080, 1080)));
        assert_eq!(frame_of("2.39:1", Fill::Crop, hd), Some((1920, 802)));
        assert_eq!(frame_of("21:9", Fill::Crop, (2560, 1440)), Some((2560, 1096)));
        assert_eq!(frame_of("16:9", Fill::Crop, (3440, 1440)), Some((2560, 1440)));
        assert_eq!(frame_of("9:16", Fill::Crop, (1080, 2400)), Some((1080, 1920)));
        assert_eq!(frame_of("4:1", Fill::Crop, (1000, 1000)), Some((1000, 250)));
        // Blur: as short as the source, no longer than its long side.
        assert_eq!(frame_of("9:16", Fill::Blur, hd), Some((1080, 1920)));
        assert_eq!(frame_of("1:1", Fill::Blur, hd), Some((1080, 1080)));
        assert_eq!(frame_of("21:9", Fill::Blur, hd), Some((1920, 822)));
        assert_eq!(frame_of("2.39:1", Fill::Blur, hd), Some((1920, 804)));
        assert_eq!(frame_of("16:9", Fill::Blur, (3440, 1440)), Some((2560, 1440)));
        assert_eq!(frame_of("21:9", Fill::Blur, (3440, 1440)), Some((3360, 1440)));
        assert_eq!(frame_of("16:9", Fill::Blur, (1080, 1920)), Some((1920, 1080)));
        assert_eq!(frame_of("4:3", Fill::Blur, (1080, 1080)), Some((1080, 810)));
        // Already that shape: nothing to do.
        assert_eq!(frame_of("16:9", Fill::Crop, hd), None);
        assert_eq!(frame_of("16:9", Fill::Blur, hd), None);
        assert_eq!(frame_of("1:1", Fill::Crop, (1080, 1080)), None);
        assert_eq!(frame_of("1:1", Fill::Blur, (1080, 1080)), None);
        assert_eq!(frame_of("9:16", Fill::Blur, (1080, 1920)), None);
        assert_eq!(reframe(&Effects::default(), hd), None);
        for fill in [Fill::Crop, Fill::Blur] {
            for t in ["16:9", "21:9", "9:16", "1:1", "2.39:1", "4:3", "1:4", "4:1"] {
                for src in [hd, (3440, 1440), (1080, 2400), (1000, 1000), (1366, 768)] {
                    let Some((w, h)) = frame_of(t, fill, src) else { continue };
                    assert!(w % 2 == 0 && h % 2 == 0 && w >= 2 && h >= 2, "{t} {fill:?} {src:?}: {w}x{h}");
                    if fill == Fill::Crop {
                        assert!(w <= src.0 && h <= src.1, "{t} {src:?}: {w}x{h}");
                    } else {
                        assert!(w.max(h) <= src.0.max(src.1) && w.min(h) <= src.0.min(src.1), "{t} {src:?}: {w}x{h}");
                    }
                }
            }
        }
    }

    fn framed(t: &str, x: f64, y: f64, zoom: f64) -> Effects {
        Effects { frame: Frame { x, y, zoom }, ..shaped(t, Fill::Crop) }
    }

    /// Box size and top-left corner of an aspect crop.
    fn boxed(e: &Effects, src: (u32, u32)) -> ((u32, u32), Option<(u32, u32)>) {
        let s = reframe(e, src).unwrap();
        (s.1, s.2)
    }

    #[test]
    fn frame_box_and_offsets() {
        let hd = (1920, 1080);
        // Centred and absent: the plain crop, as before.
        assert_eq!(boxed(&shaped("1:1", Fill::Crop), hd), ((1080, 1080), None));
        assert_eq!(boxed(&framed("1:1", 0.5, 0.5, 1.0), hd), ((1080, 1080), None));
        // Corners and centre of the room (840 px across).
        assert_eq!(boxed(&framed("1:1", 0.0, 0.0, 1.0), hd), ((1080, 1080), Some((0, 0))));
        assert_eq!(boxed(&framed("1:1", 1.0, 1.0, 1.0), hd), ((1080, 1080), Some((840, 0))));
        assert_eq!(boxed(&framed("1:1", 0.25, 0.5, 1.0), hd), ((1080, 1080), Some((210, 0))));
        // Zoom 2 halves the box; the room grows to the rest of the picture.
        assert_eq!(boxed(&framed("1:1", 0.5, 0.5, 2.0), hd), ((540, 540), Some((690, 270))));
        assert_eq!(boxed(&framed("1:1", 1.0, 1.0, 2.0), hd), ((540, 540), Some((1380, 540))));
        assert_eq!(boxed(&framed("9:16", 0.0, 1.0, 2.0), hd), ((302, 540), Some((0, 540))));
        // Clamped: zoom 1..8, x and y 0..1, never under 16 px, always even.
        assert_eq!(boxed(&framed("1:1", 0.0, 0.0, 0.2), hd), ((1080, 1080), Some((0, 0))));
        assert_eq!(boxed(&framed("1:1", -3.0, 7.0, 1.0), hd), ((1080, 1080), Some((0, 0))));
        assert_eq!(boxed(&framed("1:1", 0.0, 0.0, 99.0), hd).0, (134, 134));
        assert_eq!(boxed(&framed("1:1", 0.0, 0.0, 8.0), (100, 100)).0, (16, 16));
        assert_eq!(boxed(&framed("9:16", 1.0, 1.0, 8.0), (360, 640)).0, (44, 80));
        assert_eq!(boxed(&framed("9:16", 0.0, 0.0, 8.0), (64, 114)).0, (16, 28));
        // Offsets round to even pixels: 0.33 of 840 is 277.2.
        assert_eq!(boxed(&framed("1:1", 0.33, 0.5, 1.0), hd).1, Some((278, 0)));
        for (x, y, z) in [(0.13, 0.77, 1.7), (0.5, 0.5, 3.3), (0.91, 0.02, 7.9)] {
            let ((w, h), at) = boxed(&framed("9:16", x, y, z), hd);
            let (ox, oy) = at.unwrap();
            assert!(w % 2 == 0 && h % 2 == 0 && ox % 2 == 0 && oy % 2 == 0 && ox + w <= 1920 && oy + h <= 1080, "{x} {y} {z}: {w}x{h}+{ox}+{oy}");
        }
        // Not for blur or without a shape.
        let blur = Effects { frame: Frame { x: 0.0, y: 0.0, zoom: 3.0 }, ..shaped("1:1", Fill::Blur) };
        assert_eq!(reframe(&blur, hd), reframe(&shaped("1:1", Fill::Blur), hd));
        assert!(!Effects { frame: Frame { x: 0.0, y: 0.0, zoom: 3.0 }, ..Effects::default() }.any());
    }

    #[test]
    fn frame_in_plans_and_json() {
        let mut o = opts(0.0, 10.0, Goal::Quality { level: Level::Medium }, Format::Mp4H264);
        let plain = argv(&build(&src(), &o, &caps()).unwrap());
        // Absent's defaults and an explicit centred frame leave the command as it was.
        o.effects = shaped("1:1", Fill::Crop);
        let centred = argv(&build(&src(), &o, &caps()).unwrap());
        assert!(centred[0].contains("[0:v:0]crop=1080:1080,setsar=1[v]"), "{}", centred[0]);
        let e: Effects = serde_json::from_str(r#"{"aspect":"1:1","frame":{"x":0.5,"y":0.5,"zoom":1}}"#).unwrap();
        o.effects = e;
        assert_eq!(argv(&build(&src(), &o, &caps()).unwrap()), centred);
        let e: Effects = serde_json::from_str(r#"{"aspect":"1:1","frame":{"x":0}}"#).unwrap();
        assert_eq!(e.frame, Frame { x: 0.0, y: 0.5, zoom: 1.0 });
        assert_eq!(serde_json::from_str::<Effects>("{}").unwrap().frame, Frame::default());
        assert_eq!(plain.len(), centred.len());
        // Placed and zoomed: the summary is the zoomed frame, the crop has the offsets.
        o.effects = framed("1:1", 1.0, 0.0, 2.0);
        let plan = build(&src(), &o, &caps()).unwrap();
        assert_eq!((plan.summary.width, plan.summary.height), (Some(540), Some(540)));
        assert!(argv(&plan)[0].contains("[0:v:0]crop=540:540:1380:0,setsar=1[v]"), "{}", argv(&plan)[0]);
        // The resolution setting scales the zoomed frame.
        o.resolution = Pick::Value(360);
        let plan = build(&src(), &o, &caps()).unwrap();
        assert!(argv(&plan)[0].contains("crop=540:540:1380:0,scale=360:360,setsar=1[v]"), "{}", argv(&plan)[0]);
        // After a manual crop and rotation: the box is in the rotated picture.
        o.resolution = Pick::Auto;
        o.rotate = 90;
        o.effects = framed("1:1", 0.0, 1.0, 1.0);
        let a = argv(&build(&src(), &o, &caps()).unwrap()).remove(0);
        assert!(a.contains("transpose=1,crop=1080:1080:0:840,setsar=1"), "{a}");
        // GIF and joins take the same crop.
        let mut gif = opts(0.0, 4.0, Goal::Quality { level: Level::Medium }, Format::Gif);
        gif.effects = framed("1:1", 0.0, 0.0, 2.0);
        let plan = build(&src(), &gif, &caps()).unwrap();
        assert_eq!((plan.summary.width, plan.summary.height), (Some(480), Some(480)));
        assert!(argv(&plan)[0].contains("crop=540:540:0:0,scale=480:480"), "{}", argv(&plan)[0]);
        let ps = [piece("a.mp4", 0.0, 4.0), piece("b.mp4", 0.0, 4.0)];
        let mut j = opts(0.0, 0.0, Goal::Quality { level: Level::Medium }, Format::Mp4H264);
        j.effects = framed("1:1", 1.0, 0.5, 1.0);
        let plan = join(&ps, &[&src(), &src()], &j).unwrap();
        assert!(graph_of(&jargv(&plan)[0]).contains("[j];[j]crop=1080:1080:840:0,setsar=1[v]"));
    }

    #[test]
    fn shapes_in_plans() {
        let ultra = clip(60.0, 3440, 1440, 60.0, vec![]);
        let mut o = opts(0.0, 10.0, Goal::Quality { level: Level::Medium }, Format::Mp4H264);
        o.effects = shaped("16:9", Fill::Crop);
        let plan = build(&ultra, &o, &caps()).unwrap();
        assert_eq!((plan.summary.width, plan.summary.height), (Some(2560), Some(1440)));
        assert!(argv(&plan)[0].contains("[0:v:0]crop=2560:1440,setsar=1[v]"), "{}", argv(&plan)[0]);
        // The resolution setting is the short side of the new frame.
        o.resolution = Pick::Value(720);
        let plan = build(&ultra, &o, &caps()).unwrap();
        assert_eq!((plan.summary.width, plan.summary.height), (Some(1280), Some(720)));
        assert!(argv(&plan)[0].contains("crop=2560:1440,scale=1280:720,setsar=1[v]"), "{}", argv(&plan)[0]);
        // A custom width keeps the new shape.
        o.resolution = Pick::Auto;
        o.width = Some(1000);
        assert_eq!((build(&ultra, &o, &caps()).unwrap().summary.width, build(&ultra, &o, &caps()).unwrap().summary.height), (Some(1000), Some(562)));
        // Blur to 21:9 of 1080p: 1920x822 over the blurred picture.
        let mut o = opts(0.0, 10.0, Goal::Quality { level: Level::Medium }, Format::Mp4H264);
        o.effects = shaped("21:9", Fill::Blur);
        let plan = build(&src(), &o, &caps()).unwrap();
        assert_eq!((plan.summary.width, plan.summary.height), (Some(1920), Some(822)));
        assert!(argv(&plan)[0].contains("scale=1920:822[bg];[b1]scale=1920:822:force_original_aspect_ratio=decrease"), "{}", argv(&plan)[0]);
        // A matching shape changes nothing, bars included.
        let mut o = opts(0.0, 10.0, Goal::Quality { level: Level::Medium }, Format::Mp4H264);
        let plain = argv(&build(&src(), &o, &caps()).unwrap());
        o.effects = shaped("16:9", Fill::Blur);
        assert_eq!(argv(&build(&src(), &o, &caps()).unwrap()), plain);
        o.effects.bars = true;
        assert!(argv(&build(&src(), &o, &caps()).unwrap())[0].contains("drawbox"));
        // GIF and joins follow the shape too.
        let mut gif = opts(0.0, 4.0, Goal::Quality { level: Level::Medium }, Format::Gif);
        gif.effects = shaped("1:1", Fill::Crop);
        let plan = build(&src(), &gif, &caps()).unwrap();
        assert_eq!((plan.summary.width, plan.summary.height), (Some(480), Some(480)));
        let ps = [piece("a.mp4", 0.0, 4.0), piece("b.mp4", 0.0, 4.0)];
        let mut j = opts(0.0, 0.0, Goal::Quality { level: Level::Medium }, Format::Mp4H264);
        j.effects = shaped("1:1", Fill::Crop);
        let plan = join(&ps, &[&src(), &src()], &j).unwrap();
        assert_eq!((plan.summary.width, plan.summary.height), (Some(1080), Some(1080)));
        assert!(graph_of(&jargv(&plan)[0]).contains("[j];[j]crop=1080:1080,setsar=1[v]"));
        // Not with stream copy.
        let mut c = opts(0.0, 10.0, Goal::Copy, Format::Mp4H264);
        c.effects = shaped("1:1", Fill::Crop);
        assert_eq!(build(&src(), &c, &caps()).unwrap_err(), "Effects need re-encoding");
        // Missing filters name the effect.
        let bare = Caps { filters: ["scale"].map(String::from).into(), ..caps() };
        o.effects = shaped("1:1", Fill::Crop);
        assert_eq!(build(&src(), &o, &bare).unwrap_err(), "Aspect ratio isn't available in this ffmpeg build");
    }

    // ---------- separate audio tracks ----------

    fn multi(n: usize) -> Probe {
        clip(60.0, 1920, 1080, 60.0, (0..n).map(|_| track("aac", 2)).collect())
    }
    fn sep(mut o: ExportOptions) -> ExportOptions {
        o.audio_mode = AudioMode::Separate;
        o
    }
    const DEFAULTS: &str = "-disposition:a:0 default -disposition:a:1 0";

    #[test]
    fn separate_tracks_each_get_the_single_track_treatment() {
        let p = multi(3);
        let base = opts(0.0, 10.0, Goal::Quality { level: Level::Medium }, Format::Mp4H264);
        // Copied as they are: no mixing, no re-encode, the first is the default.
        let plan = build(&p, &sep(base.clone()), &caps()).unwrap();
        let a = argv(&plan).remove(0);
        assert!(a.contains("-map 0:v:0 -map 0:a:0 -map 0:a:1 -map 0:a:2") && !a.contains("amix"), "{a}");
        assert!(a.contains(&format!("-c:a copy {DEFAULTS} -disposition:a:2 0")), "{a}");
        assert_eq!(plan.summary.audio_tracks, 3);
        // Ticked ones only, in order.
        let mut o = sep(base.clone());
        o.audio = Some(vec![2, 0]);
        let plan = build(&p, &o, &caps()).unwrap();
        assert!(argv(&plan)[0].contains("-map 0:a:0 -map 0:a:2 -c:v"), "{}", argv(&plan)[0]);
        assert_eq!(plan.summary.audio_tracks, 2);
        // Gain, normalise, channels and fades run on every track.
        let mut o = sep(base.clone());
        o.audio = Some(vec![0, 1]);
        o.gain_db = 6.0;
        o.effects.fade_in = 1.0;
        o.channels = Channels::Mono;
        let a = argv(&build(&p, &o, &caps()).unwrap()).remove(0);
        assert!(a.contains("[0:a:0]volume=6dB,afade=t=in:st=0:d=1[a0];[0:a:1]volume=6dB,afade=t=in:st=0:d=1[a1]"), "{a}");
        assert!(a.contains("-map [a0] -map [a1]") && a.contains("-c:a aac -b:a 160k -ac 1 -disposition:a:0 default -disposition:a:1 0"), "{a}");
        // Speed and volume of the selection.
        o.playback_speed = Some(2.0);
        o.volume = Some(0.5);
        let a = argv(&build(&p, &o, &caps()).unwrap()).remove(0);
        assert!(a.contains("[0:a:0]atempo=2,volume=0.5,volume=6dB,afade"), "{a}");
        assert!(a.contains("[0:a:1]atempo=2,volume=0.5,volume=6dB,afade"), "{a}");
        // Normalising too.
        let mut o = sep(base.clone());
        o.normalize = true;
        let a = argv(&build(&p, &o, &caps()).unwrap()).remove(0);
        assert_eq!(a.matches("loudnorm").count(), 3, "{a}");
        // Mix is today's single track.
        o.audio_mode = AudioMode::Mix;
        let plan = build(&p, &o, &caps()).unwrap();
        assert_eq!(plan.summary.audio_tracks, 1);
        assert!(argv(&plan)[0].contains("amix=inputs=3"));
    }

    #[test]
    fn one_ticked_track_is_the_same_in_both_modes() {
        let p = multi(3);
        for goal in [Goal::Size { mb: 10.0 }, Goal::Quality { level: Level::Low }, Goal::Copy] {
            for tick in [vec![1], vec![]] {
                let mut o = opts(0.0, 10.0, goal, Format::Mp4H264);
                o.audio = Some(tick.clone());
                let (m, s) = (build(&p, &o, &caps()).unwrap(), build(&p, &sep(o.clone()), &caps()).unwrap());
                assert_eq!((argv(&m), &m.summary), (argv(&s), &s.summary), "{goal:?} {tick:?}");
                assert_eq!(m.summary.audio_tracks, tick.len());
            }
        }
        let mono = clip(60.0, 1920, 1080, 60.0, vec![track("aac", 2)]);
        let o = opts(0.0, 10.0, Goal::Size { mb: 10.0 }, Format::Mp4H264);
        assert_eq!(argv(&build(&mono, &o, &caps()).unwrap()), argv(&build(&mono, &sep(o), &caps()).unwrap()));
    }

    #[test]
    fn separate_tracks_share_the_size_budget() {
        let p = multi(2);
        let one = opts(0.0, 60.0, Goal::Size { mb: 10.0 }, Format::Mp4H264);
        let mixed = build(&p, &one, &caps()).unwrap();
        let two = build(&p, &sep(one.clone()), &caps()).unwrap();
        assert_eq!((mixed.summary.audio_kbps, mixed.summary.audio_tracks), (Some(128), 1));
        assert_eq!((two.summary.audio_kbps, two.summary.audio_tracks), (Some(256), 2));
        assert!(two.video_bps().unwrap() + 128_000 < mixed.video_bps().unwrap() + 1000);
        // The whole still fits: video + both tracks within the goal.
        let bits = two.video_bps().unwrap() + two.audio_bps();
        assert!(bits as f64 * 60.0 / 8.0 <= 10e6 * SAFETY + 1.0, "{bits}");
        let runs = argv(&two);
        assert_eq!(runs.len(), 2, "two-pass");
        assert!(runs[0].contains("-an -f null") && !runs[0].contains("-map 0:a"), "{}", runs[0]);
        assert!(runs[1].contains("-map 0:a:0 -map 0:a:1") && runs[1].contains(&format!("-c:a aac -b:a 128k {DEFAULTS}")), "{}", runs[1]);
        // A chosen bitrate is per track.
        let mut o = sep(one.clone());
        o.audio_kbps = Some(96);
        let plan = build(&p, &o, &caps()).unwrap();
        assert_eq!(plan.summary.audio_kbps, Some(192));
        assert!(argv(&plan)[1].contains("-b:a 96k"), "{}", argv(&plan)[1]);
        // Retries take the total into account.
        let shrunk = two.with_video_bps(1_000_000);
        assert_eq!(shrunk.audio_bps(), 256_000);
        // Too small for the tracks: say so.
        let tight = opts(0.0, 600.0, Goal::Size { mb: 4.0 }, Format::Mp4H264);
        assert!(build(&multi(3), &sep(tight), &caps()).is_err());
        // Webm gets Opus on every track; other goals count the tracks too.
        let mut w = sep(opts(0.0, 10.0, Goal::Bitrate { kbps: 2000 }, Format::WebmVp9));
        w.audio = Some(vec![0, 1]);
        let plan = build(&p, &w, &caps()).unwrap();
        assert_eq!(plan.summary.audio_kbps, Some(224));
        assert!(argv(&plan).last().unwrap().contains("-c:a libopus -b:a 112k"), "{}", argv(&plan)[1]);
        let q = sep(opts(0.0, 10.0, Goal::Quality { level: Level::High }, Format::Mp4H264));
        let mut q = ExportOptions { audio_kbps: Some(160), ..q };
        q.audio = None;
        let plan = build(&p, &q, &caps()).unwrap();
        assert_eq!(plan.summary.audio_kbps, Some(320));
        let est = plan.summary.estimated_bytes.unwrap() as f64;
        assert!(est > 320_000.0 * 10.0 / 8.0, "{est}");
    }

    #[test]
    fn separate_tracks_stream_copy() {
        let p = multi(2);
        let o = opts(0.0, 10.0, Goal::Copy, Format::Mp4H264);
        let plan = build(&p, &sep(o.clone()), &caps()).unwrap();
        let a = argv(&plan).remove(0);
        assert!(a.contains("-map 0:v:0 -map 0:a:0 -map 0:a:1 -c:v copy -c:a copy") && a.contains(DEFAULTS) && !a.contains("filter_complex"), "{a}");
        assert_eq!((plan.summary.audio_tracks, plan.summary.audio_kbps), (2, None));
        // Mixing needs a re-encode of the mix; with a gain, so does each separate track.
        let mixed = build(&p, &o, &caps()).unwrap();
        assert!(argv(&mixed)[0].contains("amix") && argv(&mixed)[0].contains("-c:a aac -b:a 160k"));
        assert_eq!(mixed.summary.audio_tracks, 1);
        let mut g = sep(o.clone());
        g.gain_db = 3.0;
        let plan = build(&p, &g, &caps()).unwrap();
        assert!(argv(&plan)[0].contains("[0:a:0]volume=3dB[a0];[0:a:1]volume=3dB[a1]") && argv(&plan)[0].contains("-c:a aac -b:a 160k"), "{}", argv(&plan)[0]);
        assert_eq!((plan.summary.audio_tracks, plan.summary.audio_kbps), (2, Some(320)));
        // A copy join keeps every track of every piece.
        let ps = [piece("a.mp4", 0.0, 4.0), piece("a.mp4", 10.0, 14.0)];
        let plan = join(&ps, &[&p, &p], &sep(o.clone())).unwrap();
        assert!(plan.is_copy_join());
        assert!(jargv(&plan)[0].contains("-map 0:a:0 -map 0:a:1") && plan.summary.audio_tracks == 2);
        // Pieces with different track counts can't be concatenated as they are.
        let one = multi(1);
        assert!(join(&ps, &[&p, &one], &sep(o)).is_err());
        // Copying audio into a re-encoded video: every track, as is.
        let mut c = sep(opts(0.0, 10.0, Goal::Quality { level: Level::Medium }, Format::Mp4H264));
        c.audio_codec = AudioCodec::Copy;
        let a = argv(&build(&p, &c, &caps()).unwrap()).remove(0);
        assert!(a.contains("-map 0:a:0 -map 0:a:1 -c:v") && a.contains("-c:a copy"), "{a}");
        let odd = clip(60.0, 1920, 1080, 60.0, vec![track("aac", 2), track("dts", 6)]);
        assert_eq!(build(&odd, &c, &caps()).unwrap_err(), "DTS audio can't be copied into MP4");
    }

    #[test]
    fn separate_falls_back_to_a_mix_where_one_stream_is_all_there_is() {
        let p = multi(2);
        for format in [Format::Mp3, Format::M4a] {
            let plan = build(&p, &sep(opts(0.0, 10.0, Goal::Size { mb: 1.0 }, format)), &caps()).unwrap();
            assert!(argv(&plan)[0].contains("amix=inputs=2") && argv(&plan)[0].contains("-map [a]"), "{}", argv(&plan)[0]);
            assert_eq!(plan.summary.audio_tracks, 1);
        }
        let plan = build(&p, &sep(opts(0.0, 4.0, Goal::Quality { level: Level::Medium }, Format::Gif)), &caps()).unwrap();
        assert_eq!(plan.summary.audio_tracks, 0);
        let none = build(&clip(60.0, 1920, 1080, 60.0, vec![]), &sep(opts(0.0, 4.0, Goal::Quality { level: Level::Medium }, Format::Mp4H264)), &caps()).unwrap();
        assert_eq!(none.summary.audio_tracks, 0);
        let mut off = opts(0.0, 4.0, Goal::Quality { level: Level::Medium }, Format::Mp4H264);
        off.audio = Some(vec![]);
        assert_eq!(build(&p, &sep(off), &caps()).unwrap().summary.audio_tracks, 0);
        let o: ExportOptions = serde_json::from_str(r#"{"audioMode":"separate"}"#).unwrap();
        assert_eq!(o.audio_mode, AudioMode::Separate);
        assert_eq!(ExportOptions::default().audio_mode, AudioMode::Mix);
    }

    #[test]
    fn joins_keep_tracks_separate_when_every_piece_has_them() {
        let p = multi(2);
        let ps = [piece("a.mp4", 0.0, 4.0), piece("a.mp4", 10.0, 14.0)];
        let o = opts(0.0, 0.0, Goal::Quality { level: Level::Medium }, Format::Mp4H264);
        let plan = join(&ps, &[&p, &p], &sep(o.clone())).unwrap();
        let g = jargv(&plan).remove(0);
        assert!(g.contains("-map [v] -map [o0] -map [o1]") && g.contains(DEFAULTS), "{g}");
        let gr = graph_of(&g);
        assert!(gr.contains("[0:a:0]aformat=sample_fmts=fltp:sample_rates=48000:channel_layouts=stereo,apad=whole_dur=4.000,atrim=duration=4.000,asetpts=PTS-STARTPTS[a0t0]"), "{gr}");
        assert!(gr.contains("[1:a:1]aformat") && gr.contains("[a1t1]") && !gr.contains("amix"), "{gr}");
        assert!(gr.contains("[a0t0][a1t0]concat=n=2:v=0:a=1[o0]") && gr.contains("[a0t1][a1t1]concat=n=2:v=0:a=1[o1]"), "{gr}");
        assert_eq!(plan.summary.audio_tracks, 2);
        // Transitions apply to every track, then the gain.
        let mut t = sep(o.clone());
        t.transition = tr(TransitionStyle::Crossfade, 0.5, Scope::All);
        t.gain_db = 3.0;
        let plan = join(&ps, &[&p, &p], &t).unwrap();
        let gr = jargv(&plan).remove(0);
        let gr = graph_of(&gr);
        assert!(gr.contains("[a0t0][a1t0]acrossfade=d=0.500:c1=tri:c2=tri[act0];[act0]volume=3dB[o0]"), "{gr}");
        assert!(gr.contains("[a0t1][a1t1]acrossfade=d=0.500:c1=tri:c2=tri[act1];[act1]volume=3dB[o1]"), "{gr}");
        // Three pieces: the chain labels stay apart per track.
        let three = [piece("a.mp4", 0.0, 4.0), piece("a.mp4", 5.0, 9.0), piece("a.mp4", 10.0, 14.0)];
        let plan = join(&three, &[&p, &p, &p], &sep(t.clone())).unwrap();
        let gr = jargv(&plan).remove(0);
        assert!(graph_of(&gr).contains("[a0t1][a1t1]acrossfade=d=0.500:c1=tri:c2=tri[y1t1];[y1t1][a2t1]acrossfade=d=0.500:c1=tri:c2=tri[act1]"), "{gr}");
        // Size goal: the audio budget counts both tracks.
        let size = opts(0.0, 0.0, Goal::Size { mb: 10.0 }, Format::Mp4H264);
        let plan = join(&ps, &[&p, &p], &sep(size.clone())).unwrap();
        assert_eq!((plan.summary.audio_kbps, plan.summary.audio_tracks), (Some(256), 2));
        assert!(jargv(&plan)[1].contains(&format!("-c:a aac -b:a 128k {DEFAULTS}")));
        // Files that each have the tracks: separate too.
        let q = multi(2);
        let plan = join(&[piece("a.mp4", 0.0, 4.0), piece("b.mp4", 0.0, 4.0)], &[&p, &q], &sep(o.clone())).unwrap();
        assert_eq!(plan.summary.audio_tracks, 2);
        assert!(graph_of(&jargv(&plan)[0]).contains("[1:a:0]aformat") && graph_of(&jargv(&plan)[0]).contains("[o1]"));
        // A piece that can't supply them all: one mixed track, said so.
        for other in [multi(1), multi(0), multi(3)] {
            let plan = join(&[piece("a.mp4", 0.0, 4.0), piece("b.mp4", 0.0, 4.0)], &[&p, &other], &sep(o.clone())).unwrap();
            assert_eq!(plan.summary.audio_tracks, 1, "{}", other.audio.len());
            assert!(jargv(&plan)[0].contains("-map [a]") && !jargv(&plan)[0].contains("-disposition"), "{}", jargv(&plan)[0]);
        }
        // Unticked tracks count as absent: the same two ticked in different files.
        let r = multi(3);
        let mut pick = sep(o.clone());
        pick.audio = Some(vec![0, 2]);
        let plan = join(&[piece("a.mp4", 0.0, 4.0), piece("b.mp4", 0.0, 4.0)], &[&p, &r], &pick).unwrap();
        assert_eq!(plan.summary.audio_tracks, 1, "track 2 is missing from the first file");
        // MP3 can't hold two.
        let plan = join(&ps, &[&p, &p], &sep(opts(0.0, 0.0, Goal::Size { mb: 1.0 }, Format::Mp3))).unwrap();
        assert_eq!(plan.summary.audio_tracks, 1);
        // One track ticked in a join is as before.
        let mut one = sep(o.clone());
        one.audio = Some(vec![1]);
        let mixed = ExportOptions { audio_mode: AudioMode::Mix, ..one.clone() };
        assert_eq!(jargv(&join(&ps, &[&p, &p], &one).unwrap()), jargv(&join(&ps, &[&p, &p], &mixed).unwrap()));
    }
}
