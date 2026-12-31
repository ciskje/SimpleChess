//! Shared UI-free helpers for the Slint window and the headless CLI:
//! settings/data paths, saved-game serialization, feedback snapshot
//! JSON and console command dispatch.

use std::time::{SystemTime, UNIX_EPOCH};

use crate::board::{Board, Move, Square};
use crate::engine::{Candidate, EngineId, Score};
use crate::engines;
use crate::settings::Settings;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    VsEngine,
    EngineMatch,
    Analysis,
    TwoPlayers,
    Tournament,
}

impl Mode {
    /// Runner-driven board modes: a match/tournament runner owns the
    /// board (read-only, engine labels, match transport).
    pub fn is_match_like(self) -> bool {
        matches!(self, Mode::EngineMatch | Mode::Tournament)
    }
}


/// Preset match lengths in the Engine-vs-Engine panel (all even, so the
/// two engines get White equally often).
pub const MATCH_GAME_PRESETS: [u32; 7] = [2, 4, 8, 16, 32, 64, 128];

/// Preset match budgets in the Engine-vs-Engine panel: depth plies and
/// time budgets in milliseconds (shown in seconds:
/// 0.25s/0.5s/1s/2s/4s/8s/16s/32s/64s).
pub const MATCH_DEPTH_PRESETS: [u32; 4] = [1, 2, 4, 8];
pub const MATCH_TIME_PRESETS_MS: [u64; 9] =
    [250, 500, 1000, 2000, 4000, 8000, 16000, 32000, 64000];

pub(crate) fn games_dir() -> Option<std::path::PathBuf> {
    if let Ok(p) = std::env::var("SIMPLECHESS_GAMES_DIR") {
        if !p.trim().is_empty() {
            return Some(std::path::PathBuf::from(p));
        }
    }
    Settings::data_dir().map(|d| d.join("games"))
}

pub(crate) fn static_engine_id(id: &str) -> EngineId {
    engines::all_engines()
        .into_iter()
        .find(|i| i.id == id)
        .map(|i| i.id)
        .unwrap_or(engines::DEFAULT_ENGINE)
}

/// Points total for display: integers bare, halves with one decimal.
pub(crate) fn fmt_half(v: f64) -> String {
    if (v - v.round()).abs() < 1e-9 {
        format!("{}", v.round() as i64)
    } else {
        format!("{v:.1}")
    }
}


pub(crate) fn snapshot_path() -> Option<std::path::PathBuf> {
    static CACHE: std::sync::OnceLock<Option<std::path::PathBuf>> =
        std::sync::OnceLock::new();
    CACHE.get_or_init(snapshot_path_uncached).clone()
}

fn snapshot_path_uncached() -> Option<std::path::PathBuf> {
    match std::env::var("SIMPLECHESS_STATE_FILE") {
        Ok(v) if v == "off" => None,
        Ok(p) => Some(std::path::PathBuf::from(p)),
        Err(_) => {
            #[cfg(test)]
            {
                None
            }
            #[cfg(not(test))]
            {
                Settings::data_dir().map(|d| d.join("state.json"))
            }
        }
    }
}

/// Shared state-signature format for the feedback snapshot
/// (both UIs delegate here; only the pending expression differs).
pub(crate) fn state_signature_of(
    fen: &str,
    mode: Mode,
    history_len: usize,
    first_move: &str,
    depth: u32,
    pending: bool,
    selected: Option<Square>,
    records_len: usize,
    running: bool,
    engine_status: &str,
) -> String {
    format!(
        "{}|{:?}|{}|{}|{}|{}|{:?}|{}|{}|{}",
        fen, mode, history_len, first_move, depth, pending, selected, records_len, running,
        engine_status,
    )
}

/// Snapshot data assembled by each UI from its own state; rendering
/// (JSON shape, escaping, standings) lives only in
/// `build_snapshot_json`.
pub(crate) struct SnapshotData<'a> {
    pub mode: &'a str,
    pub fen: &'a str,
    pub turn: &'a str,
    pub is_check: bool,
    pub is_checkmate: bool,
    pub is_stalemate: bool,
    pub is_draw: bool,
    pub status_text: &'a str,
    pub history: &'a [String],
    pub san_history: &'a [String],
    pub last_move: Option<String>,
    pub selected: Option<String>,
    pub targets: &'a [Move],
    pub hint_move: Option<&'a str>,
    pub search_depth: u32,
    pub opponent_pending: bool,
    pub analysis_pending: bool,
    pub player_color: &'a str,
    pub flipped: bool,
    pub candidates: &'a [Candidate],
    pub thinking_engine: Option<&'a str>,
    pub thinking_nodes: u64,
    pub thinking_max_depth: u32,
    pub thinking_running: bool,
    pub thinking_best: Option<&'a Candidate>,
    pub thinking_arrow: Option<String>,
    pub coach_message: Option<&'a str>,
    pub hanging: &'a [String],
    pub engine_status: &'a str,
    pub language: &'a str,
    pub theme: &'a str,
    pub opponent_engine: &'a str,
    pub analysis_engine: &'a str,
    pub analysis_on: bool,
    pub coach_on: bool,
    pub show_hints: bool,
    pub show_arrows: bool,
    pub match_white: &'a str,
    pub match_black: &'a str,
    pub match_running: bool,
    pub match_current: u32,
    pub match_total: u32,
    pub records: &'a [crate::r#match::GameRecord],
}

pub(crate) fn build_snapshot_json(d: &SnapshotData) -> String {
    let esc = json_escape;
    let mut cands = String::new();
    for c in d.candidates {
        let (kind, value) = match c.score {
            Score::Cp(v) => ("cp", v),
            Score::Mate(n) => ("mate", n),
        };
        if !cands.is_empty() {
            cands.push(',');
        }
        cands.push_str(&format!(
            "{{\"rank\":{},\"move\":\"{}\",\"score_kind\":\"{}\",\"score_value\":{},\"score_text\":\"{}\",\"white_value\":{},\"depth\":{},\"pv\":[{}]}}",
            c.rank,
            esc(&c.move_uci),
            kind,
            value,
            esc(&c.score.format()),
            c.score.white_value(),
            c.depth,
            c.pv.iter().map(|m| format!("\"{}\"", esc(m))).collect::<Vec<_>>().join(","),
        ));
    }
    let history: Vec<String> = d
        .history
        .iter()
        .map(|u| format!("\"{}\"", esc(u)))
        .collect();
    let san_history: Vec<String> = d
        .san_history
        .iter()
        .map(|u| format!("\"{}\"", esc(u)))
        .collect();
    let standings: Vec<String> = crate::r#match::standings(d.records)
        .iter()
        .map(|s| {
            format!(
                "{{\"engine\":\"{}\",\"played\":{},\"wins\":{},\"draws\":{},\"losses\":{},\"points_x2\":{}}}",
                esc(s.engine_id), s.played, s.wins, s.draws, s.losses, s.points_x2
            )
        })
        .collect();
    let records: Vec<String> = d
        .records
        .iter()
        .map(|r| {
            format!(
                "{{\"game\":{},\"white\":\"{}\",\"black\":\"{}\",\"result\":\"{}\",\"reason\":\"{:?}\",\"plies\":{}}}",
                r.game_index,
                esc(r.white),
                esc(r.black),
                r.result,
                r.reason,
                r.moves_uci.len()
            )
        })
        .collect();
    let targets: Vec<String> = d
        .targets
        .iter()
        .map(|m| format!("\"{}\"", esc(&m.uci)))
        .collect();
    let quoted = |v: &Option<String>| match v {
        Some(s) => format!("\"{s}\""),
        None => "null".to_string(),
    };
    let quoted_str = |v: &Option<&str>| match v {
        Some(s) => format!("\"{}\"", esc(s)),
        None => "null".to_string(),
    };
    format!(
        "{{\n  \"timestamp_unix\": {},\n  \"version\": \"{}\",\n  \"mode\": \"{}\",\n  \"board_fen\": \"{}\",\n  \"turn\": \"{}\",\n  \"is_check\": {},\n  \"is_checkmate\": {},\n  \"is_stalemate\": {},\n  \"is_draw\": {},\n  \"status_text\": \"{}\",\n  \"history_uci\": [{}],\n  \"san_history\": [{}],\n  \"last_move\": {},\n  \"selected\": {},\n  \"legal_targets\": [{}],\n  \"hint_move\": {},\n  \"search_depth\": {},\n  \"opponent_pending\": {},\n  \"analysis_pending\": {},\n  \"player_color\": \"{}\",\n  \"flipped\": {},\n  \"candidates\": [{}],\n  \"thinking\": {{\"engine\": {}, \"nodes\": {}, \"max_depth\": {}, \"running\": {}, \"best_move\": {}, \"arrow\": {}, \"pv\": [{}]}},\n  \"coach_message\": {},\n  \"hanging\": [{}],\n  \"engine_status\": \"{}\",\n  \"settings\": {{\"language\": \"{}\", \"theme\": \"{}\", \"opponent_engine\": \"{}\", \"analysis_engine\": \"{}\", \"analysis_on\": {}, \"coach_on\": {}, \"show_hints\": {}, \"show_arrows\": {}, \"match_white\": \"{}\", \"match_black\": \"{}\"}},\n  \"match\": {{\"running\": {}, \"current\": {}, \"total\": {}, \"records\": [{}], \"standings\": [{}]}},\n  \"log_file\": {}\n}}\n",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|ts| ts.as_secs())
            .unwrap_or(0),
        crate::version::FULL,
        d.mode,
        esc(d.fen),
        d.turn,
        d.is_check,
        d.is_checkmate,
        d.is_stalemate,
        d.is_draw,
        esc(d.status_text),
        history.join(","),
        san_history.join(","),
        quoted(&d.last_move),
        quoted(&d.selected),
        targets.join(","),
        quoted_str(&d.hint_move),
        d.search_depth,
        d.opponent_pending,
        d.analysis_pending,
        d.player_color,
        d.flipped,
        cands,
        quoted_str(&d.thinking_engine),
        d.thinking_nodes,
        d.thinking_max_depth,
        d.thinking_running,
        match d.thinking_best {
            Some(c) => format!("\"{}\"", esc(&c.move_uci)),
            None => "null".to_string(),
        },
        quoted(&d.thinking_arrow),
        match d.thinking_best {
            Some(c) => c
                .pv
                .iter()
                .map(|m| format!("\"{}\"", esc(m)))
                .collect::<Vec<_>>()
                .join(","),
            None => String::new(),
        },
        quoted_str(&d.coach_message),
        d.hanging
            .iter()
            .map(|h| format!("\"{}\"", esc(h)))
            .collect::<Vec<_>>()
            .join(","),
        esc(d.engine_status),
        esc(d.language),
        esc(d.theme),
        esc(d.opponent_engine),
        esc(d.analysis_engine),
        d.analysis_on,
        d.coach_on,
        d.show_hints,
        d.show_arrows,
        esc(d.match_white),
        esc(d.match_black),
        d.match_running,
        d.match_current,
        d.match_total,
        records.join(","),
        standings.join(","),
        match crate::log::file_path() {
            Some(p) => format!("\"{}\"", esc(&p)),
            None => "null".to_string(),
        },
    )
}

/// UI-free surface the shared console dispatch needs from either
/// window's state. Each UI implements it by delegating to its own
/// fields/methods; the command logic itself lives only in
/// `execute_console_shared`.
pub(crate) trait ConsoleHost {
    fn console_snapshot_json(&self) -> String;
    fn console_board(&self) -> &Board;
    fn console_history(&self) -> &[String];
    fn console_candidates(&self) -> &[Candidate];
    fn console_pending(&self) -> (bool, bool);
    fn console_tr(&self, key: &str, args: &[&str]) -> String;
    fn console_settings(&self) -> &Settings;
    fn console_settings_mut(&mut self) -> &mut Settings;
    fn console_save_settings(&mut self);
    fn console_new_game_as(&mut self, color: &str);
    fn console_new_game(&mut self);
    fn console_undo(&mut self);
    fn console_request_hint(&mut self);
    fn console_hint_move(&self) -> Option<String>;
    fn console_set_mode(&mut self, mode: Mode);
    fn console_load(&mut self, fen: &str);
    fn console_engine_status(&self) -> &str;
    /// Start one fresh Engine vs Engine game from startpos; true on success.
    fn console_start_match(&mut self) -> bool;
    /// Run the Play transport (resume / continue / start series); true
    /// when Play was enabled and acted.
    fn console_trigger_play(&mut self) -> bool;
    /// Start a fresh Tournament series in Tournament mode; true on success.
    fn console_start_tournament(&mut self) -> bool;
    fn console_stop_match(&mut self);
}

/// Shared console/feedback command dispatch (both UIs). Returns
/// (reply, quit-requested); each window applies quit its own way.
pub(crate) fn execute_console_shared<H: ConsoleHost>(host: &mut H, raw: &str) -> (String, bool) {
    let line = raw.trim();
    if line.is_empty() {
        return (String::new(), false);
    }
    crate::log::add(&format!("console: {line}"));
    let (cmd, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
    let rest = rest.trim();
    let mut out = String::new();
    let mut quit = false;
    match cmd {
        "help" => out.push_str(
            "commands: ping | state | fen | board | moves | eval | engines | settings | log [N] | new [white|black|random] | undo | hint | mode <vs|match|tournament|analysis|two> | load <FEN> | matchengines <white> <black> | play | startmatch | starttournament | stopmatch | quit\n",
        ),
        "ping" => out.push_str("pong\n"),
        "state" => {
            out.push_str(&host.console_snapshot_json());
            if !out.ends_with('\n') {
                out.push('\n');
            }
        }
        "fen" => out.push_str(&format!("{}\n", host.console_board().to_fen())),
        "board" => out.push_str(&format!("{}\n", crate::board::ascii(host.console_board()))),
        "moves" => {
            let history = host.console_history();
            out.push_str(&format!(
                "{}\n",
                if history.is_empty() {
                    "(none)".to_string()
                } else {
                    history.join(" ")
                }
            ))
        }
        "eval" => {
            let candidates = host.console_candidates();
            if candidates.is_empty() {
                let (opp, ana) = host.console_pending();
                out.push_str(&format!(
                    "no candidates yet (pending: opponent={} analysis={})\n",
                    opp, ana
                ));
            } else {
                for c in candidates {
                    out.push_str(&format!(
                        "{}. {} {} (depth {}) pv: {}\n",
                        c.rank,
                        c.move_uci,
                        c.score.format(),
                        c.depth,
                        c.pv.join(" ")
                    ));
                }
            }
        }
        "engines" => {
            for info in engines::all_engines() {
                out.push_str(&format!(
                    "{} {} — {} {} ({})\n",
                    info.id,
                    info.version,
                    engines::display_name(&info),
                    info.author,
                    host.console_tr(info.description_key, &[])
                ));
            }
        }
        "settings" => out.push_str(&format!("{}\n", host.console_settings().to_json().trim())),
        "log" => {
            let n: usize = rest.parse().unwrap_or(20);
            let lines = crate::log::lines();
            for l in lines.iter().rev().take(n.max(1)).rev() {
                out.push_str(&format!("{l}\n"));
            }
        }
        "new" => match rest {
            "white" | "black" | "random" => host.console_new_game_as(rest),
            _ => host.console_new_game(),
        },
        "undo" => host.console_undo(),
        "hint" => {
            let before = host.console_hint_move();
            host.console_request_hint();
            out.push_str(&format!(
                "hint: {}\n",
                host.console_hint_move().or(before).unwrap_or_else(|| "(searching)".into())
            ));
        }
        "mode" => match rest {
            "vs" => host.console_set_mode(Mode::VsEngine),
            "match" => host.console_set_mode(Mode::EngineMatch),
            "tournament" => host.console_set_mode(Mode::Tournament),
            "analysis" => host.console_set_mode(Mode::Analysis),
            "two" => host.console_set_mode(Mode::TwoPlayers),
            _ => out.push_str("usage: mode <vs|match|tournament|analysis|two>\n"),
        },
        "load" => {
            host.console_load(rest);
            let status = host.console_engine_status().to_owned();
            if status.is_empty() {
                out.push_str(&format!("loaded {}\n", host.console_board().to_fen()));
            } else {
                out.push_str(&format!("error: {status}\n"));
            }
        }
        "matchengines" => {
            let parts: Vec<&str> = rest.split_whitespace().collect();
            let ids = engines::engine_ids();
            if parts.len() == 2 && ids.contains(&parts[0]) && ids.contains(&parts[1]) {
                host.console_settings_mut().match_white = parts[0].to_string();
                host.console_settings_mut().match_black = parts[1].to_string();
                host.console_save_settings();
                out.push_str(&format!(
                    "match engines: white={} black={}\n",
                    host.console_settings().match_white,
                    host.console_settings().match_black
                ));
            } else {
                out.push_str("error: usage: matchengines <white-id> <black-id> (two registered engines)\n");
            }
        }
        "play" => {
            if host.console_trigger_play() {
                out.push_str("play triggered\n");
            } else {
                out.push_str("error: play is not available right now\n");
            }
        }
        "startmatch" => {
            if host.console_start_match() {
                out.push_str(&format!(
                    "match started: {} vs {} (1 game)\n",
                    host.console_settings().match_white,
                    host.console_settings().match_black
                ));
            } else {
                out.push_str("error: could not start match\n");
            }
        }
        "starttournament" => {
            if host.console_start_tournament() {
                out.push_str("tournament started\n");
            } else {
                out.push_str("error: tournament start not available\n");
            }
        }
        "stopmatch" => {
            host.console_stop_match();
            out.push_str("match stopped\n");
        }
        "quit" | "exit" => {
            out.push_str("bye\n");
            quit = true;
        }
        other => out.push_str(&format!("unknown command '{other}' — type 'help'\n")),
    }
    (out, quit)
}

pub(crate) fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// Compact node count for the thinking panel: 999, 12.3k, 2.5M.
pub(crate) fn format_nodes(n: u64) -> String {
    if n < 1_000 {
        n.to_string()
    } else if n < 1_000_000 {
        format!("{:.1}k", n as f64 / 1_000.0)
    } else {
        format!("{:.1}M", n as f64 / 1_000_000.0)
    }
}

/// A saved game: starting position + played moves + the settings that
/// give them context. Serialized as flat JSON (all values are codes,
/// numbers or UCI strings — no escaping surprises).
pub(crate) struct GameSave {
    pub(crate) game_start_fen: String,
    pub(crate) history_uci: Vec<String>,
    pub(crate) mode: String,
    pub(crate) player_color: String,
    pub(crate) player_current: String,
    pub(crate) flipped: bool,
    pub(crate) opponent_engine: String,
    pub(crate) analysis_engine: String,
    pub(crate) match_white: String,
    pub(crate) match_black: String,
}

impl GameSave {
    pub(crate) fn serialize(&self, saved_at_unix: u64) -> String {
        let hist: Vec<String> = self
            .history_uci
            .iter()
            .map(|u| format!("\"{}\"", json_escape(u)))
            .collect();
        format!(
            "{{\n  \"format_version\": 1,\n  \"saved_at_unix\": {saved_at_unix},\n  \"game_start_fen\": \"{}\",\n  \"history_uci\": [{}],\n  \"mode\": \"{}\",\n  \"player_color\": \"{}\",\n  \"player_current\": \"{}\",\n  \"flipped\": {},\n  \"opponent_engine\": \"{}\",\n  \"analysis_engine\": \"{}\",\n  \"match_white\": \"{}\",\n  \"match_black\": \"{}\"\n}}\n",
            json_escape(&self.game_start_fen),
            hist.join(", "),
            json_escape(&self.mode),
            json_escape(&self.player_color),
            json_escape(&self.player_current),
            self.flipped,
            json_escape(&self.opponent_engine),
            json_escape(&self.analysis_engine),
            json_escape(&self.match_white),
            json_escape(&self.match_black),
        )
    }

    pub(crate) fn parse(text: &str) -> Result<GameSave, String> {
        let game_start_fen = crate::settings::get_str(text, "game_start_fen")
            .ok_or_else(|| "missing game_start_fen".to_string())?;
        let history_uci =
            save_get_str_array(text, "history_uci").ok_or_else(|| "missing history_uci".to_string())?;
        Board::from_fen(&game_start_fen)?;
        Ok(GameSave {
            game_start_fen,
            history_uci,
            mode: crate::settings::get_str(text, "mode").unwrap_or_else(|| "engine".into()),
            player_color: crate::settings::get_str(text, "player_color").unwrap_or_else(|| "white".into()),
            player_current: crate::settings::get_str(text, "player_current").unwrap_or_default(),
            flipped: crate::settings::get_bool(text, "flipped").unwrap_or(false),
            opponent_engine: crate::settings::get_str(text, "opponent_engine")
                .unwrap_or_else(|| engines::DEFAULT_ENGINE.into()),
            analysis_engine: crate::settings::get_str(text, "analysis_engine")
                .unwrap_or_else(|| "auto".into()),
            match_white: crate::settings::get_str(text, "match_white").unwrap_or_else(|| "qwen4basaltsc".into()),
            match_black: crate::settings::get_str(text, "match_black").unwrap_or_else(|| "glimmersc".into()),
        })
    }
}

/// Ply count of a saved game without full parsing (dialog listing):
/// count the quoted strings in the history_uci array.
pub(crate) fn saved_plies(text: &str) -> usize {
    let needle = "\"history_uci\"";
    let Some(pos) = text.find(needle) else { return 0 };
    let rest = &text[pos + needle.len()..];
    let Some(start) = rest.find('[') else { return 0 };
    let rest = &rest[start + 1..];
    let Some(end) = rest.find(']') else { return 0 };
    let mut quotes = 0usize;
    let mut escaped = false;
    for c in rest[..end].chars() {
        if escaped {
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == '"' {
            quotes += 1;
        }
    }
    quotes / 2
}

/// Saved-game listing rows (file stem, modified text, plies), newest
/// first — shared by both UIs' game-files dialogs.
pub(crate) fn list_game_files(dir: &std::path::Path) -> Vec<(String, String, usize)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut rows: Vec<(String, String, usize, u64)> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().map(|e| e != "json").unwrap_or(true) {
            continue;
        }
        let modified = entry
            .metadata()
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let plies = std::fs::read_to_string(&path)
            .ok()
            .map(|t| saved_plies(&t))
            .unwrap_or(0);
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        rows.push((stem, crate::log::format_timestamp(modified), plies, modified));
    }
    rows.sort_by(|a, b| b.3.cmp(&a.3));
    rows.into_iter().map(|(s, d, p, _)| (s, d, p)).collect()
}

fn save_get_str_array(text: &str, key: &str) -> Option<Vec<String>> {
    let needle = format!("\"{key}\"");
    let pos = text.find(&needle)?;
    let rest = &text[pos + needle.len()..];
    let start = rest.find('[')?;
    let end = rest[start..].find(']')? + start;
    let inner = &rest[start + 1..end];
    let mut out = Vec::new();
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c == '"' {
            let mut s = String::new();
            while let Some(c2) = chars.next() {
                if c2 == '\\' {
                    if let Some(n) = chars.next() {
                        s.push(n);
                    }
                } else if c2 == '"' {
                    break;
                } else {
                    s.push(c2);
                }
            }
            out.push(s);
        }
    }
    Some(out)
}

/// File-stem-safe save name: trimmed, `.json` stripped, unsafe chars → `-`.
pub(crate) fn sanitize_game_name(raw: &str) -> String {
    let trimmed = raw.trim();
    let stem = trimmed.strip_suffix(".json").unwrap_or(trimmed);
    let mut out: String = stem
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    while out.starts_with('-') {
        out.remove(0);
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        format!("game-{}", crate::log::now_stamp())
    } else {
        out
    }
}

/// Depth argument for the thinking label: "…" until the first search
/// iteration completes, then the current depth number.

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn match_presets_are_valid() {
        assert_eq!(MATCH_GAME_PRESETS, [2, 4, 8, 16, 32, 64, 128]);
        assert!(MATCH_GAME_PRESETS.iter().all(|n| n % 2 == 0));
        assert_eq!(MATCH_DEPTH_PRESETS, [1, 2, 4, 8]);
        assert_eq!(
            MATCH_TIME_PRESETS_MS,
            [250, 500, 1000, 2000, 4000, 8000, 16000, 32000, 64000]
        );
        assert_eq!(
            crate::r#match::MatchBudget::FixedTimeMs(32000).label(),
            "time 32s per move"
        );
        assert_eq!(
            crate::r#match::MatchBudget::FixedTimeMs(64000).label(),
            "time 64s per move"
        );
        assert_eq!(
            crate::r#match::MatchBudget::FixedTimeMs(500).label(),
            "time 0.5s per move"
        );
        assert_eq!(
            crate::r#match::MatchBudget::FixedTimeMs(250).label(),
            "time 0.25s per move"
        );
    }

    #[test]
    fn saved_plies_counts_history_moves() {
        let text = "{\"history_uci\": [\"e2e4\", \"e7e5\", \"g1f3\"]}";
        assert_eq!(saved_plies(text), 3);
        assert_eq!(saved_plies("{}"), 0);
        assert_eq!(saved_plies("{\"history_uci\": []}"), 0);
    }

    #[test]
    fn game_save_roundtrip() {
        let save = GameSave {
            game_start_fen: Board::startpos().to_fen(),
            history_uci: vec!["e2e4".into(), "e7e5".into()],
            mode: "two".into(),
            player_color: "white".into(),
            player_current: "black".into(),
            flipped: true,
            opponent_engine: "qwen4basalt".into(),
            analysis_engine: "auto".into(),
            match_white: "qwen4basalt".into(),
            match_black: "glimmer".into(),
        };
        let text = save.serialize(123);
        let back = GameSave::parse(&text).expect("must parse");
        assert_eq!(back.history_uci, save.history_uci);
        assert_eq!(back.mode, "two");
        assert_eq!(back.flipped, true);
        assert_eq!(back.match_black, "glimmer");
    }
}
