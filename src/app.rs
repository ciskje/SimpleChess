//! Main window (PLAN.md §6, AGENTS.md §Menus): command bar on top,
//! evaluation bar + board in the center, status/best-moves panel on
//! the right, engine status/hint strip at the bottom. The engine runs
//! on its thread (`engine::run_engine_thread`); this module only sends
//! `EngineCmd`s and drains `EngineEvent`s every frame.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use eframe::egui;
use egui::{Align2, Color32, FontId, Pos2, Rect, Stroke, Vec2};

use crate::board::{Board, Color, Move, PieceKind, Square};
use crate::engine::{
    run_engine_thread, Candidate, EngineCmd, EngineEvent, EngineId, SearchPurpose,
    SearchRequest, Score,
};
use crate::engines;
use crate::l10n;
use crate::pieces;
use crate::settings::Settings;

const LIGHT: Color32 = Color32::from_rgb(232, 216, 176);
const DARK: Color32 = Color32::from_rgb(138, 90, 51);
/// Professional accent for primary actions and board selection marks
/// (deep green; board square colors above stay fixed per PLAN §6.1).
const ACCENT: Color32 = Color32::from_rgb(46, 125, 91);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    VsEngine,
    EngineMatch,
    Analysis,
    TwoPlayers,
}

/// What the error dialog's primary button does (reason + solution).
#[derive(Clone, Copy, PartialEq, Debug)]
enum ErrorAction {
    ResetPosition,
    FocusFen,
    Dismiss,
}

/// A user-facing error shown as a dialog: title, concrete reason,
/// suggested solution hint, and a primary action button.
#[derive(Clone)]
struct AppError {
    title: String,
    message: String,
    hint: String,
    action: ErrorAction,
}

/// Pre-move snapshot for the coach (M4): the mover's best score/move
/// before the move, plus facts about the played move for the message.
struct PendingCoach {
    before: Score,
    mover: Color,
    best_san: String,
    captured: Option<PieceKind>,
    gives_check: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PendingKind {
    Analysis,
    Opponent,
}

pub struct App {
    board: Board,
    fen_stack: Vec<String>,
    history: Vec<String>,
    san_history: Vec<String>,
    game_start_fullmove: u32,
    mode: Mode,
    player_color: Color,
    selected: Option<Square>,
    targets: Vec<Move>,
    pending_promotion: Option<Vec<Move>>,
    last_move: Option<(Square, Square)>,
    settings: Settings,
    lang: String,
    applied_theme: Option<egui::ThemePreference>,
    persist: bool,
    textures: HashMap<(Color, PieceKind), egui::TextureHandle>,
    // Engine thread plumbing.
    engine_tx: Sender<EngineCmd>,
    engine_rx: Receiver<EngineEvent>,
    cancel: std::sync::Arc<AtomicBool>,
    request_counter: u64,
    match_counter: u64,
    last_analysis_id: u64,
    last_opponent_id: u64,
    analysis_pending: bool,
    opponent_pending: bool,
    hint_pending: bool,
    hint_move: Option<String>,
    candidates: Vec<Candidate>,
    /// Latest ranked list reported by match search progress (mover or
    /// evaluator phase); feeds the Thinking panel's best-move/PV lines
    /// during engine-vs-engine play, where `candidates` stays empty.
    match_candidates: Vec<Candidate>,
    /// Rank-1 move (UCI) of the pending opponent search's latest
    /// progress report, whatever engine it is: feeds the yellow
    /// thinking arrow only, never the displayed evaluation
    /// (which follows the designated eval engine). Cleared on
    /// every opponent launch.
    opp_live_best: Option<String>,
    /// Squares of the opponent move just played (set at Done,
    /// before applying it): the dashed arrow stays on it until
    /// the next ranking supersedes it (fast thinks may never be
    /// sampled while running). Cleared on opponent relaunch
    /// and cancels.
    opp_last_arrow: Option<(Square, Square)>,
    /// Last move's search score during engine-vs-engine matches (match
    /// searches never feed `candidates`); drives the eval bar there.
    match_eval: Option<Score>,
    /// True while the runner is playing seeded opening-book plies.
    book_active: bool,
    /// Live eval trace of the current match game: searched-move scores
    /// (White perspective, clamped) per ply, book plies excluded.
    eval_trace: Vec<i32>,
    /// Material balance (White perspective, cp, stored unclamped;
    /// the chart clamps to its axis) parallel to `eval_trace`.
    material_trace: Vec<i32>,
    search_depth: u32,
    thinking_engine: Option<EngineId>,
    thinking_nodes: u64,
    thinking_max_depth: u32,
    thinking_started: Option<Instant>,
    pending_coach: Option<PendingCoach>,
    coach_message: Option<String>,
    hanging: Vec<crate::analysis::HangingPiece>,
    engine_status: String,
    /// Set when the opponent engine faults (illegal output): the game
    /// is lost by forfeit and this message stays in the status text.
    forfeited: Option<String>,
    // Match mode state (in-memory only; engine ids persist in settings).
    match_games: u32,
    match_depth: u32,
    match_time_ms: u64,
    match_budget_time: bool,
    match_delay_ms: u64,
    match_max_plies: u32,
    match_records: Vec<crate::r#match::GameRecord>,
    match_running: bool,
    match_paused: bool,
    match_pause: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    match_current: u32,
    match_total: u32,
    match_seed: u64,
    match_white_id: EngineId,
    match_black_id: EngineId,
    /// Shared designated match evaluator (user-selected; the runner
    /// reads it before every evaluation search).
    match_eval_engine: Option<std::sync::Arc<std::sync::Mutex<EngineId>>>,
    press_square: Option<Square>,
    // Menu/dialog state.
    fen_input: String,
    fen_focus_pending: bool,
    fen_focused: bool,
    game_start_fen: String,
    show_about: bool,
    show_log: bool,
    show_export: bool,
    show_game_files: bool,
    game_file_name: String,
    pending_overwrite: Option<String>,
    error_dialog: Option<AppError>,
    // Native macOS menu bar (muda/NSMenu); the Menu handle must stay
    // alive in the App or AppKit is left with a dangling menu.
    #[cfg(target_os = "macos")]
    native_menu: Option<muda::Menu>,
    #[cfg(target_os = "macos")]
    native_menu_rx: Option<std::sync::mpsc::Receiver<muda::MenuEvent>>,
    #[cfg(target_os = "macos")]
    native_menu_sig_stored: String,
    // Feedback port: stdin console + TCP commands feed one channel;
    // the state.json snapshot file is written from the UI thread.
    console_rx: Option<std::sync::mpsc::Receiver<crate::feedback::ConsoleMsg>>,
    snapshot_sig_stored: String,
    latest_analysis_id: std::sync::Arc<AtomicU64>,
    latest_opponent_id: std::sync::Arc<AtomicU64>,
    last_snapshot_check: Option<Instant>,
    game_files_cache: Vec<(String, String, usize)>,
    export_text_cache: String,
}

impl Drop for App {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        let _ = self.engine_tx.send(EngineCmd::Quit);
    }
}

/// Preset match lengths in the Engine-vs-Engine panel (all even, so the
/// two engines get White equally often).
pub const MATCH_GAME_PRESETS: [u32; 7] = [2, 4, 8, 16, 32, 64, 128];

/// Preset match budgets in the Engine-vs-Engine panel: depth plies and
/// time budgets in milliseconds (shown in seconds:
/// 0.25s/0.5s/1s/2s/4s/8s/16s).
pub const MATCH_DEPTH_PRESETS: [u32; 4] = [1, 2, 4, 8];
pub const MATCH_TIME_PRESETS_MS: [u64; 7] = [250, 500, 1000, 2000, 4000, 8000, 16000];

/// Persisted theme values in command-bar cycle order.
pub const THEME_VALUES: [&str; 3] = ["system", "light", "dark"];

pub(crate) fn theme_l10n_key(value: &str) -> &'static str {
    match value {
        "light" => "app.theme_light",
        "dark" => "app.theme_dark",
        _ => "app.theme_system",
    }
}

fn theme_preference(value: &str) -> egui::ThemePreference {
    match value {
        "light" => egui::ThemePreference::Light,
        "dark" => egui::ThemePreference::Dark,
        _ => egui::ThemePreference::System,
    }
}

/// (depth, time_ms) per opponent level (§5.2).
pub fn level_params(level: u8) -> (u32, u64) {
    match level {
        1 => (1, 100),
        2 => (2, 250),
        3 => (3, 600),
        4 => (3, 800),
        _ => (4, 1500),
    }
}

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

fn engine_name(id: &str) -> String {
    engines::all_engines()
        .into_iter()
        .find(|i| i.id == id)
        .map(|i| engines::display_name(&i))
        .unwrap_or_else(|| id.to_string())
}

impl App {
    pub fn new_with_console(
        cc: &eframe::CreationContext<'_>,
        console: bool,
        port_override: Option<String>,
    ) -> Self {
        Self::init(Settings::load(), true, Some(cc.egui_ctx.clone()), console, port_override)
    }

    #[cfg(test)]
    fn new_headless() -> Self {
        Self::init(Settings::default(), false, None, false, None)
    }

    fn init(
        settings: Settings,
        persist: bool,
        egui_ctx: Option<egui::Context>,
        console_arg: bool,
        port_override: Option<String>,
    ) -> Self {
        let lang =
            l10n::resolve(&settings.language, l10n::system_locale().as_deref()).to_string();
        let mode = match settings.mode.as_str() {
            "match" => Mode::EngineMatch,
            "analysis" => Mode::Analysis,
            "two" => Mode::TwoPlayers,
            _ => Mode::VsEngine,
        };
        let player_color = if settings.player_color == "black" {
            Color::Black
        } else {
            Color::White
        };
        let (engine_tx, cmd_rx) = channel::<EngineCmd>();
        let (event_tx, engine_rx) = channel::<EngineEvent>();
        let cancel = std::sync::Arc::new(AtomicBool::new(false));
        let thread_cancel = cancel.clone();
        let latest_analysis_id = std::sync::Arc::new(AtomicU64::new(0));
        let latest_opponent_id = std::sync::Arc::new(AtomicU64::new(0));
        let thread_latest_a = latest_analysis_id.clone();
        let thread_latest_o = latest_opponent_id.clone();
        std::thread::spawn(move || {
            run_engine_thread(cmd_rx, event_tx, thread_cancel, thread_latest_a, thread_latest_o)
        });
        let mut app = App {
            board: Board::startpos(),
            fen_stack: Vec::new(),
            history: Vec::new(),
            san_history: Vec::new(),
            game_start_fullmove: 1,
            mode,
            player_color,
            selected: None,
            targets: Vec::new(),
            pending_promotion: None,
            last_move: None,
            settings,
            lang,
            applied_theme: None,
            persist,
            textures: HashMap::new(),
            engine_tx,
            engine_rx,
            cancel,
            request_counter: 0,
            match_counter: 0,
            last_analysis_id: 0,
            last_opponent_id: 0,
            analysis_pending: false,
            opponent_pending: false,
            hint_pending: false,
            hint_move: None,
            candidates: Vec::new(),
            match_candidates: Vec::new(),
            opp_live_best: None,
            opp_last_arrow: None,
            match_eval: None,
            book_active: false,
            eval_trace: Vec::new(),
            material_trace: Vec::new(),
            search_depth: 0,
            thinking_engine: None,
            thinking_nodes: 0,
            thinking_max_depth: 0,
            thinking_started: None,
            pending_coach: None,
            coach_message: None,
            hanging: Vec::new(),
            engine_status: String::new(),
            forfeited: None,
            match_games: 2,
            match_depth: 2,
            match_time_ms: 1000,
            match_budget_time: false,
            match_delay_ms: 0,
            match_max_plies: 200,
            match_records: Vec::new(),
            match_running: false,
            match_paused: false,
            match_pause: None,
            match_current: 0,
            match_total: 0,
            match_seed: 1,
            match_white_id: "ember",
            match_black_id: "random",
            match_eval_engine: None,
            press_square: None,
            fen_input: String::new(),
            fen_focus_pending: false,
            fen_focused: false,
            game_start_fen: Board::startpos().to_fen(),
            show_about: false,
            show_log: false,
            show_export: false,
            show_game_files: false,
            game_file_name: String::new(),
            pending_overwrite: None,
            error_dialog: None,
            #[cfg(target_os = "macos")]
            native_menu: None,
            #[cfg(target_os = "macos")]
            native_menu_rx: None,
            #[cfg(target_os = "macos")]
            native_menu_sig_stored: String::new(),
            console_rx: None,
            snapshot_sig_stored: String::new(),
            latest_analysis_id,
            latest_opponent_id,
            last_snapshot_check: None,
            game_files_cache: Vec::new(),
            export_text_cache: String::new(),
        };
        if let Some(ctx) = &egui_ctx {
            app.setup_native_menu_handler(ctx);
            app.rebuild_native_menu();
        }
        let mut port_bind_error: Option<String> = None;
        let console_enabled = console_arg
            || std::env::var("SIMPLECHESS_CONSOLE").map(|v| v == "1").unwrap_or(false);
        let port_spec = if egui_ctx.is_some() {
            crate::feedback::resolve_port_spec(port_override)
        } else {
            None
        };
        if console_enabled || port_spec.is_some() {
            let (tx, rx) = std::sync::mpsc::channel::<crate::feedback::ConsoleMsg>();
            app.console_rx = Some(rx);
            if console_enabled {
                crate::feedback::spawn_stdin_console(tx.clone());
                println!("SimpleChess console ready. Type 'help'.");
                use std::io::Write;
                let _ = std::io::stdout().flush();
            }
            if let Some(spec) = port_spec {
                // Bind synchronously: a port clash (second instance) must
                // be visible, not just a line in the log file.
                match crate::feedback::bind_server(&spec) {
                    Ok((listener, addr)) => {
                        crate::log::add(&format!("feedback port listening on {addr}"));
                        let repaint = egui_ctx.clone().map(|ctx| {
                            std::sync::Arc::new(move || ctx.request_repaint())
                                as crate::feedback::RepaintFn
                        });
                        crate::feedback::spawn_with_listener(listener, tx, repaint);
                    }
                    Err(e) => {
                        crate::log::add(&format!("feedback port bind {spec} failed: {e}"));
                        port_bind_error = Some(format!(
                            "Feedback port {spec} unavailable: {e}"
                        ));
                    }
                }
            }
        }
        if let Some(err) = port_bind_error {
            app.show_error(
                app.tr("dialog.error_title", &[]),
                err,
                app.tr("error.port_hint", &[]),
                ErrorAction::Dismiss,
            );
        }
        crate::log::add(&format!(
            "startup v{} mode={:?} lang={} opponent={} analysis={} level={}",
            crate::version::FULL,
            app.mode,
            app.lang,
            app.settings.opponent_engine,
            app.settings.analysis_engine,
            app.settings.level,
        ));
        if app.mode == Mode::VsEngine && app.board.turn() != app.player_color {
            app.after_position_change();
        }
        app
    }

    fn save_settings(&self) {
        if self.persist {
            self.settings.save();
        }
    }

    /// Single language-setting path used by every menu/bar control.
    fn set_language(&mut self, setting: &str) {
        self.settings.language = setting.to_string();
        self.lang = l10n::resolve(setting, l10n::system_locale().as_deref()).to_string();
        self.save_settings();
    }

    /// Single theme-setting path used by every menu/bar control.
    fn set_theme(&mut self, theme: &str) {
        if THEME_VALUES.contains(&theme) {
            self.settings.theme = theme.to_string();
            self.save_settings();
        }
    }

    fn cycle_theme(&mut self) {
        let cur = THEME_VALUES
            .iter()
            .position(|v| *v == self.settings.theme)
            .unwrap_or(0);
        self.set_theme(THEME_VALUES[(cur + 1) % THEME_VALUES.len()]);
    }

    /// Push the persisted preference into egui when it changed
    /// (`System` keeps following the OS theme inside egui itself).
    fn apply_theme(&mut self, ctx: &egui::Context) {
        let pref = theme_preference(&self.settings.theme);
        if self.applied_theme != Some(pref) {
            ctx.set_theme(pref);
            self.applied_theme = Some(pref);
        }
    }

    fn tr(&self, key: &str, args: &[&str]) -> String {
        l10n::tr(&self.lang, key, args)
    }

    fn color_name(&self, c: Color) -> String {
        match c {
            Color::White => self.tr("app.white", &[]),
            Color::Black => self.tr("app.black", &[]),
        }
    }

    fn is_game_over(&self) -> bool {
        self.board.is_checkmate() || self.board.is_stalemate() || self.board.is_draw()
    }

    fn status_text(&self) -> String {
        if let Some(f) = &self.forfeited {
            return f.clone();
        }
        let turn = self.board.turn();
        if self.board.is_checkmate() {
            let winner = self.color_name(turn.opposite());
            return self.tr("app.checkmate", &[&winner]);
        }
        if self.board.is_stalemate() {
            return self.tr("app.stalemate", &[]);
        }
        if self.board.is_draw() {
            return self.tr("app.draw", &[]);
        }
        let who = self.color_name(turn);
        let mut s = format!("{}: {}", self.tr("app.turn", &[]), who);
        if self.board.is_check() {
            s.push_str(&format!(" — {}", self.tr("app.check", &[])));
        }
        s
    }

    fn refresh_local_analysis(&mut self) {
        self.hanging = crate::analysis::hanging_pieces(&self.board);
    }

    fn reset_board(&mut self) {
        self.forfeited = None;
        self.coach_message = None;
        self.pending_coach = None;
        self.game_start_fen = Board::startpos().to_fen();
        self.board = Board::startpos();
        self.refresh_local_analysis();
        self.fen_stack.clear();
        self.history.clear();
        self.san_history.clear();
        self.game_start_fullmove = 1;
        self.selected = None;
        self.targets.clear();
        self.pending_promotion = None;
        self.last_move = None;
        self.candidates.clear();
        self.search_depth = 0;
        self.hint_move = None;
    }

    fn new_game(&mut self) {
        self.cancel_searches();
        self.reset_board();
        if self.settings.player_color == "random" {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(0);
            self.player_color = if nanos % 2 == 0 { Color::White } else { Color::Black };
        } else {
            self.player_color = if self.settings.player_color == "black" {
                Color::Black
            } else {
                Color::White
            };
        }
        self.after_position_change();
    }

    fn new_game_as(&mut self, color: &str) {
        self.settings.player_color = color.to_string();
        self.save_settings();
        self.new_game();
    }

    fn load_fen_from_input(&mut self) {
        match Board::from_fen(&self.fen_input) {
            Ok(b) => {
                self.error_dialog = None;
                self.forfeited = None;
                self.cancel_searches();
                self.game_start_fullmove = b.fullmove_number();
                self.game_start_fen = b.to_fen();
                self.board = b;
                self.fen_stack.clear();
                self.history.clear();
                self.san_history.clear();
                self.selected = None;
                self.targets.clear();
                self.last_move = None;
                self.candidates.clear();
                self.search_depth = 0;
                self.hint_move = None;
                self.pending_promotion = None;
                self.engine_status.clear();
                self.coach_message = None;
                self.refresh_local_analysis();
                crate::log::add("loaded position from FEN");
                self.after_position_change();
            }
            Err(e) => {
                self.engine_status = e.clone();
                crate::log::add(&format!("FEN load failed: {e}"));
                self.show_error(
                    self.tr("error.fen_invalid", &[]),
                    e,
                    self.tr("error.fen_hint", &[]),
                    ErrorAction::FocusFen,
                );
            }
        }
    }

    fn result_token(&self) -> &'static str {
        if self.board.is_checkmate() {
            if self.board.turn() == Color::White {
                "0-1"
            } else {
                "1-0"
            }
        } else if self.board.is_stalemate() || self.board.is_draw() {
            "1/2-1/2"
        } else {
            "*"
        }
    }

    fn current_pgn(&self) -> String {
        if self.mode == Mode::EngineMatch && !self.match_records.is_empty() {
            let label = if self.match_budget_time {
                crate::r#match::MatchBudget::FixedTimeMs(self.match_time_ms).label()
            } else {
                crate::r#match::MatchBudget::FixedDepth(self.match_depth).label()
            };
            return crate::r#match::match_pgn(&self.match_records, &label, self.match_seed);
        }
        let mut out = String::new();
        out.push_str("[Event \"SimpleChess\"]\n");
        let (white_lbl, black_lbl) = match self.mode {
            Mode::VsEngine => {
                let opp = engine_name(&self.settings.opponent_engine);
                if self.player_color == Color::White {
                    ("White".to_string(), opp)
                } else {
                    (opp, "White".to_string())
                }
            }
            Mode::EngineMatch => (
                engine_name(&self.settings.match_white),
                engine_name(&self.settings.match_black),
            ),
            _ => ("White".to_string(), "Black".to_string()),
        };
        out.push_str(&format!("[White \"{white_lbl}\"]\n"));
        out.push_str(&format!("[Black \"{black_lbl}\"]\n"));
        out.push_str(&format!("[Result \"{}\"]\n\n", self.result_token()));
        let mut board = Board::from_fen(&self.game_start_fen).unwrap_or_else(|_| Board::startpos());
        let start_black = board.turn() == Color::Black;
        let mut line = String::new();
        for (i, uci) in self.history.iter().enumerate() {
            let is_white_move = (i % 2 == 0) == !start_black;
            let move_no = self.game_start_fullmove + ((i + start_black as usize) / 2) as u32;
            if is_white_move {
                line.push_str(&format!("{move_no}. "));
            } else if i == 0 {
                line.push_str(&format!("{move_no}... "));
            }
            let san = board
                .legal_moves()
                .into_iter()
                .find(|m| &m.uci == uci)
                .map(|m| board.san_of(&m))
                .unwrap_or_else(|| uci.clone());
            line.push_str(&san);
            line.push(' ');
            let _ = board.play_uci(uci);
        }
        out.push_str(&format!("{line}{}\n", self.result_token()));
        out
    }

    fn open_game_files(&mut self) {
        if self.game_file_name.is_empty() {
            self.game_file_name = format!("game-{}", crate::log::now_stamp());
        }
        self.game_files_cache = self.list_game_files();
        self.show_game_files = true;
    }

    fn open_export(&mut self) {
        self.export_text_cache = self.current_pgn();
        self.show_export = true;
    }

    fn refresh_game_files(&mut self) {
        self.game_files_cache = self.list_game_files();
    }

    fn save_named(&self, raw_name: &str) -> Result<std::path::PathBuf, String> {
        let dir = games_dir().ok_or_else(|| "data directory unavailable".to_string())?;
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let name = sanitize_game_name(raw_name);
        let path = dir.join(format!("{name}.json"));
        let mode = match self.mode {
            Mode::VsEngine => "engine",
            Mode::EngineMatch => "match",
            Mode::Analysis => "analysis",
            Mode::TwoPlayers => "two",
        };
        let save = GameSave {
            game_start_fen: self.game_start_fen.clone(),
            history_uci: self.history.clone(),
            mode: mode.into(),
            player_color: self.settings.player_color.clone(),
            player_current: match self.player_color {
                Color::White => "white".into(),
                Color::Black => "black".into(),
            },
            level: self.settings.level,
            flipped: self.settings.flipped,
            opponent_engine: self.settings.opponent_engine.clone(),
            analysis_engine: self.settings.analysis_engine.clone(),
            match_white: self.settings.match_white.clone(),
            match_black: self.settings.match_black.clone(),
        };
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        crate::settings::write_atomic(&path, &save.serialize(now))?;
        crate::log::add(&format!(
            "saved game {name} ({} plies) to {}",
            save.history_uci.len(),
            path.display()
        ));
        Ok(path)
    }

    fn load_named(&mut self, raw_name: &str) -> Result<(), String> {
        match self.load_named_inner(raw_name) {
            Ok(()) => Ok(()),
            Err(e) => {
                self.show_error(
                    self.tr("error.save_invalid", &[]),
                    e.clone(),
                    self.tr("error.save_hint", &[]),
                    ErrorAction::Dismiss,
                );
                Err(e)
            }
        }
    }

    fn load_named_inner(&mut self, raw_name: &str) -> Result<(), String> {
        let dir = games_dir().ok_or_else(|| "data directory unavailable".to_string())?;
        let name = sanitize_game_name(raw_name);
        let path = dir.join(format!("{name}.json"));
        let text = std::fs::read_to_string(&path)
            .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        let save = GameSave::parse(&text)?;

        // Replay into temporaries first: a broken file must not half-apply.
        let start_fullmove = Board::from_fen(&save.game_start_fen)?.fullmove_number();
        let mut board = Board::from_fen(&save.game_start_fen)?;
        let mut fen_stack: Vec<String> = Vec::new();
        let mut san_history: Vec<String> = Vec::new();
        let mut last_move: Option<(Square, Square)> = None;
        for uci in &save.history_uci {
            let m = board
                .legal_moves()
                .into_iter()
                .find(|m| &m.uci == uci)
                .ok_or_else(|| format!("illegal move '{uci}' in saved game"))?;
            fen_stack.push(board.to_fen());
            let san = board.san_of(&m);
            board.play(&m).map_err(|e| e.to_string())?;
            san_history.push(san);
            last_move = Some((m.from, m.to));
        }

        self.cancel_searches();
        self.game_start_fen = save.game_start_fen.clone();
        self.game_start_fullmove = start_fullmove;
        self.board = board;
        self.fen_stack = fen_stack;
        self.history = save.history_uci.clone();
        self.san_history = san_history;
        self.last_move = last_move;
        self.selected = None;
        self.targets.clear();
        self.candidates.clear();
        self.search_depth = 0;
        self.hint_move = None;
        self.hint_pending = false;
        self.pending_promotion = None;
        self.engine_status.clear();

        let ids = engines::engine_ids();
        let valid_engine = |id: &str, fallback: &str| -> String {
            if ids.contains(&id) {
                id.to_string()
            } else {
                fallback.to_string()
            }
        };
        self.settings.level = save.level;
        self.settings.flipped = save.flipped;
        self.settings.opponent_engine =
            valid_engine(&save.opponent_engine, &self.settings.opponent_engine.clone());
        self.settings.analysis_engine =
            valid_engine(&save.analysis_engine, &self.settings.analysis_engine.clone());
        self.settings.match_white =
            valid_engine(&save.match_white, &self.settings.match_white.clone());
        self.settings.match_black =
            valid_engine(&save.match_black, &self.settings.match_black.clone());
        if ["white", "black", "random"].contains(&save.player_color.as_str()) {
            self.settings.player_color = save.player_color.clone();
        }
        self.player_color = match save.player_current.as_str() {
            "black" => Color::Black,
            _ => {
                if save.player_color == "black" {
                    Color::Black
                } else {
                    Color::White
                }
            }
        };
        self.mode = match save.mode.as_str() {
            "match" => Mode::EngineMatch,
            "analysis" => Mode::Analysis,
            "two" => Mode::TwoPlayers,
            _ => Mode::VsEngine,
        };
        self.settings.mode = save.mode.clone();
        self.save_settings();
        crate::log::add(&format!(
            "loaded game {name} ({} plies) fen={}",
            self.history.len(),
            self.board.to_fen()
        ));
        self.coach_message = None;
        self.refresh_local_analysis();
        self.after_position_change();
        Ok(())
    }

    /// (file stem, modified timestamp text, played plies) newest first.
    fn list_game_files(&self) -> Vec<(String, String, usize)> {
        games_dir()
            .map(|d| list_game_files(&d))
            .unwrap_or_default()
    }

    fn log_text(&self) -> String {
        let mut s = format!(
            "SimpleChess   v{}\nopen: {}\nplatform: {} / {}\n\n=== Engine ===\nopponent: {} · analysis: {}\nlevel: {}\n\n=== Saved settings ===\n{}\n\n=== Event log ===\n",
            crate::version::FULL,
            "session",
            std::env::consts::OS,
            std::env::consts::ARCH,
            self.settings.opponent_engine,
            self.settings.analysis_engine,
            self.settings.level,
            self.settings.to_json().trim(),
        );
        let lines = crate::log::lines();
        if lines.is_empty() {
            s.push_str("(empty)\n");
        } else {
            for line in lines {
                s.push_str(&line);
                s.push('\n');
            }
        }
        s
    }

    fn set_mode(&mut self, mode: Mode) {
        if self.mode == mode {
            return;
        }
        self.cancel_searches();
        self.forfeited = None;
        self.match_counter += 1;
        self.match_running = false;
        self.mode = mode;
        self.settings.mode = match mode {
            Mode::VsEngine => "engine".into(),
            Mode::EngineMatch => "match".into(),
            Mode::Analysis => "analysis".into(),
            Mode::TwoPlayers => "two".into(),
        };
        self.save_settings();
        crate::log::add(&format!("mode -> {:?}", self.mode));
        self.selected = None;
        self.targets.clear();
        self.hint_move = None;
        self.after_position_change();
    }

    fn cancel_searches(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        self.last_analysis_id = 0;
        self.last_opponent_id = 0;
        self.analysis_pending = false;
        self.opponent_pending = false;
        self.opp_last_arrow = None;
        self.hint_pending = false;
        self.pending_coach = None;
        // Invalidate any in-flight match: its remaining events carry
        // the old match_id and must never land on a new/loaded board.
        self.match_counter += 1;
        self.match_running = false;
        self.match_paused = false;
        if let Some(pause) = &self.match_pause {
            pause.store(false, Ordering::Relaxed);
        }
        self.thinking_started = None;
    }

    fn next_request_id(&mut self) -> u64 {
        self.request_counter += 1;
        self.request_counter
    }

    fn send_search(
        &mut self,
        kind: PendingKind,
        engine_id: EngineId,
        purpose: SearchPurpose,
        multipv: u32,
        depth: u32,
        time_ms: u64,
    ) {
        let supersede = match kind {
            PendingKind::Analysis => self.analysis_pending,
            PendingKind::Opponent => self.opponent_pending,
        };
        if supersede {
            self.cancel.store(true, Ordering::Relaxed);
        }
        self.thinking_engine = Some(engine_id);
        self.thinking_max_depth = depth;
        if self.thinking_started.is_none() {
            self.thinking_started = Some(Instant::now());
        }
        let id = self.next_request_id();
        match kind {
            PendingKind::Analysis => {
                self.last_analysis_id = id;
                self.latest_analysis_id.store(id, Ordering::Relaxed);
                self.analysis_pending = true;
            }
            PendingKind::Opponent => {
                self.last_opponent_id = id;
                self.latest_opponent_id.store(id, Ordering::Relaxed);
                self.opponent_pending = true;
                self.opp_live_best = None;
                self.opp_last_arrow = None;
            }
        }
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0)
            ^ id.wrapping_mul(0xD1B5_4A32_D192_ED03);
        let req = SearchRequest {
            engine_id,
            fen: self.board.to_fen(),
            request_id: id,
            purpose,
            multipv,
            max_depth: depth,
            time_ms,
            seed,
        };
        let _ = self.engine_tx.send(EngineCmd::Search(req));
    }

    fn send_analysis(&mut self, hint: bool) {
        let time_ms = if hint { 1500 } else { 1200 };
        let id = static_engine_id(&self.settings.analysis_engine.clone());
        self.send_search(PendingKind::Analysis, id, SearchPurpose::Analysis, 3, 4, time_ms);
    }

    fn send_opponent(&mut self, merged_analysis: bool) {
        let id = static_engine_id(&self.settings.opponent_engine.clone());
        if merged_analysis {
            self.send_search(
                PendingKind::Opponent,
                id,
                SearchPurpose::Opponent { level: self.settings.level },
                3,
                4,
                1200,
            );
        } else {
            let (depth, time_ms) = level_params(self.settings.level);
            self.send_search(
                PendingKind::Opponent,
                id,
                SearchPurpose::Opponent { level: self.settings.level },
                1,
                depth,
                time_ms,
            );
        }
    }

    /// Decide which searches (if any) the current position needs (§5.2).
    fn after_position_change(&mut self) {
        if self.is_game_over() || self.mode == Mode::EngineMatch {
            return;
        }
        match self.mode {
            Mode::VsEngine => {
                if self.board.turn() != self.player_color {
                    let same_engine = self.settings.opponent_engine == self.settings.analysis_engine;
                    if same_engine && self.settings.analysis_on {
                        self.send_opponent(true);
                    } else {
                        if self.settings.analysis_on || self.settings.coach_on {
                            self.send_analysis(false);
                        }
                        self.send_opponent(false);
                    }
                } else if self.settings.analysis_on {
                    self.send_analysis(false);
                }
            }
            Mode::Analysis => {
                if self.settings.analysis_on {
                    self.send_analysis(false);
                }
            }
            Mode::TwoPlayers | Mode::EngineMatch => {}
        }
    }

    fn play_recorded(&mut self, m: Move, push_undo: bool) -> bool {
        if push_undo {
            self.fen_stack.push(self.board.to_fen());
        }
        let san = self.board.san_of(&m);
        if self.board.play(&m).is_err() {
            return false;
        }
        self.history.push(m.uci.clone());
        self.san_history.push(san);
        self.last_move = Some((m.from, m.to));
        self.refresh_local_analysis();
        self.selected = None;
        self.targets.clear();
        self.pending_promotion = None;
        true
    }

    fn can_user_move(&self) -> bool {
        if self.is_game_over() || self.mode == Mode::EngineMatch {
            return false;
        }
        match self.mode {
            Mode::VsEngine => {
                self.board.turn() == self.player_color && !self.opponent_pending
            }
            _ => true,
        }
    }

    fn apply_user_move(&mut self, m: Move) -> bool {
        if !self.can_user_move() {
            return false;
        }
        let captured_kind = m.captured;
        let coach_before = if self.settings.coach_on {
            self.candidates.first().map(|c| {
                let best_san = self
                    .board
                    .legal_moves()
                    .into_iter()
                    .find(|lm| lm.uci == c.move_uci)
                    .map(|lm| self.board.san_of(&lm))
                    .unwrap_or_else(|| c.move_uci.clone());
                (c.score, best_san)
            })
        } else {
            None
        };
        let mover = self.board.turn();
        if !self.play_recorded(m, true) {
            return false;
        }
        if let Some((before, best_san)) = coach_before {
            self.pending_coach = Some(PendingCoach {
                before,
                mover,
                best_san,
                captured: captured_kind,
                gives_check: self.board.is_check(),
            });
        }
        crate::log::add(&format!(
            "move {} fen={}",
            self.history.last().cloned().unwrap_or_default(),
            self.board.to_fen()
        ));
        self.candidates.clear();
        self.search_depth = 0;
        self.hint_move = None;
        self.hint_pending = false;
        self.after_position_change();
        true
    }

    /// Compose the coach message from the pending pre-move snapshot
    /// and the best score of the position after the move (PLAN §7.2).
    fn finish_coach_from_candidates(&mut self, after_candidates: &[Candidate]) {
        let Some(p) = self.pending_coach.take() else {
            return;
        };
        let after = after_candidates.first().map(|c| c.score).or_else(|| {
            if self.board.is_checkmate() {
                Some(Score::Mate(if p.mover == Color::White { 1 } else { -1 }))
            } else {
                None
            }
        });
        let Some(after) = after else { return };
        let loss = crate::analysis::cp_loss(p.before, after, p.mover);
        let class = crate::analysis::classify(loss);
        let loss_text = if loss == 0 {
            "0.00".to_string()
        } else {
            format!("-{:.2}", loss as f64 / 100.0)
        };
        let mut msg = match class {
            crate::analysis::MoveClass::Best | crate::analysis::MoveClass::Good => {
                self.tr(class.l10n_key(), &[])
            }
            _ => self.tr(class.l10n_key(), &[&loss_text, &p.best_san]),
        };
        if let Some(kind) = p.captured {
            let piece_name = self.tr(piece_l10n_key(kind), &[]);
            msg.push_str(&format!(" {}", self.tr("coach.capture", &[&piece_name])));
        }
        if p.gives_check {
            msg.push_str(&format!(" {}", self.tr("coach.check_fact", &[])));
        }
        crate::log::add(&format!("coach loss={loss} class={class:?}: {msg}"));
        self.coach_message = Some(msg);
    }

    // Test-only helper since the Best moves panel (its last caller)
    // was removed; keep the release build warning-free.
    #[cfg(test)]
    fn try_move_uci(&mut self, uci: &str) -> bool {
        let Some(m) = self.board.legal_moves().into_iter().find(|m| m.uci == uci) else {
            return false;
        };
        self.apply_user_move(m)
    }

    fn apply_engine_uci(&mut self, uci: &str) {
        if uci.is_empty() {
            return;
        }
        if let Some(m) = self.board.legal_moves().into_iter().find(|m| m.uci == uci) {
            self.play_recorded(m, true);
        }
    }

    fn undo(&mut self) {
        if self.mode == Mode::EngineMatch {
            return;
        }
        self.cancel_searches();
        let max_pops = if self.mode == Mode::VsEngine { 2 } else { 1 };
        for _ in 0..max_pops {
            let Some(fen) = self.fen_stack.pop() else { break };
            if let Ok(b) = Board::from_fen(&fen) {
                self.board = b;
            }
            self.history.pop();
            self.san_history.pop();
            self.last_move = None;
            if self.mode == Mode::VsEngine && self.board.turn() == self.player_color {
                break;
            }
        }
        self.selected = None;
        self.targets.clear();
        self.candidates.clear();
        self.search_depth = 0;
        self.hint_move = None;
        self.coach_message = None;
        self.refresh_local_analysis();
        self.after_position_change();
    }

    /// Pointer pressed on `sq`: select on press (immediate feedback for
    /// mouse, trackpad tap and drag alike), or move if `sq` is a legal
    /// destination of the current selection (click→click second press).
    fn handle_board_press(&mut self, sq: Square) {
        if self.pending_promotion.is_some() || !self.can_user_move() {
            return;
        }
        if let Some(sel) = self.selected {
            let dest: Vec<Move> = self
                .targets
                .iter()
                .filter(|m| m.from == sel && m.to == sq)
                .cloned()
                .collect();
            if dest.len() > 1 {
                self.pending_promotion = Some(dest);
                return;
            }
            if let Some(m) = dest.into_iter().next() {
                let _ = self.apply_user_move(m);
                return;
            }
        }
        match self.board.piece_at(sq) {
            Some((color, _)) if color == self.board.turn() => {
                self.selected = Some(sq);
                self.targets = self.board.legal_from(sq);
            }
            _ => {
                self.selected = None;
                self.targets.clear();
            }
        }
    }

    /// Pointer released on `sq`: completes a drag (press on a piece,
    /// release on its destination). A release on the press square is a
    /// plain click, keeping the click→click selection alive.
    fn handle_board_release(&mut self, sq: Square) {
        let Some(from) = self.press_square.take() else {
            return;
        };
        if self.pending_promotion.is_some() || sq == from || !self.can_user_move() {
            return;
        }
        if self.selected == Some(from) {
            let dest: Vec<Move> = self
                .targets
                .iter()
                .filter(|m| m.from == from && m.to == sq)
                .cloned()
                .collect();
            if dest.len() > 1 {
                self.pending_promotion = Some(dest);
            } else if let Some(m) = dest.into_iter().next() {
                let _ = self.apply_user_move(m);
            }
        }
    }

    /// Current best candidate for the Thinking panel: the live search
    /// ranking in human modes, the latest match-progress ranking
    /// (mover or evaluator phase) during engine-vs-engine play.
    fn thinking_best(&self) -> Option<&Candidate> {
        if self.mode == Mode::EngineMatch {
            self.match_candidates.first()
        } else {
            self.candidates.first()
        }
    }

    /// Any engine work in flight (opponent/analysis search, or a
    /// running engine-vs-engine match whose thread searches between
    /// move events): drives the thinking feedback everywhere.
    fn thinking_active(&self) -> bool {
        self.opponent_pending || self.analysis_pending || self.match_running
    }

    fn can_hint(&self) -> bool {
        !self.is_game_over()
            && self.mode != Mode::EngineMatch
            && !self.opponent_pending
            && (self.mode != Mode::VsEngine || self.board.turn() == self.player_color)
    }

    fn request_hint(&mut self) {
        if !self.can_hint() {
            return;
        }
        self.hint_pending = true;
        self.send_analysis(true);
    }

    /// Open the (single) error dialog with reason + solution hint.
    /// Every user-facing error goes through here — a status-bar line
    /// alone is not an error report.
    fn show_error(&mut self, title: String, message: String, hint: String, action: ErrorAction) {
        crate::log::add(&format!("error dialog: {title}: {message}"));
        self.error_dialog = Some(AppError { title, message, hint, action });
    }

    fn start_match(&mut self) {
        self.cancel_searches();
        self.match_counter += 1;
        let match_id = self.match_counter;
        self.match_records.clear();
        self.match_running = true;
        self.match_paused = false;
        self.match_current = 0;
        self.match_total = self.match_games;
        self.engine_status.clear();
        self.reset_board();
        let budget = if self.match_budget_time {
            crate::r#match::MatchBudget::FixedTimeMs(self.match_time_ms)
        } else {
            crate::r#match::MatchBudget::FixedDepth(self.match_depth)
        };
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(1);
        self.match_seed = seed;
        self.match_white_id = static_engine_id(&self.settings.match_white.clone());
        self.match_black_id = static_engine_id(&self.settings.match_black.clone());
        let eval_engine = std::sync::Arc::new(std::sync::Mutex::new(static_engine_id(
            &self.settings.analysis_engine.clone(),
        )));
        self.match_eval_engine = Some(eval_engine.clone());
        let pause = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.match_pause = Some(pause.clone());
        let req = crate::r#match::MatchRequest {
            match_id,
            engine_a: self.match_white_id,
            engine_b: self.match_black_id,
            games: self.match_games,
            start_fen: self.board.to_fen(),
            budget,
            max_plies: self.match_max_plies,
            seed,
            delay_ms: self.match_delay_ms,
            pause,
            eval_engine: Some(eval_engine),
        };
        crate::log::add(&format!(
            "match start {} vs {} games={} budget={}",
            req.engine_a,
            req.engine_b,
            req.games,
            req.budget.label()
        ));
        let _ = self.engine_tx.send(EngineCmd::StartMatch(req));
    }

    /// Freeze the match runner between moves (a search already running
    /// finishes its current move first).
    fn pause_match(&mut self) {
        if let Some(pause) = &self.match_pause {
            pause.store(true, Ordering::Relaxed);
        }
        self.match_paused = true;
        crate::log::add("match paused by user");
    }

    fn resume_match(&mut self) {
        if let Some(pause) = &self.match_pause {
            pause.store(false, Ordering::Relaxed);
        }
        self.match_paused = false;
        crate::log::add("match resumed by user");
    }

    fn stop_match(&mut self) {
        crate::log::add("match stopped by user");
        self.cancel.store(true, Ordering::Relaxed);
        if let Some(pause) = &self.match_pause {
            pause.store(false, Ordering::Relaxed);
        }
        self.match_counter += 1;
        self.match_running = false;
        self.match_paused = false;
        self.thinking_started = None;
    }

    /// White's share (0..1) for the evaluation bar: the leading
    /// candidate's score in human modes; in match mode the last move's
    /// search score reported by the runner (match searches do not feed
    /// `candidates`). No score yet -> even (0.5).
    fn eval_white_share(&self) -> f32 {
        let score = self
            .candidates
            .first()
            .map(|c| c.score)
            .or_else(|| {
                if self.mode == Mode::EngineMatch {
                    self.match_eval
                } else {
                    None
                }
            });
        match score {
            Some(s) => {
                let cp = (s.white_value() as f32).clamp(-1200.0, 1200.0);
                1.0 / (1.0 + (-cp / 500.0).exp())
            }
            None => 0.5,
        }
    }

    /// Yellow thinking arrow (owner request 2026-12-14): the
    /// thinking engine's rank-1 candidate for the shown position
    /// (opponent live progress in human modes, else the latest
    /// analysis ranking — running or just finished, so fast
    /// searches like castling decisions don't blink it out —
    /// else the latest match-progress ranking), drawn under the
    /// green arrow so both show together. Gated by the Visual
    /// hints toggle; the candidate must be legal now.
    fn thinking_arrow_move(&self) -> Option<(Square, Square)> {
        if !self.settings.show_hints {
            return None;
        }
        let uci: &str = if self.mode == Mode::EngineMatch {
            if !self.match_running || self.thinking_started.is_none() {
                return None;
            }
            self.match_candidates.first()?.move_uci.as_str()
        } else if self.opponent_pending {
            self.opp_live_best.as_deref()?
        } else {
            self.candidates.first()?.move_uci.as_str()
        };
        let found = self
            .board
            .legal_moves()
            .into_iter()
            .find(|m| m.uci == uci)
            .map(|m| (m.from, m.to));
        match found {
            Some(sq) => Some(sq),
            None if self.mode != Mode::EngineMatch && !self.opponent_pending => {
                self.opp_last_arrow
            }
            None => None,
        }
    }

    /// Arrow to draw on the board: the Hint move when present; during
    /// engine-vs-engine matches the last played move, so the game can be
    /// followed ply by ply. Gated by the Visual hints toggle.
    fn arrow_move(&self) -> Option<(Square, Square)> {
        if !self.settings.show_hints {
            return None;
        }
        if let Some(uci) = &self.hint_move {
            if let Some(m) = self.board.legal_moves().into_iter().find(|m| &m.uci == uci) {
                return Some((m.from, m.to));
            }
        }
        if self.mode == Mode::EngineMatch {
            self.last_move
        } else {
            None
        }
    }

    /// [(label key, engine name); 2] for the current match game, ordered
    /// top-to-bottom as the pieces sit on the board: the top side's
    /// label first, so the writings flip together with the board.
    /// `None` outside match mode or before any match has started.
    fn match_color_labels(&self) -> Option<[(&'static str, String); 2]> {
        if self.mode != Mode::EngineMatch || self.match_total == 0 {
            return None;
        }
        let white = ("app.white", engine_name(self.match_white_id));
        let black = ("app.black", engine_name(self.match_black_id));
        Some(if self.settings.flipped { [white, black] } else { [black, white] })
    }

    /// [(side color, player name); 2] ordered top-to-bottom as the
    /// pieces sit on the board (following Flip): the engine name for an
    /// engine-driven side, the localized "Human" for a human-driven
    /// one (both sides in Analysis/Two players). In matches: the
    /// current game's assignment, or the selected pair before game 1.
    fn board_side_labels(&self) -> [(Color, String); 2] {
        let name_for = |color: Color| -> String {
            match self.mode {
                Mode::EngineMatch => {
                    if self.match_total > 0 {
                        engine_name(if color == Color::White {
                            self.match_white_id
                        } else {
                            self.match_black_id
                        })
                    } else if color == Color::White {
                        engine_name(&self.settings.match_white)
                    } else {
                        engine_name(&self.settings.match_black)
                    }
                }
                Mode::VsEngine => {
                    if color == self.player_color {
                        self.tr("app.human", &[])
                    } else {
                        engine_name(&self.settings.opponent_engine)
                    }
                }
                Mode::Analysis | Mode::TwoPlayers => self.tr("app.human", &[]),
            }
        };
        let top = if self.settings.flipped {
            Color::White
        } else {
            Color::Black
        };
        let bottom = top.opposite();
        [(top, name_for(top)), (bottom, name_for(bottom))]
    }

    /// Cumulative-points chart under the match standings: one line per
    /// engine over game numbers (origin = before game 1), updated live
    /// as games complete and final at match end. Hand-drawn with the
    /// painter — no plotting crate.
    fn draw_score_chart(&self, ui: &mut egui::Ui, series: &crate::r#match::ScoreSeries) {
        // n may be 0 at match start: axes/grid/legend still render.
        let n = series.points_a.len();
        let (rect, _) = ui.allocate_exact_size(
            egui::Vec2::new(ui.available_width(), 120.0),
            egui::Sense::hover(),
        );
        let painter = ui.painter();
        let left = rect.min.x + 28.0;
        let right = rect.max.x - 8.0;
        let top = rect.min.y + 30.0;
        let bottom = rect.max.y - 18.0;
        let plot_w = (right - left).max(1.0);
        let plot_h = (bottom - top).max(1.0);
        let max_pts = series
            .points_a
            .iter()
            .chain(series.points_b.iter())
            .cloned()
            .fold(1.0f64, f64::max)
            .ceil();
        let x_at = |k: usize| left + plot_w * k as f32 / n as f32;
        let y_at = |v: f64| bottom - plot_h * (v / max_pts) as f32;
        let small = egui::FontId::proportional(10.0);
        let axis = egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(140, 140, 140));

        // Horizontal gridlines at integer points with y labels.
        let mut gv = 0.0f64;
        while gv <= max_pts {
            let y = y_at(gv);
            painter.line_segment(
                [egui::Pos2::new(left, y), egui::Pos2::new(right, y)],
                egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(80, 80, 80)),
            );
            painter.text(
                egui::Pos2::new(left - 4.0, y),
                egui::Align2::RIGHT_CENTER,
                format!("{gv:.0}"),
                small.clone(),
                egui::Color32::GRAY,
            );
            gv += 1.0;
        }
        painter.line_segment(
            [egui::Pos2::new(left, top), egui::Pos2::new(left, bottom)],
            axis,
        );
        painter.line_segment(
            [egui::Pos2::new(left, bottom), egui::Pos2::new(right, bottom)],
            axis,
        );

        // Series lines + per-game dots.
        let colors = [
            egui::Color32::from_rgb(235, 235, 235),
            egui::Color32::from_rgb(240, 170, 60),
        ];
        let trails: [&Vec<f64>; 2] = [&series.points_a, &series.points_b];
        for (idx, pts) in trails.iter().enumerate() {
            let color = colors[idx];
            let mut prev = egui::Pos2::new(x_at(0), y_at(0.0));
            for (i, &v) in pts.iter().enumerate() {
                let p = egui::Pos2::new(x_at(i + 1), y_at(v));
                painter.line_segment([prev, p], egui::Stroke::new(2.0_f32, color));
                painter.circle_filled(p, 3.0, color);
                prev = p;
            }
        }

        // Legend with final totals, stacked top-left inside the plot.
        let names = [engine_name(series.engine_a), engine_name(series.engine_b)];
        let finals = [
            *series.points_a.last().unwrap_or(&0.0),
            *series.points_b.last().unwrap_or(&0.0),
        ];
        for (idx, name) in names.iter().enumerate() {
            painter.text(
                egui::Pos2::new(left + 6.0, rect.min.y + 8.0 + idx as f32 * 12.0),
                egui::Align2::LEFT_CENTER,
                format!("{} {}", name, fmt_half(finals[idx])),
                small.clone(),
                colors[idx],
            );
        }

        // X labels: game numbers along the bottom.
        let stride = if n > 16 { 2 } else { 1 };
        let mut g = 1usize;
        while g <= n {
            if g % stride == 1 || g == n {
                painter.text(
                    egui::Pos2::new(x_at(g), bottom + 8.0),
                    egui::Align2::CENTER_CENTER,
                    g.to_string(),
                    small.clone(),
                    egui::Color32::GRAY,
                );
            }
            g += 1;
        }
    }

    /// "{score} · Depth {n}" for the pinned score line at the top of the
    /// side panel (always visible, outside the panel scroll area).
    fn score_label_text(&self) -> Option<String> {
        self.candidates.first().map(|best| {
            format!(
                "{} · {} {}",
                best.score.format(),
                self.tr("app.depth_label", &[]),
                self.search_depth
            )
        })
    }

    /// Cumulative score series for the pinned chart under the eval
    /// score: match mode only, once at least one game has finished.
    fn pinned_score_chart(&self) -> Option<crate::r#match::ScoreSeries> {
        if self.mode != Mode::EngineMatch || self.match_total == 0 {
            return None;
        }
        // From match start (before game 1 finishes) show the empty
        // chart frame; it fills in as games complete.
        Some(crate::r#match::score_series(&self.match_records).unwrap_or_else(|| {
            crate::r#match::ScoreSeries {
                engine_a: self.match_white_id,
                points_a: Vec::new(),
                engine_b: self.match_black_id,
                points_b: Vec::new(),
            }
        }))
    }

    /// Depth part of the thinking line: the localized opening-book
    /// label while book plies play (never a bare "Depth 0"), else
    /// "<=max" before the first completed depth, "cur/max" during a
    /// search, or "…" under a time budget with nothing completed yet.
    fn thinking_depth_text(&self) -> String {
        if self.book_active {
            return self.tr("app.opening_book", &[]);
        }
        if self.search_depth == 0 && self.thinking_max_depth > 0 {
            // Match searches report no per-depth progress.
            format!("<={}", self.thinking_max_depth)
        } else if self.thinking_max_depth > 0 {
            format!("{}/{}", self.search_depth, self.thinking_max_depth)
        } else if self.search_depth == 0 {
            "…".to_string()
        } else {
            self.search_depth.to_string()
        }
    }

    /// Live centipawn evaluation trace (White perspective, green)
    /// for the current match game, under the cumulative points
    /// chart, with the material balance (red, same scale) traced
    /// point-aligned beside it. The y-axis is symmetric around 0
    /// and rescales to the combined range (min 100 cp, clamped at
    /// 1500 cp); mate scores saturate at the clamp. The x-axis
    /// carries numbered ticks (1-based points, nice steps) with
    /// faint gridlines. Empty trace (book only / no searched move
    /// yet) still renders the axes.
    fn draw_eval_chart(&self, ui: &mut egui::Ui, trace: &[i32], material: &[i32]) {
        let (rect, _) = ui.allocate_exact_size(
            egui::Vec2::new(ui.available_width(), 70.0),
            egui::Sense::hover(),
        );
        let painter = ui.painter();
        painter.rect_filled(rect, 0.0, egui::Color32::from_rgb(25, 25, 25));
        let left = rect.min.x + 36.0;
        let right = rect.max.x - 8.0;
        let top = rect.min.y + 4.0;
        let bottom = rect.max.y - 14.0;
        let plot_w = (right - left).max(1.0);
        let plot_h = (bottom - top).max(1.0);
        // One shared scale for evaluation + material (Slint parity).
        let peak = trace
            .iter()
            .chain(material.iter())
            .map(|v| v.abs())
            .max()
            .unwrap_or(100)
            .max(100);
        let max_abs = ((peak + 99) / 100 * 100).min(1500);
        let y_at = |v: i32| {
            let v = v.clamp(-max_abs, max_abs);
            bottom - plot_h * ((v as f32 / max_abs as f32) * 0.5 + 0.5)
        };
        let small = egui::FontId::proportional(10.0);
        let zero_y = y_at(0);
        for (label, y) in [
            (format!("+{max_abs}"), y_at(max_abs)),
            ("0".to_string(), zero_y),
            (format!("-{max_abs}"), y_at(-max_abs)),
        ] {
            painter.text(
                egui::Pos2::new(left - 4.0, y),
                egui::Align2::RIGHT_CENTER,
                label,
                small.clone(),
                egui::Color32::GRAY,
            );
        }
        let axis = egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(140, 140, 140));
        let faint = egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(80, 80, 80));
        painter.line_segment(
            [egui::Pos2::new(left, zero_y), egui::Pos2::new(right, zero_y)],
            axis,
        );
        painter.line_segment(
            [egui::Pos2::new(left, top), egui::Pos2::new(left, bottom)],
            faint,
        );
        painter.line_segment(
            [egui::Pos2::new(left, bottom), egui::Pos2::new(right, bottom)],
            faint,
        );
        if !trace.is_empty() {
            let green = egui::Color32::from_rgb(40, 180, 80);
            let red = egui::Color32::from_rgb(224, 72, 62);
            let x_at = |i: usize| {
                if trace.len() == 1 {
                    left
                } else {
                    left + plot_w * i as f32 / (trace.len() - 1) as f32
                }
            };
            // Horizontal ticks (1-based point numbers at a nice
            // step, first/last always) with faint gridlines.
            let span = trace.len() - 1;
            let step = [1usize, 2, 5, 10, 20, 25, 50, 100, 200, 500]
                .into_iter()
                .find(|s| span / s <= 8)
                .unwrap_or(500);
            let mut ticks: Vec<usize> = (0..=span).step_by(step).collect();
            if ticks.last() != Some(&span) {
                ticks.push(span);
            }
            for &i in &ticks {
                painter.line_segment(
                    [
                        egui::Pos2::new(x_at(i), top),
                        egui::Pos2::new(x_at(i), bottom),
                    ],
                    faint,
                );
                painter.text(
                    egui::Pos2::new(x_at(i), bottom + 7.0),
                    egui::Align2::CENTER_CENTER,
                    (i + 1).to_string(),
                    small.clone(),
                    egui::Color32::GRAY,
                );
            }
            // Material balance (red), point-aligned with the eval
            // trace (zipped: the two lengths never diverge).
            if let Some((&m0, _)) = material.iter().zip(trace.iter()).next() {
                let mut mprev = egui::Pos2::new(x_at(0), y_at(m0));
                painter.circle_filled(mprev, 2.5_f32, red);
                for (i, &v) in material.iter().enumerate().skip(1).take(trace.len() - 1) {
                    let p = egui::Pos2::new(x_at(i), y_at(v));
                    painter.line_segment([mprev, p], egui::Stroke::new(2.0_f32, red));
                    painter.circle_filled(p, 2.5_f32, red);
                    mprev = p;
                }
                painter.text(
                    egui::Pos2::new(right, top + 2.0),
                    egui::Align2::RIGHT_TOP,
                    format!(
                        "{} {:+.1}",
                        self.tr("app.material", &[]),
                        material.last().copied().unwrap_or(0) as f64 / 100.0
                    ),
                    small.clone(),
                    red,
                );
            }
            let mut prev = egui::Pos2::new(x_at(0), y_at(trace[0]));
            painter.circle_filled(prev, 2.5_f32, green);
            for (i, &v) in trace.iter().enumerate().skip(1) {
                let p = egui::Pos2::new(x_at(i), y_at(v));
                painter.line_segment([prev, p], egui::Stroke::new(2.0_f32, green));
                painter.circle_filled(p, 2.5_f32, green);
                prev = p;
            }
        }
    }

    /// The single designated evaluation engine for displayed scores in
    /// human modes: always the analysis engine.
    fn is_eval_engine(&self, engine_id: EngineId) -> bool {
        engine_id == static_engine_id(&self.settings.analysis_engine.clone())
    }

    /// Persist a changed analysis/evaluation engine and refresh the
    /// displayed evaluation source (match: point the runner's shared
    /// evaluator at the selection and reset the trace; human modes:
    /// re-run the position-change searches).
    fn on_eval_engine_changed(&mut self) {
        self.save_settings();
        if self.mode == Mode::EngineMatch {
            if let Some(shared) = &self.match_eval_engine {
                *shared.lock().unwrap_or_else(|e| e.into_inner()) =
                    static_engine_id(&self.settings.analysis_engine.clone());
            }
            self.match_eval = None;
            self.eval_trace.clear();
            self.material_trace.clear();
        } else {
            self.after_position_change();
        }
    }

    fn poll_events(&mut self) {
        loop {
            match self.engine_rx.try_recv() {
                Ok(ev) => self.on_engine_event(ev),
                Err(_) => break,
            }
        }
    }

    fn on_engine_event(&mut self, ev: EngineEvent) {
        match ev {
            EngineEvent::Info { request_id, depth, nodes, engine_id, candidates } => {
                if request_id == self.last_analysis_id || request_id == self.last_opponent_id {
                    self.thinking_engine = Some(engine_id);
                    self.thinking_nodes = nodes;
                    // Yellow thinking-arrow source: the opponent's
                    // live rank-1 move (display only; the displayed
                    // evaluation below still follows only the eval
                    // engine).
                    if request_id == self.last_opponent_id {
                        if let Some(best) = candidates.first() {
                            self.opp_live_best = Some(best.move_uci.clone());
                        }
                    }
                    // Displayed evaluation comes only from the designated
                    // eval engine, never from the opponent's search.
                    if self.is_eval_engine(engine_id) {
                        self.candidates = candidates;
                        self.search_depth = depth;
                    }
                }
                if self.hint_pending && request_id == self.last_analysis_id {
                    self.hint_move = self
                        .candidates
                        .first()
                        .map(|c| c.move_uci.clone());
                }
            }
            EngineEvent::Done { request_id, depth, nodes, engine_id, candidates, chosen_uci } => {
                if request_id == self.last_analysis_id || request_id == self.last_opponent_id {
                    self.thinking_engine = Some(engine_id);
                    self.thinking_nodes = nodes;
                }
                if request_id == self.last_opponent_id && self.opponent_pending {
                    self.opponent_pending = false;
                    // Coach scores the move from this search, but the
                    // displayed evaluation only follows the eval engine.
                    let after_cands = candidates.clone();
                    if self.is_eval_engine(engine_id) {
                        self.candidates = candidates;
                        self.search_depth = depth;
                    }
                    crate::log::add(&format!(
                        "engine {} chose {} depth {} score {} fen={}",
                        self.settings.opponent_engine,
                        chosen_uci,
                        depth,
                        after_cands
                            .first()
                            .map(|c| c.score.format())
                            .unwrap_or_default(),
                        self.board.to_fen(),
                    ));
                    self.finish_coach_from_candidates(&after_cands);
                    if self.mode == Mode::VsEngine {
                        self.opp_last_arrow = self
                            .board
                            .legal_moves()
                            .into_iter()
                            .find(|m| m.uci == chosen_uci)
                            .map(|m| (m.from, m.to));
                        self.apply_engine_uci(&chosen_uci);
                    }
                    if !self.is_game_over() && self.settings.analysis_on {
                        self.send_analysis(false);
                    }
                } else if request_id == self.last_analysis_id && self.analysis_pending {
                    self.analysis_pending = false;
                    let after_cands = candidates.clone();
                    if self.is_eval_engine(engine_id) {
                        self.candidates = candidates;
                        self.search_depth = depth;
                    }
                    crate::log::add(&format!(
                        "analysis {} depth {} best {} score {}",
                        self.settings.analysis_engine,
                        depth,
                        after_cands
                            .first()
                            .map(|c| c.move_uci.as_str())
                            .unwrap_or("-"),
                        after_cands
                            .first()
                            .map(|c| c.score.format())
                            .unwrap_or_default(),
                    ));
                    self.finish_coach_from_candidates(&after_cands);
                    if self.hint_pending {
                        self.hint_move =
                            self.candidates.first().map(|c| c.move_uci.clone());
                        self.hint_pending = false;
                    }
                }
                if !self.opponent_pending && !self.analysis_pending {
                    self.thinking_started = None;
                }
            }
            EngineEvent::EngineFault { engine_id, move_uci, reason, purpose } => {
                let who = engine_name(engine_id);
                let mv = if move_uci.is_empty() { "-".to_string() } else { move_uci.clone() };
                let msg = format!(
                    "{} — {}: {}",
                    self.tr("error.illegal_move_message", &[&who, &mv]),
                    reason,
                    self.board.to_fen()
                );
                crate::log::add(&format!("engine fault {engine_id}: {reason} move='{move_uci}'"));
                // Only an opponent fault forfeits the human's game; an
                // analysis fault is reported but play continues.
                let opponent_fault =
                    matches!(purpose, SearchPurpose::Opponent { .. });
                if opponent_fault {
                    self.forfeited = Some(msg.clone());
                }
                self.engine_status = msg.clone();
                self.show_error(
                    self.tr("error.illegal_move", &[]),
                    msg,
                    self.tr("error.illegal_hint", &[]),
                    if opponent_fault {
                        ErrorAction::ResetPosition
                    } else {
                        ErrorAction::Dismiss
                    },
                );
                self.analysis_pending = false;
                self.opponent_pending = false;
                self.hint_pending = false;
                self.thinking_started = None;
            }
            EngineEvent::Failed(msg) => {
                crate::log::add(&msg);
                self.match_running = false;
                self.engine_status = msg.clone();
                self.show_error(
                    self.tr("error.engine_failed", &[]),
                    msg,
                    self.tr("error.engine_hint", &[]),
                    ErrorAction::ResetPosition,
                );
                self.analysis_pending = false;
                self.opponent_pending = false;
                self.hint_pending = false;
                self.thinking_started = None;
            }
            EngineEvent::MatchSearchProgress { match_id, engine_id, depth, nodes, candidates } => {
                if match_id == self.match_counter {
                    // A ply can contain two searches (mover, then the
                    // designated evaluator); the elapsed timer belongs
                    // to the searching engine, so restart it when the
                    // engine changes instead of showing cumulative ply
                    // time (e.g. the evaluator reaching 4s on a 2s budget).
                    if self.thinking_started.is_none()
                        || self.thinking_engine != Some(engine_id)
                    {
                        self.thinking_started = Some(Instant::now());
                    }
                    self.search_depth = depth;
                    self.thinking_nodes = nodes;
                    self.thinking_engine = Some(engine_id);
                    self.match_candidates = candidates;
                }
            }
            EngineEvent::MatchGameStarted { match_id, game_index, white, black, fen } => {
                if match_id == self.match_counter {
                    self.match_current = game_index + 1;
                    if let Ok(b) = Board::from_fen(&fen) {
                        self.board = b;
                    }
                    self.history.clear();
                    self.san_history.clear();
                    self.game_start_fullmove = self.board.fullmove_number();
                    self.fen_stack.clear();
                    self.last_move = None;
                    self.selected = None;
                    self.targets.clear();
                    self.match_white_id = white;
                    self.match_black_id = black;
                    self.thinking_engine = Some(if self.board.turn() == Color::White {
                        white
                    } else {
                        black
                    });
                    self.thinking_nodes = 0;
                    self.search_depth = 0;
                    self.match_eval = None;
                    self.match_candidates.clear();
                    self.book_active = false;
                    self.eval_trace.clear();
                    self.material_trace.clear();
                    self.thinking_max_depth = if self.match_budget_time {
                        0
                    } else {
                        self.match_depth
                    };
                    self.thinking_started = Some(Instant::now());
                }
            }
            EngineEvent::MatchMove { match_id, game_index, ply, uci, engine_id, nodes, score, book } => {
                if match_id == self.match_counter {
                    if let Some(m) =
                        self.board.legal_moves().into_iter().find(|m| m.uci == uci)
                    {
                        self.play_recorded(m, false);
                    }
                    crate::log::add(&format!(
                        "match g{} ply{} {} {}",
                        game_index + 1,
                        ply,
                        engine_id,
                        uci
                    ));
                    self.thinking_engine = Some(if engine_id == self.match_white_id {
                        self.match_black_id
                    } else {
                        self.match_white_id
                    });
                    self.thinking_nodes = nodes;
                    self.book_active = book;
                    self.match_candidates.clear();
                    // Provisional (mover's) score: the board updates
                    // with the move; the designated-evaluator score
                    // and the trace point follow on MatchMoveEvaluated.
                    // Book plies carry Cp(0) and never evaluate.
                    self.match_eval = Some(score);
                    self.thinking_started = Some(Instant::now());
                }
            }
            EngineEvent::MatchMoveEvaluated { match_id, game_index, ply, score } => {
                if match_id == self.match_counter {
                    crate::log::add(&format!(
                        "match g{} ply{} evaluated {}",
                        game_index + 1,
                        ply,
                        score.format()
                    ));
                    self.match_eval = Some(score);
                    self.eval_trace
                        .push(score.white_value().clamp(-1500, 1500));
                    self.material_trace
                        .push(crate::analysis::material_info(&self.board).diff_cp);
                }
            }
            EngineEvent::MatchGameEnded { match_id, record, .. } => {
                if match_id == self.match_counter
                    && self
                        .match_records
                        .iter()
                        .all(|r| r.game_index != record.game_index)
                {
                    crate::log::add(&format!(
                        "match game {} {} vs {} = {} ({:?}) plies={}",
                        record.game_index,
                        record.white,
                        record.black,
                        record.result,
                        record.reason,
                        record.moves_uci.len()
                    ));
                    let fault = if record.reason == crate::r#match::EndReason::IllegalMove {
                        let who = record
                            .fault_engine
                            .map(engine_name)
                            .unwrap_or_default();
                        let mv = record.fault_move.clone().unwrap_or_default();
                        Some(self.tr("error.illegal_move_message", &[&who, &mv]))
                    } else {
                        None
                    };
                    self.match_records.push(record);
                    self.thinking_started = None;
                    if let Some(msg) = fault {
                        self.engine_status = msg.clone();
                        self.show_error(
                            self.tr("error.illegal_move", &[]),
                            msg,
                            self.tr("error.illegal_hint", &[]),
                            ErrorAction::Dismiss,
                        );
                    }
                }
            }
            EngineEvent::MatchEnded { match_id, games } => {
                if match_id == self.match_counter {
                    self.match_records = games;
                    self.match_running = false;
                    self.match_paused = false;
                    self.thinking_started = None;
                }
            }
        }
    }

    // — Native macOS menu bar via muda (NSMenu); egui bar is fallback. —

    #[cfg(target_os = "macos")]
    fn setup_native_menu_handler(&mut self, ctx: &egui::Context) {
        let (tx, rx) = std::sync::mpsc::channel::<muda::MenuEvent>();
        self.native_menu_rx = Some(rx);
        let repaint = ctx.clone();
        muda::MenuEvent::set_event_handler(Some(move |event| {
            let _ = tx.send(event);
            repaint.request_repaint();
        }));
    }

    #[cfg(not(target_os = "macos"))]
    fn setup_native_menu_handler(&mut self, _ctx: &egui::Context) {}

    #[cfg(target_os = "macos")]
    fn native_menu_signature(&self) -> String {
        format!(
            "{:?}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
            self.mode,
            self.settings.level,
            self.settings.analysis_on,
            self.settings.coach_on,
            self.settings.show_hints,
            self.lang,
            self.settings.language,
            self.settings.opponent_engine,
            self.settings.analysis_engine,
            self.settings.match_white,
            self.settings.theme,
            self.can_hint(),
        )
    }

    #[cfg(target_os = "macos")]
    fn rebuild_native_menu(&mut self) {
        use muda::accelerator::{Accelerator, Code, Modifiers};
        use muda::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};

        fn acc(key: Code) -> Option<Accelerator> {
            Some(Accelerator::new(Some(Modifiers::SUPER), key))
        }
        let menu = Menu::new();

        // Application menu (first menu on macOS).
        let app_menu = Submenu::new("SimpleChess", true);
        let _ = app_menu.append(&MenuItem::with_id(
            "help.about_app",
            self.tr("help.about", &[]),
            true,
            None,
        ));
        let _ = app_menu.append(&PredefinedMenuItem::separator());
        let _ = app_menu.append(&PredefinedMenuItem::services(None));
        let _ = app_menu.append(&PredefinedMenuItem::separator());
        let _ = app_menu.append(&PredefinedMenuItem::hide(None));
        let _ = app_menu.append(&PredefinedMenuItem::hide_others(None));
        let _ = app_menu.append(&PredefinedMenuItem::show_all(None));
        let _ = app_menu.append(&PredefinedMenuItem::separator());
        let _ = app_menu.append(&MenuItem::with_id(
            "file.exit_app",
            format!("{} SimpleChess", self.tr("file.exit", &[])),
            true,
            acc(Code::KeyQ),
        ));
        let _ = menu.append(&app_menu);

        // File
        let file = Submenu::new(self.tr("menu.file", &[]), true);
        let _ = file.append(&MenuItem::with_id(
            "file.new_white",
            self.tr("file.new_white", &[]),
            true,
            acc(Code::KeyN),
        ));
        let _ = file.append(&MenuItem::with_id(
            "file.new_black",
            self.tr("file.new_black", &[]),
            true,
            None,
        ));
        let _ = file.append(&MenuItem::with_id(
            "file.new_random",
            self.tr("file.new_random", &[]),
            true,
            None,
        ));
        let _ = file.append(&PredefinedMenuItem::separator());
        let _ = file.append(&MenuItem::with_id(
            "file.load_fen",
            self.tr("file.load_fen", &[]),
            true,
            acc(Code::KeyO),
        ));
        let _ = file.append(&MenuItem::with_id(
            "file.save_game",
            self.tr("menu.save_game", &[]),
            true,
            Some(Accelerator::new(
                Some(Modifiers::SUPER | Modifiers::SHIFT),
                Code::KeyS,
            )),
        ));
        let _ = file.append(&MenuItem::with_id(
            "file.load_game",
            self.tr("menu.load_game", &[]),
            true,
            None,
        ));
        let _ = file.append(&MenuItem::with_id(
            "file.copy_fen",
            self.tr("file.copy_fen", &[]),
            true,
            None,
        ));
        let _ = file.append(&MenuItem::with_id(
            "file.export_pgn",
            self.tr("file.export_pgn", &[]),
            true,
            acc(Code::KeyS),
        ));
        let _ = file.append(&PredefinedMenuItem::separator());
        let _ = file.append(&MenuItem::with_id(
            "file.exit",
            self.tr("file.exit", &[]),
            true,
            acc(Code::KeyQ),
        ));
        let _ = menu.append(&file);

        // Game
        let game = Submenu::new(self.tr("menu.game", &[]), true);
        let _ = game.append(&MenuItem::with_id(
            "game.hint",
            self.tr("app.hint", &[]),
            self.can_hint(),
            None,
        ));
        let _ = game.append(&MenuItem::with_id(
            "game.undo",
            self.tr("app.undo", &[]),
            true,
            acc(Code::KeyZ),
        ));
        let _ = game.append(&MenuItem::with_id(
            "game.flip",
            self.tr("app.flip", &[]),
            true,
            None,
        ));
        let _ = game.append(&PredefinedMenuItem::separator());
        let mode_sub = Submenu::new(self.tr("game.mode", &[]), true);
        for (i, (mode, key)) in [
            (Mode::VsEngine, "app.mode_vs"),
            (Mode::EngineMatch, "app.mode_match"),
            (Mode::Analysis, "app.mode_analysis"),
            (Mode::TwoPlayers, "app.mode_two"),
        ]
        .into_iter()
        .enumerate()
        {
            let _ = mode_sub.append(&CheckMenuItem::with_id(
                format!("mode.{i}"),
                self.tr(key, &[]),
                true,
                self.mode == mode,
                None,
            ));
        }
        let _ = game.append(&mode_sub);
        let diff_sub = Submenu::new(self.tr("app.difficulty", &[]), true);
        for lvl in 1..=5u8 {
            let key = format!("app.level{lvl}");
            let _ = diff_sub.append(&CheckMenuItem::with_id(
                format!("level.{lvl}"),
                self.tr(&key, &[]),
                true,
                self.settings.level == lvl,
                None,
            ));
        }
        let _ = game.append(&diff_sub);
        let opp_sub = Submenu::new(self.tr("app.opponent_engine", &[]), true);
        for info in engines::all_engines() {
            let _ = opp_sub.append(&CheckMenuItem::with_id(
                format!("opponent.{}", info.id),
                format!("{} — {}", engines::display_name(&info), info.author),
                true,
                self.settings.opponent_engine == info.id,
                None,
            ));
        }
        let _ = game.append(&opp_sub);
        let ana_sub = Submenu::new(self.tr("app.analysis_engine", &[]), true);
        for info in engines::all_engines() {
            let _ = ana_sub.append(&CheckMenuItem::with_id(
                format!("analysis.{}", info.id),
                format!("{} — {}", engines::display_name(&info), info.author),
                true,
                self.settings.analysis_engine == info.id,
                None,
            ));
        }
        let _ = game.append(&ana_sub);
        let _ = menu.append(&game);

        // View
        let view = Submenu::new(self.tr("menu.view", &[]), true);
        let _ = view.append(&CheckMenuItem::with_id(
            "view.auto_analysis",
            self.tr("view.auto_analysis", &[]),
            true,
            self.settings.analysis_on,
            None,
        ));
        let _ = view.append(&CheckMenuItem::with_id(
            "view.coach",
            self.tr("view.coach", &[]),
            true,
            self.settings.coach_on,
            None,
        ));
        let _ = view.append(&CheckMenuItem::with_id(
            "view.visual_hints",
            self.tr("view.visual_hints", &[]),
            true,
            self.settings.show_hints,
            None,
        ));
        let _ = view.append(&PredefinedMenuItem::separator());
        let lang_sub = Submenu::new(self.tr("app.language", &[]), true);
        let _ = lang_sub.append(&CheckMenuItem::with_id(
            "lang.auto",
            self.tr("app.system_default", &[]),
            true,
            self.settings.language == "auto",
            None,
        ));
        let _ = lang_sub.append(&PredefinedMenuItem::separator());
        for (code, name) in l10n::CODES.iter().zip(l10n::AUTONYMS.iter()) {
            let _ = lang_sub.append(&CheckMenuItem::with_id(
                format!("lang.{code}"),
                *name,
                true,
                self.settings.language == *code,
                None,
            ));
        }
        let _ = view.append(&lang_sub);
        let theme_sub = Submenu::new(self.tr("app.theme", &[]), true);
        for value in THEME_VALUES {
            let _ = theme_sub.append(&CheckMenuItem::with_id(
                format!("theme.{value}"),
                self.tr(theme_l10n_key(value), &[]),
                true,
                self.settings.theme == value,
                None,
            ));
        }
        let _ = view.append(&theme_sub);
        let _ = menu.append(&view);

        // Help
        let help = Submenu::new(self.tr("menu.help", &[]), true);
        let _ = help.append(&MenuItem::with_id(
            "help.about",
            self.tr("help.about", &[]),
            true,
            Some(Accelerator::new(None, Code::F1)),
        ));
        let _ = help.append(&PredefinedMenuItem::separator());
        let _ = help.append(&MenuItem::with_id(
            "help.show_log",
            self.tr("help.show_log", &[]),
            true,
            None,
        ));
        let _ = menu.append(&help);

        if let Some(old) = self.native_menu.take() {
            old.remove_for_nsapp();
        }
        menu.init_for_nsapp();
        self.native_menu = Some(menu);
        self.native_menu_sig_stored = self.native_menu_signature();
    }

    #[cfg(not(target_os = "macos"))]
    fn rebuild_native_menu(&mut self) {}

    #[cfg(target_os = "macos")]
    fn native_menu_active(&self) -> bool {
        self.native_menu.is_some()
    }

    #[cfg(not(target_os = "macos"))]
    fn native_menu_active(&self) -> bool {
        false
    }

    #[cfg(target_os = "macos")]
    fn handle_native_event(&mut self, id: &str, ctx: &egui::Context) {
        match id {
            "file.new_white" => self.new_game_as("white"),
            "file.new_black" => self.new_game_as("black"),
            "file.new_random" => self.new_game_as("random"),
            "file.load_fen" => self.fen_focus_pending = true,
            "file.save_game" | "file.load_game" => self.open_game_files(),
            "file.copy_fen" => ctx.copy_text(self.board.to_fen()),
            "file.export_pgn" => self.open_export(),
            "file.exit" | "file.exit_app" => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close)
            }
            "game.hint" => self.request_hint(),
            "game.undo" => {
                if !self.fen_focused {
                    self.undo();
                }
            }
            "game.flip" => {
                self.settings.flipped = !self.settings.flipped;
                self.save_settings();
            }
            "view.auto_analysis" => {
                self.settings.analysis_on = !self.settings.analysis_on;
                self.save_settings();
                if self.settings.analysis_on {
                    self.after_position_change();
                }
            }
            "view.coach" => {
                self.settings.coach_on = !self.settings.coach_on;
                self.save_settings();
            }
            "view.visual_hints" => {
                self.settings.show_hints = !self.settings.show_hints;
                self.save_settings();
            }
            "help.about" | "help.about_app" => self.show_about = true,
            "help.show_log" => self.show_log = true,
            "lang.auto" => self.set_language("auto"),
            _ => {
                if let Some(rest) = id.strip_prefix("mode.") {
                    match rest {
                        "0" => self.set_mode(Mode::VsEngine),
                        "1" => self.set_mode(Mode::EngineMatch),
                        "2" => self.set_mode(Mode::Analysis),
                        "3" => self.set_mode(Mode::TwoPlayers),
                        _ => {}
                    }
                } else if let Some(rest) = id.strip_prefix("level.") {
                    if let Ok(lvl) = rest.parse::<u8>() {
                        if (1..=5).contains(&lvl) {
                            self.settings.level = lvl;
                            self.save_settings();
                        }
                    }
                } else if let Some(rest) = id.strip_prefix("opponent.") {
                    if engines::all_engines().iter().any(|i| i.id == rest) {
                        self.settings.opponent_engine = static_engine_id(rest).to_string();
                        self.save_settings();
                    }
                } else if let Some(rest) = id.strip_prefix("analysis.") {
                    if engines::all_engines().iter().any(|i| i.id == rest) {
                        self.settings.analysis_engine = static_engine_id(rest).to_string();
                        self.on_eval_engine_changed();
                    }
                } else if let Some(rest) = id.strip_prefix("lang.") {
                    if l10n::CODES.contains(&rest) {
                        self.set_language(rest);
                    }
                } else if let Some(rest) = id.strip_prefix("theme.") {
                    self.set_theme(rest);
                }
            }
        }
    }

    #[cfg(target_os = "macos")]
    fn poll_native_menu_events(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.native_menu_rx else { return };
        let mut events = Vec::new();
        while let Ok(ev) = rx.try_recv() {
            events.push(ev);
        }
        for ev in events {
            self.handle_native_event(&ev.id.0, ctx);
            // AppKit toggles check items itself; force a rebuild so the
            // checkmarks re-sync with our state on the next frame.
            self.native_menu_sig_stored.clear();
        }
    }

    #[cfg(not(target_os = "macos"))]
    fn poll_native_menu_events(&mut self, _ctx: &egui::Context) {}

    // — Feedback port: state.json snapshot + stdin console. —

    fn state_signature(&self) -> String {
        state_signature_of(
            &self.board.to_fen(),
            self.mode,
            self.history.len(),
            self.candidates
                .first()
                .map(|c| c.move_uci.as_str())
                .unwrap_or(""),
            self.search_depth,
            self.opponent_pending || self.analysis_pending,
            self.selected,
            self.match_records.len(),
            self.match_running,
            &self.engine_status,
        )
    }

    fn snapshot_json(&self) -> String {
        let mode = match self.mode {
            Mode::VsEngine => "engine",
            Mode::EngineMatch => "match",
            Mode::Analysis => "analysis",
            Mode::TwoPlayers => "two",
        };
        let fen = self.board.to_fen();
        let turn = format!("{:?}", self.board.turn());
        let player_color = format!("{:?}", self.player_color);
        let status = self.status_text();
        let hanging: Vec<String> =
            self.hanging.iter().map(|h| h.square.to_uci()).collect();
        build_snapshot_json(&SnapshotData {
            mode,
            fen: &fen,
            turn: &turn,
            is_check: self.board.is_check(),
            is_checkmate: self.board.is_checkmate(),
            is_stalemate: self.board.is_stalemate(),
            is_draw: self.board.is_draw(),
            status_text: &status,
            history: &self.history,
            san_history: &self.san_history,
            last_move: self.last_move.map(|(f, t)| format!("{}-{}", f.to_uci(), t.to_uci())),
            selected: self.selected.map(|s| s.to_uci()),
            targets: &self.targets,
            hint_move: self.hint_move.as_deref(),
            search_depth: self.search_depth,
            opponent_pending: self.opponent_pending,
            analysis_pending: self.analysis_pending,
            player_color: &player_color,
            flipped: self.settings.flipped,
            candidates: &self.candidates,
            thinking_engine: self.thinking_engine,
            thinking_nodes: self.thinking_nodes,
            thinking_max_depth: self.thinking_max_depth,
            thinking_running: self.thinking_started.is_some(),
            thinking_best: self.thinking_best(),
            thinking_arrow: self
                .thinking_arrow_move()
                .map(|(f, t)| format!("{}-{}", f.to_uci(), t.to_uci())),
            coach_message: self.coach_message.as_deref(),
            hanging: &hanging,
            engine_status: &self.engine_status,
            level: self.settings.level,
            language: &self.settings.language,
            theme: &self.settings.theme,
            opponent_engine: &self.settings.opponent_engine,
            analysis_engine: &self.settings.analysis_engine,
            analysis_on: self.settings.analysis_on,
            coach_on: self.settings.coach_on,
            show_hints: self.settings.show_hints,
            match_white: &self.settings.match_white,
            match_black: &self.settings.match_black,
            match_running: self.match_running,
            match_current: self.match_current,
            match_total: self.match_total,
            records: &self.match_records,
        })
    }

    fn write_state_if_changed(&mut self) {
        // Throttle signature checks: at most 5 writes/sec is plenty
        // for a feedback snapshot (the FEN string is rebuilt here).
        if let Some(t) = self.last_snapshot_check {
            if t.elapsed() < std::time::Duration::from_millis(200) {
                return;
            }
        }
        self.last_snapshot_check = Some(Instant::now());
        let Some(path) = snapshot_path() else { return };
        let sig = self.state_signature();
        if sig == self.snapshot_sig_stored {
            return;
        }
        self.snapshot_sig_stored = sig;
        let json = self.snapshot_json();
        let _ = crate::settings::write_atomic(&path, &json);
    }

    fn poll_console(&mut self, ctx: &egui::Context) {
        use crate::feedback::ConsoleMsg;
        use std::io::Write;
        let mut msgs = Vec::new();
        if let Some(rx) = &self.console_rx {
            // Cap commands handled per frame: the queue drains over
            // following frames instead of blocking the UI on a flood.
            while msgs.len() < 16 {
                match rx.try_recv() {
                    Ok(msg) => msgs.push(msg),
                    Err(_) => break,
                }
            }
        }
        for msg in msgs {
            match msg {
                ConsoleMsg::Line(line) => {
                    let out = self.execute_console(&line, ctx);
                    print!("{out}");
                    let _ = std::io::stdout().flush();
                }
                ConsoleMsg::Request { line, reply } => {
                    let out = self.execute_console(&line, ctx);
                    let _ = reply.send(out);
                }
            }
        }
    }

    fn execute_console(&mut self, raw: &str, ctx: &egui::Context) -> String {
        let (out, quit) = execute_console_shared(self, raw);
        if quit {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        out
    }

    fn show_dialogs(&mut self, ctx: &egui::Context) {
        if self.show_game_files {
            let mut open = self.show_game_files;
            let saves = self.game_files_cache.clone();
            let title = self.tr("dialog.game_files", &[]);
            let name_label = self.tr("dialog.file_name", &[]);
            let save_label = self.tr("dialog.save", &[]);
            let close_label = self.tr("dialog.close", &[]);
            let load_label = self.tr("app.load_position", &[]);
            let delete_label = self.tr("dialog.delete", &[]);
            let none_label = self.tr("app.none", &[]);
            let mut do_save = false;
            let mut do_overwrite = false;
            let mut cancel_overwrite = false;
            let mut load_name: Option<String> = None;
            let mut delete_name: Option<String> = None;
            let mut close_clicked = false;
            let pending_overwrite = self.pending_overwrite.clone();
            let overwrite_prompt = pending_overwrite
                .as_ref()
                .map(|p| format!("{}: {p}", self.tr("dialog.overwrite", &[])))
                .unwrap_or_default();
            let overwrite_label = self.tr("dialog.overwrite_confirm", &[]);
            egui::Window::new(title)
                .open(&mut open)
                .default_width(520.0)
                .show(ctx, |ui| {
                    ui.label(&name_label);
                    ui.add(
                        egui::TextEdit::singleline(&mut self.game_file_name)
                            .desired_width(320.0),
                    );
                    if ui.button(&save_label).clicked() {
                        do_save = true;
                    }
                    if pending_overwrite.is_some() {
                        ui.label(&overwrite_prompt);
                        ui.horizontal(|ui| {
                            if ui.button(&overwrite_label).clicked() {
                                do_overwrite = true;
                            }
                            if ui.button(&close_label).clicked() {
                                cancel_overwrite = true;
                            }
                        });
                    }
                    ui.separator();
                    if saves.is_empty() {
                        ui.label(&none_label);
                    }
                    for (stem, date, plies) in &saves {
                        ui.horizontal(|ui| {
                            ui.label(format!("{stem} · {date} · {plies}"));
                            if ui.button(&load_label).clicked() {
                                load_name = Some(stem.clone());
                            }
                            if ui.button(&delete_label).clicked() {
                                delete_name = Some(stem.clone());
                            }
                        });
                    }
                    if ui.button(&close_label).clicked() {
                        close_clicked = true;
                    }
                });
            if cancel_overwrite {
                self.pending_overwrite = None;
            }
            let do_save_now = do_save || do_overwrite;
            if do_save_now {
                let name = self.game_file_name.clone();
                let sanitized = sanitize_game_name(&name);
                let exists = games_dir()
                    .map(|d| d.join(format!("{sanitized}.json")).exists())
                    .unwrap_or(false);
                if exists && !do_overwrite && self.pending_overwrite.as_deref() != Some(sanitized.as_str()) {
                    self.pending_overwrite = Some(sanitized);
                } else {
                    match self.save_named(&name) {
                        Ok(_) => {
                            self.pending_overwrite = None;
                            self.refresh_game_files();
                        }
                        Err(e) => {
                            self.show_error(
                                self.tr("error.save_failed", &[]),
                                e,
                                self.tr("error.save_io_hint", &[]),
                                ErrorAction::Dismiss,
                            );
                        }
                    }
                }
            }
            if let Some(name) = load_name {
                if self.load_named(&name).is_ok() {
                    self.show_game_files = false;
                }
            }
            if let Some(name) = delete_name {
                if let Some(dir) = games_dir() {
                    let path = dir.join(format!("{}.json", sanitize_game_name(&name)));
                    let _ = std::fs::remove_file(&path);
                    crate::log::add(&format!("deleted saved game {name}"));
                    self.refresh_game_files();
                }
            }
            if close_clicked || !open {
                self.show_game_files = false;
            }
        }
        if let Some(err) = self.error_dialog.clone() {
            let mut open = true;
            let mut clicked_action = false;
            let mut clicked_log = false;
            let mut close_clicked = false;
            let action_label = match err.action {
                ErrorAction::ResetPosition => Some(self.tr("app.new_game", &[])),
                ErrorAction::FocusFen => Some(self.tr("dialog.focus_fen", &[])),
                ErrorAction::Dismiss => None,
            };
            let close_label = self.tr("dialog.close", &[]);
            let log_label = self.tr("help.show_log", &[]);
            egui::Window::new(err.title.clone())
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.label(egui::RichText::new(&err.message).strong());
                    ui.label(
                        egui::RichText::new(&err.hint)
                            .italics()
                            .color(Color32::from_rgb(120, 120, 120)),
                    );
                    ui.separator();
                    ui.horizontal(|ui| {
                        if let Some(label) = &action_label {
                            if ui.button(label).clicked() {
                                clicked_action = true;
                            }
                        }
                        if err.action == ErrorAction::ResetPosition
                            && ui.button(&log_label).clicked()
                        {
                            clicked_log = true;
                        }
                        if ui.button(&close_label).clicked() {
                            close_clicked = true;
                        }
                    });
                });
            if clicked_action {
                match err.action {
                    ErrorAction::ResetPosition => {
                        self.error_dialog = None;
                        self.new_game();
                    }
                    ErrorAction::FocusFen => {
                        self.error_dialog = None;
                        self.fen_focus_pending = true;
                    }
                    ErrorAction::Dismiss => {
                        self.error_dialog = None;
                    }
                }
            } else if clicked_log {
                self.show_log = true;
            } else if close_clicked || !open {
                self.error_dialog = None;
            }
        }
        if self.show_about {
            let mut open = self.show_about;
            let mut text = format!("SimpleChess v{}\n\n", crate::version::DISPLAY);
            for info in engines::all_engines() {
                text.push_str(&format!(
                    "{} {} ({}) — {}\n",
                    engines::display_name(&info),
                    info.version,
                    info.author,
                    self.tr(info.description_key, &[])
                ));
            }
            text.push_str(&format!(
                "\nv{}\n\n{}",
                crate::version::FULL,
                self.tr("dialog.about_commands", &[])
            ));
            let close_label = self.tr("dialog.close", &[]);
            let mut close_clicked = false;
            egui::Window::new(self.tr("help.about", &[]))
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.label(text.clone());
                    if ui.button(&close_label).clicked() {
                        close_clicked = true;
                    }
                });
            if close_clicked {
                open = false;
            }
            self.show_about = open;
        }
        if self.show_log {
            let mut open = self.show_log;
            let text = self.log_text();
            let copy_label = self.tr("dialog.copy", &[]);
            let close_label = self.tr("dialog.close", &[]);
            let mut close_clicked = false;
            egui::Window::new(self.tr("help.show_log", &[]))
                .open(&mut open)
                .default_width(560.0)
                .show(ctx, |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(320.0)
                        .show(ui, |ui| {
                            ui.label(egui::RichText::new(&text).monospace());
                        });
                    ui.horizontal(|ui| {
                        if ui.button(&copy_label).clicked() {
                            ui.ctx().copy_text(text.clone());
                        }
                        if ui.button(&close_label).clicked() {
                            close_clicked = true;
                        }
                    });
                });
            if close_clicked {
                open = false;
            }
            self.show_log = open;
        }
        if self.show_export {
            let mut open = self.show_export;
            let text = self.export_text_cache.clone();
            let copy_label = self.tr("dialog.copy", &[]);
            let close_label = self.tr("dialog.close", &[]);
            let mut close_clicked = false;
            egui::Window::new(self.tr("file.export_pgn", &[]))
                .open(&mut open)
                .default_width(560.0)
                .show(ctx, |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(320.0)
                        .show(ui, |ui| {
                            ui.label(egui::RichText::new(&text).monospace());
                        });
                    ui.horizontal(|ui| {
                        if ui.button(&copy_label).clicked() {
                            ui.ctx().copy_text(text.clone());
                        }
                        if ui.button(&close_label).clicked() {
                            close_clicked = true;
                        }
                    });
                });
            if close_clicked {
                open = false;
            }
            self.show_export = open;
        }
    }

    fn ensure_textures(&mut self, ctx: &egui::Context) {
        for (color, kind) in pieces::ALL {
            if !self.textures.contains_key(&(color, kind)) {
                if let Some(rgba) = pieces::decode_rgba(color, kind) {
                    let (w, h) = rgba.dimensions();
                    let color_image = egui::ColorImage::from_rgba_unmultiplied(
                        [w as usize, h as usize],
                        rgba.as_raw(),
                    );
                    let tex = ctx.load_texture(
                        format!("piece-{color:?}-{kind:?}"),
                        color_image,
                        egui::TextureOptions::LINEAR,
                    );
                    self.textures.insert((color, kind), tex);
                }
            }
        }
    }
}

fn display_square(col: usize, row: usize, flipped: bool) -> Square {
    let file = if flipped { 7 - col } else { col } as u8;
    let rank = if flipped { row } else { 7 - row } as u8;
    Square::from_coords(file, rank)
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
    pub level: u8,
    pub language: &'a str,
    pub theme: &'a str,
    pub opponent_engine: &'a str,
    pub analysis_engine: &'a str,
    pub analysis_on: bool,
    pub coach_on: bool,
    pub show_hints: bool,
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
        "{{\n  \"timestamp_unix\": {},\n  \"version\": \"{}\",\n  \"mode\": \"{}\",\n  \"board_fen\": \"{}\",\n  \"turn\": \"{}\",\n  \"is_check\": {},\n  \"is_checkmate\": {},\n  \"is_stalemate\": {},\n  \"is_draw\": {},\n  \"status_text\": \"{}\",\n  \"history_uci\": [{}],\n  \"san_history\": [{}],\n  \"last_move\": {},\n  \"selected\": {},\n  \"legal_targets\": [{}],\n  \"hint_move\": {},\n  \"search_depth\": {},\n  \"opponent_pending\": {},\n  \"analysis_pending\": {},\n  \"player_color\": \"{}\",\n  \"flipped\": {},\n  \"candidates\": [{}],\n  \"thinking\": {{\"engine\": {}, \"nodes\": {}, \"max_depth\": {}, \"running\": {}, \"best_move\": {}, \"arrow\": {}, \"pv\": [{}]}},\n  \"coach_message\": {},\n  \"hanging\": [{}],\n  \"engine_status\": \"{}\",\n  \"settings\": {{\"level\": {}, \"language\": \"{}\", \"theme\": \"{}\", \"opponent_engine\": \"{}\", \"analysis_engine\": \"{}\", \"analysis_on\": {}, \"coach_on\": {}, \"show_hints\": {}, \"match_white\": \"{}\", \"match_black\": \"{}\"}},\n  \"match\": {{\"running\": {}, \"current\": {}, \"total\": {}, \"records\": [{}], \"standings\": [{}]}},\n  \"log_file\": {}\n}}\n",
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
        d.level,
        esc(d.language),
        esc(d.theme),
        esc(d.opponent_engine),
        esc(d.analysis_engine),
        d.analysis_on,
        d.coach_on,
        d.show_hints,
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
    fn console_start_match(&mut self);
    fn console_stop_match(&mut self);
    fn console_match_running(&self) -> bool;
    fn console_match_games(&self) -> u32;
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
            "commands: ping | state | fen | board | moves | eval | engines | settings | log [N] | new [white|black|random] | undo | hint | mode <vs|match|analysis|two> | load <FEN> | matchengines <white> <black> | startmatch | stopmatch | quit\n",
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
            "analysis" => host.console_set_mode(Mode::Analysis),
            "two" => host.console_set_mode(Mode::TwoPlayers),
            _ => out.push_str("usage: mode <vs|match|analysis|two>\n"),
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
        "startmatch" => {
            host.console_set_mode(Mode::EngineMatch);
            host.console_start_match();
            if host.console_match_running() {
                out.push_str(&format!(
                    "match started: {} vs {} games={}\n",
                    host.console_settings().match_white,
                    host.console_settings().match_black,
                    host.console_match_games()
                ));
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

impl ConsoleHost for App {
    fn console_snapshot_json(&self) -> String {
        self.snapshot_json()
    }
    fn console_board(&self) -> &Board {
        &self.board
    }
    fn console_history(&self) -> &[String] {
        &self.history
    }
    fn console_candidates(&self) -> &[Candidate] {
        &self.candidates
    }
    fn console_pending(&self) -> (bool, bool) {
        (self.opponent_pending, self.analysis_pending)
    }
    fn console_tr(&self, key: &str, args: &[&str]) -> String {
        self.tr(key, args)
    }
    fn console_settings(&self) -> &Settings {
        &self.settings
    }
    fn console_settings_mut(&mut self) -> &mut Settings {
        &mut self.settings
    }
    fn console_save_settings(&mut self) {
        self.save_settings()
    }
    fn console_new_game_as(&mut self, color: &str) {
        self.new_game_as(color)
    }
    fn console_new_game(&mut self) {
        self.new_game()
    }
    fn console_undo(&mut self) {
        self.undo()
    }
    fn console_request_hint(&mut self) {
        self.request_hint()
    }
    fn console_hint_move(&self) -> Option<String> {
        self.hint_move.clone()
    }
    fn console_set_mode(&mut self, mode: Mode) {
        self.set_mode(mode)
    }
    fn console_load(&mut self, fen: &str) {
        self.fen_input = fen.to_string();
        self.load_fen_from_input()
    }
    fn console_engine_status(&self) -> &str {
        &self.engine_status
    }
    fn console_start_match(&mut self) {
        self.start_match()
    }
    fn console_stop_match(&mut self) {
        self.stop_match()
    }
    fn console_match_running(&self) -> bool {
        self.match_running
    }
    fn console_match_games(&self) -> u32 {
        self.match_games
    }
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

fn piece_l10n_key(kind: PieceKind) -> &'static str {
    match kind {
        PieceKind::Pawn => "piece.pawn",
        PieceKind::Knight => "piece.knight",
        PieceKind::Bishop => "piece.bishop",
        PieceKind::Rook => "piece.rook",
        PieceKind::Queen => "piece.queen",
        PieceKind::King => "piece.queen",
    }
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
    pub(crate) level: u8,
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
            "{{\n  \"format_version\": 1,\n  \"saved_at_unix\": {saved_at_unix},\n  \"game_start_fen\": \"{}\",\n  \"history_uci\": [{}],\n  \"mode\": \"{}\",\n  \"player_color\": \"{}\",\n  \"player_current\": \"{}\",\n  \"level\": {},\n  \"flipped\": {},\n  \"opponent_engine\": \"{}\",\n  \"analysis_engine\": \"{}\",\n  \"match_white\": \"{}\",\n  \"match_black\": \"{}\"\n}}\n",
            json_escape(&self.game_start_fen),
            hist.join(", "),
            json_escape(&self.mode),
            json_escape(&self.player_color),
            json_escape(&self.player_current),
            self.level,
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
            level: crate::settings::get_int(text, "level").unwrap_or(3).clamp(1, 5) as u8,
            flipped: crate::settings::get_bool(text, "flipped").unwrap_or(false),
            opponent_engine: crate::settings::get_str(text, "opponent_engine")
                .unwrap_or_else(|| engines::DEFAULT_ENGINE.into()),
            analysis_engine: crate::settings::get_str(text, "analysis_engine")
                .unwrap_or_else(|| engines::DEFAULT_ENGINE.into()),
            match_white: crate::settings::get_str(text, "match_white").unwrap_or_else(|| "ember".into()),
            match_black: crate::settings::get_str(text, "match_black").unwrap_or_else(|| "random".into()),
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
fn thinking_depth_arg(depth: u32) -> String {
    if depth == 0 {
        "…".to_string()
    } else {
        depth.to_string()
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.apply_theme(ctx);
        self.poll_events();
        self.poll_native_menu_events(ctx);
        self.poll_console(ctx);
        #[cfg(target_os = "macos")]
        if self.native_menu_rx.is_some() {
            let sig = self.native_menu_signature();
            if sig != self.native_menu_sig_stored {
                self.rebuild_native_menu();
            }
        }
        if self.thinking_active() {
            ctx.set_cursor_icon(egui::CursorIcon::Progress);
        }
        // Menu shortcuts (AGENTS.md §Menus): platform primary modifier.
        if ctx.input(|i| i.key_pressed(egui::Key::F1)) {
            self.show_about = !self.show_about;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.show_about = false;
            self.show_log = false;
            self.show_export = false;
            self.show_game_files = false;
        }
        let cmd = |key: egui::Key| {
            ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, key))
        };
        let cmd_shift_s = ctx.input_mut(|i| {
            i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::S)
        });
        if cmd_shift_s {
            self.open_game_files();
        } else if cmd(egui::Key::N) {
            self.new_game_as("white");
        } else if cmd(egui::Key::O) {
            self.fen_focus_pending = true;
        } else if cmd(egui::Key::S) {
            self.open_export();
        } else if cmd(egui::Key::Q) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if !self.fen_focused && cmd(egui::Key::Z) {
            self.undo();
        }

        // Menu bar (AGENTS.md §Menus): native NSMenu on macOS (muda);
        // this in-window egui bar is the fallback on other platforms
        // or if the native menu could not be installed. The command
        // bar below mirrors the primary actions either way.
        if !self.native_menu_active() {
            egui::TopBottomPanel::top("menubar").show(ctx, |ui| {
            egui::menu::bar(ui, |ui| {
                ui.menu_button(self.tr("menu.file", &[]), |ui| {
                    if ui.button(self.tr("file.new_white", &[])).clicked() {
                        self.new_game_as("white");
                    }
                    if ui.button(self.tr("file.new_black", &[])).clicked() {
                        self.new_game_as("black");
                    }
                    if ui.button(self.tr("file.new_random", &[])).clicked() {
                        self.new_game_as("random");
                    }
                    ui.separator();
                    if ui.button(self.tr("file.load_fen", &[])).clicked() {
                        self.fen_focus_pending = true;
                    }
                    if ui.button(self.tr("menu.save_game", &[])).clicked() {
                        self.open_game_files();
                    }
                    if ui.button(self.tr("menu.load_game", &[])).clicked() {
                        self.open_game_files();
                    }
                    if ui.button(self.tr("file.copy_fen", &[])).clicked() {
                        let fen = self.board.to_fen();
                        ui.ctx().copy_text(fen);
                    }
                    if ui.button(self.tr("file.export_pgn", &[])).clicked() {
                        self.open_export();
                    }
                    ui.separator();
                    if ui.button(self.tr("file.exit", &[])).clicked() {
                        ui.ctx()
                            .send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
                let engines_before = (
                    self.settings.opponent_engine.clone(),
                    self.settings.analysis_engine.clone(),
                );
                ui.menu_button(self.tr("menu.game", &[]), |ui| {
                    if ui
                        .add_enabled(self.can_hint(), egui::Button::new(self.tr("app.hint", &[])))
                        .clicked()
                    {
                        self.request_hint();
                    }
                    if ui.button(self.tr("app.undo", &[])).clicked() {
                        self.undo();
                    }
                    if ui.button(self.tr("app.flip", &[])).clicked() {
                        self.settings.flipped = !self.settings.flipped;
                        self.save_settings();
                    }
                    ui.separator();
                    // Mode as direct round radio rows (owner request):
                    // no nested dropdown in the egui Game menu. The
                    // native macOS menu keeps its Mode submenu (muda
                    // has check items only, no radio item).
                    let mut mode = self.mode;
                    for (m, key) in [
                        (Mode::VsEngine, "app.mode_vs"),
                        (Mode::EngineMatch, "app.mode_match"),
                        (Mode::Analysis, "app.mode_analysis"),
                        (Mode::TwoPlayers, "app.mode_two"),
                    ] {
                        if ui.radio_value(&mut mode, m, self.tr(key, &[])).changed() {
                            self.set_mode(m);
                        }
                    }
                    ui.menu_button(self.tr("app.difficulty", &[]), |ui| {
                        for lvl in 1..=5u8 {
                            let key = format!("app.level{lvl}");
                            let mark = if self.settings.level == lvl { "✓ " } else { "" };
                            if ui.button(format!("{mark}{}", self.tr(&key, &[]))).clicked() {
                                self.settings.level = lvl;
                                self.save_settings();
                            }
                        }
                    });
                    ui.menu_button(self.tr("app.opponent_engine", &[]), |ui| {
                        for info in engines::all_engines() {
                            ui.selectable_value(
                                &mut self.settings.opponent_engine,
                                info.id.to_string(),
                                format!("{} — {}", engines::display_name(&info), info.author),
                            );
                        }
                    });
                    ui.menu_button(self.tr("app.analysis_engine", &[]), |ui| {
                        for info in engines::all_engines() {
                            ui.selectable_value(
                                &mut self.settings.analysis_engine,
                                info.id.to_string(),
                                format!("{} — {}", engines::display_name(&info), info.author),
                            );
                        }
                    });
                });
                if self.settings.analysis_engine != engines_before.1 {
                    self.on_eval_engine_changed();
                } else if self.settings.opponent_engine != engines_before.0 {
                    self.save_settings();
                }
                ui.menu_button(self.tr("menu.view", &[]), |ui| {
                    let mut analysis_on = self.settings.analysis_on;
                    if ui.checkbox(&mut analysis_on, self.tr("view.auto_analysis", &[])).changed() {
                        self.settings.analysis_on = analysis_on;
                        self.save_settings();
                        if analysis_on {
                            self.after_position_change();
                        }
                    }
                    let mut coach_on = self.settings.coach_on;
                    if ui.checkbox(&mut coach_on, self.tr("view.coach", &[])).changed() {
                        self.settings.coach_on = coach_on;
                        self.save_settings();
                    }
                    let mut show_hints = self.settings.show_hints;
                    if ui.checkbox(&mut show_hints, self.tr("view.visual_hints", &[])).changed() {
                        self.settings.show_hints = show_hints;
                        self.save_settings();
                    }
                    ui.separator();
                    ui.menu_button(self.tr("app.language", &[]), |ui| {
                        let mark = if self.settings.language == "auto" { "✓ " } else { "" };
                        if ui
                            .button(format!("{mark}{}", self.tr("app.system_default", &[])))
                            .clicked()
                        {
                            self.set_language("auto");
                        }
                        ui.separator();
                        for (code, name) in l10n::CODES.iter().zip(l10n::AUTONYMS.iter()) {
                            let mark = if self.lang == *code { "✓ " } else { "" };
                            if ui.button(format!("{mark}{name}")).clicked() {
                                self.set_language(code);
                            }
                        }
                    });
                    ui.menu_button(self.tr("app.theme", &[]), |ui| {
                        for value in THEME_VALUES {
                            let mark = if self.settings.theme == value { "✓ " } else { "" };
                            let label =
                                format!("{mark}{}", self.tr(theme_l10n_key(value), &[]));
                            if ui.button(label).clicked() {
                                self.set_theme(value);
                            }
                        }
                    });
                });
                ui.menu_button(self.tr("menu.help", &[]), |ui| {
                    if ui.button(self.tr("help.about", &[])).clicked() {
                        self.show_about = true;
                    }
                    ui.separator();
                    if ui.button(self.tr("help.show_log", &[])).clicked() {
                        self.show_log = true;
                    }
                });
            });
            });
        }

        egui::TopBottomPanel::top("command").show(ctx, |ui| {
            ui.horizontal(|ui| {
                let new_game_btn = egui::Button::new(
                    egui::RichText::new(self.tr("app.new_game", &[])).color(Color32::WHITE),
                )
                .fill(ACCENT);
                if ui.add(new_game_btn).clicked() {
                    self.new_game();
                }
                let undo_enabled = !self.fen_stack.is_empty() && self.mode != Mode::EngineMatch;
                if ui
                    .add_enabled(undo_enabled, egui::Button::new(self.tr("app.undo", &[])))
                    .clicked()
                {
                    self.undo();
                }
                let flipped = self.settings.flipped;
                if ui.button(self.tr("app.flip", &[])).clicked() {
                    self.settings.flipped = !flipped;
                    self.save_settings();
                }
                let hint_btn = if self.can_hint() {
                    egui::Button::new(
                        egui::RichText::new(self.tr("app.hint", &[])).color(Color32::WHITE),
                    )
                    .fill(ACCENT)
                } else {
                    egui::Button::new(self.tr("app.hint", &[]))
                };
                if ui.add_enabled(self.can_hint(), hint_btn).clicked() {
                    self.request_hint();
                }
                if self.thinking_active() {
                    ui.spinner();
                }
                ui.separator();
                // Language selection lives in View > Language (both
                // menu bars); the command bar only cycles the theme.
                let theme_name = self.tr(theme_l10n_key(&self.settings.theme), &[]);
                let theme_btn =
                    ui.button(format!("{}: {}", self.tr("app.theme", &[]), theme_name));
                if theme_btn.clicked() {
                    self.cycle_theme();
                }
                theme_btn.on_hover_text(self.tr("tip.theme", &[&theme_name]));
            });

            ui.horizontal(|ui| {
                let modes = [
                    (Mode::VsEngine, "app.mode_vs"),
                    (Mode::EngineMatch, "app.mode_match"),
                    (Mode::Analysis, "app.mode_analysis"),
                    (Mode::TwoPlayers, "app.mode_two"),
                ];
                let mut mode = self.mode;
                for (m, key) in modes {
                    if ui.radio_value(&mut mode, m, self.tr(key, &[])).changed() {
                        self.set_mode(m);
                    }
                }
                if self.mode == Mode::VsEngine {
                    ui.separator();
                    ui.label(self.tr("app.difficulty", &[]));
                    let mut level = self.settings.level;
                    for lvl in 1..=5u8 {
                        let key = format!("app.level{lvl}");
                        if ui.radio_value(&mut level, lvl, self.tr(&key, &[])).changed() {
                            self.settings.level = lvl;
                            self.save_settings();
                        }
                    }
                    ui.separator();
                    let mut player_color = self.player_color;
                    for (color, key) in [
                        (Color::White, "app.white"),
                        (Color::Black, "app.black"),
                    ] {
                        if ui.radio_value(&mut player_color, color, self.tr(key, &[])).changed() {
                            self.player_color = color;
                            self.settings.player_color =
                                if color == Color::White { "white" } else { "black" }.into();
                            self.save_settings();
                            self.new_game();
                        }
                    }
                }
            });

            if self.mode == Mode::VsEngine || self.mode == Mode::Analysis {
                ui.horizontal(|ui| {
                    if self.mode == Mode::VsEngine {
                        ui.label(self.tr("app.opponent_engine", &[]));
                        let before = self.settings.opponent_engine.clone();
                        egui::ComboBox::from_id_salt("opponent_engine")
                            .selected_text(engine_name(&before))
                            .show_ui(ui, |ui| {
                                for info in engines::all_engines() {
                                    ui.selectable_value(
                                        &mut self.settings.opponent_engine,
                                        info.id.to_string(),
                                        engines::display_name(&info),
                                    );
                                }
                            });
                        if self.settings.opponent_engine != before {
                            self.save_settings();
                        }
                    }
                    ui.label(self.tr("app.analysis_engine", &[]));
                    let before = self.settings.analysis_engine.clone();
                    egui::ComboBox::from_id_salt("analysis_engine")
                        .selected_text(engine_name(&before))
                        .show_ui(ui, |ui| {
                            for info in engines::all_engines() {
                                ui.selectable_value(
                                    &mut self.settings.analysis_engine,
                                    info.id.to_string(),
                                    engines::display_name(&info),
                                );
                            }
                        });
                    if self.settings.analysis_engine != before {
                        self.on_eval_engine_changed();
                    }
                });
            }

            if let Some(options) = &self.pending_promotion.clone() {
                ui.horizontal(|ui| {
                    for m in options {
                        let label = m
                            .promotion
                            .map(|p| p.letter().to_string())
                            .unwrap_or_else(|| m.uci.clone());
                        if ui.button(label).clicked() {
                            let chosen = m.clone();
                            let _ = self.apply_user_move(chosen);
                        }
                    }
                });
            }
        });

        egui::TopBottomPanel::bottom("statusbar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                if !self.engine_status.is_empty() {
                    ui.label(&self.engine_status.clone());
                } else if self.match_running {
                    ui.spinner();
                    let who = self
                        .thinking_engine
                        .map(engine_name)
                        .unwrap_or_default();
                    let txt = if who.is_empty() {
                        self.tr("app.thinking", &[])
                    } else {
                        format!("{}: {}", self.tr("app.thinking", &[]), who)
                    };
                    ui.label(
                        egui::RichText::new(txt)
                            .color(Color32::from_rgb(230, 170, 60)),
                    );
                } else if self.opponent_pending || self.analysis_pending {
                    ui.spinner();
                    let d = thinking_depth_arg(self.search_depth);
                    ui.label(
                        egui::RichText::new(self.tr("app.engine_thinking", &[&d]))
                            .color(Color32::from_rgb(230, 170, 60)),
                    );
                } else {
                    ui.label(self.status_text());
                }
                ui.separator();
                ui.label(self.tr("app.hint_click", &[]));
            });
        });

        egui::SidePanel::right("panel")
            .default_width(270.0)
            .show(ctx, |ui| {
                ui.heading("SimpleChess");
                ui.label(self.status_text());
                // Pinned above the scroll area: the eval score stays
                // visible even when the rest of the panel is scrolled
                // down, and in match mode the cumulative score chart is
                // pinned here too — the Moves list remains the
                // scrollable part below.
                if let Some(text) = self.score_label_text() {
                    ui.label(egui::RichText::new(text).strong().size(14.0));
                }
                // Evaluation engine selector (always visible, pinned):
                // drives the displayed eval in every mode.
                ui.horizontal(|ui| {
                    ui.label(self.tr("app.analysis_engine", &[]));
                    let before = self.settings.analysis_engine.clone();
                    egui::ComboBox::from_id_salt("pinned_analysis_engine")
                        .selected_text(engine_name(&before))
                        .show_ui(ui, |ui| {
                            for info in engines::all_engines() {
                                ui.selectable_value(
                                    &mut self.settings.analysis_engine,
                                    info.id.to_string(),
                                    engines::display_name(&info),
                                );
                            }
                        });
                    if self.settings.analysis_engine != before {
                        self.on_eval_engine_changed();
                    }
                });
                if let Some(series) = self.pinned_score_chart() {
                    ui.separator();
                    ui.heading(self.tr("app.score_chart", &[]));
                    self.draw_score_chart(ui, &series);
                    ui.separator();
                    ui.heading(self.tr("app.eval_chart", &[]));
                    self.draw_eval_chart(ui, &self.eval_trace, &self.material_trace);
                }
                egui::ScrollArea::vertical().show(ui, |ui| {
                if let Some(key) = crate::analysis::opening_key(&self.history) {
                    ui.label(self.tr(key, &[]));
                }
                {
                    let mat = crate::analysis::material_info(&self.board);
                    let w_caps: String =
                        mat.captured_by_white.iter().map(|k| k.letter()).collect();
                    let b_caps: String =
                        mat.captured_by_black.iter().map(|k| k.letter()).collect();
                    let caps_text = if w_caps.is_empty() && b_caps.is_empty() {
                        String::new()
                    } else {
                        format!(" · {w_caps}/{b_caps}")
                    };
                    ui.label(format!(
                        "{}: {:+.1}{}",
                        self.tr("app.material", &[]),
                        mat.diff_cp as f64 / 100.0,
                        caps_text
                    ));
                }
                if let Some(msg) = &self.coach_message {
                    ui.separator();
                    ui.heading(self.tr("view.coach", &[]));
                    ui.label(msg.clone());
                }

                // Live engine thinking: who is searching, how deep, how
                // many nodes, for how long, and the best line so far.
                if let Some(eid) = self.thinking_engine {
                    ui.separator();
                    ui.heading(self.tr("app.thinking", &[]));
                    let pending = self.opponent_pending || self.analysis_pending;
                    ui.horizontal(|ui| {
                        if pending {
                            ui.spinner();
                        }
                        if self.book_active {
                            ui.label(format!(
                                "{} · {}",
                                engine_name(eid),
                                self.thinking_depth_text()
                            ));
                        } else {
                            ui.label(format!(
                                "{} · {} {}",
                                engine_name(eid),
                                self.tr("app.depth_label", &[]),
                                self.thinking_depth_text()
                            ));
                        }
                    });
                    let elapsed = self
                        .thinking_started
                        .map(|t| t.elapsed().as_secs_f64())
                        .unwrap_or(0.0);
                    ui.label(format!(
                        "{}: {} · {}: {:.1}s",
                        self.tr("app.nodes", &[]),
                        format_nodes(self.thinking_nodes),
                        self.tr("app.elapsed", &[]),
                        elapsed
                    ));
                    if let Some(best) = self.thinking_best() {
                        let san = self
                            .board
                            .legal_moves()
                            .into_iter()
                            .find(|m| m.uci == best.move_uci)
                            .map(|m| self.board.san_of(&m))
                            .unwrap_or_else(|| best.move_uci.clone());
                        ui.label(format!(
                            "{}: {} {}",
                            self.tr("app.best_so_far", &[]),
                            san,
                            best.score.format()
                        ));
                        ui.label(format!("pv: {}", best.pv.join(" ")));
                    }
                }

                // Game history: SAN moves in two columns, auto-scrolled.
                ui.separator();
                ui.heading(self.tr("app.history", &[]));
                if self.san_history.is_empty() {
                    ui.label(self.tr("app.none", &[]));
                } else {
                    let total = self.san_history.len();
                    let start_no = self.game_start_fullmove;
                    egui::ScrollArea::vertical()
                        .id_salt("move_history")
                        .auto_shrink([false, false])
                        .max_height(170.0)
                        .stick_to_bottom(true)
                        .show(ui, |ui| {
                            let mut i = 0;
                            while i < total {
                                let num = start_no + (i / 2) as u32;
                                let white = self.san_history[i].clone();
                                let black = self.san_history.get(i + 1).cloned();
                                ui.horizontal(|ui| {
                                    ui.label(format!("{num}."));
                                    if i + 1 == total {
                                        ui.label(egui::RichText::new(white).strong());
                                    } else {
                                        ui.label(white);
                                    }
                                    if let Some(b) = black {
                                        if i + 2 == total {
                                            ui.label(egui::RichText::new(b).strong());
                                        } else {
                                            ui.label(b);
                                        }
                                    }
                                });
                                i += 2;
                            }
                        });
                }

                if self.mode == Mode::EngineMatch {
                    ui.separator();
                    ui.heading(self.tr("app.mode_match", &[]));
                    if self.match_total > 0 {
                        let cur = self.match_current.to_string();
                        let tot = self.match_total.to_string();
                        ui.label(self.tr("app.match_progress", &[&cur, &tot]));
                        // Who has White/Black in the current game (the
                        // engines swap colors every game; the selectors
                        // below pick the pair, not the per-game assignment).
                        if let Some(labels) = self.match_color_labels() {
                            for (key, name) in labels {
                                ui.label(
                                    egui::RichText::new(format!("{}: {}", self.tr(key, &[]), name))
                                        .strong()
                                        .size(16.0),
                                );
                            }
                        }
                    }
                    // Pair selectors follow the board orientation like the
                    // color labels: the side on top comes first.
                    let pair_changed = if self.settings.flipped {
                        pair_selector(ui, self.tr("app.white", &[]), &mut self.settings.match_white, "match_white")
                            | pair_selector(ui, self.tr("app.black", &[]), &mut self.settings.match_black, "match_black")
                    } else {
                        pair_selector(ui, self.tr("app.black", &[]), &mut self.settings.match_black, "match_black")
                            | pair_selector(ui, self.tr("app.white", &[]), &mut self.settings.match_white, "match_white")
                    };
                    if pair_changed {
                        self.save_settings();
                    }
                    ui.horizontal(|ui| {
                        ui.label(self.tr("app.games", &[]));
                        for n in MATCH_GAME_PRESETS {
                            let mark = if self.match_games == n { "✓ " } else { "" };
                            if ui.button(format!("{mark}{n}")).clicked() {
                                self.match_games = n;
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label(self.tr("app.budget", &[]));
                        if ui.button(self.tr("app.depth_label", &[])).clicked() {
                            self.match_budget_time = false;
                        }
                        if ui.button(self.tr("app.speed", &[])).clicked() {
                            // Time budget shares the speed row's label space; values below.
                        }
                        for d in MATCH_DEPTH_PRESETS {
                            let mark = if !self.match_budget_time && self.match_depth == d { "✓ " } else { "" };
                            if ui.button(format!("{mark}{d}")).clicked() {
                                self.match_budget_time = false;
                                self.match_depth = d;
                            }
                        }
                        for ms in MATCH_TIME_PRESETS_MS {
                            let mark = if self.match_budget_time && self.match_time_ms == ms { "✓ " } else { "" };
                            let label = format!(
                                "{mark}{}",
                                crate::r#match::format_time_budget(ms)
                            );
                            if ui.button(label).clicked() {
                                self.match_budget_time = true;
                                self.match_time_ms = ms;
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        for (delay, key) in [
                            (0u64, "app.speed_instant"),
                            (500, "app.speed_watch"),
                            (1500, "app.speed_calm"),
                        ] {
                            let mark = if self.match_delay_ms == delay { "✓ " } else { "" };
                            if ui.button(format!("{mark}{}", self.tr(key, &[]))).clicked() {
                                self.match_delay_ms = delay;
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        let play_enabled = !self.match_running || self.match_paused;
                        if transport_button(ui, "play", play_enabled, self.tr("app.play", &[])) {
                            if self.match_running {
                                self.resume_match();
                            } else {
                                self.start_match();
                            }
                        }
                        if transport_button(
                            ui,
                            "pause",
                            self.match_running && !self.match_paused,
                            self.tr("app.pause", &[]),
                        ) {
                            self.pause_match();
                        }
                        if transport_button(ui, "stop", self.match_running, self.tr("app.stop_match", &[])) {
                            self.stop_match();
                        }
                    });
                    ui.separator();
                    ui.heading(self.tr("app.standings", &[]));
                    for s in crate::r#match::standings(&self.match_records) {
                        let pts = if s.points_x2 % 2 == 0 {
                            format!("{}", s.points_x2 / 2)
                        } else {
                            format!("{}.5", s.points_x2 / 2)
                        };
                        ui.label(format!(
                            "{}: {pts} ({}W {}D {}L)",
                            engine_name(s.engine_id),
                            s.wins,
                            s.draws,
                            s.losses
                        ));
                    }
                }

                ui.separator();
                ui.label(self.tr("app.fen_label", &[]));
                let fen_resp = ui.add(
                    egui::TextEdit::singleline(&mut self.fen_input)
                        .desired_width(ui.available_width()),
                );
                if self.fen_focus_pending {
                    fen_resp.request_focus();
                    self.fen_focus_pending = false;
                }
                self.fen_focused = fen_resp.has_focus();
                let load_clicked = ui.button(self.tr("app.load_position", &[])).clicked();
                let enter_pressed = fen_resp.has_focus()
                    && ui.ctx().input(|i| i.key_pressed(egui::Key::Enter));
                if load_clicked || enter_pressed {
                    self.load_fen_from_input();
                }
                ui.separator();
                ui.heading(self.tr("app.engines", &[]));
                for info in engines::all_engines() {
                    ui.label(format!(
                        "{} {} — {}",
                        engines::display_name(&info),
                        info.version,
                        self.tr(info.description_key, &[])
                    ));
                }
                });
            });

        egui::CentralPanel::default().show(ctx, |ui| {
            self.ensure_textures(ctx);
            let avail = ui.available_size();
            let bar_w = 22.0_f32;
            let gap = 10.0_f32;
            // Reserved bands above/below the board for the player labels.
            let label_h = 26.0_f32;
            let size = (avail.x - bar_w - gap).min(avail.y - 2.0 * label_h).max(50.0);
            let total_w = size + bar_w + gap;
            let origin = Pos2::new(
                ui.min_rect().min.x + (avail.x - total_w) / 2.0,
                ui.min_rect().min.y + (avail.y - size - 2.0 * label_h) / 2.0,
            );
            let board_y = origin.y + label_h;

            // Evaluation bar (White's perspective; white grows from bottom).
            let bar_rect = Rect::from_min_size(Pos2::new(origin.x, board_y), Vec2::new(bar_w, size));
            let p_white = self.eval_white_share();
            painter_rect(ui, bar_rect, Color32::from_rgb(25, 25, 25));
            let white_h = size * p_white;
            // White's segment sits on White's side of the board.
            let white_y = if self.settings.flipped {
                board_y
            } else {
                board_y + size - white_h
            };
            let white_rect = Rect::from_min_size(
                Pos2::new(origin.x, white_y),
                Vec2::new(bar_w, white_h),
            );
            painter_rect(ui, white_rect, Color32::WHITE);
            ui.painter().rect_stroke(
                bar_rect,
                0.0,
                Stroke::new(1.0_f32, Color32::from_rgb(120, 120, 120)),
            );

            let board_origin = Pos2::new(origin.x + bar_w + gap, board_y);
            let flipped = self.settings.flipped;
            let cell = size / 8.0;
            let painter = ui.painter().clone();

            // Player labels above/below the board, following Flip.
            for (i, (color, name)) in self.board_side_labels().iter().enumerate() {
                let y = if i == 0 {
                    origin.y + label_h / 2.0
                } else {
                    board_y + size + label_h / 2.0
                };
                painter.text(
                    Pos2::new(board_origin.x + size / 2.0, y),
                    Align2::CENTER_CENTER,
                    format!("{}: {}", self.color_name(*color), name),
                    FontId::proportional(16.0),
                    ui.visuals().strong_text_color(),
                );
            }

            // Board arrows (drawn after the squares): dashed yellow
            // for the thinking engine's first move, solid green for
            // the Hint or last match move — both may show at once.
            let arrow_from_to = self.arrow_move();
            let think_from_to = self.thinking_arrow_move();

            for row in 0..8 {
                for col in 0..8 {
                    let sq = display_square(col, row, flipped);
                    let min = Pos2::new(
                        board_origin.x + col as f32 * cell,
                        board_origin.y + row as f32 * cell,
                    );
                    let rect = Rect::from_min_size(min, Vec2::new(cell, cell));
                    let dark = (sq.file() + sq.rank()) % 2 == 0;
                    painter.rect_filled(rect, 0.0, if dark { DARK } else { LIGHT });

                    if let Some((f, t)) = self.last_move {
                        if sq == f || sq == t {
                            painter.rect_filled(
                                rect,
                                0.0,
                                Color32::from_rgba_unmultiplied(255, 220, 80, 90),
                            );
                        }
                    }
                    if self.selected == Some(sq) {
                        painter.rect_stroke(rect, 0.0, Stroke::new(3.0_f32, ACCENT));
                    }
                    if self.board.is_check()
                        && self.board.king_square(self.board.turn()) == Some(sq)
                    {
                        painter.rect_filled(
                            rect,
                            0.0,
                            Color32::from_rgba_unmultiplied(230, 60, 50, 110),
                        );
                    }
                    for target in self.targets.iter().filter(|_| self.settings.show_hints) {
                        if target.to == sq && self.selected == Some(target.from) {
                            let center = rect.center();
                            if target.captured.is_some() {
                                painter.circle_stroke(
                                    center,
                                    cell * 0.42,
                                    Stroke::new(
                                        3.0_f32,
                                        Color32::from_rgba_unmultiplied(46, 125, 91, 190),
                                    ),
                                );
                            } else {
                                painter.circle_filled(
                                    center,
                                    cell * 0.16,
                                    Color32::from_rgba_unmultiplied(46, 125, 91, 150),
                                );
                            }
                        }
                    }
                    if let Some((color, kind)) = self.board.piece_at(sq) {
                        let center = rect.center();
                        if let Some(tex) = self.textures.get(&(color, kind)) {
                            let trect = Rect::from_center_size(
                                center,
                                Vec2::new(cell * 0.88, cell * 0.88),
                            );
                            painter.image(
                                tex.id(),
                                trect,
                                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0_f32, 1.0_f32)),
                                Color32::WHITE,
                            );
                        } else {
                            let font = FontId::proportional(cell * 0.62);
                            let letter = kind.letter().to_string();
                            let (fg, shadow) = match color {
                                Color::White => {
                                    (Color32::WHITE, Color32::from_rgb(30, 30, 30))
                                }
                                Color::Black => (
                                    Color32::from_rgb(15, 15, 15),
                                    Color32::from_rgba_unmultiplied(255, 255, 255, 90),
                                ),
                            };
                            painter.text(
                                center + Vec2::new(2.0_f32, 2.0_f32),
                                Align2::CENTER_CENTER,
                                &letter,
                                font.clone(),
                                shadow,
                            );
                            painter.text(center, Align2::CENTER_CENTER, &letter, font, fg);
                        }
                    }
                    if self.settings.show_hints
                        && self.hanging.iter().any(|h| h.square == sq)
                    {
                        painter.circle_filled(
                            Pos2::new(rect.max.x - cell * 0.16, rect.min.y + cell * 0.16),
                            cell * 0.09,
                            Color32::from_rgb(220, 40, 40),
                        );
                    }
                    let small = FontId::proportional(cell * 0.22);
                    let coord_color = if dark { LIGHT } else { DARK };
                    if col == 0 {
                        painter.text(
                            Pos2::new(rect.min.x + 3.0_f32, rect.min.y + 2.0_f32),
                            Align2::LEFT_TOP,
                            format!("{}", sq.rank() + 1),
                            small.clone(),
                            coord_color,
                        );
                    }
                    if row == 7 {
                        painter.text(
                            Pos2::new(rect.max.x - 3.0_f32, rect.max.y - 2.0_f32),
                            Align2::RIGHT_BOTTOM,
                            (b'a' + sq.file()) as char,
                            small.clone(),
                            coord_color,
                        );
                    }
                }
            }

            {
                let square_center = |sq: Square| {
                    let flipped = self.settings.flipped;
                    let col = if flipped { 7 - sq.file() as usize } else { sq.file() as usize };
                    let row = if flipped { sq.rank() as usize } else { 7 - sq.rank() as usize };
                    Pos2::new(
                        board_origin.x + (col as f32 + 0.5) * cell,
                        board_origin.y + (row as f32 + 0.5) * cell,
                    )
                };
                // egui strokes have no dash pattern: walk the
                // segment drawing dash sub-segments when asked.
                let draw_arrow = |from: Square, to: Square, color: Color32, dashed: bool| {
                    let a = square_center(from);
                    let b = square_center(to);
                    let dir = b - a;
                    let len = dir.length().max(1.0_f32);
                    let unit = dir / len;
                    let tip = b - unit * cell * 0.18;
                    let tail = a + unit * cell * 0.18;
                    if dashed {
                        let seg_len = (tip - tail).length();
                        let mut d = 0.0_f32;
                        while d < seg_len {
                            let e = (d + cell * 0.30).min(seg_len);
                            painter.line_segment(
                                [tail + unit * d, tail + unit * e],
                                Stroke::new(5.0_f32, color),
                            );
                            d = e + cell * 0.22;
                        }
                    } else {
                        painter.line_segment([tail, tip], Stroke::new(5.0_f32, color));
                    }
                    let perp = Vec2::new(-unit.y, unit.x);
                    painter.add(egui::Shape::convex_polygon(
                        vec![tip, tip - unit * cell * 0.22 + perp * cell * 0.13, tip - unit * cell * 0.22 - perp * cell * 0.13],
                        color,
                        Stroke::NONE,
                    ));
                };
                if let Some((from, to)) = think_from_to {
                    draw_arrow(
                        from,
                        to,
                        Color32::from_rgba_unmultiplied(234, 179, 8, 215),
                        true,
                    );
                }
                if let Some((from, to)) = arrow_from_to {
                    draw_arrow(
                        from,
                        to,
                        Color32::from_rgba_unmultiplied(40, 180, 80, 200),
                        false,
                    );
                }
            }

            // Thinking feedback otherwise stays off the board
            // (owner feedback): the spinners in the bars outside
            // the board plus the side-panel thinking section. The
            // dashed yellow best-move arrow above is the
            // owner-requested exception (2026-12-14).

            // Board input from the raw pointer (not per-square widgets):
            // select on press, move on second press or on drag-release.
            // This works identically for mouse clicks, trackpad taps
            // and trackpad drags, and shows legal moves immediately.
            let (pressed, released, hover) = ui.ctx().input(|i| {
                (
                    i.pointer.primary_pressed(),
                    i.pointer.primary_released(),
                    i.pointer.hover_pos(),
                )
            });
            self.press_square = if pressed {
                match hover {
                    Some(pos) => {
                        let col = ((pos.x - board_origin.x) / cell).floor() as i32;
                        let row = ((pos.y - board_origin.y) / cell).floor() as i32;
                        if (0..8).contains(&col) && (0..8).contains(&row) {
                            let sq = display_square(col as usize, row as usize, flipped);
                            self.handle_board_press(sq);
                            Some(sq)
                        } else {
                            None
                        }
                    }
                    None => None,
                }
            } else {
                self.press_square
            };
            if released {
                if let Some(pos) = hover {
                    let col = ((pos.x - board_origin.x) / cell).floor() as i32;
                    let row = ((pos.y - board_origin.y) / cell).floor() as i32;
                    if (0..8).contains(&col) && (0..8).contains(&row) {
                        let sq = display_square(col as usize, row as usize, flipped);
                        self.handle_board_release(sq);
                    } else {
                        self.press_square = None;
                    }
                } else {
                    self.press_square = None;
                }
            }
        });
        self.show_dialogs(ctx);
        self.write_state_if_changed();
        if self.thinking_active() {
            // 10 ms (was 50 ms): fast searches finish inside a
            // 50 ms tick and the yellow thinking arrow is never
            // sampled (owner report 2026-12-14, second round).
            ctx.request_repaint_after(std::time::Duration::from_millis(10));
        }
    }
}

/// One White/Black pair-selector row (label + engine combo); returns
/// true when the selection changed.
fn pair_selector(ui: &mut egui::Ui, label: String, setting: &mut String, salt: &str) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(label);
        let before = setting.clone();
        egui::ComboBox::from_id_salt(salt)
            .selected_text(engine_name(&before))
            .show_ui(ui, |ui| {
                for info in engines::all_engines() {
                    ui.selectable_value(setting, info.id.to_string(), engines::display_name(&info));
                }
            });
        changed = *setting != before;
    });
    changed
}

/// Painted transport button (Play/Pause/Stop) with a colored shape:
/// green triangle, amber pause bars, red square. Disabled buttons are
/// dimmed gray and never report clicks. `tooltip` is the localized
/// action label shown on hover.
fn transport_button(ui: &mut egui::Ui, kind: &str, enabled: bool, tooltip: String) -> bool {
    let (rect, resp) = ui.allocate_exact_size(egui::Vec2::new(36.0, 24.0), egui::Sense::click());
    let visuals = ui.visuals();
    let bg = if !enabled {
        visuals.widgets.inactive.bg_fill
    } else if resp.hovered() {
        visuals.widgets.hovered.bg_fill
    } else {
        visuals.widgets.active.bg_fill
    };
    let color = if !enabled {
        egui::Color32::from_gray(120)
    } else {
        match kind {
            "play" => egui::Color32::from_rgb(50, 190, 85),
            "pause" => egui::Color32::from_rgb(245, 170, 45),
            _ => egui::Color32::from_rgb(225, 65, 55),
        }
    };
    let painter = ui.painter();
    painter.rect_filled(rect, 4.0, bg);
    let c = rect.center();
    match kind {
        "play" => {
            painter.add(egui::Shape::convex_polygon(
                vec![
                    egui::Pos2::new(c.x - 5.0, c.y - 7.0),
                    egui::Pos2::new(c.x - 5.0, c.y + 7.0),
                    egui::Pos2::new(c.x + 8.0, c.y),
                ],
                color,
                egui::Stroke::NONE,
            ));
        }
        "pause" => {
            for dx in [-6.5f32, 2.0] {
                painter.rect_filled(
                    egui::Rect::from_min_size(
                        egui::Pos2::new(c.x + dx, c.y - 6.5),
                        egui::Vec2::new(4.5, 13.0),
                    ),
                    1.5,
                    color,
                );
            }
        }
        _ => {
            painter.rect_filled(
                egui::Rect::from_center_size(c, egui::Vec2::new(12.0, 12.0)),
                2.0,
                color,
            );
        }
    }
    let clicked = resp.clicked();
    if enabled {
        resp.on_hover_text(tooltip);
    }
    enabled && clicked
}

fn painter_rect(ui: &egui::Ui, rect: Rect, color: Color32) {
    ui.painter().rect_filled(rect, 0.0, color);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn wait_for(app: &mut App, cond: impl Fn(&App) -> bool) -> bool {
        for _ in 0..300 {
            app.poll_events();
            if cond(app) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        app.poll_events();
        cond(app)
    }

    #[test]
    fn thinking_depth_arg_formats() {
        assert_eq!(thinking_depth_arg(0), "…");
        assert_eq!(thinking_depth_arg(3), "3");
    }

    #[test]
    fn menu_actions_new_game_as_black_and_fen_load() {
        let mut app = App::new_headless();
        app.settings.analysis_on = false;
        app.settings.coach_on = false;
        app.settings.level = 1;
        app.new_game_as("black");
        assert_eq!(app.player_color, Color::Black);
        assert!(
            wait_for(&mut app, |a| !a.history.is_empty()),
            "engine must play White first when the user picks Black"
        );

        app.fen_input =
            "rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2".into();
        app.load_fen_from_input();
        assert!(app.engine_status.is_empty(), "valid FEN must load: {}", app.engine_status);
        assert_eq!(app.history.len(), 0);

        let before = app.board.to_fen();
        app.fen_input = "garbage".into();
        app.load_fen_from_input();
        assert!(!app.engine_status.is_empty(), "invalid FEN must report an error");
        assert_eq!(app.board.to_fen(), before, "invalid FEN must not change the board");
        let dialog = app.error_dialog.clone().expect("invalid FEN must open the error dialog");
        assert_eq!(dialog.action, ErrorAction::FocusFen);
        assert!(dialog.message.contains("invalid FEN"), "dialog must carry the reason: {}", dialog.message);
        assert!(!dialog.hint.is_empty(), "dialog must carry a solution hint");

        let pgn = app.current_pgn();
        assert!(pgn.contains("[Event \"SimpleChess\"]"), "{pgn}");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn native_menu_event_mapping() {
        let mut app = App::new_headless();
        app.settings.analysis_on = false;
        app.settings.coach_on = false;
        app.settings.level = 1;
        let ctx = egui::Context::default();
        app.handle_native_event("lang.it", &ctx);
        assert_eq!(app.lang, "it");
        app.handle_native_event("opponent.random", &ctx);
        assert_eq!(app.settings.opponent_engine, "random");
        app.handle_native_event("level.5", &ctx);
        assert_eq!(app.settings.level, 5);
        app.handle_native_event("file.new_black", &ctx);
        assert_eq!(app.player_color, Color::Black);
        assert!(app.opponent_pending, "playing Black must ask the engine to move first");
        app.handle_native_event("help.about", &ctx);
        assert!(app.show_about);
        app.handle_native_event("unknown.id", &ctx); // ignored, no panic
    }

    #[test]
    fn board_press_release_selects_and_drags() {
        let mut app = App::new_headless();
        app.set_mode(Mode::TwoPlayers);
        let sq = |s: &str| Square::from_uci(s).unwrap();

        // Drag: press selects immediately, release on the target moves.
        app.press_square = Some(sq("e2"));
        app.handle_board_press(sq("e2"));
        assert_eq!(app.selected, Some(sq("e2")));
        assert_eq!(app.targets.len(), 2, "legal pawn moves must show on press");
        app.handle_board_release(sq("e4"));
        assert_eq!(app.history, vec!["e2e4".to_string()]);

        // Black drag works the same way.
        app.press_square = Some(sq("d7"));
        app.handle_board_press(sq("d7"));
        app.handle_board_release(sq("d5"));
        assert_eq!(app.history[1], "d7d5");

        // Click→click: press knight, release on same square keeps the
        // selection, second press on the target moves.
        app.press_square = Some(sq("g1"));
        app.handle_board_press(sq("g1"));
        assert_eq!(app.selected, Some(sq("g1")));
        app.handle_board_release(sq("g1"));
        assert_eq!(app.selected, Some(sq("g1")), "plain click must keep selection");
        app.press_square = Some(sq("f3"));
        app.handle_board_press(sq("f3"));
        assert_eq!(
            app.history,
            vec!["e2e4".to_string(), "d7d5".to_string(), "g1f3".to_string()]
        );
        app.handle_board_release(sq("f3")); // stale release after the move: no-op
        assert_eq!(app.history.len(), 3);
        assert_eq!(app.san_history, vec!["e4", "d5", "Nf3"]);
    }

    #[test]
    fn thinking_info_updates_panel_state() {
        let mut app = App::new_headless();
        app.last_opponent_id = 7;
        app.opponent_pending = true;
        app.on_engine_event(EngineEvent::Info {
            request_id: 7,
            depth: 3,
            nodes: 12_345,
            engine_id: "ember",
            candidates: vec![Candidate {
                rank: 1,
                score: Score::Cp(42),
                depth: 3,
                move_uci: "e2e4".into(),
                pv: vec!["e2e4".into()],
            }],
        });
        assert_eq!(app.thinking_engine, Some("ember"));
        assert_eq!(app.thinking_nodes, 12_345);
        assert_eq!(app.search_depth, 3);
        assert_eq!(format_nodes(999), "999");
        assert_eq!(format_nodes(12_345), "12.3k");
        assert_eq!(format_nodes(2_500_000), "2.5M");
    }

    #[test]
    fn snapshot_json_describes_position_and_mode() {
        let mut app = App::new_headless();
        app.set_mode(Mode::TwoPlayers);
        assert!(app.try_move_uci("e2e4"));
        let json = app.snapshot_json();
        assert!(json.contains("\"board_fen\": \"rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1\""), "{json}");
        assert!(json.contains("\"mode\": \"two\""), "{json}");
        assert!(json.contains("\"history_uci\": [\"e2e4\"]"), "{json}");
        assert!(json.contains("\"san_history\": [\"e4\"]"), "{json}");
        assert!(json.contains("\"thinking\": {\"engine\":"), "{json}");
        assert!(json.contains("\"selected\": null"), "{json}");
        assert!(json.contains("\"log_file\":"), "{json}");
    }

    #[test]
    fn console_commands_change_state() {
        let mut app = App::new_headless();
        let ctx = egui::Context::default();
        app.execute_console("mode analysis", &ctx);
        assert_eq!(app.mode, Mode::Analysis);
        app.execute_console("load garbage fen", &ctx);
        assert!(!app.engine_status.is_empty());
        app.execute_console(
            "load rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2",
            &ctx,
        );
        assert!(app.engine_status.is_empty());
        assert!(app.board.to_fen().contains("rnbqkbnr/pppp1ppp"));
        app.execute_console("matchengines ember ember", &ctx);
        assert_eq!(app.settings.match_black, "ember", "same pair is allowed");
        app.execute_console("matchengines random ember", &ctx);
        assert_eq!(
            (app.settings.match_white.as_str(), app.settings.match_black.as_str()),
            ("random", "ember")
        );
        app.execute_console("ping", &ctx);
        app.execute_console("board", &ctx);
        app.execute_console("eval", &ctx);
        app.execute_console("unknown-command-xyz", &ctx);
    }

    #[test]
    fn same_engine_match_starts() {
        let mut app = App::new_headless();
        app.settings.match_white = "ember".into();
        app.settings.match_black = "ember".into();
        app.match_games = 1;
        app.match_depth = 1;
        app.match_max_plies = 12;
        app.start_match();
        assert!(app.error_dialog.is_none(), "same-vs-same must not open the error dialog");
        assert!(app.match_running, "same-engine pair must start");
        app.stop_match();
    }

    #[test]
    fn engine_failure_opens_error_dialog_with_reset_action() {
        let mut app = App::new_headless();
        app.on_engine_event(EngineEvent::Failed("boom: unknown engine".into()));
        let dialog = app.error_dialog.clone().expect("failure must open a dialog");
        assert_eq!(dialog.action, ErrorAction::ResetPosition);
        assert!(dialog.message.contains("boom"), "reason missing: {}", dialog.message);
        assert!(!dialog.hint.is_empty(), "solution hint missing");
        assert_eq!(app.engine_status, "boom: unknown engine");
    }

    #[test]
    fn match_events_drive_thinking_state() {
        let mut app = App::new_headless();
        app.match_counter = 3;
        app.match_running = true;
        app.on_engine_event(EngineEvent::MatchGameStarted {
            match_id: 3,
            game_index: 0,
            white: "ember",
            black: "random",
            fen: Board::startpos().to_fen(),
        });
        assert_eq!(app.thinking_engine, Some("ember"));
        assert!(app.thinking_active());
        assert!(app.thinking_started.is_some());
        app.on_engine_event(EngineEvent::MatchMove {
            match_id: 3,
            game_index: 0,
            ply: 1,
            uci: "e2e4".into(),
            engine_id: "ember",
            nodes: 4321,
            score: Score::Cp(20),
            book: false,
        });
        assert_eq!(app.thinking_engine, Some("random"), "next side to move thinks next");
        assert_eq!(app.thinking_nodes, 4321);
        assert_eq!(app.history, vec!["e2e4".to_string()]);
    }

    #[test]
    fn match_move_score_feeds_eval_bar() {
        let mut app = App::new_headless();
        app.set_mode(Mode::EngineMatch);
        app.match_counter = 3;
        app.on_engine_event(EngineEvent::MatchGameStarted {
            match_id: 3,
            game_index: 0,
            white: "ember",
            black: "random",
            fen: Board::startpos().to_fen(),
        });
        assert_eq!(app.eval_white_share(), 0.5, "no move searched yet");
        app.on_engine_event(EngineEvent::MatchMove {
            match_id: 3,
            game_index: 0,
            ply: 1,
            uci: "e2e4".into(),
            engine_id: "ember",
            nodes: 10,
            score: Score::Cp(300),
            book: false,
        });
        assert!(app.eval_white_share() > 0.5, "white advantage must grow the white share");
        app.on_engine_event(EngineEvent::MatchMove {
            match_id: 3,
            game_index: 0,
            ply: 2,
            uci: "e7e5".into(),
            engine_id: "random",
            nodes: 10,
            score: Score::Cp(-300),
            book: false,
        });
        assert!(app.eval_white_share() < 0.5, "black advantage must shrink it");
    }

    #[test]
    fn match_last_move_drives_arrow() {
        let mut app = App::new_headless();
        app.set_mode(Mode::EngineMatch);
        app.match_counter = 3;
        assert_eq!(app.arrow_move(), None, "no move played yet");
        app.on_engine_event(EngineEvent::MatchGameStarted {
            match_id: 3,
            game_index: 0,
            white: "ember",
            black: "random",
            fen: Board::startpos().to_fen(),
        });
        app.on_engine_event(EngineEvent::MatchMove {
            match_id: 3,
            game_index: 0,
            ply: 1,
            uci: "e2e4".into(),
            engine_id: "ember",
            nodes: 10,
            score: Score::Cp(20),
            book: false,
        });
        assert_eq!(
            app.arrow_move(),
            Some((Square::from_uci("e2").unwrap(), Square::from_uci("e4").unwrap())),
            "arrow must follow the move just played"
        );
        app.on_engine_event(EngineEvent::MatchMove {
            match_id: 3,
            game_index: 0,
            ply: 2,
            uci: "e7e5".into(),
            engine_id: "random",
            nodes: 10,
            score: Score::Cp(10),
            book: false,
        });
        assert_eq!(
            app.arrow_move(),
            Some((Square::from_uci("e7").unwrap(), Square::from_uci("e5").unwrap()))
        );
        app.settings.show_hints = false;
        assert_eq!(app.arrow_move(), None, "visual hints toggle hides the arrow");
    }

    #[test]
    fn thinking_arrow_shows_pending_best_move() {
        let cand = |uci: &str| Candidate {
            rank: 1,
            score: Score::Cp(25),
            depth: 2,
            move_uci: uci.into(),
            pv: vec![uci.into()],
        };
        let mut app = App::new_headless();
        app.set_mode(Mode::VsEngine);
        app.settings.show_hints = true;
        assert_eq!(app.thinking_arrow_move(), None, "idle: no search, no arrow");
        // Opponent (non-eval engine) Info feeds only the arrow
        // source; the displayed evaluation stays untouched.
        app.last_opponent_id = 7;
        app.opponent_pending = true;
        app.on_engine_event(EngineEvent::Info {
            request_id: 7,
            depth: 2,
            nodes: 100,
            engine_id: "random",
            candidates: vec![cand("e2e4")],
        });
        assert!(app.candidates.is_empty(), "opponent progress never feeds the evaluation");
        assert_eq!(
            app.thinking_arrow_move(),
            Some((Square::from_uci("e2").unwrap(), Square::from_uci("e4").unwrap())),
            "thinking opponent's first move gets the yellow arrow"
        );
        app.opponent_pending = false;
        assert_eq!(app.thinking_arrow_move(), None, "search done: arrow gone");
        // Analysis pending: the analysis best shows instead.
        app.analysis_pending = true;
        app.candidates = vec![cand("d2d4")];
        assert_eq!(
            app.thinking_arrow_move(),
            Some((Square::from_uci("d2").unwrap(), Square::from_uci("d4").unwrap()))
        );
        // Finished search (pending cleared): latest ranking still shows.
        app.analysis_pending = false;
        assert_eq!(
            app.thinking_arrow_move(),
            Some((Square::from_uci("d2").unwrap(), Square::from_uci("d4").unwrap())),
            "finished search still shows its best move"
        );
        app.board = Board::from_fen(
            "r1bqk1nr/pppp1ppp/2n5/2b1p3/2B1P3/5N2/PPPP1PPP/RNBQK2R w KQkq - 4 4",
        )
        .unwrap();
        app.candidates = vec![cand("e1g1")];
        assert_eq!(
            app.thinking_arrow_move(),
            Some((Square::from_uci("e1").unwrap(), Square::from_uci("g1").unwrap())),
            "castling best move gets the arrow"
        );
        app.candidates = vec![cand("e2e5")];
        assert_eq!(app.thinking_arrow_move(), None, "illegal candidate never drawn");
        app.settings.show_hints = false;
        app.candidates = vec![cand("d2d4")];
        assert_eq!(app.thinking_arrow_move(), None, "hidden with visual hints off");
        // Just-played opponent move persists while no current
        // ranking exists; a current legal ranking supersedes it.
        app.settings.show_hints = true;
        app.board = Board::from_fen(
            "rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2",
        )
        .unwrap();
        app.candidates = vec![cand("e7e5")];
        app.opp_last_arrow = Some((
            Square::from_uci("e7").unwrap(),
            Square::from_uci("e5").unwrap(),
        ));
        assert_eq!(
            app.thinking_arrow_move(),
            Some((Square::from_uci("e7").unwrap(), Square::from_uci("e5").unwrap())),
            "just-played opponent move stays dashed"
        );
        app.candidates = vec![cand("d2d4")];
        assert_eq!(
            app.thinking_arrow_move(),
            Some((Square::from_uci("d2").unwrap(), Square::from_uci("d4").unwrap())),
            "current ranking supersedes the just-played arrow"
        );
    }

    #[test]
    fn match_game_started_tracks_swapped_colors() {
        let mut app = App::new_headless();
        app.set_mode(Mode::EngineMatch);
        app.match_counter = 3;
        app.match_total = 4;
        app.on_engine_event(EngineEvent::MatchGameStarted {
            match_id: 3,
            game_index: 0,
            white: "ember",
            black: "random",
            fen: Board::startpos().to_fen(),
        });
        assert_eq!((app.match_white_id, app.match_black_id), ("ember", "random"));
        app.on_engine_event(EngineEvent::MatchGameStarted {
            match_id: 3,
            game_index: 1,
            white: "random",
            black: "ember",
            fen: Board::startpos().to_fen(),
        });
        assert_eq!(
            (app.match_white_id, app.match_black_id),
            ("random", "ember"),
            "game 2 must swap colors between the engines"
        );
    }

    #[test]
    fn match_color_labels_follow_game_assignment() {
        let mut app = App::new_headless();
        app.set_mode(Mode::EngineMatch);
        assert_eq!(app.match_color_labels(), None, "no match started yet");
        app.match_counter = 3;
        app.match_total = 4;
        app.on_engine_event(EngineEvent::MatchGameStarted {
            match_id: 3,
            game_index: 0,
            white: "ember",
            black: "random",
            fen: Board::startpos().to_fen(),
        });
        // Standard orientation: Black sits on top, so its label comes first.
        assert_eq!(
            app.match_color_labels(),
            Some([
                ("app.black", "Random".to_string()),
                ("app.white", "Ember".to_string())
            ])
        );
        app.on_engine_event(EngineEvent::MatchGameStarted {
            match_id: 3,
            game_index: 1,
            white: "random",
            black: "ember",
            fen: Board::startpos().to_fen(),
        });
        assert_eq!(
            app.match_color_labels(),
            Some([
                ("app.black", "Ember".to_string()),
                ("app.white", "Random".to_string())
            ]),
            "labels must follow the swapped assignment"
        );
        app.settings.flipped = true;
        assert_eq!(
            app.match_color_labels(),
            Some([
                ("app.white", "Random".to_string()),
                ("app.black", "Ember".to_string())
            ]),
            "flipping the board flips the labels with the pieces"
        );
    }

    #[test]
    fn board_side_labels_follow_mode_color_and_flip() {
        let mut app = App::new_headless();
        // Vs engine, player White (default), standard orientation:
        // Black (engine) on top, Human (White) at the bottom.
        assert_eq!(
            app.board_side_labels(),
            [(Color::Black, "Ember".to_string()), (Color::White, "Human".to_string())]
        );
        // Flip swaps the sides with the pieces.
        app.settings.flipped = true;
        assert_eq!(
            app.board_side_labels(),
            [(Color::White, "Human".to_string()), (Color::Black, "Ember".to_string())]
        );
        // Playing Black: Human on top in standard orientation.
        app.settings.flipped = false;
        app.player_color = Color::Black;
        assert_eq!(
            app.board_side_labels(),
            [(Color::Black, "Human".to_string()), (Color::White, "Ember".to_string())]
        );
        // Two players / analysis: Human on both sides.
        app.set_mode(Mode::TwoPlayers);
        assert_eq!(
            app.board_side_labels(),
            [(Color::Black, "Human".to_string()), (Color::White, "Human".to_string())]
        );
        // Match before game 1: the selected pair (ember vs random
        // defaults), current assignment once a game has started.
        app.set_mode(Mode::EngineMatch);
        assert_eq!(
            app.board_side_labels(),
            [(Color::Black, "Random".to_string()), (Color::White, "Ember".to_string())]
        );
        app.match_total = 2;
        app.match_white_id = "argon";
        app.match_black_id = "ember";
        assert_eq!(
            app.board_side_labels(),
            [(Color::Black, "Ember".to_string()), (Color::White, "Argon".to_string())]
        );
    }

    #[test]
    fn score_label_shows_best_score_and_depth() {
        let mut app = App::new_headless();
        assert_eq!(app.score_label_text(), None);
        app.candidates = vec![Candidate {
            rank: 1,
            score: Score::Cp(150),
            depth: 3,
            move_uci: "e2e4".into(),
            pv: vec!["e2e4".into()],
        }];
        app.search_depth = 3;
        let text = app.score_label_text().expect("candidates present");
        assert!(text.starts_with("+1.50"), "{text}");
        assert!(text.contains('3'), "{text}");
    }

    #[test]
    fn pinned_score_chart_only_in_match_mode_with_games() {
        let mut app = App::new_headless();
        assert_eq!(app.pinned_score_chart(), None, "hidden outside match mode");
        app.set_mode(Mode::EngineMatch);
        assert_eq!(app.pinned_score_chart(), None, "hidden before any match starts");
        app.match_total = 2;
        let empty = app
            .pinned_score_chart()
            .expect("chart frame shows from match start, before game 1 ends");
        assert!(empty.points_a.is_empty() && empty.points_b.is_empty());

        app.match_records = vec![crate::r#match::GameRecord {
            game_index: 0,
            white: "ember",
            black: "random",
            result: "1-0",
            reason: crate::r#match::EndReason::Checkmate,
            moves_uci: Vec::new(),
            start_fen: Board::startpos().to_fen(),
            fault_engine: None,
            fault_move: None,
        }];
        let series = app
            .pinned_score_chart()
            .expect("match mode with a finished game shows the chart");
        assert_eq!(series.points_a, vec![1.0]);
        assert_eq!(series.points_b, vec![0.0]);
    }

    #[test]
    fn book_moves_label_thinking_as_opening_book() {
        let mut app = App::new_headless();
        app.set_mode(Mode::EngineMatch);
        app.match_counter = 3;
        app.match_total = 2;
        app.on_engine_event(EngineEvent::MatchGameStarted {
            match_id: 3,
            game_index: 0,
            white: "ember",
            black: "random",
            fen: Board::startpos().to_fen(),
        });
        assert!(!app.book_active);
        app.on_engine_event(EngineEvent::MatchMove {
            match_id: 3,
            game_index: 0,
            ply: 1,
            uci: "e2e4".into(),
            engine_id: "ember",
            nodes: 0,
            score: Score::Cp(0),
            book: true,
        });
        assert!(app.book_active, "a book ply marks the book as active");
        assert_eq!(
            app.thinking_depth_text(),
            app.tr("app.opening_book", &[]),
            "book plies must be labeled as the book, not a bare Depth 0"
        );
        app.on_engine_event(EngineEvent::MatchMove {
            match_id: 3,
            game_index: 0,
            ply: 7,
            uci: "a7a6".into(),
            engine_id: "random",
            nodes: 123,
            score: Score::Cp(15),
            book: false,
        });
        assert!(!app.book_active, "the first searched move ends the book");
        assert_eq!(app.thinking_depth_text(), "<=2");
        app.thinking_max_depth = 0;
        app.search_depth = 0;
        assert_eq!(app.thinking_depth_text(), "…", "no bare Depth 0");
    }

    #[test]
    fn eval_trace_tracks_searched_moves_only() {
        let mut app = App::new_headless();
        app.set_mode(Mode::EngineMatch);
        app.match_counter = 3;
        app.match_total = 2;
        let started = |app: &mut App, game_index: u32| {
            app.on_engine_event(EngineEvent::MatchGameStarted {
                match_id: 3,
                game_index,
                white: "ember",
                black: "random",
                fen: Board::startpos().to_fen(),
            });
        };
        started(&mut app, 0);
        assert!(app.eval_trace.is_empty());
        // Book ply: played by the runner, no search score -> not traced.
        app.on_engine_event(EngineEvent::MatchMove {
            match_id: 3,
            game_index: 0,
            ply: 1,
            uci: "e2e4".into(),
            engine_id: "ember",
            nodes: 0,
            score: Score::Cp(0),
            book: true,
        });
        assert!(app.eval_trace.is_empty(), "book plies are not traced");
        app.on_engine_event(EngineEvent::MatchMove {
            match_id: 3,
            game_index: 0,
            ply: 2,
            uci: "e7e5".into(),
            engine_id: "random",
            nodes: 10,
            score: Score::Cp(150),
            book: false,
        });
        // Move reported first (board updated, provisional score):
        // the trace point lands only with the evaluated update.
        assert!(app.eval_trace.is_empty(), "no trace point before evaluation");
        assert_eq!(app.match_eval, Some(Score::Cp(150)), "provisional mover score");
        app.on_engine_event(EngineEvent::MatchMoveEvaluated {
            match_id: 3,
            game_index: 0,
            ply: 2,
            score: Score::Cp(150),
        });
        app.on_engine_event(EngineEvent::MatchMove {
            match_id: 3,
            game_index: 0,
            ply: 3,
            uci: "d2d4".into(),
            engine_id: "ember",
            nodes: 10,
            score: Score::Mate(1),
            book: false,
        });
        app.on_engine_event(EngineEvent::MatchMoveEvaluated {
            match_id: 3,
            game_index: 0,
            ply: 3,
            score: Score::Mate(1),
        });
        assert_eq!(app.eval_trace, vec![150, 1500], "mate saturates at the clamp");
        assert_eq!(app.material_trace, vec![0, 0], "material stays level without captures");
        // exd4: Black wins a pawn, the red series drops with it.
        app.on_engine_event(EngineEvent::MatchMove {
            match_id: 3,
            game_index: 0,
            ply: 4,
            uci: "e5d4".into(),
            engine_id: "random",
            nodes: 10,
            score: Score::Cp(-100),
            book: false,
        });
        app.on_engine_event(EngineEvent::MatchMoveEvaluated {
            match_id: 3,
            game_index: 0,
            ply: 4,
            score: Score::Cp(-100),
        });
        assert_eq!(app.material_trace, vec![0, 0, -100], "red line tracks the capture");
        started(&mut app, 1);
        assert!(app.eval_trace.is_empty(), "a new game resets the trace");
        assert!(app.material_trace.is_empty(), "a new game resets the material trace");
    }

    #[test]
    fn match_pause_resume_stop_controls() {
        let mut app = App::new_headless();
        app.set_mode(Mode::EngineMatch);
        app.start_match();
        assert!(app.match_running && !app.match_paused);
        let pause = app.match_pause.clone().expect("pause flag created at start");
        assert!(!pause.load(Ordering::Relaxed));
        app.pause_match();
        assert!(app.match_paused && pause.load(Ordering::Relaxed));
        app.resume_match();
        assert!(!app.match_paused && !pause.load(Ordering::Relaxed));
        app.pause_match();
        app.stop_match();
        assert!(
            !app.match_running && !app.match_paused && !pause.load(Ordering::Relaxed),
            "stop clears the pause flag so the runner can observe cancel"
        );
    }

    #[test]
    fn displayed_evaluation_comes_from_eval_engine_only() {
        let mut app = App::new_headless();
        app.last_opponent_id = 7;
        app.last_analysis_id = 9;
        let cand = |uci: &str, cp: i32| Candidate {
            rank: 1,
            score: Score::Cp(cp),
            depth: 2,
            move_uci: uci.into(),
            pv: vec![uci.into()],
        };
        app.on_engine_event(EngineEvent::Info {
            request_id: 7,
            depth: 2,
            nodes: 10,
            engine_id: "random",
            candidates: vec![cand("a2a3", 500)],
        });
        assert!(
            app.candidates.is_empty(),
            "opponent progress is not displayed evaluation"
        );
        app.on_engine_event(EngineEvent::Info {
            request_id: 9,
            depth: 2,
            nodes: 10,
            engine_id: "ember",
            candidates: vec![cand("e2e4", 150)],
        });
        assert_eq!(app.candidates.len(), 1);
        assert_eq!(app.candidates[0].move_uci, "e2e4");
    }

    #[test]
    fn eval_engine_selection_updates_shared_match_evaluator() {
        let mut app = App::new_headless();
        assert!(app.is_eval_engine("ember"), "default analysis engine is ember");
        app.set_mode(Mode::EngineMatch);
        app.start_match();
        let shared = app
            .match_eval_engine
            .clone()
            .expect("match evaluator created at start");
        assert_eq!(*shared.lock().unwrap(), "ember");
        app.eval_trace = vec![42];
        app.match_eval = Some(Score::Cp(10));
        app.settings.analysis_engine = "argon".into();
        app.on_eval_engine_changed();
        assert_eq!(
            *shared.lock().unwrap(),
            "argon",
            "the runner's evaluator follows the user's selection, even outside the pair"
        );
        assert!(
            app.eval_trace.is_empty() && app.match_eval.is_none(),
            "switching evaluator resets the trace"
        );
        assert!(app.is_eval_engine("argon"));
    }

    #[test]
    fn match_search_progress_updates_depth() {
        let mut app = App::new_headless();
        app.set_mode(Mode::EngineMatch);
        app.match_counter = 3;
        app.match_total = 2;
        app.match_budget_time = true;
        app.on_engine_event(EngineEvent::MatchGameStarted {
            match_id: 3,
            game_index: 0,
            white: "ember",
            black: "random",
            fen: Board::startpos().to_fen(),
        });
        assert_eq!(app.thinking_depth_text(), "…", "nothing reported yet");
        app.on_engine_event(EngineEvent::MatchSearchProgress {
            match_id: 3,
            engine_id: "ember",
            depth: 3,
            nodes: 999,
            candidates: vec![Candidate {
                rank: 1,
                score: Score::Cp(25),
                depth: 3,
                move_uci: "e2e4".into(),
                pv: vec!["e2e4".into(), "e7e5".into()],
            }],
        });
        assert_eq!(app.search_depth, 3);
        assert_eq!(app.thinking_nodes, 999);
        assert_eq!(app.thinking_depth_text(), "3", "reached depth shows even under a time budget");
        let best = app.thinking_best().expect("match progress carries the current best move");
        assert_eq!(best.move_uci, "e2e4");
        assert_eq!(best.pv, vec!["e2e4".to_string(), "e7e5".to_string()]);
        app.on_engine_event(EngineEvent::MatchSearchProgress {
            match_id: 99,
            engine_id: "ember",
            depth: 7,
            nodes: 555,
            candidates: vec![],
        });
        assert_eq!(app.search_depth, 3, "stale-match progress is ignored");
    }

    #[test]
    fn match_thinking_timer_resets_on_engine_switch() {
        let mut app = App::new_headless();
        app.set_mode(Mode::EngineMatch);
        app.match_counter = 3;
        app.match_total = 2;
        app.match_budget_time = true;
        app.on_engine_event(EngineEvent::MatchGameStarted {
            match_id: 3,
            game_index: 0,
            white: "ember",
            black: "black-engine",
            fen: Board::startpos().to_fen(),
        });
        let mover_start = app.thinking_started.expect("game start arms the timer");
        // Same engine (mover phase): the timer keeps running.
        app.on_engine_event(EngineEvent::MatchSearchProgress {
            match_id: 3,
            engine_id: "ember",
            depth: 3,
            nodes: 999,
            candidates: vec![Candidate {
                rank: 1,
                score: Score::Cp(25),
                depth: 3,
                move_uci: "e2e4".into(),
                pv: vec!["e2e4".into(), "e7e5".into()],
            }],
        });
        assert_eq!(app.thinking_started, Some(mover_start));
        // Evaluator phase within the same ply: the timer restarts, so
        // the evaluator's elapsed is measured against its own budget.
        app.on_engine_event(EngineEvent::MatchSearchProgress {
            match_id: 3,
            engine_id: "argon",
            depth: 2,
            nodes: 111,
            candidates: vec![],
        });
        let eval_start = app.thinking_started.expect("engine switch re-arms the timer");
        assert!(eval_start > mover_start, "timer must restart on engine switch");
        assert_eq!(app.thinking_engine, Some("argon"));
        // Same evaluator again: no restart.
        app.on_engine_event(EngineEvent::MatchSearchProgress {
            match_id: 3,
            engine_id: "argon",
            depth: 4,
            nodes: 222,
            candidates: vec![],
        });
        assert_eq!(app.thinking_started, Some(eval_start));
    }

    #[test]
    fn theme_cycle_and_set_validate_values() {
        let mut app = App::new_headless();
        assert_eq!(app.settings.theme, "system");
        app.cycle_theme();
        assert_eq!(app.settings.theme, "light");
        app.cycle_theme();
        assert_eq!(app.settings.theme, "dark");
        app.cycle_theme();
        assert_eq!(app.settings.theme, "system");
        app.set_theme("bogus");
        assert_eq!(app.settings.theme, "system", "unknown theme values are ignored");
        app.set_theme("dark");
        assert_eq!(app.settings.theme, "dark");
        assert_eq!(theme_preference("dark"), egui::ThemePreference::Dark);
        assert_eq!(theme_preference("light"), egui::ThemePreference::Light);
        assert_eq!(theme_preference("bogus"), egui::ThemePreference::System);
    }

    #[test]
    fn save_and_load_game_roundtrip() {
        let dir = std::env::temp_dir()
            .join(format!("simplechess-test-games-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::env::set_var("SIMPLECHESS_GAMES_DIR", &dir);
        let cleanup = |dir: &std::path::Path| {
            std::env::remove_var("SIMPLECHESS_GAMES_DIR");
            let _ = std::fs::remove_dir_all(dir);
        };

        let mut app = App::new_headless();
        app.set_mode(Mode::TwoPlayers);
        assert!(app.try_move_uci("e2e4"));
        assert!(app.try_move_uci("d7d5"));
        let path = app.save_named("Test Game 1").expect("save must succeed");
        assert_eq!(path.file_name().unwrap(), "Test-Game-1.json");
        assert!(path.exists());

        let mut app2 = App::new_headless();
        app2.load_named("Test Game 1").expect("load must succeed");
        assert_eq!(app2.board.to_fen(), app.board.to_fen());
        assert_eq!(app2.history, app.history);
        assert_eq!(app2.san_history, vec!["e4", "d5"]);
        assert_eq!(app2.mode, Mode::TwoPlayers);
        // Undo stack survives the load.
        app2.undo();
        assert_eq!(app2.history, vec!["e2e4".to_string()]);

        // Broken file: error dialog with Dismiss, board untouched.
        std::fs::write(dir.join("broken.json"), "garbage").unwrap();
        let before = app2.board.to_fen();
        assert!(app2.load_named("broken").is_err());
        assert_eq!(app2.board.to_fen(), before);
        let dialog = app2.error_dialog.clone().expect("broken save must open a dialog");
        assert_eq!(dialog.action, ErrorAction::Dismiss);
        assert!(!dialog.hint.is_empty());
        cleanup(&dir);
    }

    #[test]
    fn engine_fault_and_match_forfeit_open_dialogs() {
        // Human game: an illegal engine move forfeits the game visibly.
        let mut app = App::new_headless();
        app.on_engine_event(EngineEvent::EngineFault {
            engine_id: "ember",
            move_uci: "a1a1".into(),
            reason: "illegal ranked move 'a1a1'".into(),
            purpose: SearchPurpose::Opponent { level: 3 },
        });
        let dialog = app.error_dialog.clone().expect("fault must open a dialog");
        assert_eq!(dialog.action, ErrorAction::ResetPosition);
        assert!(dialog.message.contains("a1a1"), "{}", dialog.message);
        assert!(app.forfeited.is_some());
        assert!(app.status_text().contains("a1a1"));

        // Match: a faulted game record also opens the dialog (Dismiss).
        let mut app2 = App::new_headless();
        app2.on_engine_event(EngineEvent::MatchGameEnded {
            match_id: app2.match_counter,
            record: crate::r#match::GameRecord {
                game_index: 0,
                white: "ember",
                black: "random",
                result: "0-1",
                reason: crate::r#match::EndReason::IllegalMove,
                moves_uci: Vec::new(),
                start_fen: Board::startpos().to_fen(),
                fault_engine: Some("ember"),
                fault_move: Some("a1a1".into()),
            },
        });
        let dialog2 = app2.error_dialog.clone().expect("forfeit must open a dialog");
        assert_eq!(dialog2.action, ErrorAction::Dismiss);
        assert_eq!(app2.match_records.len(), 1);
        assert_eq!(app2.match_records[0].result, "0-1");
    }

    #[test]
    fn analysis_fault_does_not_forfeit() {
        let mut app = App::new_headless();
        app.on_engine_event(EngineEvent::EngineFault {
            engine_id: "ember",
            move_uci: String::new(),
            reason: "engine panicked during search".into(),
            purpose: SearchPurpose::Analysis,
        });
        assert!(app.forfeited.is_none(), "analysis faults must not forfeit");
        let dialog = app.error_dialog.clone().expect("analysis fault still dialogues");
        assert_eq!(dialog.action, ErrorAction::Dismiss);
    }

    #[test]
    fn pgn_numbering_from_loaded_black_position() {
        let mut app = App::new_headless();
        app.set_mode(Mode::TwoPlayers);
        app.fen_input =
            "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 20".into();
        app.load_fen_from_input();
        assert!(app.engine_status.is_empty(), "{}", app.engine_status);
        assert!(app.try_move_uci("e7e5"));
        assert!(app.try_move_uci("g1f3"));
        let pgn = app.current_pgn();
        assert!(pgn.contains("20... e5 21. Nf3"), "{pgn}");
    }

    #[test]
    fn stale_match_move_ignored_after_new_game() {
        let mut app = App::new_headless();
        app.set_mode(Mode::EngineMatch);
        app.match_counter = 5;
        app.match_running = true;
        app.new_game(); // bumps match_counter, invalidating match 5 events
        assert!(!app.match_running);
        app.on_engine_event(EngineEvent::MatchMove {
            match_id: 5,
            game_index: 0,
            ply: 1,
            uci: "e2e4".into(),
            engine_id: "ember",
            nodes: 10,
            score: Score::Cp(20),
            book: false,
        });
        assert!(app.history.is_empty(), "stale match move must not land on the new board");
    }

    #[test]
    fn level_params_table() {
        assert_eq!(level_params(1), (1, 100));
        assert_eq!(level_params(2), (2, 250));
        assert_eq!(level_params(3), (3, 600));
        assert_eq!(level_params(4), (3, 800));
        assert_eq!(level_params(5), (4, 1500));
    }

    #[test]
    fn match_game_presets_are_even() {
        assert_eq!(MATCH_GAME_PRESETS, [2, 4, 8, 16, 32, 64, 128]);
        assert!(
            MATCH_GAME_PRESETS.iter().all(|n| n % 2 == 0),
            "even lengths give each engine White equally often"
        );
        let app = App::new_headless();
        assert!(
            MATCH_GAME_PRESETS.contains(&app.match_games),
            "the default match length must be one of the presets"
        );
    }

    #[test]
    fn match_budget_presets_are_powers_of_two() {
        assert_eq!(MATCH_DEPTH_PRESETS, [1, 2, 4, 8]);
        assert_eq!(
            MATCH_TIME_PRESETS_MS,
            [250, 500, 1000, 2000, 4000, 8000, 16000]
        );
        // Budget labels speak seconds (owner request): whole
        // seconds read "2s", tenths read "0.5s"/"1.5s", other
        // values keep the exact millisecond figure.
        assert_eq!(
            crate::r#match::MatchBudget::FixedTimeMs(500).label(),
            "time 0.5s per move"
        );
        assert_eq!(
            crate::r#match::MatchBudget::FixedTimeMs(2000).label(),
            "time 2s per move"
        );
        assert_eq!(
            crate::r#match::MatchBudget::FixedTimeMs(16000).label(),
            "time 16s per move"
        );
        assert_eq!(
            crate::r#match::MatchBudget::FixedTimeMs(1500).label(),
            "time 1.5s per move"
        );
        assert_eq!(
            crate::r#match::MatchBudget::FixedTimeMs(250).label(),
            "time 0.25s per move"
        );
        let app = App::new_headless();
        assert!(
            MATCH_DEPTH_PRESETS.contains(&app.match_depth),
            "default depth budget must be a preset"
        );
        assert!(
            MATCH_TIME_PRESETS_MS.contains(&app.match_time_ms),
            "default time budget must be a preset"
        );
    }

    #[test]
    fn vs_engine_replies_and_undo_returns_to_start() {
        let mut app = App::new_headless();
        app.settings.analysis_on = false;
        app.settings.coach_on = false;
        app.settings.level = 1;
        assert!(app.try_move_uci("e2e4"), "user move e2e4 must apply");
        assert_eq!(app.history.len(), 1);
        assert!(
            wait_for(&mut app, |a| a.history.len() >= 2),
            "ember at level 1 must reply within the timeout"
        );
        assert_eq!(app.board.turn(), Color::White);
        app.undo();
        assert!(app.history.is_empty());
        assert_eq!(app.board.to_fen(), Board::startpos().to_fen());
        assert_eq!(app.board.turn(), Color::White);
    }

    #[test]
    fn engine_match_runs_to_a_record() {
        let mut app = App::new_headless();
        app.set_mode(Mode::EngineMatch);
        app.match_games = 1;
        app.match_depth = 1;
        app.match_max_plies = 12;
        app.start_match();
        assert!(
            wait_for(&mut app, |a| !a.match_running && a.match_records.len() == 1),
            "1-game depth-1 match must finish"
        );
        assert!(app.match_records[0].moves_uci.len() <= 12);
    }

    #[test]
    fn saved_plies_counts_history_moves() {
        let text = "{\"history_uci\": [\"e2e4\", \"e7e5\", \"g1f3\"]}";
        assert_eq!(saved_plies(text), 3);
        assert_eq!(saved_plies("{}"), 0);
        assert_eq!(saved_plies("{\"history_uci\": []}"), 0);
    }
}
