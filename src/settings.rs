//! Tolerant settings persistence (AGENTS.md §Persistence): flat JSON
//! object, hand-written read/write (no extra dependency — every value
//! is a code, a bool or an int, so no escaping ever occurs).
//! Missing/corrupt file → defaults; values are clamped/whitelisted.

use std::path::PathBuf;

use crate::engines;

#[derive(Clone, Debug)]
pub struct Settings {
    pub language: String,
    pub theme: String,
    pub level: u8,
    pub mode: String,
    pub analysis_on: bool,
    pub coach_on: bool,
    pub show_hints: bool,
    pub flipped: bool,
    /// Engine-selector filter: true shows multi-core engines in the
    /// engine dropdowns/lists, false shows single-core engines.
    pub multicore: bool,
    pub player_color: String,
    pub opponent_engine: String,
    pub analysis_engine: String,
    pub match_white: String,
    pub match_black: String,
    pub window_width: i32,
    pub window_height: i32,
    pub window_x: i32,
    pub window_y: i32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            language: "auto".into(),
            theme: "system".into(),
            level: 3,
            mode: "engine".into(),
            analysis_on: true,
            coach_on: true,
            show_hints: true,
            flipped: false,
            multicore: true,
            player_color: "white".into(),
            opponent_engine: engines::normalize_engine_id(engines::DEFAULT_ENGINE, true),
            analysis_engine: engines::normalize_engine_id(engines::DEFAULT_ENGINE, true),
            match_white: "qwen4".into(),
            match_black: "glimmer".into(),
            window_width: 0,
            window_height: 0,
            window_x: 0,
            window_y: 0,
        }
    }
}

impl Settings {
    /// Keep every engine selection inside the active core-mode filter
    /// (e.g. after loading old settings or toggling the checkbox).
    pub fn enforce_multicore_engines(&mut self) {
        self.opponent_engine =
            engines::normalize_engine_id(&self.opponent_engine, self.multicore);
        self.analysis_engine =
            engines::normalize_engine_id(&self.analysis_engine, self.multicore);
        self.match_white = engines::normalize_engine_id(&self.match_white, self.multicore);
        self.match_black = engines::normalize_engine_id(&self.match_black, self.multicore);
    }

    pub fn to_json(&self) -> String {
        format!(
            "{{\n  \"Language\": \"{}\",\n  \"Theme\": \"{}\",\n  \"Level\": {},\n  \"Mode\": \"{}\",\n  \"AnalysisOn\": {},\n  \"CoachOn\": {},\n  \"ShowHints\": {},\n  \"Flipped\": {},\n  \"Multicore\": {},\n  \"PlayerColor\": \"{}\",\n  \"OpponentEngine\": \"{}\",\n  \"AnalysisEngine\": \"{}\",\n  \"MatchWhite\": \"{}\",\n  \"MatchBlack\": \"{}\",\n  \"WindowWidth\": {},\n  \"WindowHeight\": {},\n  \"WindowX\": {},\n  \"WindowY\": {}\n}}\n",
            self.language,
            self.theme,
            self.level,
            self.mode,
            self.analysis_on,
            self.coach_on,
            self.show_hints,
            self.flipped,
            self.multicore,
            self.player_color,
            self.opponent_engine,
            self.analysis_engine,
            self.match_white,
            self.match_black,
            self.window_width,
            self.window_height,
            self.window_x,
            self.window_y,
        )
    }

    /// Tolerant parse: unknown/corrupt/absent keys keep defaults.
    pub fn from_json(text: &str) -> Settings {
        let mut s = Settings::default();
        if let Some(v) = get_str(text, "Language") {
            s.language = v;
        }
        if let Some(v) = get_str(text, "Theme") {
            if ["system", "light", "dark"].contains(&v.as_str()) {
                s.theme = v;
            }
        }
        if let Some(v) = get_int(text, "Level") {
            s.level = v.clamp(1, 5) as u8;
        }
        if let Some(v) = get_str(text, "Mode") {
            if ["engine", "match", "analysis", "two"].contains(&v.as_str()) {
                s.mode = v;
            }
        }
        if let Some(v) = get_bool(text, "AnalysisOn") {
            s.analysis_on = v;
        }
        if let Some(v) = get_bool(text, "CoachOn") {
            s.coach_on = v;
        }
        if let Some(v) = get_bool(text, "ShowHints") {
            s.show_hints = v;
        }
        if let Some(v) = get_bool(text, "Flipped") {
            s.flipped = v;
        }
        if let Some(v) = get_bool(text, "Multicore") {
            s.multicore = v;
        }
        if let Some(v) = get_str(text, "PlayerColor") {
            if ["white", "black", "random"].contains(&v.as_str()) {
                s.player_color = v;
            }
        }
        let ids = engines::engine_ids();
        for (key, slot) in [
            ("OpponentEngine", &mut s.opponent_engine),
            ("AnalysisEngine", &mut s.analysis_engine),
            ("MatchWhite", &mut s.match_white),
            ("MatchBlack", &mut s.match_black),
        ] {
            if let Some(v) = get_str(text, key) {
                if ids.contains(&v.as_str()) {
                    *slot = v;
                }
            }
        }
        if let Some(v) = get_int(text, "WindowWidth") {
            if (200..=10000).contains(&v) {
                s.window_width = v as i32;
            }
        }
        if let Some(v) = get_int(text, "WindowHeight") {
            if (200..=10000).contains(&v) {
                s.window_height = v as i32;
            }
        }
        if let Some(v) = get_int(text, "WindowX") {
            s.window_x = v.clamp(-10000, 10000) as i32;
        }
        if let Some(v) = get_int(text, "WindowY") {
            s.window_y = v.clamp(-10000, 10000) as i32;
        }
        s
    }

    pub fn load() -> Settings {
        if let Some(path) = Self::path() {
            if let Some(dir) = path.parent() {
                cleanup_tmp_files(dir);
            }
        }
        match Self::path().and_then(|p| std::fs::read_to_string(p).ok()) {
            Some(text) => Settings::from_json(&text),
            None => Settings::default(),
        }
    }

    pub fn save(&self) {
        // Best effort: never block closing, never crash (AGENTS.md).
        if let Some(path) = Self::path() {
            let _ = write_atomic(&path, &self.to_json());
        }
    }

    pub fn path() -> Option<PathBuf> {
        Self::data_dir().map(|d| d.join("settings.json"))
    }

    /// Per-user data directory (feedback snapshot/log live here too).
    pub fn data_dir() -> Option<PathBuf> {
        // HOME on Unix; USERPROFILE on Windows (HOME is often unset there).
        let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
        let mut p = PathBuf::from(home);
        #[cfg(target_os = "macos")]
        {
            p.push("Library");
            p.push("Application Support");
            p.push("SimpleChess");
        }
        #[cfg(target_os = "linux")]
        {
            if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
                if !xdg.is_empty() {
                    p = PathBuf::from(xdg);
                } else {
                    p.push(".config");
                }
            } else {
                p.push(".config");
            }
            p.push("simplechess");
        }
        #[cfg(target_os = "windows")]
        {
            if let Ok(appdata) = std::env::var("APPDATA") {
                p = PathBuf::from(appdata);
            }
            p.push("SimpleChess");
        }
        #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
        {
            p.push(".simplechess");
        }
        Some(p)
    }
}

/// Remove leftover `*.tmp<PID>` files from interrupted atomic writes
/// in the data dir (best effort; called on settings load).
pub(crate) fn cleanup_tmp_files(dir: &std::path::Path) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        if entry.file_name().to_string_lossy().contains(".tmp") {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Atomic file write via temp-file + rename (same pattern as the
/// state snapshot): a crash mid-write never truncates the target.
pub(crate) fn write_atomic(path: &std::path::Path, contents: &str) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    std::fs::write(&tmp, contents).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

pub(crate) fn get_str(text: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let pos = text.find(&needle)?;
    let rest = &text[pos + needle.len()..];
    let colon = rest.find(':')?;
    let rest = rest[colon + 1..].trim_start();
    let rest = rest.strip_prefix('"')?;
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

pub(crate) fn get_bool(text: &str, key: &str) -> Option<bool> {
    let needle = format!("\"{key}\"");
    let pos = text.find(&needle)?;
    let rest = text[pos + needle.len()..].trim_start();
    let rest = rest.strip_prefix(':')?.trim_start();
    if rest.starts_with("true") {
        Some(true)
    } else if rest.starts_with("false") {
        Some(false)
    } else {
        None
    }
}

pub(crate) fn get_int(text: &str, key: &str) -> Option<i64> {
    let needle = format!("\"{key}\"");
    let pos = text.find(&needle)?;
    let rest = text[pos + needle.len()..].trim_start();
    let rest = rest.strip_prefix(':')?.trim_start();
    let token: String = rest
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '-')
        .collect();
    token.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_defaults() {
        let mut s = Settings::default();
        s.level = 5;
        s.flipped = true;
        s.language = "it".into();
        s.theme = "dark".into();
        s.opponent_engine = "random".into();
        s.window_width = 1400;
        s.window_height = 900;
        s.window_x = -50;
        s.window_y = 30;
        let back = Settings::from_json(&s.to_json());
        assert_eq!(back.level, 5);
        assert!(back.flipped);
        assert_eq!(back.language, "it");
        assert_eq!(back.theme, "dark");
        assert_eq!(back.opponent_engine, "random");
        assert_eq!(back.match_black, "glimmer");
        assert!(back.multicore);
        s.multicore = false;
        let off = Settings::from_json(&s.to_json());
        assert!(!off.multicore);
        let mut mismatched = Settings::default();
        mismatched.opponent_engine = "random".into();
        mismatched.match_white = "glimmer".into();
        mismatched.match_black = "random".into();
        mismatched.enforce_multicore_engines();
        assert_eq!(mismatched.match_white, "glimmer", "matching engine kept");
        assert!(mismatched.opponent_engine != "random", "single-core id leaves multicore mode");
        assert!(mismatched.match_black != "random", "single-core id leaves multicore mode");
        mismatched.multicore = false;
        mismatched.enforce_multicore_engines();
        assert_eq!(mismatched.opponent_engine, "qwen4sc");
        assert!("glimmer" != mismatched.match_white);
        assert_eq!(back.window_width, 1400);
        assert_eq!(back.window_height, 900);
        assert_eq!(back.window_x, -50);
        assert_eq!(back.window_y, 30);
    }

    #[test]
    fn corrupt_or_out_of_range_falls_back() {
        let d = Settings::default();
        let back = Settings::from_json("not json at all {{{");
        assert_eq!(back.level, d.level);
        assert_eq!(back.language, "auto");
        assert_eq!(back.theme, "system");
        let bogus_theme = Settings::from_json("{\"Theme\": \"bogus\"}");
        assert_eq!(bogus_theme.theme, "system");
        let clamped = Settings::from_json("{\"Level\": 99, \"Mode\": \"bogus\"}");
        assert_eq!(clamped.level, 5);
        assert_eq!(clamped.mode, "engine");
        let unknown_engine = Settings::from_json("{\"OpponentEngine\": \"ghost\"}");
        assert_eq!(unknown_engine.opponent_engine, "qwen4");
        let same_pair =
            Settings::from_json("{\"MatchWhite\": \"qwen4\", \"MatchBlack\": \"qwen4\"}");
        assert_eq!(same_pair.match_white, "qwen4");
        assert_eq!(same_pair.match_black, "qwen4", "same-engine pair is preserved");
    }

    #[test]
    fn cleanup_tmp_files_removes_only_tmp_leftovers() {
        let dir = std::env::temp_dir()
            .join(format!("simplechess-tmp-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("state.tmp7"), "x").unwrap();
        std::fs::write(dir.join("state.json"), "{}").unwrap();
        cleanup_tmp_files(&dir);
        assert!(!dir.join("state.tmp7").exists());
        assert!(dir.join("state.json").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
