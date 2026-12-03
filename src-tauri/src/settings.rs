//! Persisted settings (JSON in the app config dir).

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::library::Sort;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// Pinned folders. `None` until the user changes them: then the OS Videos folder is shown.
    pub folders: Option<Vec<String>>,
    /// Export folder; `None` means `<Videos>/Snip`.
    pub output_dir: Option<String>,
    /// ffmpeg binary or folder chosen by the user.
    pub ffmpeg_path: Option<String>,
    pub copy_on_finish: bool,
    pub gpu: bool,
    /// Ask GitHub for a newer release once at launch. Off unless the user turns it on.
    pub check_updates_on_start: bool,
    /// Last export choices, owned by the UI.
    pub export: Option<serde_json::Value>,
    /// Clip list order. Written by `save_list_state`, not by `save_settings`.
    pub clip_sort: Sort,
    /// Expanded folders per location.
    pub expanded: HashMap<String, Vec<String>>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { folders: None, output_dir: None, ffmpeg_path: None, copy_on_finish: true, gpu: true, check_updates_on_start: false, export: None, clip_sort: Sort::default(), expanded: HashMap::new() }
    }
}

impl Settings {
    pub fn load(file: &Path) -> Settings {
        std::fs::read_to_string(file).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    pub fn save(&self, file: &Path) -> std::io::Result<()> {
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let json = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        let tmp = file.with_extension("json.tmp");
        std::fs::write(&tmp, json)?;
        std::fs::rename(&tmp, file)
    }

    /// Drop empty strings and duplicate folders.
    pub fn normalized(mut self) -> Settings {
        let blank = |o: Option<String>| o.filter(|p| !p.trim().is_empty());
        self.output_dir = blank(self.output_dir);
        self.ffmpeg_path = blank(self.ffmpeg_path);
        if let Some(f) = &mut self.folders {
            let mut seen = std::collections::HashSet::new();
            f.retain(|p| !p.trim().is_empty() && seen.insert(p.clone()));
        }
        self
    }

    /// Pinned folders, with the default applied.
    pub fn effective_folders(&self, videos: Option<&Path>) -> Vec<String> {
        match &self.folders {
            Some(f) => f.clone(),
            None => videos.filter(|v| v.is_dir()).map(|v| vec![v.to_string_lossy().into_owned()]).unwrap_or_default(),
        }
    }

    pub fn export_dir(&self, videos: Option<&Path>, data_dir: &Path) -> PathBuf {
        match &self.output_dir {
            Some(d) => PathBuf::from(d),
            None => default_export_dir(videos, data_dir),
        }
    }
}

pub fn default_export_dir(videos: Option<&Path>, data_dir: &Path) -> PathBuf {
    videos.map(|v| v.join("Snip")).unwrap_or_else(|| data_dir.join("Exports"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_round_trip_and_folders() {
        let dir = crate::testutil::temp_dir("settings");
        let file = dir.join("cfg").join("settings.json");
        let s = Settings::load(&file);
        assert_eq!(s, Settings::default());
        assert!(s.copy_on_finish && s.gpu && !s.check_updates_on_start);
        assert_eq!(s.effective_folders(Some(&dir)), vec![dir.to_string_lossy().into_owned()]);
        assert!(s.effective_folders(Some(&dir.join("missing"))).is_empty());
        assert_eq!(s.export_dir(Some(Path::new("/home/u/Videos")), Path::new("/data")), PathBuf::from("/home/u/Videos/Snip"));
        assert_eq!(s.export_dir(None, Path::new("/data")), PathBuf::from("/data/Exports"));

        let s = Settings { folders: Some(vec!["/a".into(), "".into(), "/a".into(), "/b".into()]), output_dir: Some(" ".into()), ..s }.normalized();
        assert_eq!(s.folders.as_deref(), Some(&["/a".to_string(), "/b".to_string()][..]));
        assert_eq!(s.output_dir, None);
        s.save(&file).unwrap();
        assert_eq!(Settings::load(&file), s);
        // Unknown/missing fields fall back to defaults.
        std::fs::write(&file, r#"{"gpu":false,"unknown":1}"#).unwrap();
        let l = Settings::load(&file);
        assert!(!l.gpu && l.copy_on_finish);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
