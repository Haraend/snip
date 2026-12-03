//! Putting a *file* on the clipboard, so Ctrl+V in Discord (or a file manager) attaches it.
//! clipboard-rs writes CF_HDROP on Windows, NSURL file URLs on macOS, and on X11 both
//! `text/uri-list` and `x-special/gnome-copied-files`.

use clipboard_rs::{Clipboard, ClipboardContext};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// On X11 the clipboard is served by the owning process; one long-lived context keeps serving.
static CTX: Mutex<Option<ClipboardContext>> = Mutex::new(None);

/// What clipboard-rs expects per platform: X11 builds `file://` URIs from plain paths without
/// escaping, so pass escaped URIs there; Windows and macOS take plain paths.
pub fn clipboard_entry(path: &Path) -> String {
    if cfg!(any(windows, target_os = "macos")) {
        path.to_string_lossy().into_owned()
    } else {
        file_uri(path)
    }
}

/// `file://` URI with RFC 3986 escaping of the path bytes.
pub fn file_uri(path: &Path) -> String {
    use percent_encoding::{percent_encode, AsciiSet, CONTROLS};
    const SET: &AsciiSet = &CONTROLS
        .add(b' ')
        .add(b'"')
        .add(b'#')
        .add(b'%')
        .add(b'<')
        .add(b'>')
        .add(b'?')
        .add(b'[')
        .add(b'\\')
        .add(b']')
        .add(b'^')
        .add(b'`')
        .add(b'{')
        .add(b'|')
        .add(b'}');
    format!("file://{}", percent_encode(path.as_os_str().as_encoded_bytes(), SET))
}

/// Put every file on the clipboard at once.
pub fn copy_files(paths: &[PathBuf]) -> Result<(), String> {
    if let Some(missing) = paths.iter().find(|p| !p.is_file()) {
        return Err(format!("{} no longer exists", missing.display()));
    }
    if paths.is_empty() {
        return Err("Nothing to copy".into());
    }
    let mut guard = CTX.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        *guard = Some(ClipboardContext::new().map_err(|e| format!("Clipboard unavailable: {e}"))?);
    }
    let ctx = guard.as_ref().ok_or("Clipboard unavailable")?;
    ctx.set_files(paths.iter().map(|p| clipboard_entry(p)).collect()).map_err(|e| format!("Could not copy: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uris_are_escaped() {
        assert_eq!(file_uri(Path::new("/home/u/Videos/Snip/boss fight #2 ü.mp4")), "file:///home/u/Videos/Snip/boss%20fight%20%232%20%C3%BC.mp4");
        #[cfg(target_os = "linux")]
        assert!(clipboard_entry(Path::new("/a b")).starts_with("file:///a%20b"));
    }
}
