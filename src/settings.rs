//! Tolerant settings persistence (AGENTS.md §Persistence): flat JSON
//! object, hand-written read/write (no extra dependency — every value
//! is a code, a bool or an int, so no escaping ever occurs).
//! Missing/corrupt file → defaults; values are clamped/whitelisted.

use std::path::PathBuf;

use crate::engines;

/// Right-panel width range and default in logical px (LOT 30):
/// the draggable splitter clamps drags to [344, 520], persisted
/// values outside the range fall back to the 372 default (the
/// same tolerance pattern as `WindowWidth`).
pub const PANEL_WIDTH_MIN: i32 = 344;
pub const PANEL_WIDTH_DEFAULT: i32 = 372;
pub const PANEL_WIDTH_MAX: i32 = 520;

#[derive(Clone, Debug)]
pub struct Settings {
    pub language: String,
    pub theme: String,
    pub mode: String,
    pub analysis_on: bool,
    pub coach_on: bool,
    pub show_hints: bool,
    /// Dedicated arrow gate (View -> Arrows): hides both the green
    /// hint arrow and the dashed yellow thinking arrow (2D and 3D)
    /// on top of `show_hints`; the other Visual hints aids stay.
    pub show_arrows: bool,
    pub move_colors: bool,
    /// Optional software-rendered 3D board view (View → 3D board).
    pub board3d: bool,
    /// 3D backend preference (View → 3D renderer submenu):
    /// `"auto"` | `"gpu"` | `"software"`, same whitelist pattern
    /// as `theme`/`mode` (unknown values fall back to `"auto"`).
    pub board3d_renderer: String,
    /// 3D dynamic shadows (View → Shadows).
    pub board3d_shadows: bool,
    /// 3D planar reflections (View → Reflections).
    pub board3d_reflections: bool,
    pub flipped: bool,
    /// Engine-selector filter: true shows multi-core engines in the
    /// engine dropdowns/lists, false shows single-core engines.
    pub multicore: bool,
    pub player_color: String,
    pub opponent_engine: String,
    pub analysis_engine: String,
    pub match_white: String,
    pub match_black: String,
    pub match_games: u32,
    pub match_delay_ms: u64,
    pub opp_budget_time: bool,
    pub opp_depth: u32,
    pub opp_time_ms: u64,
    /// Right-panel width in logical px (LOT 30 draggable splitter):
    /// default 372, persisted range 344..=520.
    pub panel_width: i32,
    pub window_width: i32,
    pub window_height: i32,
    pub window_x: i32,
    pub window_y: i32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            language: "auto".into(),
            theme: "dark".into(),
            mode: "engine".into(),
            analysis_on: true,
            coach_on: true,
            show_hints: true,
            show_arrows: true,
            move_colors: true,
            board3d: false,
            board3d_renderer: "auto".into(),
            board3d_shadows: true,
            board3d_reflections: true,
            flipped: false,
            multicore: false,
            player_color: "white".into(),
            opponent_engine: engines::normalize_engine_id(engines::DEFAULT_ENGINE, false),
            analysis_engine: "auto".into(),
            match_white: engines::normalize_engine_id(engines::DEFAULT_ENGINE, false),
            match_black: "glimmersc".into(),
            match_games: 2,
            match_delay_ms: 0,
            opp_budget_time: false,
            opp_depth: 2,
            opp_time_ms: 1000,
            panel_width: PANEL_WIDTH_DEFAULT,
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
        if self.analysis_engine != "auto" {
            self.analysis_engine =
                engines::normalize_engine_id(&self.analysis_engine, self.multicore);
        }
        self.match_white = engines::normalize_engine_id(&self.match_white, self.multicore);
        self.match_black = engines::normalize_engine_id(&self.match_black, self.multicore);
    }

    pub fn to_json(&self) -> String {
        format!(
            "{{\n  \"Language\": \"{}\",\n  \"Theme\": \"{}\",\n  \"Mode\": \"{}\",\n  \"AnalysisOn\": {},\n  \"CoachOn\": {},\n  \"ShowHints\": {},\n  \"ShowArrows\": {},\n  \"MoveColors\": {},\n  \"Board3D\": {},\n  \"Board3DRenderer\": \"{}\",\n  \"Board3DShadows\": {},\n  \"Board3DReflections\": {},\n  \"Flipped\": {},\n  \"Multicore\": {},\n  \"PlayerColor\": \"{}\",\n  \"OpponentEngine\": \"{}\",\n  \"AnalysisEngine\": \"{}\",\n  \"MatchWhite\": \"{}\",\n  \"MatchBlack\": \"{}\",\n  \"MatchGames\": {},\n  \"MatchDelayMs\": {},\n  \"BudgetTime\": {},\n  \"BudgetDepth\": {},\n  \"BudgetTimeMs\": {},\n  \"PanelWidth\": {},\n  \"WindowWidth\": {},\n  \"WindowHeight\": {},\n  \"WindowX\": {},\n  \"WindowY\": {}\n}}\n",
            self.language,
            self.theme,
            self.mode,
            self.analysis_on,
            self.coach_on,
            self.show_hints,
            self.show_arrows,
            self.move_colors,
            self.board3d,
            self.board3d_renderer,
            self.board3d_shadows,
            self.board3d_reflections,
            self.flipped,
            self.multicore,
            self.player_color,
            self.opponent_engine,
            self.analysis_engine,
            self.match_white,
            self.match_black,
            self.match_games,
            self.match_delay_ms,
            self.opp_budget_time,
            self.opp_depth,
            self.opp_time_ms,
            self.panel_width,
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
        if let Some(v) = get_str(text, "Mode") {
            if ["engine", "match", "tournament", "analysis", "two"].contains(&v.as_str()) {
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
        if let Some(v) = get_bool(text, "ShowArrows") {
            s.show_arrows = v;
        }
        if let Some(v) = get_bool(text, "MoveColors") {
            s.move_colors = v;
        }
        if let Some(v) = get_bool(text, "Board3D") {
            s.board3d = v;
        }
        if let Some(v) = get_str(text, "Board3DRenderer") {
            if ["auto", "gpu", "software"].contains(&v.as_str()) {
                s.board3d_renderer = v;
            }
        }
        if let Some(v) = get_bool(text, "Board3DShadows") {
            s.board3d_shadows = v;
        }
        if let Some(v) = get_bool(text, "Board3DReflections") {
            s.board3d_reflections = v;
        }
        if let Some(v) = get_bool(text, "Flipped") {
            s.flipped = v;
        }
        if let Some(v) = get_bool(text, "Multicore") {
            s.multicore = v;
        }
        if let Some(v) = get_int(text, "MatchGames") {
            if [2, 4, 8, 16, 32, 64, 128].contains(&v) {
                s.match_games = v as u32;
            }
        }
        if let Some(v) = get_int(text, "MatchDelayMs") {
            if [0, 500, 1500].contains(&v) {
                s.match_delay_ms = v as u64;
            }
        }
        if let Some(v) = get_bool(text, "BudgetTime") {
            s.opp_budget_time = v;
        }
        if let Some(v) = get_int(text, "BudgetDepth") {
            if [1, 2, 4, 8].contains(&v) {
                s.opp_depth = v as u32;
            }
        }
        if let Some(v) = get_int(text, "BudgetTimeMs") {
            if [250, 500, 1000, 2000, 4000, 8000, 16000, 32000, 64000].contains(&v) {
                s.opp_time_ms = v as u64;
            }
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
                if ids.contains(&v.as_str())
                    || (key == "AnalysisEngine" && v == "auto")
                {
                    *slot = v;
                }
            }
        }
        if let Some(v) = get_int(text, "PanelWidth") {
            if (PANEL_WIDTH_MIN as i64..=PANEL_WIDTH_MAX as i64).contains(&v) {
                s.panel_width = v as i32;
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

    #[cfg_attr(test, allow(dead_code))]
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

    #[cfg_attr(test, allow(dead_code))]
    pub fn save(&self) {
        // Best effort: never block closing, never crash (AGENTS.md).
        if let Some(path) = Self::path() {
            let _ = write_atomic(&path, &self.to_json());
        }
    }

    #[cfg_attr(test, allow(dead_code))]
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
        s.flipped = true;
        s.language = "it".into();
        s.theme = "dark".into();
        s.opponent_engine = "random".into();
        s.panel_width = 450;
        s.window_width = 1400;
        s.window_height = 900;
        s.window_x = -50;
        s.window_y = 30;
        s.match_games = 16;
        s.match_delay_ms = 500;
        s.opp_budget_time = true;
        s.opp_depth = 8;
        s.opp_time_ms = 4000;
        s.move_colors = false;
        s.show_arrows = false;
        s.board3d = true;
        s.board3d_renderer = "gpu".into();
        s.board3d_shadows = false;
        s.board3d_reflections = false;
        let back = Settings::from_json(&s.to_json());
        assert!(back.flipped);
        assert!(!back.move_colors, "MoveColors false round-trips");
        assert!(!back.show_arrows, "ShowArrows false round-trips");
        assert!(
            s.to_json().contains("\"ShowArrows\""),
            "ShowArrows key is always written on save"
        );
        assert!(back.board3d, "Board3D true round-trips");
        assert_eq!(back.board3d_renderer, "gpu", "Board3DRenderer round-trips");
        assert!(!back.board3d_shadows, "Board3DShadows false round-trips");
        assert!(
            !back.board3d_reflections,
            "Board3DReflections false round-trips"
        );
        assert!(
            s.to_json().contains("\"Board3DRenderer\""),
            "renderer key is always written on save"
        );
        assert_eq!(back.language, "it");
        assert_eq!(back.theme, "dark");
        assert_eq!(back.opponent_engine, "random");
        assert_eq!(back.match_black, "glimmersc");
        assert_eq!(back.analysis_engine, "auto");
        assert!(!back.multicore, "multi-core off by default and round-tripped");
        assert_eq!(back.match_games, 16);
        assert_eq!(back.match_delay_ms, 500);
        assert!(back.opp_budget_time);
        assert_eq!(back.opp_depth, 8);
        assert_eq!(back.opp_time_ms, 4000);
        for ms in [16000, 32000, 64000] {
            let parsed = Settings::from_json(&format!("{{\"BudgetTimeMs\": {ms}}}"));
            assert_eq!(parsed.opp_time_ms, ms, "BudgetTimeMs {ms} loads");
        }
        let bad = Settings::from_json("{\"BudgetTimeMs\": 48000}");
        assert_eq!(bad.opp_time_ms, 1000, "off-preset BudgetTimeMs -> default");
        let fallback = Settings::default();
        assert_eq!(fallback.theme, "dark");
        assert!(fallback.move_colors, "destination colors on by default");
        assert!(fallback.show_arrows, "arrows on by default");
        assert!(!fallback.board3d, "3D board off by default");
        assert_eq!(fallback.board3d_renderer, "auto", "3D renderer auto by default");
        assert!(fallback.board3d_shadows, "3D shadows on by default");
        assert!(fallback.board3d_reflections, "3D reflections on by default");
        assert!(!fallback.multicore);
        assert_eq!(fallback.opponent_engine, "qwen4basaltsc");
        let mut mismatched = Settings::default();
        mismatched.multicore = true;
        mismatched.opponent_engine = "qwen4basaltsc".into();
        mismatched.match_white = "glimmer".into();
        mismatched.match_black = "random".into();
        mismatched.enforce_multicore_engines();
        assert_eq!(mismatched.match_white, "glimmer", "matching engine kept");
        assert!(mismatched.opponent_engine != "qwen4basaltsc", "single-core id leaves multicore mode");
        assert!(mismatched.match_black != "random", "single-core id leaves multicore mode");
        assert_eq!(mismatched.analysis_engine, "auto", "auto stays valid");
        mismatched.multicore = false;
        mismatched.enforce_multicore_engines();
        assert_eq!(mismatched.opponent_engine, "qwen4basaltsc");
        assert!("glimmer" != mismatched.match_white);
        assert_eq!(mismatched.analysis_engine, "auto");
        let explicit = Settings::from_json("{\"AnalysisEngine\": \"qwen4basalt\"}");
        assert_eq!(explicit.analysis_engine, "qwen4basalt");
        assert_eq!(back.panel_width, 450, "PanelWidth round-trips");
        assert!(
            s.to_json().contains("\"PanelWidth\""),
            "panel width key is always written on save"
        );
        assert_eq!(back.window_width, 1400);
        assert_eq!(back.window_height, 900);
        assert_eq!(back.window_x, -50);
        assert_eq!(back.window_y, 30);
    }

    #[test]
    fn corrupt_or_out_of_range_falls_back() {
        let back = Settings::from_json("not json at all {{{");
        assert_eq!(back.language, "auto");
        let legacy = Settings::from_json("{\"Level\": 99}");
        assert_eq!(legacy.mode, "engine", "legacy Level key is ignored, defaults kept");
        assert_eq!(back.theme, "dark");
        assert!(back.move_colors, "missing MoveColors keeps the true default");
        assert!(back.show_arrows, "missing ShowArrows keeps the true default");
        let arrows_off = Settings::from_json("{\"ShowArrows\": false}");
        assert!(!arrows_off.show_arrows, "explicit ShowArrows false is honored");
        let arrows_bogus = Settings::from_json("{\"ShowArrows\": \"bogus\"}");
        assert!(arrows_bogus.show_arrows, "corrupt ShowArrows falls back to true");
        let off = Settings::from_json("{\"MoveColors\": false}");
        assert!(!off.move_colors, "explicit false is honored");
        assert!(!back.board3d, "missing Board3D keeps the false default");
        let on3d = Settings::from_json("{\"Board3D\": true}");
        assert!(on3d.board3d, "explicit Board3D true is honored");
        assert_eq!(back.board3d_renderer, "auto", "missing Board3DRenderer keeps auto");
        assert!(back.board3d_shadows, "missing Board3DShadows keeps true");
        assert!(back.board3d_reflections, "missing Board3DReflections keeps true");
        let bogus_renderer = Settings::from_json("{\"Board3DRenderer\": \"bogus\"}");
        assert_eq!(bogus_renderer.board3d_renderer, "auto", "unknown renderer falls back to auto");
        let software = Settings::from_json("{\"Board3DRenderer\": \"software\"}");
        assert_eq!(software.board3d_renderer, "software", "software renderer persists");
        let effects_off =
            Settings::from_json("{\"Board3DShadows\": false, \"Board3DReflections\": false}");
        assert!(!effects_off.board3d_shadows, "explicit shadows false is honored");
        assert!(!effects_off.board3d_reflections, "explicit reflections false is honored");
        let bogus_theme = Settings::from_json("{\"Theme\": \"bogus\"}");
        assert_eq!(bogus_theme.theme, "dark");
        let clamped = Settings::from_json("{\"Mode\": \"bogus\"}");
        assert_eq!(clamped.mode, "engine");
        let tournament = Settings::from_json("{\"Mode\": \"tournament\"}");
        assert_eq!(tournament.mode, "tournament", "tournament mode persists");
        let bogus_mode = Settings::from_json("{\"Mode\": \"bogus\"}");
        assert_eq!(bogus_mode.mode, "engine", "unknown mode falls back to engine");
        let unknown_engine = Settings::from_json("{\"OpponentEngine\": \"ghost\"}");
        assert_eq!(unknown_engine.opponent_engine, "qwen4basaltsc");
        let same_pair =
            Settings::from_json("{\"MatchWhite\": \"qwen4basalt\", \"MatchBlack\": \"qwen4basalt\"}");
        assert_eq!(same_pair.match_white, "qwen4basalt");
        assert_eq!(same_pair.match_black, "qwen4basalt", "same-engine pair is preserved");
    }

    #[test]
    fn panel_width_default_roundtrip_and_range() {
        assert_eq!(
            Settings::default().panel_width,
            PANEL_WIDTH_DEFAULT,
            "panel width defaults to 372"
        );
        assert_eq!(
            Settings::from_json("{}").panel_width,
            372,
            "missing PanelWidth keeps the default"
        );
        assert_eq!(
            Settings::from_json("{\"PanelWidth\": 450}").panel_width,
            450,
            "in-range PanelWidth is honored"
        );
        assert_eq!(
            Settings::from_json("{\"PanelWidth\": 344}").panel_width,
            344,
            "lower bound is kept"
        );
        assert_eq!(
            Settings::from_json("{\"PanelWidth\": 520}").panel_width,
            520,
            "upper bound is kept"
        );
        // Out-of-range values keep the default, the same tolerance
        // as WindowWidth (the drag itself only writes in-range).
        assert_eq!(
            Settings::from_json("{\"PanelWidth\": 100}").panel_width,
            372,
            "below-range PanelWidth falls back to the default"
        );
        assert_eq!(
            Settings::from_json("{\"PanelWidth\": 999}").panel_width,
            372,
            "above-range PanelWidth falls back to the default"
        );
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
