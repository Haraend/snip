//! Saving the current frame as a PNG at source resolution.

use std::ffi::OsString;
use std::path::Path;

use crate::osargs;

/// `1m23.4s`, or `1h02m03.4s` from an hour on: safe in a file name on every OS.
pub fn time_tag(t: f64) -> String {
    let tenths = (t.max(0.0) * 10.0).round() as u64;
    let (h, m, s) = (tenths / 36000, tenths / 600 % 60, (tenths % 600) as f64 / 10.0);
    match (h, m) {
        (0, 0) => format!("{s:.1}s"),
        (0, _) => format!("{m}m{s:04.1}s"),
        _ => format!("{h}h{m:02}m{s:04.1}s"),
    }
}

/// `<source stem>-<time>`: the stem of the PNG a frame grab makes.
pub fn grab_stem(input: &Path, t: f64) -> String {
    let stem = input.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "frame".into());
    format!("{stem}-{}", time_tag(t))
}

/// ffmpeg args for the frame at `t` seconds (relative to the file's start, as exports are), decoded
/// exactly: `-ss` before `-i` seeks to the previous keyframe and then drops frames up to `t`.
pub fn grab_args(input: &Path, t: f64, output: &Path) -> Vec<OsString> {
    let mut a = osargs!["-hide_banner", "-nostdin", "-y", "-v", "error", "-ss", format!("{:.3}", t.max(0.0))];
    a.extend(osargs!["-i", input, "-map", "0:v:0", "-frames:v", "1", "-an", "-sn", "-dn", "-update", "1", "-f", "image2", output]);
    a
}

/// For a time at or past the last frame: the first frame of the final half second.
pub fn grab_end_args(input: &Path, output: &Path) -> Vec<OsString> {
    let mut a = osargs!["-hide_banner", "-nostdin", "-y", "-v", "error", "-sseof", "-0.5"];
    a.extend(osargs!["-i", input, "-map", "0:v:0", "-frames:v", "1", "-an", "-sn", "-dn", "-update", "1", "-f", "image2", output]);
    a
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_args() {
        assert_eq!(time_tag(0.0), "0.0s");
        assert_eq!(time_tag(7.25), "7.3s");
        assert_eq!(time_tag(83.4), "1m23.4s");
        assert_eq!(time_tag(125.0), "2m05.0s");
        assert_eq!(time_tag(3723.4), "1h02m03.4s");
        assert_eq!(grab_stem(Path::new("/v/boss fight.mkv"), 83.4), "boss fight-1m23.4s");
        let a: Vec<String> = grab_args(Path::new("/v/a.mp4"), 12.3456, Path::new("/w/o.png")).iter().map(|s| s.to_string_lossy().into_owned()).collect();
        let e: Vec<String> = grab_end_args(Path::new("/v/a.mp4"), Path::new("/w/o.png")).iter().map(|s| s.to_string_lossy().into_owned()).collect();
        assert!(e.join(" ").contains("-sseof -0.5 -i /v/a.mp4"));
        assert_eq!(a.join(" "), "-hide_banner -nostdin -y -v error -ss 12.346 -i /v/a.mp4 -map 0:v:0 -frames:v 1 -an -sn -dn -update 1 -f image2 /w/o.png");
    }
}
