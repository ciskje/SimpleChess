//! Slint UI (PLAN.md section 12): the only window (the legacy egui
//! fallback was removed 2026-12-22).
//! Searches and the match runner run on the shared engine thread
//! (`crate::engine::run_engine_thread`); a Slint `Timer` drains its
//! event channel, the feedback console channel and refreshes the view.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use shakmaty::{Color, Role};

use crate::analysis::{self, HangingPiece};
use crate::app::{
    sanitize_game_name, GameSave, Mode, MATCH_DEPTH_PRESETS, MATCH_GAME_PRESETS,
    MATCH_TIME_PRESETS_MS,
};
use crate::board::{Board as AppBoard, Color as PieceColor, Move, PieceKind, Square as AppSquare};
use crate::engine::{
    Candidate, EngineCmd, EngineEvent, EngineId, EngineInfo, Score, SearchPurpose,
    SearchRequest,
};
use crate::engines;
use crate::l10n;
use crate::log;
use crate::pieces;
use crate::r#match::{self as match_mod, GameRecord, MatchBudget, MatchRequest};
use crate::settings::Settings;

slint::include_modules!();

#[derive(Debug, Clone)]
struct DoneData {
    top: Vec<Candidate>,
    depth: u32,
    nodes: u64,
    chosen: String,
}

#[derive(Debug, Clone)]
enum MatchEventMsg {
    GameStarted { match_id: u64, game_index: u32, white: EngineId, black: EngineId, fen: String },
    MovePlayed { match_id: u64, game_index: u32, ply: u32, uci: String, engine_id: EngineId, nodes: u64, score: Score, book: bool },
    MoveEvaluated { match_id: u64, game_index: u32, ply: u32, score: Score },
    SearchProgress { match_id: u64, engine_id: EngineId, depth: u32, nodes: u64, candidates: Vec<Candidate> },
    GameEnded { match_id: u64, record: GameRecord },
    Ended { match_id: u64, games: Vec<GameRecord> },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum JobKind {
    Opponent,
    Analysis { hint: bool },
}

/// Latest completed-depth snapshot published by a search thread
/// (depth, nodes, top candidates) for live UI updates.
#[derive(Debug, Clone)]
struct ProgressSnap {
    depth: u32,
    nodes: u64,
    top: Vec<Candidate>,
}

struct PendingSearch {
    id: u64,
    engine_id: EngineId,
    hint: bool,
    cancel: Arc<AtomicBool>,
    progress: Arc<Mutex<ProgressSnap>>,
}

/// What the error dialog's primary button does: reason + solution
/// hint with a primary fix action.
#[derive(Debug, Clone, Copy, PartialEq)]
enum SlintErrorAction {
    ResetPosition,
    FocusFen,
    Dismiss,
}

/// Primary-button label for an error action (`None` = no primary
/// button, the dismiss case).
fn error_action_label(lang: &str, action: &SlintErrorAction) -> Option<String> {
    match action {
        SlintErrorAction::ResetPosition => Some(l10n::tr(lang, "app.new_game", &[])),
        SlintErrorAction::FocusFen => Some(l10n::tr(lang, "dialog.focus_fen", &[])),
        SlintErrorAction::Dismiss => None,
    }
}

fn copy_to_clipboard(text: &str) {
    match arboard::Clipboard::new() {
        Ok(mut clipboard) => {
            if let Err(e) = clipboard.set_text(text.to_string()) {
                log::add(&format!("clipboard set failed: {e}"));
            }
        }
        Err(e) => log::add(&format!("clipboard unavailable: {e}")),
    }
}

struct PendingCoach {
    before: Score,
    mover: PieceColor,
    best_san: String,
    captured: Option<PieceKind>,
    gives_check: bool,
}

struct UiState {
    settings: Settings,
    lang: String,
    board: AppBoard,
    fen_stack: Vec<String>,
    history: Vec<String>,
    san_history: Vec<String>,
    game_start_fen: String,
    game_start_fullmove: u32,
    mode: Mode,
    player_color: PieceColor,
    selected: Option<AppSquare>,
    targets: Vec<Move>,
    pending_promotion: Option<Vec<Move>>,
    last_move: Option<(AppSquare, AppSquare)>,
    hint_move: Option<String>,
    view_ply: Option<usize>,
    view_board: Option<AppBoard>,
    view_last: Option<(AppSquare, AppSquare)>,
    candidates: Vec<Candidate>,
    match_candidates: Vec<Candidate>,
    /// Latest rank-1..n list published by the pending opponent
    /// search (cleared on every opponent launch/cancel): feeds
    /// the yellow thinking arrow only, never the displayed
    /// evaluation (which follows the designated eval engine).
    opp_live_top: Vec<Candidate>,
    /// Squares of the opponent move just played (set at Done,
    /// before applying it): the dashed arrow stays on it until
    /// the next ranking supersedes it, so fast thinks (castling
    /// decisions, Depth-2 openings) still show the arrow around
    /// the move instead of never sampling it (owner report,
    /// third round). Cleared on opponent relaunch and cancels.
    opp_last_arrow: Option<(AppSquare, AppSquare)>,
    match_eval: Option<Score>,
    eval_trace: Vec<i32>,
    /// Material balance (White perspective, cp) parallel to
    /// `eval_trace` in match mode (pushed at the same points).
    material_trace: Vec<i32>,
    human_eval: Vec<i32>,
    /// Material balance parallel to `human_eval` (same ply indices).
    human_material: Vec<i32>,
    book_active: bool,
    analysis_pending: Option<PendingSearch>,
    opponent_pending: Option<PendingSearch>,
    request_counter: u64,
    search_depth: u32,
    thinking_engine: Option<EngineId>,
    thinking_nodes: u64,
    thinking_max_depth: u32,
    thinking_started: Option<Instant>,
    pending_coach: Option<PendingCoach>,
    coach_message: Option<String>,
    hanging: Vec<HangingPiece>,
    engine_status: String,
    forfeited: Option<String>,
    fen_input: String,
    engine_tx: mpsc::Sender<EngineCmd>,
    engine_rx: mpsc::Receiver<EngineEvent>,
    latest_analysis: Arc<AtomicU64>,
    latest_opponent: Arc<AtomicU64>,
    console_rx: Option<Arc<Mutex<mpsc::Receiver<crate::feedback::ConsoleMsg>>>>,
    #[cfg(debug_assertions)]
    debug_rx: Option<Arc<Mutex<mpsc::Receiver<crate::feedback::ConsoleMsg>>>>,
    snapshot_sig_stored: String,
    last_snapshot_check: Option<Instant>,
    squares_sig: RefCell<String>,
    /// Signature of every input `refresh_charts` reads (scalars plus
    /// full-content FNV-1a hashes of the eval/material traces and of
    /// the pinned score series): the chart properties are rebuilt only
    /// when it changes, so unchanged ticks skip the work.
    charts_sig: RefCell<String>,
    /// Selection signature for the native menu repeater models; a fresh
    /// model identity recreates the menu items with live `checked`
    /// bindings (Slint's activate setter removes a plain binding).
    menu_models_sig: RefCell<String>,
    /// Tick countdown for the native menu selection callbacks (including
    /// re-clicking the current item): waits two refresh ticks before
    /// replacing the models so Muda's cache first observes the checked
    /// property toggle, then applies the rebuilt fresh model.
    menu_models_refresh_ticks: std::cell::Cell<u8>,
    /// Signature of the opening sub-block inputs (resolved language plus
    /// a full-content FNV-1a hash of the UCI move history): the opening
    /// name is recomputed and republished only when it changes.
    opening_sig: RefCell<String>,
    /// FEN of the live board — the only input `material_info` reads
    /// (it iterates piece placement): the material texts are republished
    /// only when the FEN changes. Not the display board: match/engine
    /// moves apply to the live board even while history is browsed, and
    /// the display FEN would not track that.
    material_sig: RefCell<String>,
    /// Signature of the history-text sub-block inputs (resolved lang,
    /// SAN list, start FEN, start fullmove number).
    history_text_sig: RefCell<String>,
    /// Signature of the match progress/colors sub-block inputs (mode,
    /// match counters, both engine ids, flipped, lang). Engine display
    /// names are a pure function of the ids (static registry), so the
    /// ids cover them.
    match_texts_sig: RefCell<String>,
    /// Last status string published to the UI: `set_status` is skipped
    /// only when the freshly composed text is identical (the composed
    /// string is the output itself, so no input enumeration is needed).
    status_published: RefCell<String>,
    /// Signature of every input the two board side labels read (mode,
    /// match counters and engine ids, match-engine settings, player
    /// color, opponent engine, flipped, lang): the two side-label
    /// properties are republished only when it changes.
    labels_sig: RefCell<String>,
    /// Signature of the published score texts (show flag + both value
    /// strings): the three score properties are republished only when
    /// one of them changes.
    score_sig: RefCell<String>,
    /// Signature of the four published arrow path strings (board arrow
    /// line/head, thinking arrow line/head): all four are republished
    /// only when one of them changes.
    arrows_sig: RefCell<String>,
    /// Signature of the speed sub-block inputs (match delay, lang,
    /// paused flag): the three speed labels and the pause tooltip are
    /// republished only when it changes.
    speed_sig: RefCell<String>,
    /// Last standings text published to the UI: the set_ is skipped when
    /// the freshly composed text is identical (no separate record hash).
    standings_published: RefCell<String>,
    /// Last coach message published to the UI (`None` == hidden): both
    /// coach properties are republished only when the message changes.
    coach_published: RefCell<Option<String>>,
    thinking_sig: RefCell<String>,
    thinking_at: RefCell<Option<Instant>>,
    thinking_depth: RefCell<u32>,
    promo_sig: RefCell<String>,
    about_open: std::cell::Cell<bool>,
    pending_bounds: Option<(i32, i32, i32, i32)>,
    pending_bounds_since: Option<Instant>,
    images: HashMap<(Color, Role), slint::Image>,
    match_games: u32,
    match_delay_ms: u64,
    /// The one header budget (Depth/Time presets): shown in every
    /// mode except TwoPlayers and used by the VsEngine opponent,
    /// the match runner and the Hint.
    opp_budget_time: bool,
    opp_depth: u32,
    opp_time_ms: u64,
    opp_budget_sig: RefCell<String>,
    match_records: Vec<GameRecord>,
    match_running: bool,
    match_paused: bool,
    match_current: u32,
    match_total: u32,
    match_seed: u64,
    match_counter: u64,
    match_white_id: EngineId,
    match_black_id: EngineId,
    match_cancel: Option<Arc<AtomicBool>>,
    match_pause: Option<Arc<AtomicBool>>,
    /// Evaluator Arc shared with the live match runner (updated when
    /// the Analysis engine selection changes mid-match).
    match_eval_engine: Option<Arc<Mutex<EngineId>>>,
    /// Budget Arc shared with the live match runner (updated, with a
    /// pause, when the header Budget changes mid-run: owner decision
    /// 2026-12-28).
    match_budget: Option<Arc<Mutex<MatchBudget>>>,
    /// Mode that owns the live runner (a paused background runner is
    /// resumed back into this mode).
    match_owner_mode: Mode,
    /// One-shot flag for a continuation launch: `GameStarted` keeps the
    /// current board/history instead of starting a fresh game.
    preserve_history_for_next_game: bool,
    /// True while the single-game Engine vs Engine run is a handover
    /// continuation of a game that already had moves (kept through the
    /// run and after it, until the next game/load): `current_pgn` labels
    /// the event "SimpleChess handover".
    match_handover: bool,
    error_dialog: Option<SlintErrorAction>,
    export_text: String,
    game_name: String,
    game_files: Vec<(String, String, usize)>,
    pending_overwrite: Option<String>,
    main_win: slint::Weak<AppWindow>,
    error_win: slint::Weak<ErrorWindow>,
    about_win: slint::Weak<AboutWindow>,
    log_win: slint::Weak<TextWindow>,
    export_win: slint::Weak<TextWindow>,
    gamefiles_win: slint::Weak<GameFilesWindow>,
    fen_win: slint::Weak<FenDialogWindow>,
}

/// Replay `history[..plies]` from `start_fen`: board + last move.
fn board_after_ply(
    start_fen: &str,
    history: &[String],
    plies: usize,
) -> (AppBoard, Option<(AppSquare, AppSquare)>) {
    let mut board = AppBoard::from_fen(start_fen).unwrap_or_else(|_| AppBoard::startpos());
    let mut last = None;
    for uci in history.iter().take(plies) {
        let Some(m) = board.legal_moves().into_iter().find(|m| &m.uci == uci) else {
            break;
        };
        last = Some((m.from, m.to));
        let _ = board.play(&m);
    }
    (board, last)
}

/// Board side in logical px for a Slint client area (owner request
/// 2026-12-16): the bottom charts bar is fixed height and the
/// board row takes the remaining height, so the board scales square
/// to the row. Vertical budget outside the board: root padding 24
/// + root spacing 30 + command row 38 + mode row 36 + charts bar
/// 134 (20 title + 4 + 110 plot) + board label rows and gaps 60 =
/// 322; the promotion picker adds 60. Horizontal budget: padding
/// 24 + column gap 12 + label-row overhang 60 + right panel
/// minimum 320 = 416. Minimum 250px.
fn board_size_for(width: f32, height: f32, show_promotion: bool) -> f32 {
    let promotion = if show_promotion { 60.0 } else { 0.0 };
    let by_height = height - 322.0 - promotion;
    let by_width = width - 416.0;
    by_height.min(by_width).max(250.0)
}

/// Display-order square index from board-overlay pixel coords on a
/// `size` px square board (cells `size / 8`), `None` outside the
/// board. The board scales with the window (owner request
/// 2026-12-16), so the Slint TouchArea passes its own width.
fn square_idx_at(x: f32, y: f32, size: f32) -> Option<i32> {
    if !(size > 0.0) || x < 0.0 || y < 0.0 || x >= size || y >= size {
        return None;
    }
    let cell = size / 8.0;
    Some(((y / cell) as i32) * 8 + (x / cell) as i32)
}

fn engine_name_of(id: &str) -> String {
    engines::all_engines()
        .into_iter()
        .find(|i| i.id == id)
        .map(|i| engines::display_name(&i))
        .unwrap_or_else(|| id.to_string())
}

fn seed_now(tag: u64) -> u64 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    nanos ^ tag.wrapping_mul(0xD1B5_4A32_D192_ED03)
}

fn piece_l10n_key(kind: PieceKind) -> &'static str {
    match kind {
        PieceKind::Pawn => "piece.pawn",
        PieceKind::Knight => "piece.knight",
        PieceKind::Bishop => "piece.bishop",
        PieceKind::Rook => "piece.rook",
        PieceKind::Queen => "piece.queen",
        PieceKind::King => "app.none",
    }
}

fn load_window_icon() -> slint::Image {
    let decoded = image::load_from_memory(include_bytes!("../assets/icon.png"))
        .ok()
        .map(|img| img.to_rgba8());
    match decoded {
        Some(rgba) => {
            let (w, h) = (rgba.width(), rgba.height());
            let mut buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(w, h);
            buffer.make_mut_bytes().copy_from_slice(rgba.as_raw());
            slint::Image::from_rgba8(buffer)
        }
        None => slint::Image::default(),
    }
}

fn load_piece_images() -> HashMap<(Color, Role), slint::Image> {
    let mut map = HashMap::new();
    for (color, kind) in pieces::ALL {
        let role = match kind {
            PieceKind::King => Role::King,
            PieceKind::Queen => Role::Queen,
            PieceKind::Rook => Role::Rook,
            PieceKind::Bishop => Role::Bishop,
            PieceKind::Knight => Role::Knight,
            PieceKind::Pawn => Role::Pawn,
        };
        let scolor = match color {
            PieceColor::White => Color::White,
            PieceColor::Black => Color::Black,
        };
        if let Some(rgba) = image::load_from_memory(pieces::bytes_of(color, kind))
            .ok()
            .map(|img| img.to_rgba8())
        {
            let (w, h) = (rgba.width(), rgba.height());
            let mut buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(w, h);
            buffer.make_mut_bytes().copy_from_slice(rgba.as_raw());
            map.insert((scolor, role), slint::Image::from_rgba8(buffer));
        }
    }
    map
}

/// Fresh-launch mode from the persisted setting. Persisted `"match"`
/// and `"tournament"` deliberately start in VsEngine: no runner is
/// running at launch, so those modes would leave the board frozen with
/// dead clicks (the user switches to the mode and presses Play).
fn initial_mode(persisted: &str) -> Mode {
    match persisted {
        "analysis" => Mode::Analysis,
        "two" => Mode::TwoPlayers,
        "tournament" => Mode::VsEngine,
        _ => Mode::VsEngine,
    }
}

impl Drop for UiState {
    fn drop(&mut self) {
        self.cancel_searches();
        self.stop_match_internal();
        let _ = self.engine_tx.send(EngineCmd::Quit);
    }
}

impl UiState {
    fn new() -> Self {
        // Tests run isolated and deterministic, never touch the user's profile.
        #[cfg(test)]
        let mut settings = Settings::default();
        #[cfg(not(test))]
        let mut settings = Settings::load();
        settings.enforce_multicore_engines();
        let lang = l10n::resolve(&settings.language, l10n::system_locale().as_deref()).to_string();
        let mode = initial_mode(&settings.mode);
        let player_color = if settings.player_color == "black" {
            PieceColor::Black
        } else {
            PieceColor::White
        };
        let match_games = settings.match_games;
        let match_delay_ms = settings.match_delay_ms;
        let opp_budget_time = settings.opp_budget_time;
        let opp_depth = settings.opp_depth;
        let opp_time_ms = settings.opp_time_ms;
        let match_white_id = crate::app::static_engine_id(&settings.match_white);
        let match_black_id = crate::app::static_engine_id(&settings.match_black);
        let (engine_tx, engine_cmd_rx) = mpsc::channel();
        let (engine_event_tx, engine_rx) = mpsc::channel();
        let latest_analysis = Arc::new(AtomicU64::new(0));
        let latest_opponent = Arc::new(AtomicU64::new(0));
        {
            let la = latest_analysis.clone();
            let lo = latest_opponent.clone();
            std::thread::spawn(move || {
                crate::engine::run_engine_thread(engine_cmd_rx, engine_event_tx, la, lo);
            });
        }
        let mut state = UiState {
            settings,
            lang,
            board: AppBoard::startpos(),
            fen_stack: Vec::new(),
            history: Vec::new(),
            san_history: Vec::new(),
            game_start_fen: AppBoard::startpos().to_fen(),
            game_start_fullmove: 1,
            mode,
            player_color,
            selected: None,
            targets: Vec::new(),
            pending_promotion: None,
            last_move: None,
            hint_move: None,
            view_ply: None,
            view_board: None,
            view_last: None,
            candidates: Vec::new(),
            match_candidates: Vec::new(),
            opp_live_top: Vec::new(),
            opp_last_arrow: None,
            match_eval: None,
            eval_trace: Vec::new(),
            material_trace: Vec::new(),
            human_eval: Vec::new(),
            human_material: Vec::new(),
            book_active: false,
            analysis_pending: None,
            opponent_pending: None,
            request_counter: 0,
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
            fen_input: String::new(),
            engine_tx,
            engine_rx,
            latest_analysis,
            latest_opponent,
            console_rx: None,
            #[cfg(debug_assertions)]
            debug_rx: None,
            snapshot_sig_stored: String::new(),
            last_snapshot_check: None,
            squares_sig: RefCell::new(String::new()),
            charts_sig: RefCell::new(String::new()),
            menu_models_sig: RefCell::new(String::new()),
            menu_models_refresh_ticks: std::cell::Cell::new(0),
            opening_sig: RefCell::new(String::new()),
            material_sig: RefCell::new(String::new()),
            history_text_sig: RefCell::new(String::new()),
            match_texts_sig: RefCell::new(String::new()),
            status_published: RefCell::new(String::new()),
            labels_sig: RefCell::new(String::new()),
            score_sig: RefCell::new(String::new()),
            arrows_sig: RefCell::new(String::new()),
            speed_sig: RefCell::new(String::new()),
            standings_published: RefCell::new(String::new()),
            coach_published: RefCell::new(None),
            thinking_sig: RefCell::new(String::new()),
            thinking_at: RefCell::new(None),
            thinking_depth: RefCell::new(0),
            promo_sig: RefCell::new(String::new()),
            about_open: std::cell::Cell::new(false),
            pending_bounds: None,
            pending_bounds_since: None,
            images: load_piece_images(),
            match_games,
            match_delay_ms,
            opp_budget_time,
            opp_depth,
            opp_time_ms,
            opp_budget_sig: RefCell::new(String::new()),
            match_records: Vec::new(),
            match_running: false,
            match_paused: false,
            match_current: 0,
            match_total: 0,
            match_seed: 1,
            match_counter: 0,
            match_white_id,
            match_black_id,
            match_cancel: None,
            match_pause: None,
            match_eval_engine: None,
            match_budget: None,
            match_owner_mode: Mode::EngineMatch,
            preserve_history_for_next_game: false,
            match_handover: false,
            error_dialog: None,
            export_text: String::new(),
            game_name: String::new(),
            game_files: Vec::new(),
            pending_overwrite: None,
            main_win: slint::Weak::default(),
            error_win: slint::Weak::default(),
            about_win: slint::Weak::default(),
            log_win: slint::Weak::default(),
            export_win: slint::Weak::default(),
            gamefiles_win: slint::Weak::default(),
            fen_win: slint::Weak::default(),
        };
        state.refresh_hanging();
        state
    }

    fn tr(&self, key: &str, args: &[&str]) -> String {
        l10n::tr(&self.lang, key, args)
    }

    fn save_settings(&self) {
        #[cfg(not(test))]
        self.settings.save();
    }

    /// Toggle the engine-pool filter (multi-core vs single-core) and keep
    /// every selection inside the newly active pool.
    fn set_multicore(&mut self, multicore: bool) {
        let match_ids_before = (
            self.settings.match_white.clone(),
            self.settings.match_black.clone(),
        );
        self.settings.multicore = multicore;
        self.settings.enforce_multicore_engines();
        self.save_settings();
        self.sync_match_eval_engine();
        if self.mode.is_match_like() {
            self.match_eval = None;
            self.eval_trace.clear();
            self.material_trace.clear();
        } else {
            self.after_position_change();
        }
        let engines_changed = self.settings.match_white != match_ids_before.0
            || self.settings.match_black != match_ids_before.1;
        if engines_changed {
            self.restart_running_match_for_engine_change();
        }
    }

    fn sync_match_eval_engine(&self) {
        if !self.match_running {
            return;
        }
        if let Some(arc) = &self.match_eval_engine {
            let id = self.live_match_eval_engine_id();
            if let Ok(mut guard) = arc.lock() {
                *guard = id;
            }
        }
    }

    fn match_engine_changed(&mut self, white: bool, idx: i32) {
        let multicore = self.settings.multicore;
        let selected = engine_name_at(idx, multicore).to_string();
        let slot = if white {
            &mut self.settings.match_white
        } else {
            &mut self.settings.match_black
        };
        if *slot == selected {
            return;
        }
        *slot = selected;
        self.save_settings();
        self.restart_running_match_for_engine_change();
    }

    fn match_white_changed(&mut self, idx: i32) {
        self.match_engine_changed(true, idx);
    }

    fn match_black_changed(&mut self, idx: i32) {
        self.match_engine_changed(false, idx);
    }

    fn opponent_changed(&mut self, idx: i32) {
        let multicore = self.settings.multicore;
        let selected = engine_name_at(idx, multicore).to_string();
        let changed = self.settings.opponent_engine != selected;
        self.settings.opponent_engine = selected;
        self.save_settings();
        if changed
            && self.mode == Mode::VsEngine
            && !self.is_game_over()
            && self.board.turn() != self.player_color
            && !self.match_background_frozen()
        {
            self.after_position_change();
        }
    }

    fn analysis_engine_changed(&mut self, idx: i32) {
        let multicore = self.settings.multicore;
        let selected = if idx < 0 {
            "auto".to_string()
        } else {
            engine_name_at(idx, multicore).to_string()
        };
        if selected == self.settings.analysis_engine {
            self.sync_match_eval_engine();
            return;
        }
        self.settings.analysis_engine = selected;
        self.save_settings();
        self.sync_match_eval_engine();
        self.after_position_change();
    }

    /// Restart a live match runner in its owner mode with the newly
    /// selected engine pairing. A paused background runner belongs to
    /// another mode and is left alone.
    fn restart_running_match_for_engine_change(&mut self) {
        if !self.match_running || self.mode != self.match_owner_mode {
            return;
        }
        match self.mode {
            Mode::EngineMatch => {
                self.reset_board();
                self.send_match_request(
                    1,
                    AppBoard::startpos().to_fen(),
                    false,
                    Mode::EngineMatch,
                );
                log::add("match restarted: engine selection changed");
            }
            Mode::Tournament => {
                self.start_tournament();
                log::add("match restarted: engine selection changed");
            }
            _ => {}
        }
    }

    fn set_language(&mut self, setting: &str) {
        self.settings.language = setting.to_string();
        self.lang = l10n::resolve(setting, l10n::system_locale().as_deref()).to_string();
        self.save_settings();
    }

    fn is_game_over(&self) -> bool {
        self.board.is_checkmate() || self.board.is_stalemate() || self.board.is_draw()
    }

    /// Effective analysis/evaluation engine: `auto` follows the second
    /// match engine in Engine vs Engine mode, otherwise the first engine
    /// of the active core-mode pool (qwen4sc by default, qwen4 when the
    /// multi-core filter is on).
    fn analysis_engine_id(&self) -> EngineId {
        if self.settings.analysis_engine == "auto" {
            if self.mode.is_match_like() {
                return crate::app::static_engine_id(&self.settings.match_black);
            }
            return engines::engines_for_mode(self.settings.multicore)
                .first()
                .map(|i| i.id)
                .unwrap_or(engines::DEFAULT_ENGINE);
        }
        crate::app::static_engine_id(&self.settings.analysis_engine)
    }

    fn is_eval_engine(&self, id: &str) -> bool {
        id == self.analysis_engine_id()
    }

    /// Evaluator id for the live match runner. `auto` follows the
    /// runner's actual Black player independent of the current UI mode,
    /// so a background-paused Tournament keeps the engine pair it
    /// started with.
    fn live_match_eval_engine_id(&self) -> EngineId {
        if self.settings.analysis_engine == "auto" {
            self.match_black_id
        } else {
            crate::app::static_engine_id(&self.settings.analysis_engine)
        }
    }

    fn color_name(&self, c: PieceColor) -> String {
        match c {
            PieceColor::White => self.tr("app.white", &[]),
            PieceColor::Black => self.tr("app.black", &[]),
        }
    }

    fn refresh_hanging(&mut self) {
        self.hanging = analysis::hanging_pieces(&self.board);
    }

    /// A match/tournament paused in the background (mode switched
    /// away from its owner mode) freezes the shared board until it is
    /// resumed or stopped.
    fn match_background_frozen(&self) -> bool {
        self.match_running && self.mode != self.match_owner_mode
    }

    fn can_user_move(&self) -> bool {
        if self.match_background_frozen()
            || self.view_ply.is_some()
            || self.is_game_over()
            || self.mode.is_match_like()
        {
            return false;
        }
        match self.mode {
            Mode::VsEngine => {
                self.board.turn() == self.player_color && self.opponent_pending.is_none()
            }
            _ => true,
        }
    }

    /// Whether a move may be played from the currently displayed
    /// position (live board, or the browsed-back view): in
    /// VsEngine only on the player's turn at that position.
    fn can_move_at_display(&self) -> bool {
        if self.match_background_frozen() || self.mode.is_match_like() {
            return false;
        }
        let board = self.display_board();
        if board.is_checkmate() || board.is_stalemate() || board.is_draw() {
            return false;
        }
        match self.mode {
            Mode::EngineMatch | Mode::Tournament => false,
            Mode::VsEngine => board.turn() == self.player_color,
            _ => true,
        }
    }

    /// Play is enabled in every mode unless a background runner owns
    /// the frozen board or a match is running unpaused: it resumes a
    /// paused game, continues the current position in Engine vs
    /// Engine, or starts a new game/series.
    fn play_enabled(&self) -> bool {
        !self.match_background_frozen() && (!self.match_running || self.match_paused)
    }

    /// Pause controls a match that exists, in any mode: a match paused
    /// in the background by a mode change must stay pausable/resumable.
    fn pause_enabled(&self) -> bool {
        self.match_running
    }

    fn can_hint(&self) -> bool {
        !self.match_background_frozen()
            && !self.is_game_over()
            && !self.mode.is_match_like()
            && self.opponent_pending.is_none()
            && (self.mode != Mode::VsEngine || self.board.turn() == self.player_color)
    }

    fn thinking_best(&self) -> Option<&Candidate> {
        if self.mode.is_match_like() {
            self.match_candidates.first()
        } else {
            self.candidates.first()
        }
    }

    fn eval_white_share(&self) -> f32 {
        let score = self
            .candidates
            .first()
            .map(|c| c.score)
            .or_else(|| {
                if self.mode.is_match_like() {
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

    fn board_side_labels(&self) -> [(PieceColor, String); 2] {
        let name_for = |color: PieceColor| -> String {
            match self.mode {
                Mode::EngineMatch | Mode::Tournament => {
                    if self.match_total > 0 {
                        engine_name_of(if color == PieceColor::White {
                            self.match_white_id
                        } else {
                            self.match_black_id
                        })
                    } else if color == PieceColor::White {
                        engine_name_of(&self.settings.match_white)
                    } else {
                        engine_name_of(&self.settings.match_black)
                    }
                }
                Mode::VsEngine => {
                    if color == self.player_color {
                        self.tr("app.human", &[])
                    } else {
                        engine_name_of(&self.settings.opponent_engine)
                    }
                }
                Mode::Analysis | Mode::TwoPlayers => self.tr("app.human", &[]),
            }
        };
        let top = if self.settings.flipped {
            PieceColor::White
        } else {
            PieceColor::Black
        };
        let bottom = top.opposite();
        [(top, name_for(top)), (bottom, name_for(bottom))]
    }

    /// Whether `color` is to move on the displayed board (the
    /// yellow turn rectangle around its side label).
    fn turn_highlight(&self, color: PieceColor) -> bool {
        let board = self.display_board();
        board.turn() == color
            && !board.is_checkmate()
            && !board.is_stalemate()
            && !board.is_draw()
    }

    /// Whether `color` is played by a CPU in the current mode.
    fn side_is_cpu(&self, color: PieceColor) -> bool {
        match self.mode {
            Mode::EngineMatch | Mode::Tournament => true,
            Mode::VsEngine => color != self.player_color,
            Mode::Analysis | Mode::TwoPlayers => false,
        }
    }

    /// Whether a CPU is currently thinking for `color` on the
    /// live position (its turn spinner): the VsEngine opponent
    /// search pending, or a running unpaused match. Paused or
    /// finished games never spin.
    fn cpu_thinking(&self, color: PieceColor) -> bool {
        if self.view_ply.is_some()
            || !self.side_is_cpu(color)
            || !self.turn_highlight(color)
        {
            return false;
        }
        match self.mode {
            Mode::VsEngine => self.opponent_pending.is_some(),
            Mode::EngineMatch | Mode::Tournament => self.match_running && !self.match_paused,
            Mode::Analysis | Mode::TwoPlayers => false,
        }
    }

    /// Spinner position (0..8) from the wall clock: one step
    /// every 75 ms, i.e. one revolution per 600 ms. Discrete
    /// positions on purpose: the software renderer ignores item
    /// rotation, so the .slint ring steps a dot through 8
    /// fixed spots instead of rotating it.
    fn spinner_step(&self) -> i32 {
        let ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64);
        ((ms / 75) % 8) as i32
    }

    /// Current pinned evaluation as signed white-centric
    /// centipawns (mate as M-notation), same source as the
    /// pinned score line above the panel: shown next to the
    /// Evaluation chart heading.
    fn pinned_eval_cp(&self) -> Option<String> {
        let score = self
            .candidates
            .first()
            .map(|best| best.score)
            .or_else(|| {
                if self.mode.is_match_like() {
                    self.match_eval
                } else {
                    None
                }
            })?;
        Some(match score {
            Score::Cp(cp) => format!("{cp:+}"),
            m => m.format(),
        })
    }

    fn status_text(&self) -> String {
        if let Some(f) = &self.forfeited {
            return f.clone();
        }
        if self.board.is_checkmate() {
            let winner = self.color_name(self.board.turn().opposite());
            return self.tr("app.checkmate", &[&winner]);
        }
        if self.board.is_stalemate() {
            return self.tr("app.stalemate", &[]);
        }
        if self.board.is_draw() {
            return self.tr("app.draw", &[]);
        }
        let mut s = format!("{}: {}", self.tr("app.turn", &[]), self.color_name(self.board.turn()));
        if self.board.is_check() {
            s.push_str(&format!(" — {}", self.tr("app.check", &[])));
        }
        s
    }

    fn clear_thinking(&mut self) {
        self.thinking_engine = None;
        self.thinking_nodes = 0;
        self.thinking_max_depth = 0;
        self.thinking_started = None;
        self.book_active = false;
    }

    fn cancel_searches(&mut self) {
        // Invalidate queued requests with the sentinel id 0 (real ids
        // start at 1) and flip each pending search's own write-once
        // cancel token; the engine thread never resets tokens.
        self.latest_analysis.store(0, Ordering::Relaxed);
        self.latest_opponent.store(0, Ordering::Relaxed);
        if let Some(p) = &self.analysis_pending {
            p.cancel.store(true, Ordering::Relaxed);
        }
        if let Some(p) = &self.opponent_pending {
            p.cancel.store(true, Ordering::Relaxed);
        }
        self.analysis_pending = None;
        self.opponent_pending = None;
        self.opp_live_top.clear();
        self.opp_last_arrow = None;
        self.clear_thinking();
        self.pending_coach = None;
    }

    fn start_search(
        &mut self,
        kind: JobKind,
        engine_id: EngineId,
        purpose: SearchPurpose,
        multipv: u32,
        depth: u32,
        time_ms: u64,
    ) {
        let slot = match kind {
            JobKind::Opponent => &mut self.opponent_pending,
            JobKind::Analysis { .. } => &mut self.analysis_pending,
        };
        if let Some(old) = slot.take() {
            old.cancel.store(true, Ordering::Relaxed);
        }
        if kind == JobKind::Opponent {
            self.opp_live_top.clear();
            self.opp_last_arrow = None;
        }
        self.request_counter += 1;
        let id = self.request_counter;
        // Fresh per-request write-once cancel token: cancelling one
        // search never affects another pending search or match.
        let cancel = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(Mutex::new(ProgressSnap {
            depth: 0,
            nodes: 0,
            top: Vec::new(),
        }));
        self.thinking_started = Some(Instant::now());
        self.thinking_engine = Some(engine_id);
        self.thinking_nodes = 0;
        self.thinking_max_depth = depth;
        self.book_active = false;
        let pending = PendingSearch {
            id,
            engine_id,
            hint: matches!(kind, JobKind::Analysis { hint: true }),
            cancel: cancel.clone(),
            progress: progress.clone(),
        };
        match kind {
            JobKind::Opponent => self.opponent_pending = Some(pending),
            JobKind::Analysis { .. } => self.analysis_pending = Some(pending),
        }
        let fen = self.board.to_fen();
        let seed = seed_now(id);
        match kind {
            JobKind::Opponent => self.latest_opponent.store(id, Ordering::Relaxed),
            JobKind::Analysis { .. } => self.latest_analysis.store(id, Ordering::Relaxed),
        }
        let _ = self.engine_tx.send(EngineCmd::Search(
            SearchRequest {
                engine_id,
                fen,
                request_id: id,
                purpose,
                multipv,
                max_depth: depth,
                time_ms,
                seed,
            },
            cancel,
        ));
    }

    /// The one header budget as a runner budget: single source
    /// for the VsEngine opponent, the match runner and the Hint.
    fn budget(&self) -> MatchBudget {
        if self.opp_budget_time {
            MatchBudget::FixedTimeMs(self.opp_time_ms)
        } else {
            MatchBudget::FixedDepth(self.opp_depth)
        }
    }

    /// Header Budget kind selector (Depth/Time). Re-selecting the
    /// current kind is a no-op.
    fn budget_kind_changed(&mut self, idx: i32) {
        let new_time = idx == 1;
        if self.opp_budget_time == new_time {
            return;
        }
        self.opp_budget_time = new_time;
        self.settings.opp_budget_time = new_time;
        self.opp_budget_sig.replace(String::new());
        self.save_settings();
        self.on_budget_changed();
    }

    /// Header Budget value selector (depth/time preset for the
    /// active kind). Re-selecting the current value is a no-op, so
    /// combo refreshes never pause a live runner spuriously.
    fn budget_value_changed(&mut self, idx: i32) {
        let i = idx.max(0) as usize;
        let changed = if self.opp_budget_time {
            let v = MATCH_TIME_PRESETS_MS.get(i).copied().unwrap_or(1000);
            if v == self.opp_time_ms {
                false
            } else {
                self.opp_time_ms = v;
                self.settings.opp_time_ms = v;
                true
            }
        } else {
            let v = MATCH_DEPTH_PRESETS.get(i).copied().unwrap_or(2);
            if v == self.opp_depth {
                false
            } else {
                self.opp_depth = v;
                self.settings.opp_depth = v;
                true
            }
        };
        if !changed {
            return;
        }
        self.save_settings();
        self.on_budget_changed();
    }

    /// A real budget change (owner decision 2026-12-28): publish it
    /// to the live runner's shared budget and pause the runner at
    /// the next move boundary, so Play resumes with the new budget
    /// from the next move — immediately, with no series restart.
    /// Without a runner, a VsEngine opponent search pending on the
    /// opponent's turn restarts at once with the new budget (the
    /// next opponent move would pick it up anyway).
    fn on_budget_changed(&mut self) {
        if let Some(arc) = &self.match_budget {
            if let Ok(mut guard) = arc.lock() {
                *guard = self.budget();
            }
        }
        if self.match_running {
            if !self.match_paused {
                self.match_paused = true;
                if let Some(p) = &self.match_pause {
                    p.store(true, Ordering::Relaxed);
                }
                self.thinking_started = None;
                log::add("match paused: budget changed");
            }
            return;
        }
        if self.mode == Mode::VsEngine
            && !self.is_game_over()
            && self.board.turn() != self.player_color
            && !self.match_background_frozen()
        {
            self.after_position_change();
        }
    }

    /// Hint search budget: the header budget everywhere the
    /// budget is shown; TwoPlayers (no budget UI) keeps the
    /// fixed depth-4 suggestion.
    fn hint_params(&self) -> (u32, u64) {
        if self.mode == Mode::TwoPlayers {
            (4, 1500)
        } else {
            self.budget().search_params()
        }
    }

    fn start_analysis(&mut self, hint: bool) {
        let engine_id = self.analysis_engine_id();
        if self.mode == Mode::Analysis && !hint {
            // Continuous analysis: effectively unbounded (1h
            // deadline, depth cap 64), cancelled by any position
            // or mode change; progress publishes live from poll().
            self.start_search(
                JobKind::Analysis { hint },
                engine_id,
                SearchPurpose::Analysis,
                3,
                64,
                3_600_000,
            );
        } else if hint {
            let (depth, time_ms) = self.hint_params();
            self.start_search(JobKind::Analysis { hint }, engine_id, SearchPurpose::Analysis, 3, depth, time_ms);
        } else {
            self.start_search(JobKind::Analysis { hint }, engine_id, SearchPurpose::Analysis, 3, 4, 1200);
        }
    }

    fn start_opponent(&mut self, merged_analysis: bool) {
        let engine_id = crate::app::static_engine_id(&self.settings.opponent_engine.clone());
        // Direct budget like a tournament (Depth/Time chosen in the
        // panel): best-move policy, depth/time from the budget.
        let budget = self.budget();
        let (depth, time_ms) = budget.search_params();
        if merged_analysis {
            self.start_search(
                JobKind::Opponent,
                engine_id,
                SearchPurpose::Opponent { level: 5 },
                3,
                depth,
                time_ms,
            );
        } else {
            self.start_search(
                JobKind::Opponent,
                engine_id,
                SearchPurpose::Opponent { level: 5 },
                1,
                depth,
                time_ms,
            );
        }
    }

    fn after_position_change(&mut self) {
        if self.match_background_frozen() || self.is_game_over() || self.mode.is_match_like() {
            return;
        }
        match self.mode {
            Mode::VsEngine => {
                if self.board.turn() != self.player_color {
                    let same_engine = crate::app::static_engine_id(&self.settings.opponent_engine)
                        == self.analysis_engine_id();
                    if same_engine && self.settings.analysis_on {
                        self.start_opponent(true);
                    } else {
                        if self.settings.analysis_on || self.settings.coach_on {
                            self.start_analysis(false);
                        }
                        self.start_opponent(false);
                    }
                } else if self.settings.analysis_on {
                    self.start_analysis(false);
                }
            }
            Mode::Analysis => {
                self.start_analysis(false);
            }
            Mode::TwoPlayers | Mode::EngineMatch | Mode::Tournament => {}
        }
    }

    fn play_recorded(&mut self, m: Move, push_undo: bool) -> bool {
        if push_undo {
            self.fen_stack.push(self.board.to_fen());
        }
        let san = self.board.san_of(&m);
        if self.board.play(&m).is_err() {
            if push_undo {
                self.fen_stack.pop();
            }
            return false;
        }
        self.history.push(m.uci.clone());
        self.san_history.push(san);
        self.last_move = Some((m.from, m.to));
        self.refresh_hanging();
        self.selected = None;
        self.targets.clear();
        self.pending_promotion = None;
        true
    }

    fn finish_coach_from_candidates(&mut self, after_candidates: &[Candidate]) {
        let Some(p) = self.pending_coach.take() else {
            return;
        };
        let after = after_candidates.first().map(|c| c.score).or_else(|| {
            if self.board.is_checkmate() {
                let n = if p.mover == PieceColor::White { 1 } else { -1 };
                Some(Score::Mate(n))
            } else {
                None
            }
        });
        let Some(after) = after else { return };
        let loss = analysis::cp_loss(p.before, after, p.mover);
        let class = analysis::classify(loss);
        let loss_text = if loss == 0 {
            "0.00".to_string()
        } else {
            format!("-{:.2}", loss as f64 / 100.0)
        };
        let mut msg = match class {
            analysis::MoveClass::Best | analysis::MoveClass::Good => self.tr(class.l10n_key(), &[]),
            _ => self.tr(class.l10n_key(), &[&loss_text, &p.best_san]),
        };
        if let Some(kind) = p.captured {
            let piece_name = self.tr(piece_l10n_key(kind), &[]);
            msg.push_str(&format!(" {}", self.tr("coach.capture", &[&piece_name])));
        }
        if p.gives_check {
            msg.push_str(&format!(" {}", self.tr("coach.check_fact", &[])));
        }
        log::add(&format!("coach loss={loss} class={class:?}: {msg}"));
        self.coach_message = Some(msg);
    }

    fn apply_engine_uci(&mut self, uci: &str) {
        if uci.is_empty() {
            return;
        }
        if let Some(m) = self.board.legal_moves().into_iter().find(|m| m.uci == uci) {
            self.play_recorded(m, true);
        }
    }

    fn apply_user_move(&mut self, m: Move) {
        if !self.can_user_move() {
            return;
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
            return;
        }
        self.cancel_searches();
        if let Some((before, best_san)) = coach_before {
            self.pending_coach = Some(PendingCoach {
                before,
                mover,
                best_san,
                captured: captured_kind,
                gives_check: self.board.is_check(),
            });
        }
        log::add(&format!(
            "move {} fen={}",
            self.history.last().cloned().unwrap_or_default(),
            self.board.to_fen()
        ));
        self.candidates.clear();
        self.search_depth = 0;
        self.hint_move = None;
        self.after_position_change();
    }

    fn display_square(&self, idx: u8) -> AppSquare {
        let col = idx % 8;
        let row = idx / 8;
        let file = if self.settings.flipped { 7 - col } else { col };
        let rank = if self.settings.flipped { row } else { 7 - row };
        AppSquare::from_coords(file, rank)
    }

    /// Attempt the selected piece's move to `sq` (promotion opens
    /// the picker). Shared by click-click and drag-release.
    fn try_move_selected(&mut self, sel: AppSquare, sq: AppSquare) {
        let dest: Vec<Move> = self
            .targets
            .iter()
            .filter(|m| m.from == sel && m.to == sq)
            .cloned()
            .collect();
        if dest.len() > 1 {
            // Promotion choice: the picker row under the board
            // applies the selected move. Options are ordered
            // Queen/Rook/Bishop/Knight here so picker indices
            // match this vector.
            let mut dest = dest;
            dest.sort_by_key(|m| match m.promotion {
                Some(PieceKind::Queen) => 0,
                Some(PieceKind::Rook) => 1,
                Some(PieceKind::Bishop) => 2,
                Some(PieceKind::Knight) => 3,
                _ => 4,
            });
            self.pending_promotion = Some(dest);
            return;
        }
        if let Some(m) = dest.into_iter().next() {
            self.adopt_view_as_live();
            self.apply_user_move(m);
        }
    }

    /// Pointer press on a board square: select our piece there.
    /// Pressing elsewhere keeps any existing selection so the
    /// following release can still move (click-click flow).
    fn press_square(&mut self, idx: i32) {
        if idx < 0 || idx >= 64 {
            return;
        }
        let sq = self.display_square(idx as u8);
        if self.pending_promotion.is_some() {
            return;
        }
        if self.view_ply.is_some() {
            if !self.can_move_at_display() {
                return;
            }
        } else if !self.can_user_move() {
            return;
        }
        if self.selected == Some(sq) {
            return;
        }
        if let Some((color, _)) = self.display_board().piece_at(sq) {
            if color == self.display_board().turn() {
                let targets = self.display_board().legal_from(sq);
                self.selected = Some(sq);
                self.targets = targets;
            }
        }
    }

    /// Pointer release on a board square: move the selected piece
    /// here when it differs from the press square (drag-release;
    /// a plain click on the target also lands here).
    fn release_square(&mut self, idx: i32) {
        if idx < 0 || idx >= 64 {
            return;
        }
        let sq = self.display_square(idx as u8);
        if self.pending_promotion.is_some() {
            return;
        }
        if self.view_ply.is_some() {
            if !self.can_move_at_display() {
                return;
            }
        } else if !self.can_user_move() {
            return;
        }
        let Some(sel) = self.selected else {
            return;
        };
        if sq != sel {
            self.try_move_selected(sel, sq);
        }
    }

    fn display_board(&self) -> &AppBoard {
        self.view_board.as_ref().unwrap_or(&self.board)
    }

    fn display_last_move(&self) -> Option<(AppSquare, AppSquare)> {
        if self.view_ply.is_some() {
            self.view_last
        } else {
            self.last_move
        }
    }

    fn clear_view(&mut self) {
        self.view_ply = None;
        self.view_board = None;
        self.view_last = None;
    }

    fn set_view_ply(&mut self, n: usize) {
        if n >= self.history.len() {
            self.clear_view();
            return;
        }
        let (board, last) = board_after_ply(&self.game_start_fen, &self.history, n);
        self.view_board = Some(board);
        self.view_last = last;
        self.view_ply = Some(n);
        self.selected = None;
        self.targets.clear();
    }

    /// Playing a move from a browsed-back position makes that
    /// position live again: truncate the future, cancel pending
    /// searches, and resume normal play from there.
    fn adopt_view_as_live(&mut self) {
        let Some(n) = self.view_ply else {
            return;
        };
        self.cancel_searches();
        if let Some(vb) = self.view_board.take() {
            self.board = vb;
        }
        self.history.truncate(n);
        self.san_history.truncate(n);
        self.fen_stack.truncate(n);
        self.human_eval.truncate(n);
        self.human_material.truncate(n);
        self.last_move = self.view_last.take();
        self.view_ply = None;
        self.candidates.clear();
        self.search_depth = 0;
        self.hint_move = None;
        self.pending_coach = None;
        self.coach_message = None;
        self.refresh_hanging();
    }

    /// Ply count where this game's opening phase ends (startpos
    /// games only; 0 for loaded positions).
    fn opening_end(&self) -> usize {
        if self.game_start_fen != AppBoard::startpos().to_fen() {
            return 0;
        }
        match_mod::opening_end_ply(&self.history)
    }

    /// Book lines consistent with the current history that still
    /// have moves to play (startpos games only).
    fn consistent_book_lines(&self) -> Vec<&'static [&'static str]> {
        if self.game_start_fen != AppBoard::startpos().to_fen() {
            return Vec::new();
        }
        match_mod::OPENING_BOOK
            .iter()
            .copied()
            .filter(|line| {
                line.len() > self.history.len()
                    && line
                        .iter()
                        .zip(self.history.iter())
                        .all(|(b, h)| b == h)
            })
            .collect()
    }

    /// Advance the live game along a randomly chosen book line
    /// consistent with the current history, to the end of the
    /// opening; normal play (opponent/analysis) resumes after.
    fn play_random_opening(&mut self) {
        if self.view_ply.is_some() || self.mode.is_match_like() || self.is_game_over() {
            return;
        }
        let candidates = self.consistent_book_lines();
        if candidates.is_empty() {
            return;
        }
        let line = candidates[(seed_now(0xA17) as usize) % candidates.len()];
        let start = self.history.len();
        self.cancel_searches();
        self.candidates.clear();
        self.search_depth = 0;
        self.hint_move = None;
        self.coach_message = None;
        for uci in &line[start..] {
            let Some(m) = self
                .board
                .legal_moves()
                .into_iter()
                .find(|m| m.uci == *uci)
            else {
                break;
            };
            if !self.play_recorded(m, true) {
                break;
            }
        }
        log::add(&format!(
            "random opening advanced to ply {} ({})",
            self.history.len(),
            self.history.join(" ")
        ));
        self.after_position_change();
    }

    fn history_opening_end(&mut self) {
        if self.view_ply.is_some() {
            let end = self.opening_end();
            self.set_view_ply(end);
        }
    }

    fn history_back(&mut self) {
        let len = self.history.len();
        if len == 0 {
            return;
        }
        let cur = self.view_ply.unwrap_or(len);
        if cur > 0 {
            self.set_view_ply(cur - 1);
        }
    }

    fn history_forward(&mut self) {
        if let Some(n) = self.view_ply {
            self.set_view_ply(n + 1);
        }
    }

    /// Clear stale match series/progress/trace/handover state on board
    /// reset, FEN load and saved-game load so standings, results and
    /// handover provenance from a previous run never leak into the next
    /// game.
    fn clear_match_records_state(&mut self) {
        self.match_records.clear();
        self.match_current = 0;
        self.match_total = 0;
        self.match_eval = None;
        self.eval_trace.clear();
        self.material_trace.clear();
        self.match_handover = false;
    }

    fn reset_board(&mut self) {
        self.preserve_history_for_next_game = false;
        self.clear_match_records_state();
        self.forfeited = None;
        self.clear_view();
        self.coach_message = None;
        self.pending_coach = None;
        self.clear_thinking();
        self.game_start_fen = AppBoard::startpos().to_fen();
        self.board = AppBoard::startpos();
        self.game_start_fullmove = 1;
        self.fen_stack.clear();
        self.history.clear();
        self.san_history.clear();
        self.selected = None;
        self.targets.clear();
        self.pending_promotion = None;
        self.last_move = None;
        self.candidates.clear();
        self.search_depth = 0;
        self.hint_move = None;
        self.human_eval.clear();
        self.human_material.clear();
        self.refresh_hanging();
    }

    /// Pause/Resume toggle (the Pause transport button): works
    /// in any mode while a match runs; resuming from a human mode
    /// returns to the match view first (`set_mode` keeps the
    /// pause), so the runner never plays unseen behind Analysis.
    fn toggle_match_pause(&mut self) {
        if !self.match_running {
            return;
        }
        if self.match_paused && self.mode != self.match_owner_mode {
            self.set_mode(self.match_owner_mode);
        }
        self.match_paused = !self.match_paused;
        if let Some(p) = &self.match_pause {
            p.store(self.match_paused, Ordering::Relaxed);
        }
        log::add(if self.match_paused {
            "match paused by user"
        } else {
            "match resumed by user"
        });
    }

    fn stop_match_internal(&mut self) {
        if let Some(c) = &self.match_cancel {
            c.store(true, Ordering::Relaxed);
        }
        if let Some(p) = &self.match_pause {
            p.store(false, Ordering::Relaxed);
        }
        self.match_running = false;
        self.match_paused = false;
        self.match_eval_engine = None;
        self.match_budget = None;
        self.preserve_history_for_next_game = false;
        self.thinking_started = None;
        // Invalidate the stopped runner: its late events carry the old
        // match id and are discarded after a quick Play restart.
        self.match_counter += 1;
    }

    fn new_game(&mut self) {
        self.cancel_searches();
        self.stop_match_internal();
        self.reset_board();
        if self.settings.player_color == "random" {
            self.player_color = if seed_now(9) % 2 == 0 {
                PieceColor::White
            } else {
                PieceColor::Black
            };
        } else {
            self.player_color = if self.settings.player_color == "black" {
                PieceColor::Black
            } else {
                PieceColor::White
            };
        }
        self.after_position_change();
    }

    fn undo(&mut self) {
        if self.mode.is_match_like() || self.match_background_frozen() {
            return;
        }
        self.cancel_searches();
        self.clear_view();
        let max_pops = if self.mode == Mode::VsEngine { 2 } else { 1 };
        for _ in 0..max_pops {
            let Some(fen) = self.fen_stack.pop() else { break };
            if let Ok(b) = AppBoard::from_fen(&fen) {
                self.board = b;
            }
            self.history.pop();
            self.san_history.pop();
            self.last_move = None;
            if self.mode == Mode::VsEngine && self.board.turn() == self.player_color {
                break;
            }
        }
        self.human_eval.truncate(self.history.len());
        self.human_material.truncate(self.history.len());
        self.selected = None;
        self.targets.clear();
        self.candidates.clear();
        self.search_depth = 0;
        self.hint_move = None;
        self.coach_message = None;
        self.refresh_hanging();
        self.after_position_change();
    }

    fn set_mode(&mut self, mode: Mode) {
        if self.mode == mode {
            return;
        }
        self.cancel_searches();
        // Leaving Engine vs Engine stops its single-game runner at the
        // current position: the board and move list stay intact (Play
        // continues from here) and no paused runner can freeze a human
        // mode that has no Stop button.
        if self.match_running
            && self.match_owner_mode == Mode::EngineMatch
            && mode != Mode::EngineMatch
        {
            self.stop_match_internal();
            log::add("single game stopped by mode change");
        } else if self.match_running && !self.match_paused {
            // A running Tournament series is paused in the background
            // instead of cancelled: the runner stays alive (paused)
            // and Play resumes it back in Tournament.
            self.match_paused = true;
            if let Some(p) = &self.match_pause {
                p.store(true, Ordering::Relaxed);
            }
            self.thinking_started = None;
            log::add("match paused by mode change");
        }
        self.forfeited = None;
        self.mode = mode;
        self.settings.mode = match mode {
            Mode::VsEngine => "engine".into(),
            Mode::EngineMatch => "match".into(),
            Mode::Analysis => "analysis".into(),
            Mode::TwoPlayers => "two".into(),
            Mode::Tournament => "tournament".into(),
        };
        self.save_settings();
        log::add(&format!("mode -> {:?}", self.mode));
        self.selected = None;
        self.targets.clear();
        self.candidates.clear();
        self.search_depth = 0;
        self.hint_move = None;
        self.after_position_change();
    }

    fn load_fen(&mut self, fen: &str) {
        match AppBoard::from_fen(fen) {
            Ok(b) => {
                self.cancel_searches();
                self.stop_match_internal();
                self.clear_match_records_state();
                self.forfeited = None;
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
                self.clear_view();
                self.human_eval.clear();
                self.human_material.clear();
                self.coach_message = None;
                self.refresh_hanging();
                log::add("loaded position from FEN");
                self.after_position_change();
            }
            Err(e) => {
                self.engine_status = e.clone();
                log::add(&format!("FEN load failed: {e}"));
                self.show_error(
                    self.tr("error.fen_invalid", &[]),
                    e,
                    self.tr("error.fen_hint", &[]),
                    SlintErrorAction::FocusFen,
                );
            }
        }
    }

    fn new_game_as(&mut self, color: &str) {
        self.settings.player_color = color.to_string();
        self.save_settings();
        self.new_game();
    }

    /// Open the (single) error dialog with reason + solution hint —
    /// Single error-dialog path (AGENTS.md §Error dialogs). Every
    /// user-facing error goes through here, never status-bar only.
    fn show_error(
        &mut self,
        title: String,
        message: String,
        hint: String,
        action: SlintErrorAction,
    ) {
        log::add(&format!("error dialog: {title}: {message}"));
        let show_log_button = matches!(action, SlintErrorAction::ResetPosition);
        let action_label = error_action_label(&self.lang, &action);
        self.error_dialog = Some(action);
        if let Some(win) = self.error_win.upgrade() {
            win.set_err_title(title.into());
            win.set_win_theme(self.settings.theme.as_str().into());
            win.set_err_message(message.into());
            win.set_err_hint(hint.into());
            win.set_show_action(action_label.is_some());
            win.set_action_label(action_label.unwrap_or_default().into());
            win.set_show_log_button(show_log_button);
            win.set_log_label(self.tr("help.show_log", &[]).into());
            win.set_close_label(self.tr("dialog.close", &[]).into());
            let _ = win.show();
        }
    }

    fn dismiss_error(&mut self) {
        self.error_dialog = None;
        if let Some(win) = self.error_win.upgrade() {
            let _ = win.hide();
        }
    }

    fn apply_error_action(&mut self) {
        let Some(action) = self.error_dialog else {
            return;
        };
        match action {
            SlintErrorAction::ResetPosition => {
                self.dismiss_error();
                self.new_game();
            }
            SlintErrorAction::FocusFen => {
                self.dismiss_error();
                if let Some(ui) = self.main_win.upgrade() {
                    ui.invoke_focus_fen();
                }
            }
            SlintErrorAction::Dismiss => self.dismiss_error(),
        }
    }

    fn about_text(&self) -> String {
        let mut controls = self.tr("about.controls", &[]);
        controls.push('\n');
        controls.push_str(&self.tr("dialog.about_commands", &[]));
        let mut engines_text = self.tr("app.engines", &[]);
        for (multicore, heading) in [(true, "app.multicore"), (false, "about.singlecore")] {
            engines_text.push_str("\n\n");
            engines_text.push_str(&self.tr(heading, &[]));
            for info in engines::engines_for_mode(multicore) {
                engines_text.push_str(&format!(
                    "\n• {} {} [{}] — {}",
                    engines::display_name(&info),
                    info.version,
                    info.id,
                    self.tr(info.description_key, &[])
                ));
                let feats: Vec<String> = engines::feature_keys(&info)
                    .iter()
                    .map(|k| self.tr(k, &[]))
                    .collect();
                if !feats.is_empty() {
                    engines_text.push_str(&format!("\n    {}", feats.join(" · ")));
                }
            }
        }
        format!("{controls}\n\n{engines_text}")
    }

    fn log_text(&self) -> String {
        let mut s = format!(
            "SimpleChess   v{}\nopen: {}\nplatform: {} / {}\n\n=== Engine ===\nopponent: {} · analysis: {}\n\n=== Saved settings ===\n{}\n\n=== Event log ===\n",
            crate::version::FULL,
            "session",
            std::env::consts::OS,
            std::env::consts::ARCH,
            self.settings.opponent_engine,
            self.settings.analysis_engine,
            self.settings.to_json().trim(),
        );
        let lines = log::lines();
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

    fn open_fen_dialog(&self) {
        if let Some(win) = self.fen_win.upgrade() {
            win.set_win_title(self.tr("file.load_fen", &[]).into());
            win.set_win_theme(self.settings.theme.as_str().into());
            win.set_load_label(self.tr("app.load_position", &[]).into());
            win.set_close_label(self.tr("dialog.close", &[]).into());
            win.set_fen_text(self.fen_input.as_str().into());
            let _ = win.show();
        }
    }

    fn open_about(&self) {
        self.about_open.set(true);
        if let Some(win) = self.about_win.upgrade() {
            win.set_about_title(self.tr("help.about", &[]).into());
            win.set_win_theme(self.settings.theme.as_str().into());
            win.set_about_heading(format!("SimpleChess v{}", crate::version::DISPLAY).into());
            win.set_about_tagline(self.tr("about.tagline", &[]).into());
            win.set_about_version(
                self.tr("about.version", &[crate::version::FULL]).into(),
            );
            win.set_about_text(self.about_text().into());
            win.set_close_label(self.tr("dialog.close", &[]).into());
            let _ = win.show();
        }
    }

    fn open_log(&self) {
        if let Some(win) = self.log_win.upgrade() {
            win.set_win_title(self.tr("help.show_log", &[]).into());
            win.set_win_theme(self.settings.theme.as_str().into());
            win.set_text(self.log_text().into());
            win.set_copy_label(self.tr("dialog.copy", &[]).into());
            win.set_close_label(self.tr("dialog.close", &[]).into());
            let _ = win.show();
        }
    }

    fn result_token(&self) -> &'static str {
        if self.board.is_checkmate() {
            if self.board.turn() == PieceColor::White {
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
        if self.mode == Mode::Tournament && !self.match_records.is_empty() {
            let label = self.budget().label();
            return match_mod::match_pgn(&self.match_records, &label, self.match_seed);
        }
        let mut out = String::new();
        // PGN tags stay unlocalized English (AGENTS.md §Languages). A
        // single-game handover continuation is labelled as such so its
        // provenance differs from a fresh game or a Tournament series.
        let event = if self.mode == Mode::EngineMatch && self.match_handover {
            "SimpleChess handover"
        } else {
            "SimpleChess"
        };
        out.push_str(&format!("[Event \"{event}\"]\n"));
        let (white_lbl, black_lbl) = match self.mode {
            Mode::VsEngine => {
                let opp = engine_name_of(&self.settings.opponent_engine);
                if self.player_color == PieceColor::White {
                    ("White".to_string(), opp)
                } else {
                    (opp, "White".to_string())
                }
            }
            Mode::EngineMatch | Mode::Tournament => (
                engine_name_of(self.match_white_id),
                engine_name_of(self.match_black_id),
            ),
            _ => ("White".to_string(), "Black".to_string()),
        };
        let result = if self.mode == Mode::EngineMatch {
            self.match_records
                .last()
                .map(|r| r.result)
                .unwrap_or_else(|| self.result_token())
        } else {
            self.result_token()
        };
        out.push_str(&format!("[White \"{white_lbl}\"]\n"));
        out.push_str(&format!("[Black \"{black_lbl}\"]\n"));
        out.push_str(&format!("[Result \"{result}\"]\n"));
        // A custom start position needs SetUp/FEN so the PGN replays
        // legally from that position; a startpos game omits them.
        if self.game_start_fen != AppBoard::startpos().to_fen() {
            out.push_str("[SetUp \"1\"]\n");
            out.push_str(&format!("[FEN \"{}\"]\n", self.game_start_fen));
        }
        out.push('\n');
        let mut board =
            AppBoard::from_fen(&self.game_start_fen).unwrap_or_else(|_| AppBoard::startpos());
        let start_black = board.turn() == PieceColor::Black;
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
        out.push_str(&format!("{line}{result}\n"));
        out
    }

    fn open_export(&mut self) {
        self.export_text = self.current_pgn();
        if let Some(win) = self.export_win.upgrade() {
            win.set_win_title(self.tr("file.export_pgn", &[]).into());
            win.set_win_theme(self.settings.theme.as_str().into());
            win.set_text(self.export_text.clone().into());
            win.set_copy_label(self.tr("dialog.copy", &[]).into());
            win.set_close_label(self.tr("dialog.close", &[]).into());
            let _ = win.show();
        }
    }

    /// (file stem, modified timestamp text, played plies) newest first.
    fn list_game_files(&self) -> Vec<(String, String, usize)> {
        crate::app::games_dir()
            .map(|d| crate::app::list_game_files(&d))
            .unwrap_or_default()
    }

    fn open_game_files(&mut self) {
        if self.game_name.is_empty() {
            self.game_name = format!("game-{}", log::now_stamp());
        }
        self.game_files = self.list_game_files();
        self.pending_overwrite = None;
        if let Some(win) = self.gamefiles_win.upgrade() {
            win.set_win_title(self.tr("dialog.game_files", &[]).into());
            win.set_win_theme(self.settings.theme.as_str().into());
            win.set_name_label(self.tr("dialog.file_name", &[]).into());
            win.set_save_label(self.tr("dialog.save", &[]).into());
            win.set_close_label(self.tr("dialog.close", &[]).into());
            win.set_load_label(self.tr("app.load_position", &[]).into());
            win.set_delete_label(self.tr("dialog.delete", &[]).into());
            win.set_none_label(self.tr("app.none", &[]).into());
            win.set_overwrite_label(self.tr("dialog.overwrite_confirm", &[]).into());
            win.set_game_name(self.game_name.as_str().into());
            self.update_game_files_window(&win);
            let _ = win.show();
        }
    }

    fn update_game_files_window(&self, win: &GameFilesWindow) {
        let rows: Vec<GameFileRow> = self
            .game_files
            .iter()
            .map(|(stem, date, plies)| GameFileRow {
                stem: stem.as_str().into(),
                label: format!("{stem} · {date} · {plies}").into(),
            })
            .collect();
        win.set_no_files(self.game_files.is_empty());
        win.set_files(slint::ModelRc::new(slint::VecModel::from(rows)));
        win.set_show_overwrite(self.pending_overwrite.is_some());
        win.set_overwrite_prompt(
            match &self.pending_overwrite {
                Some(p) => format!("{}: {p}", self.tr("dialog.overwrite", &[])),
                None => String::new(),
            }
            .into(),
        );
    }

    fn refresh_game_files_window(&mut self) {
        self.game_files = self.list_game_files();
        if let Some(win) = self.gamefiles_win.upgrade() {
            self.update_game_files_window(&win);
        }
    }

    fn save_named(&self, raw_name: &str) -> Result<PathBuf, String> {
        let dir = crate::app::games_dir().ok_or_else(|| "data directory unavailable".to_string())?;
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let name = sanitize_game_name(raw_name);
        let path = dir.join(format!("{name}.json"));
        let mode = match self.mode {
            Mode::VsEngine => "engine",
            Mode::EngineMatch => "match",
            Mode::Analysis => "analysis",
            Mode::TwoPlayers => "two",
            Mode::Tournament => "tournament",
        };
        let save = GameSave {
            game_start_fen: self.game_start_fen.clone(),
            history_uci: self.history.clone(),
            mode: mode.into(),
            player_color: self.settings.player_color.clone(),
            player_current: match self.player_color {
                PieceColor::White => "white".into(),
                PieceColor::Black => "black".into(),
            },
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
        log::add(&format!(
            "saved game {name} ({} plies) to {}",
            save.history_uci.len(),
            path.display()
        ));
        Ok(path)
    }

    /// Save button flow: an existing file first asks
    /// for overwrite confirmation inside the same dialog.
    fn save_game_flow(&mut self) {
        let sanitized = sanitize_game_name(&self.game_name.clone());
        let exists = crate::app::games_dir()
            .map(|d| d.join(format!("{sanitized}.json")).exists())
            .unwrap_or(false);
        if exists && self.pending_overwrite.as_deref() != Some(sanitized.as_str()) {
            self.pending_overwrite = Some(sanitized);
            if let Some(win) = self.gamefiles_win.upgrade() {
                let prompt = format!(
                    "{}: {}",
                    self.tr("dialog.overwrite", &[]),
                    self.pending_overwrite.clone().unwrap_or_default()
                );
                win.set_show_overwrite(true);
                win.set_overwrite_prompt(prompt.into());
            }
        } else {
            self.overwrite_game();
        }
    }

    fn overwrite_game(&mut self) {
        let name = self.game_name.clone();
        match self.save_named(&name) {
            Ok(_) => {
                self.pending_overwrite = None;
                self.refresh_game_files_window();
            }
            Err(e) => {
                self.show_error(
                    self.tr("error.save_failed", &[]),
                    e,
                    self.tr("error.save_io_hint", &[]),
                    SlintErrorAction::Dismiss,
                );
            }
        }
    }

    fn load_named(&mut self, raw_name: &str) -> Result<(), String> {
        match self.load_named_inner(raw_name) {
            Ok(()) => Ok(()),
            Err(e) => {
                self.show_error(
                    self.tr("error.save_invalid", &[]),
                    e.clone(),
                    self.tr("error.save_hint", &[]),
                    SlintErrorAction::Dismiss,
                );
                Err(e)
            }
        }
    }

    fn load_named_inner(&mut self, raw_name: &str) -> Result<(), String> {
        let dir = crate::app::games_dir().ok_or_else(|| "data directory unavailable".to_string())?;
        let name = sanitize_game_name(raw_name);
        let path = dir.join(format!("{name}.json"));
        let text = std::fs::read_to_string(&path)
            .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        let save = GameSave::parse(&text)?;

        // Replay into temporaries first: a broken file must not half-apply.
        let start_fullmove = AppBoard::from_fen(&save.game_start_fen)?.fullmove_number();
        let mut board = AppBoard::from_fen(&save.game_start_fen)?;
        let mut fen_stack: Vec<String> = Vec::new();
        let mut san_history: Vec<String> = Vec::new();
        let mut last_move: Option<(AppSquare, AppSquare)> = None;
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
        self.stop_match_internal();
        self.clear_match_records_state();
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
        self.pending_promotion = None;
        self.engine_status.clear();
        self.forfeited = None;
        self.clear_view();
        self.human_eval.clear();
        self.human_material.clear();

        let ids = engines::engine_ids();
        let valid_engine = |id: &str, fallback: &str| -> String {
            if ids.contains(&id) {
                id.to_string()
            } else {
                fallback.to_string()
            }
        };
        self.settings.flipped = save.flipped;
        self.settings.opponent_engine =
            valid_engine(&save.opponent_engine, &self.settings.opponent_engine.clone());
        self.settings.analysis_engine = if save.analysis_engine == "auto" {
            "auto".into()
        } else {
            valid_engine(&save.analysis_engine, &self.settings.analysis_engine.clone())
        };
        self.settings.match_white =
            valid_engine(&save.match_white, &self.settings.match_white.clone());
        self.settings.match_black =
            valid_engine(&save.match_black, &self.settings.match_black.clone());
        if ["white", "black", "random"].contains(&save.player_color.as_str()) {
            self.settings.player_color = save.player_color.clone();
        }
        self.player_color = match save.player_current.as_str() {
            "black" => PieceColor::Black,
            _ => {
                if save.player_color == "black" {
                    PieceColor::Black
                } else {
                    PieceColor::White
                }
            }
        };
        self.mode = match save.mode.as_str() {
            "match" => Mode::EngineMatch,
            "tournament" => Mode::Tournament,
            "analysis" => Mode::Analysis,
            "two" => Mode::TwoPlayers,
            _ => Mode::VsEngine,
        };
        self.settings.mode = save.mode.clone();
        self.save_settings();
        log::add(&format!(
            "loaded game {name} ({} plies) fen={}",
            self.history.len(),
            self.board.to_fen()
        ));
        self.coach_message = None;
        self.refresh_hanging();
        self.after_position_change();
        Ok(())
    }

    fn delete_game_named(&mut self, stem: &str) {
        if let Some(dir) = crate::app::games_dir() {
            let path = dir.join(format!("{}.json", sanitize_game_name(stem)));
            let _ = std::fs::remove_file(&path);
            log::add(&format!("deleted saved game {stem}"));
            self.refresh_game_files_window();
        }
    }

    /// Arrow to draw on the board: the Hint move
    /// when present; during engine-vs-engine matches the last
    /// played move. Gated by the Visual hints toggle.
    fn arrow_move(&self) -> Option<(AppSquare, AppSquare)> {
        if !self.settings.show_hints {
            return None;
        }
        if self.view_ply.is_some() {
            return None;
        }
        if let Some(uci) = &self.hint_move {
            if let Some(m) = self.board.legal_moves().into_iter().find(|m| &m.uci == uci) {
                return Some((m.from, m.to));
            }
        }
        if self.mode.is_match_like() {
            self.last_move
        } else {
            None
        }
    }

    /// Yellow thinking arrow (owner request 2026-12-14): the
    /// thinking engine's rank-1 candidate for the shown position
    /// — the opponent's live progress top in human modes when the
    /// opponent is the one thinking, else the latest analysis
    /// ranking, else (matches) the latest match-progress ranking.
    /// The analysis ranking counts whether its search is still
    /// running or just finished (fast searches — castling
    /// decisions, mate early-exits — must not blink the arrow
    /// out; candidates are cleared on position changes and the
    /// legality guard below hides any stale leftover). Drawn
    /// under the green arrow so both show together. Gated by the
    /// Visual hints toggle and history browsing.
    fn thinking_arrow_move(&self) -> Option<(AppSquare, AppSquare)> {
        if !self.settings.show_hints || self.view_ply.is_some() {
            return None;
        }
        let uci: &str = if self.mode.is_match_like() {
            if !self.match_running || self.thinking_started.is_none() {
                return None;
            }
            self.match_candidates.first()?.move_uci.as_str()
        } else if self.opponent_pending.is_some() {
            self.opp_live_top.first()?.move_uci.as_str()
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
            // No current ranking sampled (fast think already
            // played): keep the dashed arrow on the opponent's
            // just-played move until the next ranking lands.
            None if !self.mode.is_match_like() && self.opponent_pending.is_none() => {
                self.opp_last_arrow
            }
            None => None,
        }
    }

    /// Record the analyzed evaluation for the current ply (human
    /// modes): pads with the last value when analysis was off for
    /// some positions, replaces on re-analysis of the same ply.
    /// The material series records at the same ply indices; padded
    /// plies replay the real material (known without a search), so
    /// the red line stays point-aligned with the evaluation.
    fn record_human_eval(&mut self, score: Score) {
        if self.mode.is_match_like() {
            return;
        }
        let ply = self.history.len();
        let v = score.white_value().clamp(-1500, 1500);
        if self.human_eval.len() < ply {
            let fill = self.human_eval.last().copied().unwrap_or(0);
            self.human_eval.resize(ply, fill);
        }
        if self.human_eval.len() == ply {
            self.human_eval.push(v);
        } else {
            self.human_eval[ply] = v;
        }
        while self.human_material.len() < ply {
            let k = self.human_material.len();
            let m = self.material_at_ply(k);
            self.human_material.push(m);
        }
        let mat = board_material_cp(&self.board);
        if self.human_material.len() == ply {
            self.human_material.push(mat);
        } else {
            self.human_material[ply] = mat;
        }
    }

    /// Material balance after `ply` plies of the current game,
    /// replayed from the game-start position (padding helper).
    fn material_at_ply(&self, ply: usize) -> i32 {
        let (b, _) = board_after_ply(&self.game_start_fen, &self.history, ply);
        board_material_cp(&b)
    }

    fn current_material_trace(&self) -> &[i32] {
        if self.mode.is_match_like() {
            &self.material_trace
        } else {
            &self.human_material
        }
    }

    fn current_eval_trace(&self) -> &[i32] {
        if self.mode.is_match_like() {
            &self.eval_trace
        } else {
            &self.human_eval
        }
    }

    fn opp_budget_value_index(&self) -> i32 {
        if self.opp_budget_time {
            MATCH_TIME_PRESETS_MS
                .iter()
                .position(|v| *v == self.opp_time_ms)
                .unwrap_or(0) as i32
        } else {
            MATCH_DEPTH_PRESETS
                .iter()
                .position(|d| *d == self.opp_depth)
                .unwrap_or(0) as i32
        }
    }

    fn pinned_score_series(&self) -> Option<match_mod::ScoreSeries> {
        if self.mode != Mode::Tournament || self.match_total == 0 {
            return None;
        }
        Some(match_mod::score_series(&self.match_records).unwrap_or_else(|| {
            match_mod::ScoreSeries {
                engine_a: self.match_white_id,
                points_a: Vec::new(),
                engine_b: self.match_black_id,
                points_b: Vec::new(),
            }
        }))
    }

    fn score_chart_commands(&self) -> (String, String) {
        let Some(series) = self.pinned_score_series() else {
            return (String::new(), String::new());
        };
        let max_pts = series
            .points_a
            .iter()
            .chain(series.points_b.iter())
            .cloned()
            .fold(1.0f64, f64::max)
            .ceil() as f32;
        (
            score_commands(&series.points_a, self.match_total, max_pts, 328.0, 110.0),
            score_commands(&series.points_b, self.match_total, max_pts, 328.0, 110.0),
        )
    }

    fn eval_chart_commands(&self) -> String {
        let max = eval_chart_max(self.current_eval_trace(), self.current_material_trace());
        eval_commands(self.current_eval_trace(), 328.0, 110.0, max)
    }

    /// Red material-balance path, same shared scale as the
    /// evaluation path so the two lines are directly comparable.
    fn material_chart_commands(&self) -> String {
        let max = eval_chart_max(self.current_eval_trace(), self.current_material_trace());
        eval_commands(self.current_material_trace(), 328.0, 110.0, max)
    }

    fn pick_promotion(&mut self, idx: i32) {
        let Some(moves) = self.pending_promotion.take() else {
            return;
        };
        if let Some(m) = moves.get(idx.max(0) as usize).cloned() {
            self.adopt_view_as_live();
            self.apply_user_move(m);
        }
    }

    fn cancel_promotion(&mut self) {
        self.pending_promotion = None;
    }

    fn close_dialogs(&self) {
        self.about_open.set(false);
        if let Some(w) = self.about_win.upgrade() {
            let _ = w.hide();
        }
        if let Some(w) = self.log_win.upgrade() {
            let _ = w.hide();
        }
        if let Some(w) = self.export_win.upgrade() {
            let _ = w.hide();
        }
        if let Some(w) = self.gamefiles_win.upgrade() {
            let _ = w.hide();
        }
    }

    fn toggle_about(&self) {
        if self.about_open.get() {
            self.about_open.set(false);
            if let Some(w) = self.about_win.upgrade() {
                let _ = w.hide();
            }
        } else {
            self.open_about();
        }
    }

    /// Persist logical window size/position, throttled to one check
    /// per second and only written when changed (Slint-only bounds).
    fn persist_window_bounds(&mut self, ui: &AppWindow) {
        let win = ui.window();
        if win.is_maximized() || win.is_minimized() {
            return;
        }
        let scale = win.scale_factor().max(0.25);
        let size = win.size();
        let pos = win.position();
        let w = (size.width as f32 / scale).round() as i32;
        let h = (size.height as f32 / scale).round() as i32;
        let x = (pos.x as f32 / scale).round() as i32;
        let y = (pos.y as f32 / scale).round() as i32;
        if w < 200 || h < 200 {
            return;
        }
        let cur = (w, h, x, y);
        let saved = (
            self.settings.window_width,
            self.settings.window_height,
            self.settings.window_x,
            self.settings.window_y,
        );
        if cur == saved {
            self.pending_bounds = None;
            self.pending_bounds_since = None;
            return;
        }
        // Save only once the bounds have settled (unchanged for 1s),
        // so a resize drag does not write settings on every tick.
        let now = Instant::now();
        if self.pending_bounds != Some(cur) {
            self.pending_bounds = Some(cur);
            self.pending_bounds_since = Some(now);
            return;
        }
        if self
            .pending_bounds_since
            .map_or(false, |t| now.duration_since(t) >= Duration::from_secs(1))
        {
            self.settings.window_width = w;
            self.settings.window_height = h;
            self.settings.window_x = x;
            self.settings.window_y = y;
            self.save_settings();
            self.pending_bounds = None;
            self.pending_bounds_since = None;
        }
    }

    fn state_signature(&self) -> String {
        crate::app::state_signature_of(
            &self.board.to_fen(),
            self.mode,
            self.history.len(),
            self.candidates
                .first()
                .map(|c| c.move_uci.as_str())
                .unwrap_or(""),
            self.search_depth,
            self.opponent_pending.is_some() || self.analysis_pending.is_some(),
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
            Mode::Tournament => "tournament",
        };
        let fen = self.board.to_fen();
        let turn = format!("{:?}", self.board.turn());
        let player_color = format!("{:?}", self.player_color);
        let status = self.status_text();
        let hanging: Vec<String> =
            self.hanging.iter().map(|h| h.square.to_uci()).collect();
        crate::app::build_snapshot_json(&crate::app::SnapshotData {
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
            opponent_pending: self.opponent_pending.is_some(),
            analysis_pending: self.analysis_pending.is_some(),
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
        if let Some(t) = self.last_snapshot_check {
            if t.elapsed() < Duration::from_millis(200) {
                return;
            }
        }
        self.last_snapshot_check = Some(Instant::now());
        let Some(path) = crate::app::snapshot_path() else { return };
        let sig = self.state_signature();
        if sig == self.snapshot_sig_stored {
            return;
        }
        self.snapshot_sig_stored = sig;
        let json = self.snapshot_json();
        let _ = crate::settings::write_atomic(&path, &json);
    }

    /// Execute one console/feedback command; returns (reply, quit).
    fn execute_console(&mut self, raw: &str) -> (String, bool) {
        crate::app::execute_console_shared(self, raw)
    }

    /// Common runner launch plumbing (fresh `match_id`, pause Arc,
    /// request): records/traces and board setup belong to the caller.
    fn send_match_request(
        &mut self,
        games: u32,
        start_fen: String,
        preserve_history: bool,
        owner_mode: Mode,
    ) {
        self.stop_match_internal();
        self.cancel_searches();
        self.match_counter += 1;
        let match_id = self.match_counter;
        self.match_running = true;
        self.match_paused = false;
        self.match_current = 0;
        self.match_total = games;
        self.engine_status.clear();
        self.preserve_history_for_next_game = preserve_history;
        self.match_owner_mode = owner_mode;
        let budget = self.budget();
        let seed = seed_now(77).max(1);
        self.match_seed = seed;
        self.match_white_id = crate::app::static_engine_id(&self.settings.match_white.clone());
        self.match_black_id = crate::app::static_engine_id(&self.settings.match_black.clone());
        let eval_engine = Arc::new(Mutex::new(self.live_match_eval_engine_id()));
        self.match_eval_engine = Some(eval_engine.clone());
        let budget_arc = Arc::new(Mutex::new(budget));
        self.match_budget = Some(budget_arc.clone());
        let pause = Arc::new(AtomicBool::new(false));
        let req = MatchRequest {
            match_id,
            engine_a: self.match_white_id,
            engine_b: self.match_black_id,
            games,
            start_fen,
            budget: budget_arc,
            max_plies: 200,
            seed,
            delay_ms: self.match_delay_ms,
            pause: pause.clone(),
            eval_engine: Some(eval_engine),
        };
        log::add(&format!(
            "match start {} vs {} games={} budget={} owner={:?} fen={}",
            req.engine_a,
            req.engine_b,
            req.games,
            budget.label(),
            owner_mode,
            req.start_fen
        ));
        let match_cancel = Arc::new(AtomicBool::new(false));
        self.match_cancel = Some(match_cancel.clone());
        self.match_pause = Some(pause);
        let _ = self.engine_tx.send(EngineCmd::StartMatch(req, match_cancel));
    }

    /// Tournament Play: fresh series from startpos for all selected games.
    fn start_tournament(&mut self) {
        self.reset_board();
        self.send_match_request(
            self.match_games,
            AppBoard::startpos().to_fen(),
            false,
            Mode::Tournament,
        );
    }

    /// Engine vs Engine Play: continue the current position with the
    /// engines (keeping the game's move list) when it is continuable,
    /// otherwise start one fresh game from startpos.
    fn start_single_or_continue(&mut self) {
        let continue_current = !self.is_game_over()
            && (!self.history.is_empty() || self.board.to_fen() != AppBoard::startpos().to_fen());
        let handover = continue_current && !self.history.is_empty();
        // Both paths start from a clean series/trace/handover state; the
        // continuation path keeps only the board and move list.
        self.clear_match_records_state();
        if continue_current {
            // Keep board, history, san_history, game_start_fen and
            // game_start_fullmove; the runner starts from this position
            // and GameStarted preserves the move list.
            self.match_eval = self.candidates.first().map(|c| c.score);
            let fen = self.board.to_fen();
            self.send_match_request(1, fen, true, Mode::EngineMatch);
        } else {
            self.reset_board();
            self.send_match_request(1, AppBoard::startpos().to_fen(), false, Mode::EngineMatch);
        }
        // Set after send_match_request (which stops/cancels the old
        // runner) so the provenance flag sticks for the run and its PGN.
        self.match_handover = handover;
    }

    /// Play transport (all modes): resume a paused live runner, or
    /// start/continue the runner of the current mode (human modes
    /// switch to Engine vs Engine first).
    fn trigger_play(&mut self) {
        if !self.play_enabled() {
            return;
        }
        if self.match_running && self.match_paused {
            // play_enabled() already rejects a background-frozen runner,
            // so the paused runner belongs to the current mode here.
            if let Some(p) = &self.match_pause {
                p.store(false, Ordering::Relaxed);
            }
            self.match_paused = false;
            log::add("match resumed by user");
            return;
        }
        if self.match_running {
            return;
        }
        if self.mode == Mode::Tournament {
            self.start_tournament();
        } else {
            if self.mode != Mode::EngineMatch {
                self.set_mode(Mode::EngineMatch);
            }
            self.start_single_or_continue();
        }
    }

    fn on_match_event(&mut self, ev: MatchEventMsg) {
        match ev {
            MatchEventMsg::GameStarted { match_id, game_index, white, black, fen } => {
                if match_id != self.match_counter {
                    return;
                }
                // A history-back click between Play and GameStarted must
                // not survive into the new game.
                self.clear_view();
                self.match_current = game_index + 1;
                if self.preserve_history_for_next_game {
                    // Continuation: keep the board and the game's move
                    // list (history, san_history, fen_stack, start
                    // position/number) so prior moves stay in the Moves
                    // list and the runner's moves append to them.
                    self.preserve_history_for_next_game = false;
                } else {
                    if let Ok(b) = AppBoard::from_fen(&fen) {
                        self.board = b;
                    }
                    self.history.clear();
                    self.san_history.clear();
                    self.game_start_fullmove = self.board.fullmove_number();
                    self.game_start_fen = fen;
                    self.fen_stack.clear();
                    self.last_move = None;
                    self.match_eval = None;
                    self.eval_trace.clear();
                    self.material_trace.clear();
                    self.human_eval.clear();
                    self.human_material.clear();
                }
                self.selected = None;
                self.targets.clear();
                self.match_white_id = white;
                self.match_black_id = black;
                self.thinking_engine = Some(if self.board.turn() == PieceColor::White { white } else { black });
                self.thinking_nodes = 0;
                self.search_depth = 0;
                self.match_candidates.clear();
                self.book_active = false;
                self.thinking_max_depth = if self.opp_budget_time { 0 } else { self.opp_depth };
                self.thinking_started = Some(Instant::now());
                self.refresh_hanging();
            }
            MatchEventMsg::MovePlayed { match_id, game_index, ply, uci, engine_id, nodes, score, book } => {
                if match_id != self.match_counter {
                    return;
                }
                if let Some(m) = self.board.legal_moves().into_iter().find(|m| m.uci == uci) {
                    // Push the pre-move FEN too so fen_stack stays aligned
                    // with history (fen_stack.len() == history.len()):
                    // Undo is disabled in match-like modes, and restores
                    // the exact position once a human mode is active.
                    self.play_recorded(m, true);
                }
                log::add(&format!("match g{} ply{} {} {}", game_index + 1, ply, engine_id, uci));
                self.thinking_engine = Some(if engine_id == self.match_white_id {
                    self.match_black_id
                } else {
                    self.match_white_id
                });
                self.thinking_nodes = nodes;
                self.book_active = book;
                // Provisional (mover's) score: the board updates with
                // the move; the designated-evaluator score and the
                // trace point follow on MoveEvaluated.
                self.match_eval = Some(score);
                self.match_candidates.clear();
                self.thinking_started = Some(Instant::now());
            }
            MatchEventMsg::MoveEvaluated { match_id, game_index, ply, score } => {
                if match_id != self.match_counter {
                    return;
                }
                log::add(&format!(
                    "match g{} ply{} evaluated {}",
                    game_index + 1,
                    ply,
                    score.format()
                ));
                self.match_eval = Some(score);
                self.eval_trace.push(score.white_value().clamp(-1500, 1500));
                self.material_trace.push(board_material_cp(&self.board));
            }
            MatchEventMsg::SearchProgress { match_id, engine_id, depth, nodes, candidates } => {
                if match_id != self.match_counter {
                    return;
                }
                if self.thinking_started.is_none() || self.thinking_engine != Some(engine_id) {
                    self.thinking_started = Some(Instant::now());
                }
                self.search_depth = depth;
                self.thinking_nodes = nodes;
                self.thinking_engine = Some(engine_id);
                self.match_candidates = candidates;
            }
            MatchEventMsg::GameEnded { match_id, record } => {
                if match_id != self.match_counter {
                    return;
                }
                if self.match_records.iter().all(|r| r.game_index != record.game_index) {
                    log::add(&format!(
                        "match game {} {} vs {} = {} ({:?}) plies={}",
                        record.game_index,
                        record.white,
                        record.black,
                        record.result,
                        record.reason,
                        record.moves_uci.len()
                    ));
                    if record.reason == match_mod::EndReason::IllegalMove {
                        let who = record
                            .fault_engine
                            .map(engine_name_of)
                            .unwrap_or_default();
                        let mv = record.fault_move.clone().unwrap_or_default();
                        let msg = self.tr("error.illegal_move_message", &[&who, &mv]);
                        self.engine_status = msg.clone();
                        self.show_error(
                            self.tr("error.illegal_move", &[]),
                            msg,
                            self.tr("error.illegal_hint", &[]),
                            SlintErrorAction::Dismiss,
                        );
                    }
                    self.match_records.push(record);
                }
                self.thinking_started = None;
            }
            MatchEventMsg::Ended { match_id, games } => {
                if match_id != self.match_counter {
                    return;
                }
                self.match_records = games;
                self.match_running = false;
                self.match_paused = false;
                self.thinking_started = None;
            }
        }
    }

    /// Translate one engine-thread event into the existing Slint
    /// Translate one engine-thread event into the Slint handlers.
    fn on_engine_event(&mut self, ev: EngineEvent) {
        match ev {
            EngineEvent::Info { request_id, depth, nodes, candidates, .. } => {
                let slot = if self
                    .opponent_pending
                    .as_ref()
                    .map_or(false, |p| p.id == request_id)
                {
                    self.opponent_pending.as_mut()
                } else if self
                    .analysis_pending
                    .as_ref()
                    .map_or(false, |p| p.id == request_id)
                {
                    self.analysis_pending.as_mut()
                } else {
                    None
                };
                if let Some(p) = slot {
                    if let Ok(mut g) = p.progress.lock() {
                        *g = ProgressSnap {
                            depth,
                            nodes,
                            top: candidates.into_iter().take(3).collect(),
                        };
                    }
                }
            }
            EngineEvent::Done { request_id, depth, nodes, candidates, chosen_uci, .. } => {
                let kind = if self
                    .opponent_pending
                    .as_ref()
                    .map_or(false, |p| p.id == request_id)
                {
                    Some(JobKind::Opponent)
                } else if self
                    .analysis_pending
                    .as_ref()
                    .map_or(false, |p| p.id == request_id)
                {
                    self.analysis_pending
                        .as_ref()
                        .map(|p| JobKind::Analysis { hint: p.hint })
                } else {
                    None
                };
                if let Some(kind) = kind {
                    let data = DoneData {
                        top: candidates,
                        depth,
                        nodes,
                        chosen: chosen_uci,
                    };
                    self.on_search_done(request_id, kind, Some(data));
                }
            }
            EngineEvent::EngineFault { request_id, engine_id, move_uci, reason, purpose } => {
                self.on_engine_fault(request_id, engine_id, &move_uci, &reason, purpose);
            }
            EngineEvent::SearchFailed { request_id, message } => {
                // Clear only the pending slot whose id matches; failures
                // of superseded or cancelled searches are stale and must
                // not pop a dialog on newer positions.
                let mut cleared = false;
                if self
                    .analysis_pending
                    .as_ref()
                    .map_or(false, |p| p.id == request_id)
                {
                    if let Some(p) = self.analysis_pending.take() {
                        p.cancel.store(true, Ordering::Relaxed);
                        cleared = true;
                    }
                }
                if self
                    .opponent_pending
                    .as_ref()
                    .map_or(false, |p| p.id == request_id)
                {
                    if let Some(p) = self.opponent_pending.take() {
                        p.cancel.store(true, Ordering::Relaxed);
                        cleared = true;
                    }
                }
                if !cleared {
                    log::add(&format!(
                        "ignored stale search failure req={request_id}: {message}"
                    ));
                    return;
                }
                if self.analysis_pending.is_none() && self.opponent_pending.is_none() {
                    self.clear_thinking();
                } else if let Some(p) = self
                    .opponent_pending
                    .as_ref()
                    .or(self.analysis_pending.as_ref())
                {
                    self.thinking_engine = Some(p.engine_id);
                    self.thinking_started = Some(Instant::now());
                }
                self.engine_status = message.clone();
                log::add(&message);
                self.show_error(
                    self.tr("error.engine_failed", &[]),
                    message,
                    self.tr("error.engine_hint", &[]),
                    SlintErrorAction::ResetPosition,
                );
            }
            EngineEvent::MatchFailed { match_id, message } => {
                if match_id != self.match_counter || !self.match_running {
                    log::add(&format!(
                        "ignored stale match failure match_id={match_id}: {message}"
                    ));
                    return;
                }
                self.stop_match_internal();
                self.engine_status = message.clone();
                log::add(&message);
                self.show_error(
                    self.tr("error.engine_failed", &[]),
                    message,
                    self.tr("error.engine_hint", &[]),
                    SlintErrorAction::ResetPosition,
                );
            }
            EngineEvent::MatchGameStarted { match_id, game_index, white, black, fen } => {
                self.on_match_event(MatchEventMsg::GameStarted {
                    match_id,
                    game_index,
                    white,
                    black,
                    fen,
                });
            }
            EngineEvent::MatchMove { match_id, game_index, ply, uci, engine_id, nodes, score, book } => {
                self.on_match_event(MatchEventMsg::MovePlayed {
                    match_id,
                    game_index,
                    ply,
                    uci,
                    engine_id,
                    nodes,
                    score,
                    book,
                });
            }
            EngineEvent::MatchMoveEvaluated { match_id, game_index, ply, score } => {
                self.on_match_event(MatchEventMsg::MoveEvaluated {
                    match_id,
                    game_index,
                    ply,
                    score,
                });
            }
            EngineEvent::MatchSearchProgress { match_id, engine_id, depth, nodes, candidates } => {
                self.on_match_event(MatchEventMsg::SearchProgress {
                    match_id,
                    engine_id,
                    depth,
                    nodes,
                    candidates,
                });
            }
            EngineEvent::MatchGameEnded { match_id, record } => {
                self.on_match_event(MatchEventMsg::GameEnded { match_id, record });
            }
            EngineEvent::MatchEnded { match_id, games } => {
                self.on_match_event(MatchEventMsg::Ended { match_id, games });
            }
        }
    }

    /// Engine produced unusable output (the engine thread already
    /// validated the full ranking, so Slint only reports it here —
    /// same dialog/forfeit logic as the AGENTS.md §Error dialogs
    /// contract).
    /// A fault whose request id is not the current pending search for
    /// its purpose is stale and ignored.
    fn on_engine_fault(
        &mut self,
        request_id: u64,
        engine_id: EngineId,
        move_uci: &str,
        reason: &str,
        purpose: SearchPurpose,
    ) {
        let is_current = match purpose {
            SearchPurpose::Opponent { .. } => self
                .opponent_pending
                .as_ref()
                .map_or(false, |p| p.id == request_id),
            SearchPurpose::Analysis | SearchPurpose::Match => self
                .analysis_pending
                .as_ref()
                .map_or(false, |p| p.id == request_id),
        };
        if !is_current {
            log::add(&format!(
                "ignored stale engine fault req={request_id} engine={engine_id}"
            ));
            return;
        }
        let opponent_fault = matches!(purpose, SearchPurpose::Opponent { .. });
        if opponent_fault {
            self.opponent_pending = None;
        } else {
            self.analysis_pending = None;
        }
        if self.analysis_pending.is_none() && self.opponent_pending.is_none() {
            self.clear_thinking();
        } else if let Some(p) = self
            .opponent_pending
            .as_ref()
            .or(self.analysis_pending.as_ref())
        {
            self.thinking_engine = Some(p.engine_id);
            // The remaining search keeps its own timer; its depth cap is
            // the running budget for the opponent slot, or the current
            // cap for a remaining analysis search.
            self.thinking_started = Some(Instant::now());
            if self.opponent_pending.is_some() {
                self.thinking_max_depth = self.budget().search_params().0;
            }
        }
        let who = engine_name_of(engine_id);
        let mv = if move_uci.is_empty() {
            "-".to_string()
        } else {
            move_uci.to_string()
        };
        let msg = format!(
            "{} — {}: {}",
            self.tr("error.illegal_move_message", &[&who, &mv]),
            reason,
            self.board.to_fen()
        );
        log::add(&format!("engine fault {engine_id}: {reason} move='{move_uci}'"));
        if opponent_fault {
            self.forfeited = Some(msg.clone());
        }
        self.engine_status = msg.clone();
        self.show_error(
            self.tr("error.illegal_move", &[]),
            msg,
            self.tr("error.illegal_hint", &[]),
            if opponent_fault {
                SlintErrorAction::ResetPosition
            } else {
                SlintErrorAction::Dismiss
            },
        );
    }

    fn on_search_done(&mut self, id: u64, kind: JobKind, data: Option<DoneData>) {
        let slot_taken = match kind {
            JobKind::Opponent => {
                let cur = self.opponent_pending.as_ref().map(|p| p.id);
                if cur == Some(id) {
                    self.opponent_pending = None;
                    true
                } else {
                    false
                }
            }
            JobKind::Analysis { .. } => {
                let cur = self.analysis_pending.as_ref().map(|p| p.id);
                if cur == Some(id) {
                    self.analysis_pending = None;
                    true
                } else {
                    false
                }
            }
        };
        if !slot_taken {
            return;
        }
        if self.analysis_pending.is_none() && self.opponent_pending.is_none() {
            self.thinking_started = None;
        }
        let Some(data) = data else {
            return;
        };
        self.search_depth = data.depth;
        self.thinking_nodes = data.nodes;
        match kind {
            JobKind::Opponent => {
                let engine_id = self.settings.opponent_engine.clone();
                let after_cands = data.top.clone();
                if self.is_eval_engine(&engine_id) {
                    self.candidates = data.top.clone();
                }
                log::add(&format!(
                    "engine {} chose {} depth {} score {} fen={}",
                    engine_id,
                    data.chosen,
                    data.depth,
                    data.top.first().map(|c| c.score.format()).unwrap_or_default(),
                    self.board.to_fen()
                ));
                self.finish_coach_from_candidates(&after_cands);
                if self.mode == Mode::VsEngine {
                    // Remember the just-played move for the dashed
                    // arrow: fast searches may never be sampled
                    // while running (owner report, third round).
                    self.opp_last_arrow = self
                        .board
                        .legal_moves()
                        .into_iter()
                        .find(|m| m.uci == data.chosen)
                        .map(|m| (m.from, m.to));
                    self.apply_engine_uci(&data.chosen.clone());
                }
                if !self.is_game_over() && self.settings.analysis_on && self.mode == Mode::VsEngine {
                    self.start_analysis(false);
                }
            }
            JobKind::Analysis { hint } => {
                let engine_id = self.analysis_engine_id();
                let after_cands = data.top.clone();
                if self.is_eval_engine(engine_id) {
                    self.candidates = data.top.clone();
                }
                if let Some(best) = data.top.first() {
                    self.record_human_eval(best.score);
                }
                if hint {
                    self.hint_move = data.top.first().map(|c| c.move_uci.clone());
                }
                log::add(&format!(
                    "analysis {} depth {} best {} score {}",
                    engine_id,
                    data.depth,
                    data.top.first().map(|c| c.move_uci.as_str()).unwrap_or("-"),
                    data.top.first().map(|c| c.score.format()).unwrap_or_default()
                ));
                self.finish_coach_from_candidates(&after_cands);
            }
        }
    }

    fn setup_feedback(&mut self, console_arg: bool, port_override: Option<String>) {
        let console_enabled = console_arg
            || std::env::var("SIMPLECHESS_CONSOLE").map(|v| v == "1").unwrap_or(false);
        let port_spec = crate::feedback::resolve_port_spec(port_override);
        if console_enabled || port_spec.is_some() {
            let (tx, rx) = mpsc::channel::<crate::feedback::ConsoleMsg>();
            self.console_rx = Some(Arc::new(Mutex::new(rx)));
            if console_enabled {
                crate::feedback::spawn_stdin_console(tx.clone());
                println!("SimpleChess console ready. Type 'help'.");
                use std::io::Write;
                let _ = std::io::stdout().flush();
            }
            if let Some(spec) = port_spec {
                match crate::feedback::bind_server(&spec) {
                    Ok((listener, addr)) => {
                        log::add(&format!("feedback port listening on {addr}"));
                        crate::feedback::spawn_with_listener(
                            listener,
                            tx,
                            Some(Arc::new(|| {}) as crate::feedback::RepaintFn),
                        );
                    }
                    Err(e) => {
                        log::add(&format!("feedback port bind {spec} failed: {e}"));
                        let err_text = format!("Feedback port {spec} unavailable: {e}");
                        self.engine_status = err_text.clone();
                        self.show_error(
                            self.tr("dialog.error_title", &[]),
                            err_text,
                            self.tr("error.port_hint", &[]),
                            SlintErrorAction::Dismiss,
                        );
                    }
                }
            }
        }
        #[cfg(debug_assertions)]
        self.setup_debug_port();
    }

    /// Debug-build-only local UI command port (AGENTS.md section
    /// "Feedback port"): a bind failure is logged and ignored, never a
    /// dialog, so a second debug instance still runs normally.
    #[cfg(debug_assertions)]
    fn setup_debug_port(&mut self) {
        let Some(spec) = crate::feedback::resolve_debug_port_spec() else {
            return;
        };
        let (tx, rx) = mpsc::channel::<crate::feedback::ConsoleMsg>();
        match crate::feedback::bind_server(&spec) {
            Ok((listener, addr)) => {
                self.debug_rx = Some(Arc::new(Mutex::new(rx)));
                log::add(&format!("debug port listening on {addr}"));
                crate::feedback::spawn_debug_with_listener(listener, tx);
            }
            Err(e) => {
                log::add(&format!("debug port bind {spec} failed: {e}"));
            }
        }
    }
}

fn blend(base: slint::Color, over: slint::Color) -> slint::Color {
    let a = over.alpha() as f32 / 255.0;
    slint::Color::from_rgb_u8(
        ((base.red() as f32) * (1.0 - a) + (over.red() as f32) * a) as u8,
        ((base.green() as f32) * (1.0 - a) + (over.green() as f32) * a) as u8,
        ((base.blue() as f32) * (1.0 - a) + (over.blue() as f32) * a) as u8,
    )
}

fn square_bg(
    state: &UiState,
    sq: AppSquare,
    tint: Option<analysis::DestTint>,
) -> slint::Color {
    let dark = (sq.file() + sq.rank()) % 2 == 0;
    let mut c = if dark {
        slint::Color::from_rgb_u8(138, 90, 51)
    } else {
        slint::Color::from_rgb_u8(232, 216, 176)
    };
    if let Some((f, t)) = state.display_last_move() {
        if sq == f || sq == t {
            c = blend(c, slint::Color::from_argb_u8(90, 255, 220, 80));
        }
    }
    if state.settings.move_colors {
        match tint {
            Some(analysis::DestTint::Safe) => {
                c = blend(c, slint::Color::from_argb_u8(155, 40, 170, 80));
            }
            Some(analysis::DestTint::Attacked) => {
                c = blend(c, slint::Color::from_argb_u8(165, 250, 200, 20));
            }
            Some(analysis::DestTint::Illegal) => {
                c = blend(c, slint::Color::from_argb_u8(135, 230, 40, 40));
            }
            None => {}
        }
    } else {
        let is_target = state
            .targets
            .iter()
            .any(|m| m.to == sq && state.selected == Some(m.from));
        if is_target {
            c = blend(c, slint::Color::from_argb_u8(110, 46, 125, 91));
        }
    }
    c
}

/// SVG path for the cumulative score chart: origin before game 1,
/// one point per finished game, y scaled to the match total.
fn score_commands(
    points: &[f64],
    total_games: u32,
    max_pts: f32,
    width: f32,
    height: f32,
) -> String {
    if points.is_empty() {
        return String::new();
    }
    // Plot area leaves room for the y-axis labels (left) and the
    // legend (top). Y scales to the current max points, X to total
    // games.
    let left = 30.0f32;
    let right = width - 6.0;
    let top = 34.0f32;
    let bottom = height - 14.0;
    let total = total_games.max(1) as f32;
    let scale = max_pts.max(1.0);
    let mut out = format!("M {left:.1} {bottom:.1}");
    for (i, p) in points.iter().enumerate() {
        let x = left + ((i + 1) as f32 / total) * (right - left);
        let y = bottom - (*p as f32 / scale) * (bottom - top);
        out.push_str(&format!(" L {x:.1} {y:.1}"));
    }
    out
}

/// Material balance (White perspective, cp) of a board: the red
/// series on the eval chart. Stored unclamped (the legend shows
/// the true value); the chart geometry clamps to the axis scale.
fn board_material_cp(board: &AppBoard) -> i32 {
    analysis::material_info(board).diff_cp
}

/// SVG path for the per-ply eval trace (White perspective, clamped
/// to ±1500 cp by the caller), zero line at vertical centre.
/// Eval-chart axis scale: combined evaluation +
/// material max rounded up to the next 100, at least 100, capped
/// at 1500. Shared by both line geometries and the +/0/- labels
/// so they always agree.
fn eval_chart_max(eval: &[i32], material: &[i32]) -> i32 {
    let peak = eval
        .iter()
        .chain(material.iter())
        .map(|v| v.abs())
        .max()
        .unwrap_or(100)
        .max(100);
    ((peak + 99) / 100 * 100).min(1500)
}

fn eval_commands(trace: &[i32], width: f32, height: f32, max_abs: i32) -> String {
    if trace.is_empty() {
        return String::new();
    }
    let pad = 6.0f32;
    let mid = height / 2.0;
    let n = trace.len() as f32;
    // Start at the zero origin (left edge, vertical centre) so the
    // trace always begins at =0, then follow the searched values.
    let mut out = format!("M 40.0 {mid:.1}");
    for (i, v) in trace.iter().enumerate() {
        let x = if trace.len() == 1 {
            40.0
        } else {
            40.0 + (i as f32 / (n - 1.0)) * (width - 46.0)
        };
        let vv = (*v).clamp(-max_abs, max_abs);
        let y = mid - (vv as f32 / max_abs.max(1) as f32) * (mid - pad);
        out.push_str(&format!(" L {x:.1} {y:.1}"));
    }
    out
}

/// 0-based trace indices for the horizontal-axis ticks: first and
/// last always, interior at a nice step (1/2/5/10/20/…) keeping
/// at most ~9 labels. Tick labels are 1-based point numbers.
fn eval_x_ticks(n: usize) -> Vec<usize> {
    if n == 0 {
        return Vec::new();
    }
    if n == 1 {
        return vec![0];
    }
    let span = n - 1;
    let step = [1usize, 2, 5, 10, 20, 25, 50, 100, 200, 500]
        .into_iter()
        .find(|s| span / s <= 8)
        .unwrap_or(500);
    let mut ticks: Vec<usize> = (0..=span).step_by(step).collect();
    if ticks.last() != Some(&span) {
        ticks.push(span);
    }
    ticks
}

/// Horizontal position of trace point `idx` as a fraction of the
/// chart width (the `eval_commands` viewbox geometry at 328px:
/// plot from x=40 to x=width-6), for tick labels/gridlines.
fn eval_x_frac(idx: usize, n: usize) -> f32 {
    if n <= 1 {
        return 40.0 / 328.0;
    }
    (40.0 + idx as f32 / (n - 1) as f32 * (328.0 - 46.0)) / 328.0
}

/// SVG line + head commands for a board arrow (64px cells on the
/// 512px viewbox, shared by the green and yellow arrows). Tail and
/// head tip sit exactly on the two square centers; the shaft ends at
/// the base of a sharper arrowhead (0.36 x 0.28 cell) so the thick
/// stroke never blunts the point.
fn arrow_commands(from: AppSquare, to: AppSquare, flipped: bool) -> (String, String) {
    let center = |sq: AppSquare| {
        let col = if flipped { 7 - sq.file() } else { sq.file() };
        let row = if flipped { sq.rank() } else { 7 - sq.rank() };
        ((col as f32 + 0.5) * 64.0, (row as f32 + 0.5) * 64.0)
    };
    let (ax, ay) = center(from);
    let (bx, by) = center(to);
    let dx = bx - ax;
    let dy = by - ay;
    let len = (dx * dx + dy * dy).sqrt().max(1.0);
    let (ux, uy) = (dx / len, dy / len);
    let tip = (bx, by);
    let tail = (ax, ay);
    let head_len = 64.0 * 0.36;
    let head_half = 64.0 * 0.14;
    let base = (tip.0 - ux * head_len, tip.1 - uy * head_len);
    let perp = (-uy, ux);
    let h1 = (
        base.0 + perp.0 * head_half,
        base.1 + perp.1 * head_half,
    );
    let h2 = (
        base.0 - perp.0 * head_half,
        base.1 - perp.1 * head_half,
    );
    (
        format!("M {:.1} {:.1} L {:.1} {:.1}", tail.0, tail.1, base.0, base.1),
        format!(
            "M {:.1} {:.1} L {:.1} {:.1} L {:.1} {:.1} Z",
            tip.0, tip.1, h1.0, h1.1, h2.0, h2.1
        ),
    )
}

/// Board coordinate label for a displayed square: the rank
/// digit on the first displayed column, the file letter on
/// the last displayed row, both on the corner square.
fn square_coord(file: u8, rank: u8, left_edge: bool, bottom_edge: bool) -> String {
    let mut s = String::new();
    if left_edge && bottom_edge {
        s.push((b'a' + file) as char);
    }
    if left_edge {
        s.push((b'1' + rank) as char);
    }
    if bottom_edge && !left_edge {
        s.push((b'a' + file) as char);
    }
    s
}

/// A UCI principal variation as numbered SAN from `root`
/// (e.g. "1. e4 e5 2. Nf3"), stopping at the first illegal ply.
fn pv_san_line(root: &AppBoard, pv: &[String]) -> String {
    let mut board = root.clone();
    let start_black = board.turn() == PieceColor::Black;
    let start_no = board.fullmove_number();
    let mut out = String::new();
    for (i, uci) in pv.iter().enumerate() {
        let move_no = start_no + ((i + start_black as usize) / 2) as u32;
        if board.turn() == PieceColor::White {
            out.push_str(&format!("{move_no}. "));
        } else if i == 0 {
            out.push_str(&format!("{move_no}... "));
        }
        let san = board
            .legal_moves()
            .into_iter()
            .find(|m| &m.uci == uci)
            .map(|m| board.san_of(&m))
            .unwrap_or_else(|| uci.clone());
        out.push_str(&san);
        out.push(' ');
        if board.play_uci(uci).is_err() {
            break;
        }
    }
    out.trim_end().to_string()
}

/// Refresh every UI property from the current state. Pure sequence of
/// block refreshes, kept in the original execution order (lot 2a:
/// extraction of the former single-method refresh body).
fn refresh(ui: &AppWindow, state: &UiState) {
    refresh_board(ui, state);
    refresh_status_and_labels(ui, state);
    refresh_mode_and_indices(ui, state);
    refresh_charts(ui, state);
    refresh_promotion(ui, state);
    refresh_match_indices(ui, state);
    refresh_score_and_arrows(ui, state);
    refresh_panel_texts(ui, state);
    refresh_match_controls(ui, state);
}

fn refresh_board(ui: &AppWindow, state: &UiState) {
    // Board scales with the resizable board row (owner request
    // 2026-12-16): recomputed from the live client area on every
    // refresh, so resizing the window resizes the board row and
    // not the fixed-height bottom charts bar.
    let (client_w, client_h) = {
        let win = ui.window();
        let scale = win.scale_factor().max(0.25) as f32;
        let size = win.size();
        (size.width as f32 / scale, size.height as f32 / scale)
    };
    ui.set_board_size(board_size_for(
        client_w,
        client_h,
        state.pending_promotion.is_some(),
    ));
    // Squares in display order (row 0 = top of the window). The
    // signature covers every input of `squares`, and the square model
    // is rebuilt only when it changes: rebuilding on every 10 ms poll
    // would recreate the square elements under the mouse and cancel
    // TouchArea clicks.
    let sig_board = state.display_board();
    let sig = format!(
        "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
        sig_board.to_fen(),
        sig_board
            .raw_ep_square()
            .map(|s| s.to_uci())
            .unwrap_or_default(),
        state.selected.map(|s| s.to_uci()).unwrap_or_default(),
        state
            .targets
            .iter()
            .map(|m| m.uci.as_str())
            .collect::<Vec<_>>()
            .join(","),
        state
            .display_last_move()
            .map(|(f, t)| format!("{}-{}", f.to_uci(), t.to_uci()))
            .unwrap_or_default(),
        state.settings.flipped,
        state.view_ply.unwrap_or(usize::MAX),
        state.settings.move_colors,
        state.settings.show_hints,
        state
            .hanging
            .iter()
            .map(|h| h.square.to_uci())
            .collect::<Vec<_>>()
            .join(","),
    );
    {
        let mut cached = state.squares_sig.borrow_mut();
        if *cached != sig {
            *cached = sig;
            let disp_board = state.display_board();
            // Destination colors are computed once per rebuild from
            // the shown position (never per square in square_bg).
            let dest_tints: HashMap<AppSquare, analysis::DestTint> =
                if state.settings.move_colors {
                    match state.selected {
                        Some(from)
                            if disp_board
                                .piece_at(from)
                                .map(|(c, _)| c == disp_board.turn())
                                .unwrap_or(false)
                                && !disp_board.is_checkmate()
                                && !disp_board.is_stalemate()
                                && !disp_board.is_draw() =>
                        {
                            analysis::destination_tints(disp_board, from)
                                .into_iter()
                                .collect()
                        }
                        _ => HashMap::new(),
                    }
                } else {
                    HashMap::new()
                };
            let mut squares = Vec::with_capacity(64);
            for row in 0..8u8 {
                for col in 0..8u8 {
                    let file = if state.settings.flipped { 7 - col } else { col };
                    let rank = if state.settings.flipped { row } else { 7 - row };
                    let sq = AppSquare::from_coords(file, rank);
                    let img = disp_board
                        .piece_at(sq)
                        .and_then(|(color, kind)| {
                            let scolor = match color {
                                PieceColor::White => Color::White,
                                PieceColor::Black => Color::Black,
                            };
                            let role = match kind {
                                PieceKind::King => Role::King,
                                PieceKind::Queen => Role::Queen,
                                PieceKind::Rook => Role::Rook,
                                PieceKind::Bishop => Role::Bishop,
                                PieceKind::Knight => Role::Knight,
                                PieceKind::Pawn => Role::Pawn,
                            };
                            state.images.get(&(scolor, role)).cloned()
                        })
                        .unwrap_or_default();
                    squares.push(SquareData {
                        bg: square_bg(state, sq, dest_tints.get(&sq).copied()),
                        img,
                        sel: state.selected == Some(sq),
                        hangdot: state.view_ply.is_none()
                            && state.settings.show_hints
                            && state.hanging.iter().any(|h| h.square == sq),
                        coord: square_coord(file, rank, col == 0, row == 7).into(),
                        // a1 is a dark square: (file+rank) even == dark.
                        coord_dark: (file + rank) % 2 == 0,
                    });
                }
            }
            ui.set_squares(slint::ModelRc::new(slint::VecModel::from(squares)));
        }
    }
}

fn refresh_status_and_labels(ui: &AppWindow, state: &UiState) {
    let status = if let Some(n) = state.view_ply {
        format!(
            "{}: {}/{}",
            state.tr("app.history", &[]),
            n,
            state.history.len()
        )
    } else if !state.engine_status.is_empty() && state.forfeited.is_none() {
        format!("{}  ({})", state.status_text(), state.engine_status)
    } else {
        state.status_text()
    };
    {
        let mut published = state.status_published.borrow_mut();
        if *published != status {
            *published = status.clone();
            drop(published);
            ui.set_status(status.into());
        }
    }

    let labels = state.board_side_labels();
    {
        let sig = labels_signature_of(state);
        let mut cached = state.labels_sig.borrow_mut();
        if *cached != sig {
            *cached = sig;
            drop(cached);
            ui.set_top_label(
                format!("{}: {}", state.color_name(labels[0].0), labels[0].1).into(),
            );
            ui.set_bottom_label(
                format!("{}: {}", state.color_name(labels[1].0), labels[1].1).into(),
            );
        }
    }
    ui.set_top_turn(state.turn_highlight(labels[0].0));
    ui.set_bottom_turn(state.turn_highlight(labels[1].0));
    ui.set_top_spinner(state.cpu_thinking(labels[0].0));
    ui.set_bottom_spinner(state.cpu_thinking(labels[1].0));
    ui.set_spinner_step(state.spinner_step());

    // Segment heights are color shares of the (scalable) board
    // height; the .slint layout swaps their order when flipped so
    // white stays on White's side.
    let share = state.eval_white_share().clamp(0.01, 0.99) as f32;
    ui.set_eval_white_share(share);
}

fn refresh_mode_and_indices(ui: &AppWindow, state: &UiState) {
    ui.set_mode(mode_index(state.mode));
    ui.set_opp_budget_kind_index(if state.opp_budget_time { 1 } else { 0 });
    ui.set_opp_budget_value_index(state.opp_budget_value_index());
    {
        let sig = if state.opp_budget_time { "time" } else { "depth" }.to_string();
        let mut cached = state.opp_budget_sig.borrow_mut();
        if *cached != sig {
            *cached = sig;
            drop(cached);
            refresh_opp_budget_values(ui, state);
        }
    }
    ui.set_player_color(if state.player_color == PieceColor::White { 0 } else { 1 });
    ui.set_multicore(state.settings.multicore);
    let multicore = state.settings.multicore;
    ui.set_opponent_index(engine_index(&state.settings.opponent_engine, multicore));
    ui.set_analysis_auto(state.settings.analysis_engine == "auto");
    let analysis_id = if state.settings.analysis_engine == "auto" {
        state.analysis_engine_id()
    } else {
        state.settings.analysis_engine.as_str()
    };
    ui.set_analysis_index(engine_index(analysis_id, multicore));
    ui.set_language_index(language_index(&state.settings.language));
    ui.set_theme_index(theme_index(&state.settings.theme));
    ui.set_win_theme(state.settings.theme.as_str().into());
    ui.set_analysis_on(state.settings.analysis_on);
    ui.set_coach_on(state.settings.coach_on);
    ui.set_show_hints(state.settings.show_hints);
    ui.set_move_colors(state.settings.move_colors);
    let menu_sig = menu_models_sig(state);
    let menu_models_stale = {
        let cached = state.menu_models_sig.borrow();
        *cached != menu_sig
    };
    let menu_ticks = state.menu_models_refresh_ticks.get();
    if menu_ticks > 0 {
        let remaining = menu_ticks - 1;
        state.menu_models_refresh_ticks.set(remaining);
        if remaining == 0 {
            set_menu_models(ui, state);
        }
    } else if menu_models_stale {
        set_menu_models(ui, state);
    }
    ui.set_can_hint(state.can_hint());
}

const FNV_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

/// FNV-1a over the bytes of `s`, chained from `seed`.
fn fnv1a_bytes(seed: u64, s: &[u8]) -> u64 {
    let mut h = seed;
    for &b in s {
        h ^= b as u64;
        h = h.wrapping_mul(FNV_PRIME);
    }
    h
}

/// FNV-1a over a numeric slice: length plus every value (little-endian
/// bytes), so appends, pops, truncates and in-place rewrites all change
/// the digest (a len+last summary would miss in-place ply rewrites).
macro_rules! fnv1a_num_slice {
    ($seed:expr, $slice:expr) => {{
        let mut h = fnv1a_bytes($seed, &($slice.len() as u64).to_le_bytes());
        for &x in $slice {
            h = fnv1a_bytes(h, &x.to_le_bytes());
        }
        h
    }};
}

/// Signature of every input `refresh_charts` reads: the scalars first
/// (resolved lang, mode index, match total, show_charts, pinned eval),
/// then full-content FNV-1a hashes of both eval traces and both material
/// traces (the match/human pair selected by mode) and of the pinned
/// score series (engine ids plus every point value). Everything else
/// the body reads is a pure function of these inputs (`engine_name_of`,
/// `fmt_half`, `eval_x_ticks`, `eval_x_frac`, `eval_chart_max`,
/// `eval_commands`, `score_commands`) or already covered by a component
/// (`tr` depends on `lang` only; no settings are read by the body).
fn charts_signature_of(state: &UiState) -> String {
    let show_charts = state.mode == Mode::Tournament && state.match_total > 0;
    let mut h = FNV_OFFSET_BASIS;
    h = fnv1a_num_slice!(h, &state.eval_trace);
    h = fnv1a_num_slice!(h, &state.human_eval);
    h = fnv1a_num_slice!(h, &state.material_trace);
    h = fnv1a_num_slice!(h, &state.human_material);
    let series = match state.pinned_score_series() {
        Some(s) => {
            let mut sh = FNV_OFFSET_BASIS;
            sh = fnv1a_bytes(sh, s.engine_a.as_bytes());
            sh = fnv1a_bytes(sh, s.engine_b.as_bytes());
            sh = fnv1a_num_slice!(sh, &s.points_a);
            sh = fnv1a_num_slice!(sh, &s.points_b);
            sh.to_string()
        }
        None => "none".to_string(),
    };
    format!(
        "{}|{}|{}|{}|{}|{}|{}",
        state.lang,
        mode_index(state.mode),
        state.match_total,
        show_charts as u8,
        state.pinned_eval_cp().unwrap_or_default(),
        h,
        series,
    )
}

/// FNV-1a over a list of strings: the list length, then each string's
/// length plus its bytes, so pushes, pops, truncates and in-place
/// rewrites all change the digest.
fn fnv1a_str_list(seed: u64, list: &[String]) -> u64 {
    let mut h = fnv1a_bytes(seed, &(list.len() as u64).to_le_bytes());
    for s in list {
        h = fnv1a_bytes(h, &(s.len() as u64).to_le_bytes());
        h = fnv1a_bytes(h, s.as_bytes());
    }
    h
}

/// Signature of every input the opening sub-block reads: the resolved
/// language (the opening name is localized through `tr`) and the full
/// UCI move history (hashed with lengths). `analysis::opening_key` is a
/// pure function of the history, so these two cover the whole body.
fn opening_signature_of(state: &UiState) -> String {
    let h = fnv1a_str_list(FNV_OFFSET_BASIS, &state.history);
    format!("{}|{}", state.lang, h)
}

/// Signature of the material sub-block: the live board FEN. `material_info`
/// only reads piece placement (`board.pieces_iter`), which the FEN covers
/// (turn/castling/en-passant are extra, harmless coverage).
fn material_signature_of(state: &UiState) -> String {
    state.board.to_fen()
}

/// Signature of every input the history-text sub-block reads: the resolved
/// lang (`app.none`), the SAN list, the start FEN and the start fullmove
/// number (both feed the move numbering); the SAN list is hashed with
/// lengths so appends and rewrites all change it.
fn history_text_signature_of(state: &UiState) -> String {
    let mut h = fnv1a_str_list(FNV_OFFSET_BASIS, &state.san_history);
    h = fnv1a_bytes(h, state.game_start_fen.as_bytes());
    h = fnv1a_bytes(h, &state.game_start_fullmove.to_le_bytes());
    format!("{}|{}", state.lang, h)
}

/// Signature of every input the match progress/colors sub-block reads:
/// the mode (selects the progress branch and `is_match_like`), the match
/// counters, both engine ids (their display names are a pure function of
/// the id via the static registry) and the flipped/board orientation.
fn match_texts_signature_of(state: &UiState) -> String {
    format!(
        "{}|{}|{}|{}|{}|{}|{}",
        mode_index(state.mode),
        state.match_total,
        state.match_current,
        state.match_white_id,
        state.match_black_id,
        state.settings.flipped,
        state.lang,
    )
}

/// Signature of every input the two board side labels read: the mode
/// (selects the label branch), the match counters and engine ids (their
/// display names are a pure function of the id via the static registry),
/// the match-engine settings (used while the match counters are zero),
/// the player color, the opponent engine, the board orientation and the
/// resolved language (`tr`/`color_name` depend on it only).
fn labels_signature_of(state: &UiState) -> String {
    format!(
        "{}|{}|{}|{}|{}|{}|{:?}|{}|{}|{}",
        mode_index(state.mode),
        state.match_total,
        state.match_white_id,
        state.match_black_id,
        state.settings.match_white,
        state.settings.match_black,
        state.player_color,
        state.settings.opponent_engine,
        state.settings.flipped,
        state.lang,
    )
}

/// Signature of the speed sub-block inputs: the match delay (selects
/// which speed label carries the check mark), the resolved language
/// (label texts and the pause/resume tooltip) and the paused flag
/// (tooltip text).
fn speed_signature_of(state: &UiState) -> String {
    format!("{}|{}|{}", state.match_delay_ms, state.lang, state.match_paused)
}

/// Signature of the four published arrow path strings, composed from
/// their real inputs (the board-arrow move, the thinking-arrow move and
/// the board orientation) through the very `arrow_commands` that produce
/// the published paths: identical inputs yield identical paths, so the
/// four `set_` calls are skipped only when nothing below changed.
/// `arrow_commands` never emits `|`, so the composition is unambiguous.
fn arrows_signature_of(
    arrow: Option<(AppSquare, AppSquare)>,
    think: Option<(AppSquare, AppSquare)>,
    flipped: bool,
) -> String {
    let path = |m: Option<(AppSquare, AppSquare)>| match m {
        Some((from, to)) => arrow_commands(from, to, flipped),
        None => (String::new(), String::new()),
    };
    let (arrow_line, arrow_head) = path(arrow);
    let (think_line, think_head) = path(think);
    format!("{}|{}|{}|{}", arrow_line, arrow_head, think_line, think_head)
}

fn refresh_charts(ui: &AppWindow, state: &UiState) {
    // Signature guard: every property below is rebuilt only when one of
    // its inputs changed; an unchanged signature skips the whole body
    // (identical output, less work per tick). The score-chart properties
    // stay inside the existing `show_charts` branch, so that branch's
    // behavior is unchanged.
    let sig = charts_signature_of(state);
    {
        let mut cached = state.charts_sig.borrow_mut();
        if *cached == sig {
            return;
        }
        *cached = sig;
    }
    // Match charts (pinned block above the panel scroll area):
    // score series + per-ply eval trace.
    // Charts: score-by-game in match mode; the eval trace shows in
    // every mode (match trace in EngineMatch, per-ply analysis
    // values in human modes).
    let show_charts = state.mode == Mode::Tournament && state.match_total > 0;
    let eval_trace = state.current_eval_trace();
    // The evaluation chart itself is always rendered (owner
    // request 2026-12-14): empty traces draw just the axes frame
    // (commands are empty strings, max_abs falls back to 100).
    if show_charts {
        ui.set_score_chart_label(state.tr("app.score_chart", &[]).into());
        let (a_cmd, b_cmd) = state.score_chart_commands();
        ui.set_score_chart_a(a_cmd.into());
        ui.set_score_chart_b(b_cmd.into());
        if let Some(series) = state.pinned_score_series() {
            let fin = |v: &[f64]| v.last().copied().unwrap_or(0.0);
            ui.set_score_chart_legend_a(
                format!(
                    "{} {}",
                    engine_name_of(series.engine_a),
                    crate::app::fmt_half(fin(&series.points_a))
                )
                .into(),
            );
            ui.set_score_chart_legend_b(
                format!(
                    "{} {}",
                    engine_name_of(series.engine_b),
                    crate::app::fmt_half(fin(&series.points_b))
                )
                .into(),
            );
            let max_pts = series
                .points_a
                .iter()
                .chain(series.points_b.iter())
                .cloned()
                .fold(1.0f64, f64::max)
                .ceil() as i32;
            ui.set_score_chart_max(max_pts);
            ui.set_score_chart_y_labels(slint::ModelRc::new(slint::VecModel::from(
                (0..=max_pts)
                    .map(|v| slint::SharedString::from(v.to_string()))
                    .collect::<Vec<_>>(),
            )));
        }
    }
    ui.set_eval_chart_label(
        match state.pinned_eval_cp() {
            Some(cp) => format!("{} ({cp})", state.tr("app.eval_chart", &[])),
            None => state.tr("app.eval_chart", &[]).to_string(),
        }
        .into(),
    );
    ui.set_eval_chart_commands(state.eval_chart_commands().into());
    ui.set_eval_chart_material_commands(state.material_chart_commands().into());
    ui.set_eval_chart_material_legend(
        match state.current_material_trace().last() {
            Some(cp) => format!("{} {:+.1}", state.tr("app.material", &[]), *cp as f64 / 100.0),
            None => String::new(),
        }
        .into(),
    );
    ui.set_eval_chart_x_labels(slint::ModelRc::new(slint::VecModel::from(
        eval_x_ticks(eval_trace.len())
            .into_iter()
            .map(|i| EvalXTick {
                text: (i + 1).to_string().into(),
                frac: eval_x_frac(i, eval_trace.len()),
            })
            .collect::<Vec<_>>(),
    )));
    let max_abs = eval_chart_max(eval_trace, state.current_material_trace());
    ui.set_eval_chart_top_label(format!("+{max_abs}").into());
    ui.set_eval_chart_bottom_label(format!("-{max_abs}").into());
}

fn refresh_promotion(ui: &AppWindow, state: &UiState) {
    // Promotion picker options, rebuilt only when the pending
    // promotion changes (same mid-press rebuild hazard as squares).
    let promo_sig = match &state.pending_promotion {
        Some(moves) => moves
            .iter()
            .map(|m| m.uci.as_str())
            .collect::<Vec<_>>()
            .join(","),
        None => String::new(),
    };
    {
        let mut cached = state.promo_sig.borrow_mut();
        if *cached != promo_sig {
            *cached = promo_sig;
            ui.set_show_promotion(state.pending_promotion.is_some());
            let rows: Vec<PromotionOption> = match &state.pending_promotion {
                Some(moves) => {
                    let color = state.board.turn();
                    moves
                        .iter()
                        .map(|m| {
                            let kind = m.promotion.unwrap_or(PieceKind::Queen);
                            let scolor = match color {
                                PieceColor::White => Color::White,
                                PieceColor::Black => Color::Black,
                            };
                            let role = match kind {
                                PieceKind::King => Role::King,
                                PieceKind::Queen => Role::Queen,
                                PieceKind::Rook => Role::Rook,
                                PieceKind::Bishop => Role::Bishop,
                                PieceKind::Knight => Role::Knight,
                                PieceKind::Pawn => Role::Pawn,
                            };
                            PromotionOption {
                                img: state
                                    .images
                                    .get(&(scolor, role))
                                    .cloned()
                                    .unwrap_or_default(),
                                label: kind.letter().to_string().into(),
                            }
                        })
                        .collect()
                }
                None => Vec::new(),
            };
            ui.set_promotion_options(slint::ModelRc::new(slint::VecModel::from(rows)));
        }
    }
}

/// Match engine / game-count indices. Kept as its own block at the
/// original execution position (between the promotion picker and
/// the side-panel score); the trailing match controls (speed
/// labels, play/pause, nav, flip) live in refresh_match_controls.
fn refresh_match_indices(ui: &AppWindow, state: &UiState) {
    let multicore = state.settings.multicore;
    ui.set_match_white_index(engine_index(&state.settings.match_white, multicore));
    ui.set_match_black_index(engine_index(&state.settings.match_black, multicore));
    ui.set_match_games_index(
        MATCH_GAME_PRESETS
            .iter()
            .position(|g| *g == state.match_games)
            .unwrap_or(0) as i32,
    );
}

fn refresh_score_and_arrows(ui: &AppWindow, state: &UiState) {
    // Side-panel sections: pinned score above,
    // scrollable opening/material/coach/thinking/history/match/
    // FEN/engines sections below.
    let score_parts = state
        .candidates
        .first()
        .map(|best| (best.score, state.search_depth))
        .or_else(|| {
            if state.mode.is_match_like() {
                state.match_eval.map(|s| (s, state.search_depth))
            } else {
                None
            }
        })
        .map(|(score, depth)| (score.format(), depth.to_string()));
    let show_score = score_parts.is_some();
    let (score_value, depth_value) = score_parts
        .unwrap_or_else(|| (String::new(), String::new()));
    {
        // Score guard: compare the published texts themselves (the
        // output), so no input enumeration can ever be incomplete.
        let sig = format!("{}|{}|{}", show_score, score_value, depth_value);
        let mut cached = state.score_sig.borrow_mut();
        if *cached != sig {
            *cached = sig;
            drop(cached);
            ui.set_show_score(show_score);
            ui.set_score_value(score_value.into());
            ui.set_depth_value(depth_value.into());
        }
    }
    // Board arrows (64px cells on the 512 viewbox, square-center
    // anchored, 0.36 x 0.28 cell sharp head): solid green for the
    // Hint or last match move; dashed yellow (drawn under it in the
    // .slint) for the thinking engine's first move.
    let arrow = state.arrow_move();
    let think = state.thinking_arrow_move();
    {
        let sig = arrows_signature_of(arrow, think, state.settings.flipped);
        let mut cached = state.arrows_sig.borrow_mut();
        if *cached != sig {
            *cached = sig;
            drop(cached);
            let (arrow_line, arrow_head) = match arrow {
                Some((from, to)) => arrow_commands(from, to, state.settings.flipped),
                None => (String::new(), String::new()),
            };
            ui.set_board_arrow(arrow_line.into());
            ui.set_board_arrow_head(arrow_head.into());
            let (think_line, think_head) = match think {
                Some((from, to)) => arrow_commands(from, to, state.settings.flipped),
                None => (String::new(), String::new()),
            };
            ui.set_thinking_arrow(think_line.into());
            ui.set_thinking_arrow_head(think_head.into());
        }
    }
}

fn refresh_panel_texts(ui: &AppWindow, state: &UiState) {
    // Per-sub-block signature guards (step 7.2): each text group below is
    // recomputed and published only when one of its real inputs changed.
    // Each guard skips only its own group's set_/rebuild — never an early
    // return of this function — so the thinking block keeps running on
    // every tick exactly as before.
    {
        let sig = opening_signature_of(state);
        let mut cached = state.opening_sig.borrow_mut();
        if *cached != sig {
            *cached = sig;
            drop(cached);
            ui.set_opening_text(
                analysis::opening_key(&state.history)
                    .map(|key| state.tr(key, &[]))
                    .unwrap_or_default()
                    .into(),
            );
        }
    }
    {
        let sig = material_signature_of(state);
        let mut cached = state.material_sig.borrow_mut();
        if *cached != sig {
            *cached = sig;
            drop(cached);
            let mat = analysis::material_info(&state.board);
            let caps = |v: &[PieceKind]| -> String {
                v.iter().map(|k| k.letter().to_string()).collect::<Vec<_>>().join("")
            };
            let captures = if mat.captured_by_white.is_empty() && mat.captured_by_black.is_empty()
            {
                String::new()
            } else {
                format!("{}/{}", caps(&mat.captured_by_white), caps(&mat.captured_by_black))
            };
            ui.set_material_value(format!("{:+.1}", mat.diff_cp as f64 / 100.0).into());
            ui.set_material_captures(captures.into());
        }
    }
    {
        let current = state.coach_message.clone();
        let mut published = state.coach_published.borrow_mut();
        if *published != current {
            *published = current;
            drop(published);
            ui.set_show_coach(state.coach_message.is_some());
            ui.set_coach_text(state.coach_message.clone().unwrap_or_default().into());
        }
    }
    let mut t_engine = String::new();
    let mut t_depth = String::new();
    let mut t_nodes = String::new();
    let mut t_elapsed = String::new();
    let mut t_best = String::new();
    let mut t_pv = String::new();
    if let Some(eid) = state.thinking_engine {
        t_engine = engine_name_of(eid);
        t_depth = if state.search_depth == 0 && state.thinking_max_depth > 0 {
            format!("<={}", state.thinking_max_depth)
        } else if state.thinking_max_depth > 0 {
            format!("{}/{}", state.search_depth, state.thinking_max_depth)
        } else if state.search_depth > 0 {
            state.search_depth.to_string()
        } else {
            "…".to_string()
        };
        let elapsed = state
            .thinking_started
            .map(|t| t.elapsed().as_secs_f64())
            .unwrap_or(0.0);
        t_nodes = crate::app::format_nodes(state.thinking_nodes);
        t_elapsed = format!("{:.1}s", elapsed);
        if let Some(best) = state.thinking_best() {
            let san = state
                .board
                .legal_moves()
                .into_iter()
                .find(|m| m.uci == best.move_uci)
                .map(|m| state.board.san_of(&m))
                .unwrap_or_else(|| best.move_uci.clone());
            t_best = format!("{} {}", san, best.score.format());
            t_pv = pv_san_line(&state.board, &best.pv);
        }
    }
    ui.set_show_thinking(state.thinking_engine.is_some());
    // Publish the thinking fields at intervals (owner request):
    // at most every 400ms, but immediately on a depth change or
    // when the search ends, so the PV line stays readable
    // instead of being rewritten on every 50ms poll.
    let thinking = if state.thinking_engine.is_some() {
        format!(
            "{}\n{}\n{}\n{}\n{}\n{}",
            t_engine, t_depth, t_nodes, t_elapsed, t_best, t_pv
        )
    } else {
        String::new()
    };
    let mut sig = state.thinking_sig.borrow_mut();
    let mut at = state.thinking_at.borrow_mut();
    let mut last_depth = state.thinking_depth.borrow_mut();
    let due = state.thinking_engine.is_none()
        || sig.is_empty()
        || *last_depth != state.search_depth
        || (state.thinking_started.is_none() && *sig != thinking)
        || at.map_or(true, |t| {
            t.elapsed() >= std::time::Duration::from_millis(400)
        });
    let publish = if due {
        *sig = thinking;
        *at = Some(Instant::now());
        *last_depth = state.search_depth;
        Some((t_engine, t_depth, t_nodes, t_elapsed, t_best, t_pv))
    } else {
        None
    };
    drop(sig);
    drop(at);
    drop(last_depth);
    if let Some((engine, depth, nodes, elapsed, best, pv)) = publish {
        ui.set_thinking_engine(engine.into());
        ui.set_thinking_depth(depth.into());
        ui.set_thinking_nodes(nodes.into());
        ui.set_thinking_elapsed(elapsed.into());
        ui.set_thinking_best(best.into());
        ui.set_thinking_pv(pv.into());
    }
    {
        let sig = history_text_signature_of(state);
        let mut cached = state.history_text_sig.borrow_mut();
        if *cached != sig {
            *cached = sig;
            drop(cached);
            let history_text = if state.san_history.is_empty() {
                state.tr("app.none", &[])
            } else {
                let mut out = String::new();
                let start_black = AppBoard::from_fen(&state.game_start_fen)
                    .map(|b| b.turn() == PieceColor::Black)
                    .unwrap_or(false);
                let mut i = 0;
                while i < state.san_history.len() {
                    let is_white = (i % 2 == 0) == !start_black;
                    let move_no = state.game_start_fullmove + ((i + start_black as usize) / 2) as u32;
                    if is_white || i == 0 {
                        out.push_str(&format!("{}. {}", move_no, state.san_history[i]));
                    } else {
                        out.push_str(&state.san_history[i]);
                    }
                    out.push_str(if i + 1 < state.san_history.len() { "  " } else { "\n" });
                    i += 1;
                }
                out
            };
            ui.set_history_text(history_text.into());
        }
    }
    {
        let sig = match_texts_signature_of(state);
        let mut cached = state.match_texts_sig.borrow_mut();
        if *cached != sig {
            *cached = sig;
            drop(cached);
            let in_match = state.mode.is_match_like();
            ui.set_match_progress_text(
                if state.mode == Mode::Tournament && state.match_total > 0 {
                    state
                        .tr(
                            "app.match_progress",
                            &[&state.match_current.to_string(), &state.match_total.to_string()],
                        )
                        .into()
                } else {
                    "".into()
                },
            );
            let colors_text = if in_match && state.match_total > 0 {
                let white_line = format!(
                    "{}: {}",
                    state.color_name(PieceColor::White),
                    engine_name_of(state.match_white_id)
                );
                let black_line = format!(
                    "{}: {}",
                    state.color_name(PieceColor::Black),
                    engine_name_of(state.match_black_id)
                );
                if state.settings.flipped {
                    format!("{white_line}\n{black_line}")
                } else {
                    format!("{black_line}\n{white_line}")
                }
            } else {
                String::new()
            };
            ui.set_match_colors_text(colors_text.into());
        }
    }
    let in_match = state.mode.is_match_like();
    let standings_text = if in_match {
        match_mod::standings(&state.match_records)
            .iter()
            .map(|s| {
                let pts = crate::app::fmt_half(s.points_x2 as f64 / 2.0);
                format!(
                    "{}: {pts} ({}W {}D {}L)",
                    engine_name_of(s.engine_id),
                    s.wins,
                    s.draws,
                    s.losses
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        String::new()
    };
    {
        let mut published = state.standings_published.borrow_mut();
        if *published != standings_text {
            *published = standings_text.clone();
            drop(published);
            ui.set_standings_text(standings_text.into());
        }
    }
}

fn refresh_match_controls(ui: &AppWindow, state: &UiState) {
    let mark = |active: bool, label: String| {
        if active {
            format!("✓ {label}")
        } else {
            label
        }
    };
    {
        // Speed guard: the three speed labels and the pause/resume
        // tooltip depend only on the match delay, the resolved language
        // and the paused flag; republish only when one of them changes.
        let sig = speed_signature_of(state);
        let mut cached = state.speed_sig.borrow_mut();
        if *cached != sig {
            *cached = sig;
            drop(cached);
            ui.set_speed_instant_label(
                mark(state.match_delay_ms == 0, state.tr("app.speed_instant", &[])).into(),
            );
            ui.set_speed_watch_label(
                mark(state.match_delay_ms == 500, state.tr("app.speed_watch", &[])).into(),
            );
            ui.set_speed_calm_label(
                mark(state.match_delay_ms == 1500, state.tr("app.speed_calm", &[])).into(),
            );
            ui.set_tip_pause(
                state
                    .tr(if state.match_paused { "tip.resume" } else { "tip.pause" }, &[])
                    .into(),
            );
        }
    }
    ui.set_play_enabled(state.play_enabled());
    ui.set_pause_enabled(state.pause_enabled());
    let cur_ply = state.view_ply.unwrap_or(state.history.len());
    ui.set_back_enabled(cur_ply > 0);
    ui.set_forward_enabled(state.view_ply.is_some());
    ui.set_opening_end_enabled(
        state
            .view_ply
            .map_or(false, |n| n < state.opening_end()),
    );
    ui.set_random_opening_enabled(
        state.view_ply.is_none()
            && !state.mode.is_match_like()
            && !state.is_game_over()
            && !state.consistent_book_lines().is_empty(),
    );
    ui.set_board_flipped(state.settings.flipped);
}

fn mode_index(m: Mode) -> i32 {
    match m {
        Mode::VsEngine => 0,
        Mode::EngineMatch => 1,
        Mode::Analysis => 2,
        Mode::TwoPlayers => 3,
        Mode::Tournament => 4,
    }
}

fn mode_from_index(i: i32) -> Mode {
    match i {
        1 => Mode::EngineMatch,
        2 => Mode::Analysis,
        3 => Mode::TwoPlayers,
        4 => Mode::Tournament,
        _ => Mode::VsEngine,
    }
}

/// The registry is a compile-time constant, so the full engine list
/// is cached once per process; the filtered views keep registry
/// order, identical to `engines::engines_for_mode`.
fn cached_engines() -> &'static [EngineInfo] {
    static CACHE: std::sync::OnceLock<Vec<EngineInfo>> = std::sync::OnceLock::new();
    CACHE.get_or_init(engines::all_engines).as_slice()
}

fn engine_index(id: &str, multicore: bool) -> i32 {
    cached_engines()
        .iter()
        .filter(|i| i.multicore == multicore)
        .position(|i| i.id == id)
        .map(|i| i as i32)
        .unwrap_or(0)
}

fn engine_name_at(idx: i32, multicore: bool) -> EngineId {
    cached_engines()
        .iter()
        .filter(|i| i.multicore == multicore)
        .map(|i| i.id)
        .nth(idx.max(0) as usize)
        .unwrap_or(engines::DEFAULT_ENGINE)
}

fn language_index(setting: &str) -> i32 {
    if setting == "auto" {
        0
    } else {
        l10n::CODES
            .iter()
            .position(|c| *c == setting)
            .map(|i| i as i32 + 1)
            .unwrap_or(0)
    }
}

fn theme_index(setting: &str) -> i32 {
    match setting {
        "light" => 1,
        "dark" => 2,
        _ => 0,
    }
}

fn menu_models_sig(state: &UiState) -> String {
    let multicore = state.settings.multicore;
    let analysis_auto = state.settings.analysis_engine == "auto";
    let analysis_id = if analysis_auto {
        state.analysis_engine_id()
    } else {
        state.settings.analysis_engine.as_str()
    };
    [
        mode_index(state.mode).to_string(),
        (multicore as u8).to_string(),
        engine_index(&state.settings.opponent_engine, multicore).to_string(),
        engine_index(&state.settings.match_white, multicore).to_string(),
        engine_index(&state.settings.match_black, multicore).to_string(),
        (analysis_auto as u8).to_string(),
        engine_index(analysis_id, multicore).to_string(),
        language_index(&state.settings.language).to_string(),
        theme_index(&state.settings.theme).to_string(),
        state.lang.clone(),
    ]
    .join("|")
}

/// Set fresh model Rc identities for every native-menu repeater group.
/// Slint's menu activate toggles `checked` via a property set that
/// removes a plain binding; recreating the MenuItem instances restores
/// live bindings for all items in the group.
fn set_menu_models(ui: &AppWindow, state: &UiState) {
    ui.set_mode_labels(slint::ModelRc::new(slint::VecModel::from(vec![
        slint::SharedString::from(state.tr("app.mode_vs", &[])),
        slint::SharedString::from(state.tr("app.mode_match", &[])),
        slint::SharedString::from(state.tr("app.mode_analysis", &[])),
        slint::SharedString::from(state.tr("app.mode_two", &[])),
        slint::SharedString::from(state.tr("app.mode_tournament", &[])),
    ])));
    let engine_names = cached_engines()
        .iter()
        .filter(|i| i.multicore == state.settings.multicore)
        .map(|i| slint::SharedString::from(engines::display_name(i)))
        .collect::<Vec<_>>();
    ui.set_engines(slint::ModelRc::new(slint::VecModel::from(
        engine_names.clone(),
    )));
    let mut analysis_choices = vec![slint::SharedString::from(state.tr("app.auto", &[]))];
    analysis_choices.extend(engine_names);
    ui.set_analysis_choices(slint::ModelRc::new(slint::VecModel::from(
        analysis_choices,
    )));
    ui.set_languages(slint::ModelRc::new(slint::VecModel::from(
        std::iter::once(state.tr("app.system_default", &[]))
            .chain(l10n::AUTONYMS.iter().map(|s| s.to_string()))
            .collect::<Vec<_>>()
            .into_iter()
            .map(slint::SharedString::from)
            .collect::<Vec<_>>(),
    )));
    ui.set_themes(slint::ModelRc::new(slint::VecModel::from(vec![
        slint::SharedString::from(state.tr("app.theme_system", &[])),
        slint::SharedString::from(state.tr("app.theme_light", &[])),
        slint::SharedString::from(state.tr("app.theme_dark", &[])),
    ])));
    *state.menu_models_sig.borrow_mut() = menu_models_sig(state);
    state.menu_models_refresh_ticks.set(0);
}

fn apply_labels(ui: &AppWindow, state: &UiState) {
    ui.set_new_game_label(state.tr("app.new_game", &[]).into());
    ui.set_undo_label(state.tr("app.undo", &[]).into());
    ui.set_flip_label(state.tr("app.flip", &[]).into());
    ui.set_hint_label(state.tr("app.hint", &[]).into());
    ui.set_opponent_label(state.tr("app.opponent_engine", &[]).into());
    ui.set_white_engine_label(state.tr("app.white_engine", &[]).into());
    ui.set_black_engine_label(state.tr("app.black_engine", &[]).into());
    ui.set_analysis_label(state.tr("app.analysis_engine", &[]).into());
    ui.set_auto_label(state.tr("app.auto", &[]).into());
    ui.set_language_label(state.tr("app.language", &[]).into());
    ui.set_theme_label(state.tr("app.theme", &[]).into());
    ui.set_load_label(state.tr("app.load_position", &[]).into());
    ui.set_color_labels(slint::ModelRc::new(slint::VecModel::from(vec![
        slint::SharedString::from(state.tr("app.white", &[])),
        slint::SharedString::from(state.tr("app.black", &[])),
    ])));
    ui.set_opp_budget_kind_options(slint::ModelRc::new(slint::VecModel::from(vec![
        slint::SharedString::from(state.tr("app.budget_depth", &[])),
        slint::SharedString::from(state.tr("app.budget_time", &[])),
    ])));
    refresh_opp_budget_values(ui, state);
    ui.set_match_play_label(state.tr("app.play", &[]).into());
    ui.set_match_pause_label(state.tr("app.pause", &[]).into());
    ui.set_match_games_options(slint::ModelRc::new(slint::VecModel::from(
        MATCH_GAME_PRESETS
            .iter()
            .map(|g| slint::SharedString::from(g.to_string()))
            .collect::<Vec<_>>(),
    )));
    ui.set_file_menu_label(state.tr("menu.file", &[]).into());
    ui.set_game_menu_label(state.tr("menu.game", &[]).into());
    ui.set_view_menu_label(state.tr("menu.view", &[]).into());
    ui.set_help_menu_label(state.tr("menu.help", &[]).into());
    ui.set_file_new_white_label(state.tr("file.new_white", &[]).into());
    ui.set_file_new_black_label(state.tr("file.new_black", &[]).into());
    ui.set_file_new_random_label(state.tr("file.new_random", &[]).into());
    ui.set_file_load_fen_label(state.tr("file.load_fen", &[]).into());
    ui.set_menu_save_game_label(state.tr("menu.save_game", &[]).into());
    ui.set_menu_load_game_label(state.tr("menu.load_game", &[]).into());
    ui.set_file_copy_fen_label(state.tr("file.copy_fen", &[]).into());
    ui.set_file_export_pgn_label(state.tr("file.export_pgn", &[]).into());
    ui.set_file_exit_label(state.tr("file.exit", &[]).into());
    ui.set_view_analysis_label(state.tr("view.auto_analysis", &[]).into());
    ui.set_view_coach_label(state.tr("view.coach", &[]).into());
    ui.set_view_hints_label(state.tr("view.visual_hints", &[]).into());
    ui.set_view_move_colors_label(state.tr("view.move_colors", &[]).into());
    ui.set_help_about_label(state.tr("help.about", &[]).into());
    ui.set_help_log_label(state.tr("help.show_log", &[]).into());
    ui.set_promotion_cancel_label(state.tr("dialog.close", &[]).into());
    ui.set_coach_heading_label(state.tr("view.coach", &[]).into());
    ui.set_thinking_label(state.tr("app.thinking", &[]).into());
    ui.set_score_label(state.tr("app.score", &[]).into());
    ui.set_depth_label(state.tr("app.depth_label", &[]).into());
    ui.set_opening_label(state.tr("app.opening", &[]).into());
    ui.set_material_label(state.tr("app.material", &[]).into());
    ui.set_engine_label(state.tr("app.engine", &[]).into());
    ui.set_nodes_label(state.tr("app.nodes", &[]).into());
    ui.set_elapsed_label(state.tr("app.elapsed", &[]).into());
    ui.set_best_label(state.tr("app.best", &[]).into());
    ui.set_pv_label(state.tr("app.pv", &[]).into());
    ui.set_history_label(state.tr("app.history", &[]).into());
    ui.set_games_label(state.tr("app.games", &[]).into());
    ui.set_budget_label(state.tr("app.budget", &[]).into());
    ui.set_standings_label(state.tr("app.standings", &[]).into());
    ui.set_multicore_label(state.tr("app.multicore", &[]).into());
    ui.set_tip_multicore(state.tr("tip.multicore", &[]).into());
    ui.set_tip_new_game(state.tr("tip.new_game", &[]).into());
    ui.set_tip_undo(state.tr("tip.undo", &[]).into());
    ui.set_tip_flip(state.tr("tip.flip", &[]).into());
    ui.set_tip_hint(state.tr("tip.hint", &[]).into());
    ui.set_tip_play(state.tr("tip.play", &[]).into());
    ui.set_tip_pause(state.tr("tip.pause", &[]).into());
    ui.set_tip_history_back(state.tr("tip.history_back", &[]).into());
    ui.set_tip_history_forward(state.tr("tip.history_forward", &[]).into());
    ui.set_tip_opening_end(state.tr("tip.opening_end", &[]).into());
    ui.set_tip_random_opening(state.tr("tip.random_opening", &[]).into());
}

fn refresh_opp_budget_values(ui: &AppWindow, state: &UiState) {
    let opts: Vec<slint::SharedString> = if state.opp_budget_time {
        // Seconds via the shared budget formatter (owner
        // request): "0.5s", "2s", "16s".
        MATCH_TIME_PRESETS_MS
            .iter()
            .map(|v| {
                slint::SharedString::from(match_mod::format_time_budget(*v))
            })
            .collect()
    } else {
        MATCH_DEPTH_PRESETS
            .iter()
            .map(|v| slint::SharedString::from(v.to_string()))
            .collect()
    };
    ui.set_opp_budget_value_options(slint::ModelRc::new(slint::VecModel::from(opts)));
}

impl crate::app::ConsoleHost for UiState {
    fn console_snapshot_json(&self) -> String {
        self.snapshot_json()
    }
    fn console_board(&self) -> &crate::board::Board {
        &self.board
    }
    fn console_history(&self) -> &[String] {
        &self.history
    }
    fn console_candidates(&self) -> &[Candidate] {
        &self.candidates
    }
    fn console_pending(&self) -> (bool, bool) {
        (
            self.opponent_pending.is_some(),
            self.analysis_pending.is_some(),
        )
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
        if self.can_hint() {
            self.start_analysis(true);
        }
    }
    fn console_hint_move(&self) -> Option<String> {
        self.hint_move.clone()
    }
    fn console_set_mode(&mut self, mode: Mode) {
        self.set_mode(mode)
    }
    fn console_load(&mut self, fen: &str) {
        self.fen_input = fen.to_string();
        self.load_fen(fen)
    }
    fn console_engine_status(&self) -> &str {
        &self.engine_status
    }
    fn console_start_match(&mut self) -> bool {
        // Fresh single game from startpos: stop anything running, enter
        // Engine vs Engine, clear old match state and launch one game.
        self.stop_match_internal();
        self.cancel_searches();
        if self.mode != Mode::EngineMatch {
            self.set_mode(Mode::EngineMatch);
        }
        self.reset_board();
        self.send_match_request(1, AppBoard::startpos().to_fen(), false, Mode::EngineMatch);
        true
    }
    fn console_trigger_play(&mut self) -> bool {
        if !self.play_enabled() {
            return false;
        }
        self.trigger_play();
        true
    }
    fn console_start_tournament(&mut self) -> bool {
        if self.match_background_frozen() {
            return false;
        }
        if self.mode != Mode::Tournament {
            self.set_mode(Mode::Tournament);
        }
        self.start_tournament();
        true
    }
    fn console_stop_match(&mut self) {
        log::add("match stopped by user");
        self.stop_match_internal()
    }
}

fn poll(ui_weak: &slint::Weak<AppWindow>, state: &Rc<RefCell<UiState>>) {
    let Some(ui) = ui_weak.upgrade() else {
        return;
    };
    #[cfg(debug_assertions)]
    handle_debug_messages(&ui, state);
    let mut st = state.borrow_mut();
    // Drain engine-thread events.
    let mut events = Vec::new();
    loop {
        match st.engine_rx.try_recv() {
            Ok(ev) => events.push(ev),
            Err(_) => break,
        }
    }
    for ev in events {
        st.on_engine_event(ev);
    }
    // Drain feedback console commands.
    if let Some(rx) = st.console_rx.clone() {
        // Cap commands handled per poll tick so the UI stays
        // responsive under a flood of console commands.
        let mut handled = 0usize;
        loop {
            if handled >= 16 {
                break;
            }
            handled += 1;
            let msg = {
                let lock = rx.lock().unwrap();
                lock.try_recv()
            };
            match msg {
                Ok(crate::feedback::ConsoleMsg::Line(line)) => {
                    let (out, quit) = st.execute_console(&line);
                    print!("{out}");
                    use std::io::Write;
                    let _ = std::io::stdout().flush();
                    if quit {
                        let _ = slint::quit_event_loop();
                    }
                }
                Ok(crate::feedback::ConsoleMsg::Request { line, reply }) => {
                    let (out, quit) = st.execute_console(&line);
                    let _ = reply.send(out);
                    if quit {
                        let _ = slint::quit_event_loop();
                    }
                }
                Err(_) => break,
            }
        }
    }
    // Refresh thinking progress from pending searches.
    let mut updates: Vec<(EngineId, u32, u64)> = Vec::new();
    for slot in [&st.analysis_pending, &st.opponent_pending] {
        if let Some(p) = slot {
            if let Ok(g) = p.progress.lock() {
                updates.push((p.engine_id, g.depth, g.nodes));
            }
        }
    }
    for (eid, d, n) in updates {
        if st.thinking_engine == Some(eid) {
            if d > 0 {
                st.search_depth = d;
            }
            st.thinking_nodes = n;
        }
    }
    // The pending opponent search likewise publishes each depth:
    // keep its top for the yellow thinking arrow (displayed
    // evaluation still follows the designated eval engine only).
    let opp_top = st.opponent_pending.as_ref().and_then(|p| {
        let g = p.progress.lock().ok()?;
        (g.depth > 0 && !g.top.is_empty()).then(|| g.top.clone())
    });
    if let Some(top) = opp_top {
        st.opp_live_top = top;
    }
    // Continuous analysis publishes each completed depth live:
    // surface its candidates (score line, PV, chart) immediately
    // instead of waiting for a Done that may never come.
    let live_top: Option<(u32, Vec<Candidate>)> = st
        .analysis_pending
        .as_ref()
        .and_then(|p| p.progress.lock().ok().map(|g| (g.depth, g.top.clone())));
    if let Some((depth, top)) = live_top {
        if depth > 0 && !top.is_empty() && depth >= st.search_depth {
            if let Some(best) = top.first() {
                let score = best.score;
                st.candidates = top;
                st.record_human_eval(score);
            }
        }
    }
    st.write_state_if_changed();
    drop(st);
    {
        let st = state.borrow();
        refresh(&ui, &st);
    }
    state.borrow_mut().persist_window_bounds(&ui);
}

#[cfg(debug_assertions)]
fn handle_debug_messages(ui: &AppWindow, state: &Rc<RefCell<UiState>>) {
    let rx = {
        let st = state.borrow();
        st.debug_rx.clone()
    };
    let Some(rx) = rx else {
        return;
    };
    let mut handled = 0usize;
    loop {
        if handled >= 16 {
            break;
        }
        handled += 1;
        let msg = {
            let lock = rx.lock().unwrap();
            lock.try_recv()
        };
        match msg {
            Ok(crate::feedback::ConsoleMsg::Request { line, reply }) => {
                let (out, quit) = handle_debug_command(ui, state, &line);
                let _ = reply.send(out);
                if quit {
                    let _ = slint::quit_event_loop();
                }
            }
            Ok(crate::feedback::ConsoleMsg::Line(line)) => {
                let (out, quit) = handle_debug_command(ui, state, &line);
                print!("{out}");
                use std::io::Write;
                let _ = std::io::stdout().flush();
                if quit {
                    let _ = slint::quit_event_loop();
                }
            }
            Err(_) => break,
        }
    }
}

#[cfg(debug_assertions)]
fn handle_debug_command(
    ui: &AppWindow,
    state: &Rc<RefCell<UiState>>,
    raw: &str,
) -> (String, bool) {
    let line = raw.trim();
    if line.is_empty() {
        return (String::new(), false);
    }
    if let Some(cmd) = crate::debug_ui::parse_command(line) {
        return (
            crate::debug_ui::execute_with_window(&cmd, ui.window()),
            false,
        );
    }
    let (out, quit) = {
        let mut st = state.borrow_mut();
        st.execute_console(line)
    };
    (out, quit)
}

/// Registers every callback on the main window (`AppWindow`).
/// Extracted verbatim from `run()` (revision LOTTO 2c, step 8): the
/// capture setup lines, the registration order and every closure body
/// are unchanged from the inline wiring this replaces.
fn wire_main_window_callbacks(ui: &AppWindow, state: &Rc<RefCell<UiState>>) {
    let ui_weak = ui.as_weak();
    let st_press = state.clone();
    ui.on_square_pressed_at(move |x, y, size| {
        if let Some(ui) = ui_weak.upgrade() {
            if let Some(idx) = square_idx_at(x, y, size) {
                st_press.borrow_mut().press_square(idx);
            }
            refresh(&ui, &st_press.borrow());
        }
    });
    let ui_weak = ui.as_weak();
    let st_rel = state.clone();
    ui.on_square_released_at(move |x, y, size| {
        if let Some(ui) = ui_weak.upgrade() {
            if let Some(idx) = square_idx_at(x, y, size) {
                st_rel.borrow_mut().release_square(idx);
            }
            refresh(&ui, &st_rel.borrow());
        }
    });
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_new_game(move || {
        if let Some(ui) = ui_weak.upgrade() {
            st.borrow_mut().new_game();
            refresh(&ui, &st.borrow());
        }
    });
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_undo(move || {
        if let Some(ui) = ui_weak.upgrade() {
            st.borrow_mut().undo();
            refresh(&ui, &st.borrow());
        }
    });
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_flip(move || {
        if let Some(ui) = ui_weak.upgrade() {
            let mut s = st.borrow_mut();
            s.settings.flipped = !s.settings.flipped;
            s.save_settings();
            drop(s);
            refresh(&ui, &st.borrow());
        }
    });
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_hint(move || {
        if let Some(ui) = ui_weak.upgrade() {
            let mut s = st.borrow_mut();
            if s.can_hint() {
                s.start_analysis(true);
            }
            drop(s);
            refresh(&ui, &st.borrow());
        }
    });
    let st = state.clone();
    ui.on_mode_changed(move |idx| {
        let mut s = st.borrow_mut();
        s.set_mode(mode_from_index(idx));
        s.menu_models_refresh_ticks.set(2);
    });
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_color_changed(move |c| {
        if let Some(ui) = ui_weak.upgrade() {
            let mut s = st.borrow_mut();
            s.player_color = if c == 1 { PieceColor::Black } else { PieceColor::White };
            s.settings.player_color = if c == 1 { "black" } else { "white" }.into();
            s.save_settings();
            s.new_game();
            drop(s);
            refresh(&ui, &st.borrow());
        }
    });
    let st = state.clone();
    ui.on_opponent_changed(move |idx| {
        let mut s = st.borrow_mut();
        s.opponent_changed(idx);
        s.menu_models_refresh_ticks.set(2);
    });
    let st = state.clone();
    ui.on_analysis_changed(move |idx| {
        let mut s = st.borrow_mut();
        s.analysis_engine_changed(idx);
        s.menu_models_refresh_ticks.set(2);
    });
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_multicore_changed(move |checked| {
        if let Some(ui) = ui_weak.upgrade() {
            st.borrow_mut().set_multicore(checked);
            refresh(&ui, &st.borrow());
        }
    });
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_language_changed(move |idx| {
        if let Some(ui) = ui_weak.upgrade() {
            let code = if idx <= 0 {
                "auto"
            } else {
                l10n::CODES.get((idx - 1) as usize).copied().unwrap_or("auto")
            };
            let mut s = st.borrow_mut();
            s.set_language(code);
            s.menu_models_refresh_ticks.set(2);
            drop(s);
            apply_labels(&ui, &st.borrow());
        }
    });
    let st = state.clone();
    ui.on_theme_changed(move |idx| {
        let mut s = st.borrow_mut();
        s.settings.theme = match idx {
            1 => "light".into(),
            2 => "dark".into(),
            _ => "system".into(),
        };
        s.save_settings();
        s.menu_models_refresh_ticks.set(2);
    });
    let st = state.clone();
    ui.on_focus_fen(move || {
        st.borrow().open_fen_dialog();
    });
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_match_play(move || {
        if let Some(ui) = ui_weak.upgrade() {
            st.borrow_mut().trigger_play();
            refresh(&ui, &st.borrow());
        }
    });
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_match_pause(move || {
        if let Some(ui) = ui_weak.upgrade() {
            let mut s = st.borrow_mut();
            s.toggle_match_pause();
            drop(s);
            refresh(&ui, &st.borrow());
        }
    });
    let st = state.clone();
    ui.on_match_white_changed(move |idx| {
        let mut s = st.borrow_mut();
        s.match_white_changed(idx);
        s.menu_models_refresh_ticks.set(2);
    });
    let st = state.clone();
    ui.on_match_black_changed(move |idx| {
        let mut s = st.borrow_mut();
        s.match_black_changed(idx);
        s.menu_models_refresh_ticks.set(2);
    });
    let st = state.clone();
    ui.on_match_games_changed(move |idx| {
        let mut s = st.borrow_mut();
        s.match_games = MATCH_GAME_PRESETS.get(idx.max(0) as usize).copied().unwrap_or(2);
        s.settings.match_games = s.match_games;
        s.save_settings();
    });

    // Menu actions (AGENTS.md §Menus).
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_menu_new_game_as(move |idx| {
        if let Some(ui) = ui_weak.upgrade() {
            let color = match idx {
                1 => "black",
                2 => "random",
                _ => "white",
            };
            st.borrow_mut().new_game_as(color);
            refresh(&ui, &st.borrow());
        }
    });
    let st = state.clone();
    ui.on_menu_open_game_files(move || {
        st.borrow_mut().open_game_files();
    });
    let st = state.clone();
    ui.on_menu_copy_fen(move || {
        let fen = st.borrow().board.to_fen();
        copy_to_clipboard(&fen);
    });
    let st = state.clone();
    ui.on_menu_open_export(move || {
        st.borrow_mut().open_export();
    });
    ui.on_menu_exit(move || {
        let _ = slint::quit_event_loop();
    });
    let st = state.clone();
    ui.on_menu_show_about(move || {
        st.borrow().open_about();
    });
    let st = state.clone();
    ui.on_menu_show_log(move || {
        st.borrow().open_log();
    });
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_toggle_analysis(move || {
        if let Some(ui) = ui_weak.upgrade() {
            let mut s = st.borrow_mut();
            s.settings.analysis_on = !s.settings.analysis_on;
            let on = s.settings.analysis_on;
            s.save_settings();
            if on {
                if !(s.mode == Mode::Analysis && s.analysis_pending.is_some()) {
                    s.after_position_change();
                }
            } else if s.mode != Mode::Analysis {
                if let Some(p) = s.analysis_pending.take() {
                    s.latest_analysis.store(0, Ordering::Relaxed);
                    p.cancel.store(true, Ordering::Relaxed);
                }
                s.candidates.clear();
                s.search_depth = 0;
                if s.opponent_pending.is_none() {
                    s.clear_thinking();
                }
            }
            drop(s);
            refresh(&ui, &st.borrow());
        }
    });
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_toggle_coach(move || {
        if let Some(ui) = ui_weak.upgrade() {
            let mut s = st.borrow_mut();
            s.settings.coach_on = !s.settings.coach_on;
            s.save_settings();
            drop(s);
            refresh(&ui, &st.borrow());
        }
    });
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_toggle_hints(move || {
        if let Some(ui) = ui_weak.upgrade() {
            let mut s = st.borrow_mut();
            s.settings.show_hints = !s.settings.show_hints;
            s.save_settings();
            drop(s);
            refresh(&ui, &st.borrow());
        }
    });
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_toggle_move_colors(move || {
        if let Some(ui) = ui_weak.upgrade() {
            let mut s = st.borrow_mut();
            s.settings.move_colors = !s.settings.move_colors;
            s.save_settings();
            log::add(&format!("move colors -> {}", s.settings.move_colors));
            s.squares_sig.replace(String::new());
            drop(s);
            refresh(&ui, &st.borrow());
        }
    });

    // Keyboard shortcuts beyond the menus (FocusScope capture in
    // the .slint) + promotion picker actions.
    let st = state.clone();
    ui.on_escape_pressed(move || {
        st.borrow().close_dialogs();
    });
    let st = state.clone();
    ui.on_f1_pressed(move || {
        st.borrow().toggle_about();
    });
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_promotion_picked(move |idx| {
        if let Some(ui) = ui_weak.upgrade() {
            st.borrow_mut().pick_promotion(idx);
            refresh(&ui, &st.borrow());
        }
    });
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_promotion_cancelled(move || {
        if let Some(ui) = ui_weak.upgrade() {
            st.borrow_mut().cancel_promotion();
            refresh(&ui, &st.borrow());
        }
    });
    let st = state.clone();
    ui.on_speed_changed(move |idx| {
        let mut s = st.borrow_mut();
        s.match_delay_ms = match idx {
            1 => 500,
            2 => 1500,
            _ => 0,
        };
        s.settings.match_delay_ms = s.match_delay_ms;
        s.save_settings();
    });
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_history_back(move || {
        if let Some(ui) = ui_weak.upgrade() {
            st.borrow_mut().history_back();
            refresh(&ui, &st.borrow());
        }
    });
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_history_forward(move || {
        if let Some(ui) = ui_weak.upgrade() {
            st.borrow_mut().history_forward();
            refresh(&ui, &st.borrow());
        }
    });
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_opp_budget_kind_changed(move |idx| {
        if let Some(ui) = ui_weak.upgrade() {
            st.borrow_mut().budget_kind_changed(idx);
            refresh_opp_budget_values(&ui, &st.borrow());
            refresh(&ui, &st.borrow());
        }
    });
    let st = state.clone();
    ui.on_opp_budget_value_changed(move |idx| {
        st.borrow_mut().budget_value_changed(idx);
    });
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_history_opening_end(move || {
        if let Some(ui) = ui_weak.upgrade() {
            st.borrow_mut().history_opening_end();
            refresh(&ui, &st.borrow());
        }
    });
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_random_opening(move || {
        if let Some(ui) = ui_weak.upgrade() {
            st.borrow_mut().play_random_opening();
            refresh(&ui, &st.borrow());
        }
    });
}

/// Registers every callback on the dialog windows. Extracted verbatim
/// from `run()` (revision LOTTO 2c, step 8). `ui` is part of the signature
/// because the FEN-load, error-primary and load-game callbacks refresh the
/// main window (behaviour unchanged).
fn wire_dialog_callbacks(
    ui: &AppWindow,
    state: &Rc<RefCell<UiState>>,
    fen_win: &FenDialogWindow,
    error_win: &ErrorWindow,
    about_win: &AboutWindow,
    log_win: &TextWindow,
    export_win: &TextWindow,
    gamefiles_win: &GameFilesWindow,
) {
    let st = state.clone();
    fen_win.on_fen_edited(move |s| {
        st.borrow_mut().fen_input = s.to_string();
    });
    let fw_load = fen_win.as_weak();
    let ui_weak = ui.as_weak();
    let st = state.clone();
    fen_win.on_fen_load(move || {
        let ok = {
            let mut s = st.borrow_mut();
            let fen = s.fen_input.clone();
            s.load_fen(&fen);
            s.engine_status.is_empty()
        };
        if ok {
            if let Some(w) = fw_load.upgrade() {
                let _ = w.hide();
            }
        }
        if let Some(ui) = ui_weak.upgrade() {
            refresh(&ui, &st.borrow());
        }
    });
    let fw_close = fen_win.as_weak();
    fen_win.on_close_window(move || {
        if let Some(w) = fw_close.upgrade() {
            let _ = w.hide();
        }
    });

    // Error dialog actions.
    let ui_weak = ui.as_weak();
    let st = state.clone();
    error_win.on_primary(move || {
        {
            let mut s = st.borrow_mut();
            s.apply_error_action();
        }
        if let Some(ui) = ui_weak.upgrade() {
            refresh(&ui, &st.borrow());
        }
    });
    let st = state.clone();
    error_win.on_show_log(move || {
        st.borrow().open_log();
    });
    let st = state.clone();
    error_win.on_close_window(move || {
        st.borrow_mut().dismiss_error();
    });

    // About / log / export dialog actions.
    let aw = about_win.as_weak();
    let st = state.clone();
    about_win.on_close_window(move || {
        st.borrow().about_open.set(false);
        if let Some(w) = aw.upgrade() {
            let _ = w.hide();
        }
    });
    let lw = log_win.as_weak();
    log_win.on_close_window(move || {
        if let Some(w) = lw.upgrade() {
            let _ = w.hide();
        }
    });
    let lw = log_win.as_weak();
    log_win.on_copy_text(move || {
        if let Some(w) = lw.upgrade() {
            copy_to_clipboard(&w.get_text());
        }
    });
    let ew = export_win.as_weak();
    export_win.on_close_window(move || {
        if let Some(w) = ew.upgrade() {
            let _ = w.hide();
        }
    });
    let st = state.clone();
    export_win.on_copy_text(move || {
        let text = st.borrow().export_text.clone();
        copy_to_clipboard(&text);
    });

    // Game files dialog actions.
    let gw = gamefiles_win.as_weak();
    gamefiles_win.on_close_window(move || {
        if let Some(w) = gw.upgrade() {
            let _ = w.hide();
        }
    });
    let st = state.clone();
    gamefiles_win.on_game_name_edited(move |text| {
        st.borrow_mut().game_name = text.to_string();
    });
    let st = state.clone();
    gamefiles_win.on_save_game(move || {
        st.borrow_mut().save_game_flow();
    });
    let st = state.clone();
    gamefiles_win.on_overwrite_game(move || {
        st.borrow_mut().overwrite_game();
    });
    let gw = gamefiles_win.as_weak();
    let st = state.clone();
    gamefiles_win.on_cancel_overwrite(move || {
        let mut s = st.borrow_mut();
        s.pending_overwrite = None;
        if let Some(w) = gw.upgrade() {
            s.update_game_files_window(&w);
        }
    });
    let gw = gamefiles_win.as_weak();
    let ui_weak = ui.as_weak();
    let st = state.clone();
    gamefiles_win.on_load_game(move |stem| {
        let ok = st.borrow_mut().load_named(&stem.to_string()).is_ok();
        if ok {
            if let Some(w) = gw.upgrade() {
                let _ = w.hide();
            }
        }
        if let Some(ui) = ui_weak.upgrade() {
            refresh(&ui, &st.borrow());
        }
    });
    let st = state.clone();
    gamefiles_win.on_delete_game(move |stem| {
        st.borrow_mut().delete_game_named(&stem.to_string());
    });
}

pub fn run(console: bool, port: Option<String>) -> Result<(), Box<dyn std::error::Error>> {
    let ui = AppWindow::new()?;
    ui.set_win_title(format!("SimpleChess v{}", crate::version::DISPLAY).into());
    let error_win = ErrorWindow::new()?;
    let about_win = AboutWindow::new()?;
    let log_win = TextWindow::new()?;
    let export_win = TextWindow::new()?;
    let gamefiles_win = GameFilesWindow::new()?;
    let fen_win = FenDialogWindow::new()?;
    let win_icon = load_window_icon();
    ui.set_win_icon(win_icon.clone());
    error_win.set_win_icon(win_icon.clone());
    about_win.set_win_icon(win_icon.clone());
    log_win.set_win_icon(win_icon.clone());
    export_win.set_win_icon(win_icon.clone());
    fen_win.set_win_icon(win_icon.clone());
    gamefiles_win.set_win_icon(win_icon);
    let mut state = UiState::new();
    state.main_win = ui.as_weak();
    state.error_win = error_win.as_weak();
    state.about_win = about_win.as_weak();
    state.log_win = log_win.as_weak();
    state.export_win = export_win.as_weak();
    state.gamefiles_win = gamefiles_win.as_weak();
    state.fen_win = fen_win.as_weak();
    state.setup_feedback(console, port);
    apply_labels(&ui, &state);
    refresh(&ui, &state);
    if state.settings.window_width > 0 && state.settings.window_height > 0 {
        let win = ui.window();
        win.set_size(slint::LogicalSize::new(
            state.settings.window_width as f32,
            state.settings.window_height as f32,
        ));
        win.set_position(slint::LogicalPosition::new(
            state.settings.window_x as f32,
            state.settings.window_y as f32,
        ));
    }
    state.after_position_change();
    let state = Rc::new(RefCell::new(state));

    wire_main_window_callbacks(&ui, &state);
    wire_dialog_callbacks(
        &ui,
        &state,
        &fen_win,
        &error_win,
        &about_win,
        &log_win,
        &export_win,
        &gamefiles_win,
    );

    let timer = slint::Timer::default();
    let ui_weak_poll = ui.as_weak();
    let st_poll = state.clone();
    // 10 ms poll (was 50 ms): fast searches (Depth-2 opening
    // thinks, castling decisions) start and finish inside a
    // 50 ms tick, so the yellow thinking arrow was never
    // sampled — owner report 2026-12-14, second round.
    timer.start(slint::TimerMode::Repeated, Duration::from_millis(10), move || {
        poll(&ui_weak_poll, &st_poll);
    });

    ui.run()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_move(board: &AppBoard, uci: &str) -> Move {
        board
            .legal_moves()
            .into_iter()
            .find(|m| m.uci == uci)
            .unwrap_or_else(|| panic!("legal test move {uci}"))
    }

    #[test]
    fn about_text_groups_controls_and_engines_by_core_mode() {
        let mut st = UiState::new();
        st.lang = "en".into();
        let text = st.about_text();
        assert!(text.starts_with("Controls\n"), "{text}");
        let engines = text.find("Engines\n").expect("engines section");
        let multi = text.find("Multi-core\n").expect("multi-core heading");
        let single = text.find("Single-core\n").expect("single-core heading");
        assert!(text.find("• Qwen4 ⚡").expect("multi-core entry") > multi);
        assert!(text.find("• Argon").expect("single-core entry") > single);
        assert!(engines < multi && multi < single, "{text}");
        let basalt = text.find("• Qwen4 Basalt ⚡").expect("basalt entry");
        assert!(text[basalt..].contains("PVS"), "basalt tags must list PVS: {text}");
        assert!(text[basalt..].contains("transposition table"), "basalt tags must list the TT: {text}");
        let mistral = text.find("• Mistral 5 Nano ⚡").expect("mistral entry");
        assert!(text[mistral..single].contains("alpha-beta"), "mistral tags must list alpha-beta: {text}");
        assert!(!text[mistral..single].contains("PVS"), "mistral has no PVS: {text}");
    }

    #[test]
    fn menu_models_sig_tracks_selection_inputs() {
        let mut st = UiState::new();
        st.mode = Mode::VsEngine;
        st.settings.multicore = false;
        st.settings.opponent_engine = "qwen4sc".into();
        st.settings.match_white = "qwen4sc".into();
        st.settings.match_black = "glimmersc".into();
        st.settings.analysis_engine = "auto".into();
        st.settings.language = "auto".into();
        st.settings.theme = "dark".into();
        st.lang = "en".into();
        let base = menu_models_sig(&st);
        st.mode = Mode::Analysis;
        assert_ne!(menu_models_sig(&st), base, "mode");
        st.mode = Mode::VsEngine;
        st.settings.multicore = true;
        assert_ne!(menu_models_sig(&st), base, "multicore");
        st.settings.multicore = false;
        st.settings.opponent_engine = "argon".into();
        assert_ne!(menu_models_sig(&st), base, "opponent index");
        st.settings.opponent_engine = "qwen4sc".into();
        st.settings.match_white = "argon".into();
        assert_ne!(menu_models_sig(&st), base, "match white index");
        st.settings.match_white = "qwen4sc".into();
        st.settings.match_black = "argon".into();
        assert_ne!(menu_models_sig(&st), base, "match black index");
        st.settings.match_black = "glimmersc".into();
        st.settings.analysis_engine = "argon".into();
        assert_ne!(menu_models_sig(&st), base, "analysis auto/index");
        st.settings.analysis_engine = "qwen4sc".into();
        let explicit_base = menu_models_sig(&st);
        st.settings.analysis_engine = "argon".into();
        assert_ne!(menu_models_sig(&st), explicit_base, "analysis index");
        st.settings.analysis_engine = "auto".into();
        st.settings.language = "it".into();
        assert_ne!(menu_models_sig(&st), base, "language index");
        st.settings.language = "auto".into();
        st.settings.theme = "light".into();
        assert_ne!(menu_models_sig(&st), base, "theme index");
        st.settings.theme = "dark".into();
        st.lang = "it".into();
        assert_ne!(menu_models_sig(&st), base, "resolved lang");
    }

    #[test]
    fn charts_sig_tracks_chart_inputs() {
        let mut st = UiState::new();
        st.lang = "en".into();
        st.mode = Mode::Tournament;
        st.match_total = 2;
        st.eval_trace.push(10);
        st.material_trace.push(3);
        st.match_records.push(test_record("1-0"));
        let base = charts_signature_of(&st);
        assert_eq!(charts_signature_of(&st), base, "stable while inputs unchanged");

        // Eval trace: push, pop, truncate, in-place rewrite.
        st.eval_trace.push(20);
        assert_ne!(charts_signature_of(&st), base, "eval_trace push");
        st.eval_trace.pop();
        assert_eq!(charts_signature_of(&st), base, "pop restores the base");
        st.eval_trace.truncate(0);
        assert_ne!(charts_signature_of(&st), base, "truncate");
        st.eval_trace.push(10);
        st.eval_trace[0] = -80;
        assert_ne!(charts_signature_of(&st), base, "in-place eval rewrite");
        st.eval_trace[0] = 10;

        // Material trace (match-like branch): same coverage.
        st.material_trace.push(7);
        assert_ne!(charts_signature_of(&st), base, "material_trace push");
        st.material_trace.pop();
        st.material_trace[0] = -3;
        assert_ne!(charts_signature_of(&st), base, "in-place material rewrite");
        st.material_trace[0] = 3;

        // Human-mode traces feed the same chart in human modes. They
        // are hashed regardless of the active mode (the signature must
        // not depend on which branch `current_*_trace` picks), so this
        // detour restores the empty traces afterwards, like the board
        // reset does (`reset_board`), before the `base` comparisons.
        st.mode = Mode::TwoPlayers;
        st.human_eval.push(12);
        st.human_material.push(4);
        let human_base = charts_signature_of(&st);
        assert_eq!(charts_signature_of(&st), human_base, "human traces stable");
        st.human_eval[0] = -12;
        assert_ne!(charts_signature_of(&st), human_base, "human_eval rewrite");
        st.human_eval[0] = 12;
        st.human_material[0] = -4;
        assert_ne!(charts_signature_of(&st), human_base, "human_material rewrite");
        st.human_material[0] = 4;
        st.human_eval.clear();
        st.human_material.clear();
        st.mode = Mode::Tournament;

        // Pinned score series (derived from match_records): in-place
        // result flip changes the points, append adds a point.
        st.match_records[0].result = "0-1";
        assert_ne!(charts_signature_of(&st), base, "in-place series rewrite");
        st.match_records[0].result = "1-0";
        assert_eq!(charts_signature_of(&st), base, "series restored");
        st.match_records.push(test_record("0-1"));
        assert_ne!(charts_signature_of(&st), base, "series point appended");
        st.match_records.pop();

        // Scalars: lang, mode, match_total, pinned eval.
        st.lang = "it".into();
        assert_ne!(charts_signature_of(&st), base, "lang");
        st.lang = "en".into();
        st.mode = Mode::EngineMatch;
        assert_ne!(charts_signature_of(&st), base, "mode");
        st.mode = Mode::Tournament;
        st.match_total = 3;
        assert_ne!(charts_signature_of(&st), base, "match_total");
        st.match_total = 2;
        st.match_eval = Some(Score::Cp(5));
        assert_ne!(charts_signature_of(&st), base, "pinned eval cp");
        st.match_eval = None;
        assert_eq!(charts_signature_of(&st), base, "all inputs restored");
    }

    #[test]
    fn opening_sig_tracks_history_and_lang() {
        let mut st = UiState::new();
        st.lang = "en".into();
        st.history.push("e2e4".into());
        let base = opening_signature_of(&st);
        assert_eq!(opening_signature_of(&st), base, "stable while inputs unchanged");
        st.history.push("e7e5".into());
        assert_ne!(opening_signature_of(&st), base, "history push");
        st.history.pop();
        assert_eq!(opening_signature_of(&st), base, "pop restores the base");
        st.history[0] = "d2d4".into();
        assert_ne!(opening_signature_of(&st), base, "in-place history rewrite");
        st.history[0] = "e2e4".into();
        st.lang = "it".into();
        assert_ne!(opening_signature_of(&st), base, "lang");
        st.lang = "en".into();
        assert_eq!(opening_signature_of(&st), base, "all inputs restored");
    }

    #[test]
    fn material_sig_tracks_live_board_fen() {
        let mut st = UiState::new();
        let base = material_signature_of(&st);
        assert_eq!(material_signature_of(&st), base, "stable on startpos");
        st.board = AppBoard::from_fen(
            "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq e3 0 1",
        )
        .unwrap();
        let moved = material_signature_of(&st);
        assert_ne!(moved, base, "board move");
        // The signature covers the live board only: browsing history
        // sets view_board without changing the material signature
        // (material_info reads `state.board`, never the display board).
        st.view_board = Some(AppBoard::startpos());
        assert_eq!(material_signature_of(&st), moved, "view_board does not feed the sig");
        st.view_board = None;
        st.board = AppBoard::startpos();
        assert_eq!(material_signature_of(&st), base, "board restored");
    }

    #[test]
    fn history_text_sig_tracks_san_and_start_inputs() {
        let mut st = UiState::new();
        st.lang = "en".into();
        st.san_history.push("e4".into());
        let base = history_text_signature_of(&st);
        assert_eq!(history_text_signature_of(&st), base, "stable while inputs unchanged");
        st.san_history.push("e5".into());
        assert_ne!(history_text_signature_of(&st), base, "san push");
        st.san_history.pop();
        assert_eq!(history_text_signature_of(&st), base, "pop restores the base");
        st.san_history[0] = "d4".into();
        assert_ne!(history_text_signature_of(&st), base, "in-place san rewrite");
        st.san_history[0] = "e4".into();
        st.game_start_fen = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR b KQkq - 0 1".into();
        assert_ne!(history_text_signature_of(&st), base, "start fen");
        st.game_start_fen = AppBoard::startpos().to_fen();
        st.game_start_fullmove = 2;
        assert_ne!(history_text_signature_of(&st), base, "start fullmove");
        st.game_start_fullmove = 1;
        st.lang = "it".into();
        assert_ne!(history_text_signature_of(&st), base, "lang");
        st.lang = "en".into();
        assert_eq!(history_text_signature_of(&st), base, "all inputs restored");
    }

    #[test]
    fn match_texts_sig_tracks_match_inputs() {
        let mut st = UiState::new();
        st.lang = "en".into();
        st.mode = Mode::Tournament;
        st.match_total = 2;
        st.match_current = 1;
        let base = match_texts_signature_of(&st);
        assert_eq!(match_texts_signature_of(&st), base, "stable while inputs unchanged");
        st.match_current = 2;
        assert_ne!(match_texts_signature_of(&st), base, "match_current");
        st.match_current = 1;
        st.match_total = 4;
        assert_ne!(match_texts_signature_of(&st), base, "match_total");
        st.match_total = 2;
        st.mode = Mode::EngineMatch;
        assert_ne!(match_texts_signature_of(&st), base, "mode");
        st.mode = Mode::Tournament;
        st.match_white_id = "qwen4";
        assert_ne!(match_texts_signature_of(&st), base, "white engine id");
        st.match_white_id = crate::app::static_engine_id(&st.settings.match_white);
        st.match_black_id = "glimmer";
        assert_ne!(match_texts_signature_of(&st), base, "black engine id");
        st.match_black_id = crate::app::static_engine_id(&st.settings.match_black);
        st.settings.flipped = true;
        assert_ne!(match_texts_signature_of(&st), base, "flipped");
        st.settings.flipped = false;
        st.lang = "it".into();
        assert_ne!(match_texts_signature_of(&st), base, "lang");
        st.lang = "en".into();
        assert_eq!(match_texts_signature_of(&st), base, "all inputs restored");
    }

    #[test]
    fn labels_sig_tracks_label_inputs() {
        let mut st = UiState::new();
        // Pin every input `labels_signature_of` reads to a known value so
        // the base is well-defined and each single-field change is isolated.
        st.lang = "en".into();
        st.mode = Mode::VsEngine;
        st.match_total = 0;
        st.settings.match_white = "qwen4sc".into();
        st.settings.match_black = "glimmersc".into();
        st.match_white_id = crate::app::static_engine_id(&st.settings.match_white);
        st.match_black_id = crate::app::static_engine_id(&st.settings.match_black);
        st.player_color = PieceColor::White;
        st.settings.opponent_engine = "qwen4sc".into();
        st.settings.flipped = false;
        let base = labels_signature_of(&st);
        assert_eq!(labels_signature_of(&st), base, "stable while inputs unchanged");
        st.mode = Mode::EngineMatch;
        assert_ne!(labels_signature_of(&st), base, "mode");
        st.mode = Mode::VsEngine;
        st.match_total = 2;
        assert_ne!(labels_signature_of(&st), base, "match_total");
        st.match_total = 0;
        st.match_white_id = "qwen4";
        assert_ne!(labels_signature_of(&st), base, "white match id");
        st.match_white_id = crate::app::static_engine_id(&st.settings.match_white);
        st.match_black_id = "glimmer";
        assert_ne!(labels_signature_of(&st), base, "black match id");
        st.match_black_id = crate::app::static_engine_id(&st.settings.match_black);
        st.settings.match_white = "glimmer".into();
        assert_ne!(labels_signature_of(&st), base, "match_white setting");
        st.settings.match_white = "qwen4sc".into();
        st.settings.match_black = "qwen4".into();
        assert_ne!(labels_signature_of(&st), base, "match_black setting");
        st.settings.match_black = "glimmersc".into();
        st.player_color = PieceColor::Black;
        assert_ne!(labels_signature_of(&st), base, "player color");
        st.player_color = PieceColor::White;
        st.settings.opponent_engine = "glimmer".into();
        assert_ne!(labels_signature_of(&st), base, "opponent engine");
        st.settings.opponent_engine = "qwen4sc".into();
        st.settings.flipped = true;
        assert_ne!(labels_signature_of(&st), base, "flipped");
        st.settings.flipped = false;
        st.lang = "it".into();
        assert_ne!(labels_signature_of(&st), base, "lang");
        st.lang = "en".into();
        assert_eq!(labels_signature_of(&st), base, "all inputs restored");
    }

    #[test]
    fn speed_sig_tracks_speed_inputs() {
        let mut st = UiState::new();
        st.lang = "en".into();
        st.match_delay_ms = 0;
        st.match_paused = false;
        let base = speed_signature_of(&st);
        assert_eq!(speed_signature_of(&st), base, "stable while inputs unchanged");
        st.match_delay_ms = 500;
        assert_ne!(speed_signature_of(&st), base, "delay 500");
        st.match_delay_ms = 1500;
        assert_ne!(speed_signature_of(&st), base, "delay 1500");
        st.match_delay_ms = 0;
        st.match_paused = true;
        assert_ne!(speed_signature_of(&st), base, "paused");
        st.match_paused = false;
        st.lang = "it".into();
        assert_ne!(speed_signature_of(&st), base, "lang");
        st.lang = "en".into();
        assert_eq!(speed_signature_of(&st), base, "all inputs restored");
    }

    #[test]
    fn arrows_sig_tracks_arrow_inputs() {
        let sq = |s: &str| AppSquare::from_uci(s).expect("valid square");
        let none: Option<(AppSquare, AppSquare)> = None;
        let base = arrows_signature_of(none, none, false);
        assert_eq!(
            arrows_signature_of(none, none, false),
            base,
            "stable while inputs unchanged"
        );
        let e2e4: Option<(AppSquare, AppSquare)> = Some((sq("e2"), sq("e4")));
        assert_ne!(arrows_signature_of(e2e4, none, false), base, "board arrow appears");
        assert_ne!(arrows_signature_of(none, e2e4, false), base, "thinking arrow appears");
        let d2d4: Option<(AppSquare, AppSquare)> = Some((sq("d2"), sq("d4")));
        assert_ne!(
            arrows_signature_of(e2e4, d2d4, false),
            arrows_signature_of(e2e4, none, false),
            "thinking arrow added"
        );
        assert_ne!(
            arrows_signature_of(e2e4, d2d4, false),
            arrows_signature_of(none, d2d4, false),
            "board arrow added"
        );
        assert_ne!(
            arrows_signature_of(e2e4, d2d4, true),
            arrows_signature_of(e2e4, d2d4, false),
            "flipped orientation changes the published paths"
        );
        assert_ne!(
            arrows_signature_of(Some((sq("e2"), sq("e3"))), none, false),
            arrows_signature_of(e2e4, none, false),
            "moving an endpoint changes the sig"
        );
        assert_eq!(
            arrows_signature_of(e2e4, d2d4, false),
            arrows_signature_of(e2e4, d2d4, false),
            "same inputs stay stable"
        );
    }

    #[test]
    fn analysis_auto_follows_second_match_engine() {
        let mut st = UiState::new();
        st.settings.analysis_engine = "auto".into();
        st.mode = Mode::VsEngine;
        st.settings.multicore = true;
        assert_eq!(st.analysis_engine_id(), "qwen4");
        st.settings.multicore = false;
        assert_eq!(st.analysis_engine_id(), "qwen4sc");
        st.mode = Mode::EngineMatch;
        st.settings.match_white = "qwen4".into();
        st.settings.match_black = "glimmer".into();
        assert_eq!(st.analysis_engine_id(), "glimmer");
        st.mode = Mode::Tournament;
        assert_eq!(st.analysis_engine_id(), "glimmer", "tournament follows match_black too");
        st.mode = Mode::EngineMatch;
        st.settings.analysis_engine = "deepseekv41flash1214".into();
        assert_eq!(st.analysis_engine_id(), "deepseekv41flash1214");
    }

    #[test]
    fn initial_mode_never_starts_frozen_match() {
        assert_eq!(initial_mode("match"), Mode::VsEngine);
        assert_eq!(initial_mode("tournament"), Mode::VsEngine);
        assert_eq!(initial_mode("analysis"), Mode::Analysis);
        assert_eq!(initial_mode("two"), Mode::TwoPlayers);
        assert_eq!(initial_mode("engine"), Mode::VsEngine);
        assert_eq!(initial_mode("bogus"), Mode::VsEngine);
    }

    #[test]
    fn tournament_mode_index_is_4_and_old_indices_unchanged() {
        assert_eq!(mode_index(Mode::VsEngine), 0);
        assert_eq!(mode_index(Mode::EngineMatch), 1);
        assert_eq!(mode_index(Mode::Analysis), 2);
        assert_eq!(mode_index(Mode::TwoPlayers), 3);
        assert_eq!(mode_index(Mode::Tournament), 4);
        assert_eq!(mode_from_index(0), Mode::VsEngine);
        assert_eq!(mode_from_index(1), Mode::EngineMatch);
        assert_eq!(mode_from_index(2), Mode::Analysis);
        assert_eq!(mode_from_index(3), Mode::TwoPlayers);
        assert_eq!(mode_from_index(4), Mode::Tournament);
    }

    #[test]
    fn cached_engine_order_matches_registry() {
        for multicore in [true, false] {
            let cached: Vec<EngineId> = cached_engines()
                .iter()
                .filter(|i| i.multicore == multicore)
                .map(|i| i.id)
                .collect();
            let registry: Vec<EngineId> = engines::engines_for_mode(multicore)
                .into_iter()
                .map(|i| i.id)
                .collect();
            assert_eq!(cached, registry, "multicore={multicore}");
        }
    }

    #[test]
    fn error_action_labels_match_sites() {
        assert_eq!(error_action_label("en", &SlintErrorAction::Dismiss), None);
        assert_eq!(
            error_action_label("en", &SlintErrorAction::ResetPosition),
            Some(l10n::tr("en", "app.new_game", &[]))
        );
        assert_eq!(
            error_action_label("en", &SlintErrorAction::FocusFen),
            Some(l10n::tr("en", "dialog.focus_fen", &[]))
        );
    }

    #[test]
    fn arrows_anchor_square_centers_and_end_shaft_at_head_base() {
        let a4 = AppSquare::from_coords(0, 3);
        let b2 = AppSquare::from_coords(1, 1);
        let (line, head) = arrow_commands(a4, b2, false);
        assert!(line.starts_with("M 32.0 288.0 "), "tail at a4 centre: {line}");
        assert!(head.starts_with("M 96.0 416.0 "), "tip at b2 centre: {head}");
        assert!(
            !line.ends_with("96.0 416.0"),
            "shaft must stop at the arrowhead base, not cover its tip: {line}"
        );
        let (flipped_line, flipped_head) = arrow_commands(a4, b2, true);
        assert!(flipped_line.starts_with("M 480.0 224.0 "), "{flipped_line}");
        assert!(flipped_head.starts_with("M 416.0 96.0 "), "{flipped_head}");
    }

    #[test]
    fn chart_commands_shape() {
        assert_eq!(score_commands(&[], 4, 1.0, 328.0, 104.0), "");
        let s = score_commands(&[1.0, 1.5], 4, 2.0, 328.0, 104.0);
        assert!(s.starts_with("M "), "origin move: {s}");
        assert_eq!(s.matches(" L ").count(), 2, "one point per game: {s}");
        assert!(eval_commands(&[100], 328.0, 84.0, 100).starts_with("M 40.0 42.0"));
        let e = eval_commands(&[0, 1500, -1500], 328.0, 84.0, 1500);
        assert_eq!(e.matches(" L ").count(), 3, "origin plus trace points: {e}");
        // Zero value sits at vertical centre (84/2 = 42).
        assert!(e.contains(" 42.0"), "zero at centre: {e}");
        // Shared scale: the material peak drives the axis max, and
        // the material path uses the same geometry as the eval path.
        assert_eq!(eval_chart_max(&[100], &[900]), 900);
        assert_eq!(eval_chart_max(&[], &[]), 100);
        assert_eq!(eval_chart_max(&[150], &[]), 200);
        let mat = eval_commands(&[0, -100], 328.0, 84.0, 900);
        assert_eq!(mat.matches(" L ").count(), 2, "origin plus material points: {mat}");
        // Values beyond the axis scale saturate at the edge (the
        // stored material trace stays unclamped for the legend).
        assert_eq!(
            eval_commands(&[3000], 328.0, 84.0, 1500),
            eval_commands(&[1500], 328.0, 84.0, 1500)
        );
    }

    #[test]
    fn eval_chart_frame_exists_before_first_evaluation() {
        // Always-visible chart (owner request): with no recorded
        // evaluation yet both paths are empty and the axis scale
        // falls back to the ±100 default — the frame still draws.
        let st = UiState::new();
        assert!(st.current_eval_trace().is_empty());
        assert_eq!(st.eval_chart_commands(), "");
        assert_eq!(st.material_chart_commands(), "");
        assert_eq!(
            eval_chart_max(st.current_eval_trace(), st.current_material_trace()),
            100
        );
        assert_eq!(eval_commands(&[], 328.0, 110.0, 100), "");
        assert!(eval_x_ticks(0).is_empty());
    }

    #[test]
    fn eval_x_ticks_are_nice_and_bounded() {
        assert_eq!(eval_x_ticks(0), Vec::<usize>::new());
        assert_eq!(eval_x_ticks(1), vec![0]);
        assert_eq!(eval_x_ticks(2), vec![0, 1]);
        assert_eq!(eval_x_ticks(9), (0..=8).collect::<Vec<_>>());
        assert_eq!(eval_x_ticks(10), vec![0, 2, 4, 6, 8, 9]);
        assert_eq!(eval_x_ticks(100), vec![0, 20, 40, 60, 80, 99]);
        for n in [3usize, 17, 42, 200, 999] {
            let t = eval_x_ticks(n);
            assert!(t.len() <= 10, "n={n} -> {} ticks", t.len());
            assert_eq!(t.first(), Some(&0), "n={n} first tick");
            assert_eq!(t.last(), Some(&(n - 1)), "n={n} last tick");
        }
        // Fractions map the first/last points to the plot edges.
        assert!((eval_x_frac(0, 3) - 40.0 / 328.0).abs() < 1e-6);
        assert!((eval_x_frac(2, 3) - 322.0 / 328.0).abs() < 1e-6);
        assert!((eval_x_frac(0, 1) - 40.0 / 328.0).abs() < 1e-6);
    }

    #[test]
    fn human_material_trace_tracks_eval_plies() {
        let mut st = UiState::new();
        st.mode = Mode::VsEngine;
        st.settings.analysis_on = false;
        st.settings.coach_on = false;
        st.board = AppBoard::startpos();
        // Play 1.e4 e5 2.d4 exd4 without recording, then record once:
        // padded plies must carry the replayed material, not zeros.
        for uci in ["e2e4", "e7e5", "d2d4", "e5d4"] {
            let m = st
                .board
                .legal_moves()
                .into_iter()
                .find(|m| m.uci == uci)
                .expect("legal test move");
            assert!(st.play_recorded(m, true), "played {uci}");
        }
        st.record_human_eval(Score::Cp(-80));
        assert_eq!(
            st.human_material,
            vec![0, 0, 0, 0, -100],
            "exd4 drops White a pawn from ply 4 on"
        );
        assert_eq!(st.human_material.len(), st.human_eval.len(), "parallel traces");
        // Re-recording the same ply replaces, never duplicates.
        st.record_human_eval(Score::Cp(-90));
        assert_eq!(st.human_material, vec![0, 0, 0, 0, -100]);
        assert_eq!(st.human_eval.len(), 5);
    }

    #[test]
    fn thinking_arrow_follows_pending_search() {
        let cand = |uci: &str| Candidate {
            rank: 1,
            score: Score::Cp(30),
            depth: 2,
            move_uci: uci.to_string(),
            pv: vec![uci.to_string()],
        };
        let pending = |engine: EngineId| {
            Some(PendingSearch {
                id: 1,
                engine_id: engine,
                hint: false,
                cancel: Arc::new(AtomicBool::new(false)),
                progress: Arc::new(Mutex::new(ProgressSnap {
                    depth: 1,
                    nodes: 0,
                    top: Vec::new(),
                })),
            })
        };
        let mut st = UiState::new();
        st.mode = Mode::VsEngine;
        st.settings.show_hints = true;
        st.board = AppBoard::startpos();
        assert_eq!(st.thinking_arrow_move(), None, "idle: no search, no arrow");
        // Opponent thinking: its live progress top drives the arrow.
        st.opponent_pending = pending("qwen4");
        st.opp_live_top = vec![cand("e2e4")];
        assert_eq!(
            st.thinking_arrow_move(),
            Some((AppSquare::from_uci("e2").unwrap(), AppSquare::from_uci("e4").unwrap()))
        );
        st.opp_live_top = vec![cand("e2e5")];
        assert_eq!(st.thinking_arrow_move(), None, "illegal candidate never drawn");
        // Analysis thinking (opponent done): the analysis best shows.
        st.opponent_pending = None;
        st.analysis_pending = pending("qwen4");
        st.candidates = vec![cand("d2d4")];
        assert_eq!(
            st.thinking_arrow_move(),
            Some((AppSquare::from_uci("d2").unwrap(), AppSquare::from_uci("d4").unwrap()))
        );
        // Search finished (pending cleared — mate early-exit or a
        // fast castling decision): the latest ranking of this
        // position still drives the arrow (owner repro).
        st.analysis_pending = None;
        assert_eq!(
            st.thinking_arrow_move(),
            Some((AppSquare::from_uci("d2").unwrap(), AppSquare::from_uci("d4").unwrap())),
            "finished search still shows its best move"
        );
        st.board = AppBoard::from_fen(
            "r1bqk1nr/pppp1ppp/2n5/2b1p3/2B1P3/5N2/PPPP1PPP/RNBQK2R w KQkq - 4 4",
        )
        .unwrap();
        st.candidates = vec![cand("e1g1")];
        assert_eq!(
            st.thinking_arrow_move(),
            Some((AppSquare::from_uci("e1").unwrap(), AppSquare::from_uci("g1").unwrap())),
            "castling best move gets the arrow"
        );
        st.board = AppBoard::startpos();
        st.candidates = vec![cand("d2d4")];
        // Browsing history and the Visual hints toggle both hide it.
        st.view_ply = Some(0);
        assert_eq!(st.thinking_arrow_move(), None, "hidden while browsing history");
        st.view_ply = None;
        st.settings.show_hints = false;
        assert_eq!(st.thinking_arrow_move(), None, "hidden with visual hints off");
        st.settings.show_hints = true;
        // Just-played opponent move persists while no current
        // ranking exists (fast think never sampled); a current
        // legal ranking supersedes it.
        st.board = AppBoard::from_fen(
            "rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2",
        )
        .unwrap();
        st.candidates = vec![cand("e7e5")];
        st.opp_last_arrow = Some((
            AppSquare::from_uci("e7").unwrap(),
            AppSquare::from_uci("e5").unwrap(),
        ));
        assert_eq!(
            st.thinking_arrow_move(),
            Some((AppSquare::from_uci("e7").unwrap(), AppSquare::from_uci("e5").unwrap())),
            "just-played opponent move stays dashed"
        );
        st.candidates = vec![cand("d2d4")];
        assert_eq!(
            st.thinking_arrow_move(),
            Some((AppSquare::from_uci("d2").unwrap(), AppSquare::from_uci("d4").unwrap())),
            "current ranking supersedes the just-played arrow"
        );
        // Matches: latest progress ranking while the runner thinks.
        st.mode = Mode::EngineMatch;
        st.match_running = true;
        st.thinking_started = Some(Instant::now());
        st.match_candidates = vec![cand("g1f3")];
        assert_eq!(
            st.thinking_arrow_move(),
            Some((AppSquare::from_uci("g1").unwrap(), AppSquare::from_uci("f3").unwrap()))
        );
        st.thinking_started = None;
        assert_eq!(st.thinking_arrow_move(), None, "no match search in flight");
        st.match_running = false;
    }

    #[test]
    fn match_material_trace_tracks_searched_moves_only() {
        let mut st = UiState::new();
        st.mode = Mode::EngineMatch;
        st.match_counter = 3;
        st.board = AppBoard::startpos();
        let mv = |uci: &str, score: Score, book: bool| MatchEventMsg::MovePlayed {
            match_id: 3,
            game_index: 0,
            ply: 0,
            uci: uci.to_string(),
            engine_id: "qwen4",
            nodes: 0,
            score,
            book,
        };
        let ev = |score: Score| MatchEventMsg::MoveEvaluated {
            match_id: 3,
            game_index: 0,
            ply: 0,
            score,
        };
        st.on_match_event(mv("e2e4", Score::Cp(0), true));
        assert!(st.eval_trace.is_empty() && st.material_trace.is_empty(), "book ply untraced");
        // Moves land first (board + provisional score); the trace
        // points follow on the evaluated updates.
        st.on_match_event(mv("e7e5", Score::Cp(10), false));
        assert!(st.eval_trace.is_empty(), "no trace point before evaluation");
        st.on_match_event(ev(Score::Cp(10)));
        st.on_match_event(mv("d2d4", Score::Cp(20), false));
        st.on_match_event(ev(Score::Cp(20)));
        st.on_match_event(mv("e5d4", Score::Cp(-80), false));
        st.on_match_event(ev(Score::Cp(-80)));
        assert_eq!(st.eval_trace, vec![10, 20, -80]);
        assert_eq!(st.material_trace, vec![0, 0, -100], "red line tracks the capture");
    }

    #[test]
    fn square_idx_at_bounds() {
        // 512px board baseline.
        assert_eq!(square_idx_at(0.0, 0.0, 512.0), Some(0));
        assert_eq!(square_idx_at(63.9, 63.9, 512.0), Some(0));
        assert_eq!(square_idx_at(64.0, 0.0, 512.0), Some(1));
        assert_eq!(square_idx_at(511.0, 511.0, 512.0), Some(63));
        assert_eq!(square_idx_at(512.0, 0.0, 512.0), None);
        assert_eq!(square_idx_at(-1.0, 5.0, 512.0), None);
        // Scaled board (owner request 2026-12-16): the click mapping
        // follows the TouchArea size, e.g. an 824px board.
        assert_eq!(square_idx_at(0.0, 0.0, 824.0), Some(0));
        assert_eq!(square_idx_at(102.9, 0.0, 824.0), Some(0), "first cell is 103px");
        assert_eq!(square_idx_at(103.0, 0.0, 824.0), Some(1));
        assert_eq!(square_idx_at(206.0, 0.0, 824.0), Some(2));
        assert_eq!(square_idx_at(823.9, 823.9, 824.0), Some(63));
        assert_eq!(square_idx_at(824.0, 0.0, 824.0), None);
        assert_eq!(square_idx_at(5.0, 5.0, 0.0), None, "empty board never maps");
    }

    #[test]
    fn board_size_tracks_window_and_fixed_charts() {
        // Default 1240x820 client: height-limited 498px board.
        assert_eq!(board_size_for(1240.0, 820.0, false), 498.0);
        // +100px of window height all goes to the board row (the
        // charts bar is fixed), never to the bottom charts.
        assert_eq!(board_size_for(1240.0, 920.0, false), 598.0);
        // Tall owner window 1240x1238: height allows 916 but the
        // 320px panel minimum (width budget 824) caps it.
        assert_eq!(board_size_for(1240.0, 1238.0, false), 824.0);
        // Width-capped: the promotion row reservation does not
        // shrink it further.
        assert_eq!(board_size_for(1240.0, 1238.0, true), 824.0);
        // Height-capped: the promotion picker reserves its 60px.
        assert_eq!(board_size_for(1400.0, 1238.0, false), 916.0);
        assert_eq!(board_size_for(1400.0, 1238.0, true), 856.0);
        // Minimum clamp in a tiny client area.
        assert_eq!(board_size_for(500.0, 500.0, false), 250.0);
    }

    #[test]
    fn board_after_ply_replays_history() {
        let hist: Vec<String> = ["e2e4", "e7e5", "g1f3"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let start = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
        let (b0, l0) = board_after_ply(start, &hist, 0);
        assert_eq!(b0.to_fen(), start);
        assert!(l0.is_none());
        let (b2, l2) = board_after_ply(start, &hist, 2);
        assert_eq!(
            b2.to_fen(),
            "rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2"
        );
        assert_eq!(l2.unwrap().1.to_uci(), "e5");
        let (b3, _) = board_after_ply(start, &hist, 3);
        assert_eq!(
            b3.piece_at(AppSquare::from_coords(5, 2))
                .map(|(c, _)| format!("{c:?}"))
                .as_deref(),
            Some("White")
        );
    }

    #[test]
    fn adopt_view_truncates_future() {
        let mut st = UiState::new();
        st.game_start_fen = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1".into();
        st.history = ["e2e4", "e7e5", "g1f3"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        st.san_history = ["e4", "e5", "Nf3"].iter().map(|s| s.to_string()).collect();
        st.fen_stack = vec![st.game_start_fen.clone(); 3];
        st.board = AppBoard::from_fen(&st.game_start_fen).unwrap();
        st.set_view_ply(1);
        assert_eq!(st.view_ply, Some(1));
        assert_eq!(
            st.display_board().to_fen(),
            "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1"
        );
        st.adopt_view_as_live();
        assert!(st.view_ply.is_none());
        assert_eq!(st.history, ["e2e4"]);
        assert_eq!(st.san_history.len(), 1);
        assert_eq!(st.fen_stack.len(), 1);
        assert_eq!(
            st.board.to_fen(),
            "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1"
        );
        assert_eq!(st.last_move.unwrap().1.to_uci(), "e4");
    }

    #[test]
    fn mode_change_pauses_running_match() {
        let mut st = UiState::new();
        st.settings.analysis_on = false;
        st.settings.coach_on = false;
        st.player_color = PieceColor::White;
        st.board = AppBoard::startpos();
        let pause = Arc::new(AtomicBool::new(false));
        st.match_pause = Some(pause.clone());
        st.match_running = true;
        st.match_paused = false;
        st.match_owner_mode = Mode::Tournament;
        st.mode = Mode::Tournament;
        st.set_mode(Mode::VsEngine);
        assert!(st.match_running, "runner must stay alive (paused, not cancelled)");
        assert!(st.match_paused);
        assert!(pause.load(Ordering::Relaxed));
        assert!(st.match_background_frozen());
        st.set_mode(Mode::Tournament);
        assert!(st.match_paused, "switching back keeps the pause");
        assert!(!st.match_background_frozen());
    }

    #[test]
    fn budget_change_pauses_live_runner_and_publishes_live_budget() {
        let mut st = UiState::new();
        st.settings.analysis_on = false;
        st.settings.coach_on = false;
        st.mode = Mode::Tournament;
        st.match_owner_mode = Mode::Tournament;
        st.match_running = true;
        st.match_paused = false;
        let pause = Arc::new(AtomicBool::new(false));
        st.match_pause = Some(pause.clone());
        let budget = Arc::new(Mutex::new(MatchBudget::FixedDepth(2)));
        st.match_budget = Some(budget.clone());
        st.opp_budget_time = false;
        st.opp_depth = 2;
        st.opp_time_ms = 1000;
        // Re-selecting the current value (depth preset idx 1 = 2) is a no-op.
        st.budget_value_changed(1);
        assert!(!st.match_paused, "same budget value must not pause");
        assert!(!pause.load(Ordering::Relaxed));
        // A real change (idx 2 = depth 4) pauses and publishes live.
        st.budget_value_changed(2);
        assert!(st.match_paused, "budget change pauses the live runner");
        assert!(pause.load(Ordering::Relaxed));
        assert_eq!(*budget.lock().unwrap(), MatchBudget::FixedDepth(4));
        // Kind change while paused: the live budget follows, still paused.
        st.budget_kind_changed(1);
        assert!(st.match_paused);
        assert_eq!(*budget.lock().unwrap(), MatchBudget::FixedTimeMs(1000));
        // Resume via Play: unpaused, the new budget governs the next move.
        st.trigger_play();
        assert!(!st.match_paused, "Play resumes after a budget pause");
        assert!(!pause.load(Ordering::Relaxed));
    }

    #[test]
    fn budget_change_restarts_pending_opponent_search_in_vs_engine() {
        let mut st = UiState::new();
        st.settings.analysis_on = false;
        st.settings.coach_on = false;
        st.mode = Mode::VsEngine;
        st.player_color = PieceColor::White;
        st.board =
            AppBoard::from_fen("rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1")
                .unwrap();
        st.opp_budget_time = false;
        st.opp_depth = 2;
        st.opp_time_ms = 1000;
        st.after_position_change();
        let first = st
            .opponent_pending
            .as_ref()
            .expect("opponent search pending")
            .id;
        st.budget_value_changed(2); // depth 2 -> 4
        let second = st
            .opponent_pending
            .as_ref()
            .expect("opponent search restarted with the new budget")
            .id;
        assert_ne!(first, second, "budget change restarts the pending search");
        st.cancel_searches();
    }

    #[test]
    fn leaving_engine_match_stops_single_game_and_keeps_undoable_board() {
        let mut st = prepare_play_test_state();
        st.mode = Mode::TwoPlayers;
        for uci in ["e2e4", "e7e5"] {
            let m = test_move(&st.board, uci);
            assert!(st.play_recorded(m, true), "played {uci}");
        }
        // Simulate a live single-game runner without a thread: Engine
        // vs Engine handover on the current position.
        st.mode = Mode::EngineMatch;
        st.match_owner_mode = Mode::EngineMatch;
        st.match_running = true;
        st.match_paused = false;
        let pause = Arc::new(AtomicBool::new(false));
        st.match_pause = Some(pause.clone());
        st.match_counter += 1;
        st.preserve_history_for_next_game = true;
        st.on_match_event(MatchEventMsg::GameStarted {
            match_id: st.match_counter,
            game_index: 0,
            white: "qwen4sc".into(),
            black: "glimmersc".into(),
            fen: "unused".into(),
        });
        for (ply, uci) in [(2u32, "b1c3"), (3, "b8c6")] {
            st.on_match_event(MatchEventMsg::MovePlayed {
                match_id: st.match_counter,
                game_index: 0,
                ply,
                uci: uci.into(),
                engine_id: if ply == 2 { "qwen4sc" } else { "glimmersc" }.into(),
                nodes: 0,
                score: Score::Cp(0),
                book: false,
            });
        }
        let fen_before_leave = st.board.to_fen();
        let hist_before_leave = st.history.len();
        assert_eq!(hist_before_leave, 4);
        st.set_mode(Mode::TwoPlayers);
        assert!(!st.match_running, "single-game runner stops on leaving EngineMatch");
        assert!(!st.match_paused);
        assert!(!pause.load(Ordering::Relaxed));
        assert!(!st.match_background_frozen(), "human mode is not frozen");
        assert_eq!(st.board.to_fen(), fen_before_leave, "position preserved");
        assert_eq!(st.history.len(), hist_before_leave, "move list preserved");
        assert!(!st.board.is_checkmate(), "sanity: board not terminal");
        assert!(st.can_user_move(), "human can move right away");
        st.undo();
        assert_eq!(st.history.len(), hist_before_leave - 1);
        let (expected, _) = board_after_ply(&st.game_start_fen, &st.history, st.history.len());
        assert_eq!(st.board.to_fen(), expected.to_fen(), "Undo restores exact position");
        assert_eq!(st.fen_stack.len(), st.history.len(), "fen_stack stays aligned");

        // A Tournament series still pauses in the background and keeps
        // the human mode frozen (Undo is a no-op until resumed/stopped).
        st.mode = Mode::Tournament;
        st.match_owner_mode = Mode::Tournament;
        st.match_running = true;
        st.match_paused = false;
        let pause = Arc::new(AtomicBool::new(false));
        st.match_pause = Some(pause.clone());
        st.set_mode(Mode::Analysis);
        assert!(st.match_running && st.match_paused, "Tournament runner pauses");
        assert!(pause.load(Ordering::Relaxed));
        assert!(st.match_background_frozen());
        assert!(!st.can_user_move());
        let before = st.history.len();
        st.undo();
        assert_eq!(st.history.len(), before, "Undo blocked by background Tournament");
        assert!(st.pause_enabled());
        st.cancel_searches();
        st.stop_match_internal();
    }

    #[test]
    fn consistent_book_lines_follow_history_prefix() {
        let mut st = UiState::new();
        st.game_start_fen = AppBoard::startpos().to_fen();
        st.history = vec!["e2e4".into()];
        assert_eq!(st.consistent_book_lines().len(), 4);
        st.history = vec![
            "e2e4".into(),
            "e7e5".into(),
            "g1f3".into(),
            "b8c6".into(),
            "f1b5".into(),
            "a7a6".into(),
        ];
        assert!(
            st.consistent_book_lines().is_empty(),
            "full line played: nothing remaining"
        );
        st.history = vec!["a2a3".into()];
        assert!(st.consistent_book_lines().is_empty());
    }

    #[test]
    fn play_is_enabled_when_idle_and_no_background_runner() {
        let mut st = UiState::new();
        st.match_owner_mode = Mode::EngineMatch;
        st.match_running = false;
        st.match_paused = false;
        for mode in [
            Mode::VsEngine,
            Mode::Analysis,
            Mode::TwoPlayers,
            Mode::EngineMatch,
            Mode::Tournament,
        ] {
            st.mode = mode;
            assert!(st.play_enabled(), "Play enabled when idle ({mode:?})");
        }
        // Paused in its owner mode: Play resumes (live runner).
        for owner in [Mode::EngineMatch, Mode::Tournament] {
            st.mode = owner;
            st.match_owner_mode = owner;
            st.match_running = true;
            st.match_paused = true;
            assert!(st.play_enabled(), "Play resumes the paused owner ({owner:?})");
        }
        // Running unpaused in the owner mode: Play disabled.
        st.mode = Mode::EngineMatch;
        st.match_owner_mode = Mode::EngineMatch;
        st.match_running = true;
        st.match_paused = false;
        assert!(!st.play_enabled(), "disabled while running unpaused");
        // Background Tournament runner (mode switched away): frozen
        // board blocks Play.
        st.match_owner_mode = Mode::Tournament;
        st.mode = Mode::Tournament;
        assert!(!st.play_enabled(), "running unpaused in Tournament owner");
        st.mode = Mode::Analysis;
        assert!(st.match_background_frozen());
        assert!(!st.play_enabled(), "blocked by the background-frozen runner");
        st.match_paused = true;
        assert!(
            !st.play_enabled(),
            "a paused background runner still blocks Play in another mode"
        );
        st.mode = Mode::Tournament;
        assert!(st.play_enabled(), "back in the owner mode Play resumes");
    }

    #[test]
    fn pause_stays_active_for_background_match() {
        let mut st = UiState::new();
        // Idle human mode: pause is off.
        st.mode = Mode::Analysis;
        st.match_owner_mode = Mode::Tournament;
        st.match_running = false;
        assert!(!st.pause_enabled());
        // Paused background match (mode switched away): Pause stays
        // active and Play is blocked by the frozen board.
        st.match_running = true;
        st.match_paused = true;
        assert!(st.pause_enabled(), "Pause toggles a paused match");
        assert!(!st.play_enabled(), "Play cannot resume a background runner");
        st.match_paused = false;
        assert!(st.pause_enabled());
        // In Tournament too, Pause stays active while its runner runs.
        st.mode = Mode::Tournament;
        st.match_owner_mode = Mode::Tournament;
        st.match_running = true;
        assert!(st.pause_enabled());
        st.match_running = false;
        assert!(!st.pause_enabled(), "idle Tournament has no live runner to pause");
        for mode in [
            Mode::VsEngine,
            Mode::Analysis,
            Mode::TwoPlayers,
            Mode::EngineMatch,
        ] {
            st.mode = mode;
            st.match_running = true;
            assert!(st.pause_enabled(), "Pause controls any live match ({mode:?})");
        }
    }

    #[test]
    fn toggle_pause_resumes_background_match_into_match_mode() {
        let mut st = UiState::new();
        st.settings.analysis_on = false;
        st.settings.coach_on = false;
        st.player_color = PieceColor::White;
        st.board = AppBoard::startpos();
        let pause = Arc::new(AtomicBool::new(true));
        st.match_pause = Some(pause.clone());
        st.match_running = true;
        st.match_paused = true;
        st.mode = Mode::Analysis;
        st.match_owner_mode = Mode::Tournament;
        st.toggle_match_pause();
        assert_eq!(
            st.mode,
            Mode::Tournament,
            "resume returns to the tournament view"
        );
        assert!(!st.match_paused, "toggle resumes");
        assert!(!pause.load(Ordering::Relaxed));
        st.toggle_match_pause();
        assert!(st.match_paused, "second toggle pauses again");
        assert!(pause.load(Ordering::Relaxed));
        st.match_running = false;
        st.toggle_match_pause();
        assert!(st.match_paused, "no-op without a running match");
        // A paused Tournament background runner resumes into Tournament.
        let pause = Arc::new(AtomicBool::new(true));
        st.match_pause = Some(pause.clone());
        st.match_running = true;
        st.match_paused = true;
        st.mode = Mode::Analysis;
        st.match_owner_mode = Mode::Tournament;
        st.toggle_match_pause();
        assert_eq!(
            st.mode,
            Mode::Tournament,
            "resume returns to the tournament view"
        );
        assert!(!st.match_paused);
        assert!(!pause.load(Ordering::Relaxed));
    }

    fn prepare_play_test_state() -> UiState {
        let mut st = UiState::new();
        st.settings.analysis_on = false;
        st.settings.coach_on = false;
        st.settings.match_white = "qwen4sc".into();
        st.settings.match_black = "glimmersc".into();
        st.player_color = PieceColor::White;
        st.opp_budget_time = true;
        st.opp_time_ms = 1;
        st.match_delay_ms = 0;
        st.match_running = false;
        st.match_paused = false;
        st.board = AppBoard::startpos();
        st.game_start_fen = AppBoard::startpos().to_fen();
        st.game_start_fullmove = 1;
        st.history.clear();
        st.san_history.clear();
        st.fen_stack.clear();
        st
    }

    #[test]
    fn play_in_engine_match_continues_current_game_preserving_history() {
        let mut st = prepare_play_test_state();
        st.mode = Mode::Analysis;
        for uci in ["e2e4", "e7e5"] {
            let m = test_move(&st.board, uci);
            assert!(st.play_recorded(m, true), "played {uci}");
        }
        let history_len = st.history.len();
        let fen = st.board.to_fen();
        let start_fen = st.game_start_fen.clone();
        let start_fullmove = st.game_start_fullmove;
        st.trigger_play();
        assert_eq!(st.mode, Mode::EngineMatch, "Play switches human modes to EngineMatch");
        assert!(st.match_running);
        assert_eq!(st.match_total, 1, "one continued game");
        assert_eq!(st.match_owner_mode, Mode::EngineMatch);
        assert!(st.preserve_history_for_next_game);
        assert_eq!(st.board.to_fen(), fen, "position kept");
        assert_eq!(st.history.len(), history_len, "history kept");
        // Simulated GameStarted for the continuation must not wipe it.
        st.on_match_event(MatchEventMsg::GameStarted {
            match_id: st.match_counter,
            game_index: 0,
            white: "qwen4sc",
            black: "glimmersc",
            fen: fen.clone(),
        });
        assert_eq!(st.history.len(), history_len, "prior moves preserved");
        assert_eq!(st.san_history.len(), history_len);
        assert_eq!(st.game_start_fen, start_fen);
        assert_eq!(st.game_start_fullmove, start_fullmove);
        assert_eq!(st.board.to_fen(), fen);
        assert!(!st.preserve_history_for_next_game, "one-shot flag cleared");
        st.stop_match_internal();
    }

    #[test]
    fn play_in_engine_match_at_startpos_starts_one_fresh_game() {
        let mut st = prepare_play_test_state();
        st.mode = Mode::EngineMatch;
        st.preserve_history_for_next_game = false;
        st.trigger_play();
        assert_eq!(st.mode, Mode::EngineMatch);
        assert!(st.match_running);
        assert_eq!(st.match_total, 1, "fresh single game");
        assert_eq!(st.match_owner_mode, Mode::EngineMatch);
        assert!(!st.preserve_history_for_next_game, "no continuation at startpos");
        st.on_match_event(MatchEventMsg::GameStarted {
            match_id: st.match_counter,
            game_index: 0,
            white: "qwen4sc",
            black: "glimmersc",
            fen: AppBoard::startpos().to_fen(),
        });
        assert_eq!(st.board.to_fen(), AppBoard::startpos().to_fen());
        assert!(st.history.is_empty());
        st.stop_match_internal();
    }

    #[test]
    fn play_on_terminal_board_starts_fresh_single_game() {
        let mut st = prepare_play_test_state();
        st.mode = Mode::EngineMatch;
        let mate_fen = "4R1k1/5ppp/8/8/8/8/8/6K1 b - - 1 1";
        st.board = AppBoard::from_fen(mate_fen).unwrap();
        st.history = vec!["e2e4".into()];
        st.san_history = vec!["e4".into()];
        assert!(st.is_game_over());
        st.trigger_play();
        assert!(st.match_running);
        assert_eq!(st.match_total, 1);
        assert!(!st.preserve_history_for_next_game, "terminal board is not continued");
        assert_eq!(st.board.to_fen(), AppBoard::startpos().to_fen());
        st.on_match_event(MatchEventMsg::GameStarted {
            match_id: st.match_counter,
            game_index: 0,
            white: "qwen4sc",
            black: "glimmersc",
            fen: AppBoard::startpos().to_fen(),
        });
        assert_eq!(st.board.to_fen(), AppBoard::startpos().to_fen());
        assert!(st.history.is_empty(), "fresh game clears the old history");
        st.stop_match_internal();
    }

    #[test]
    fn play_from_human_modes_switches_to_engine_match_and_continues() {
        for mode in [Mode::VsEngine, Mode::Analysis, Mode::TwoPlayers] {
            let mut st = prepare_play_test_state();
            st.mode = mode;
            for uci in ["e2e4", "e7e5"] {
                let m = test_move(&st.board, uci);
                assert!(st.play_recorded(m, true), "played {uci}");
            }
            let fen = st.board.to_fen();
            let history_len = st.history.len();
            st.trigger_play();
            assert_eq!(
                st.mode,
                Mode::EngineMatch,
                "Play from {mode:?} switches to EngineMatch"
            );
            assert!(st.match_running, "runner started from {mode:?}");
            assert_eq!(st.match_total, 1, "single continued game from {mode:?}");
            assert_eq!(st.match_owner_mode, Mode::EngineMatch);
            assert!(st.preserve_history_for_next_game);
            assert_eq!(st.board.to_fen(), fen, "position kept from {mode:?}");
            assert_eq!(st.history.len(), history_len, "history kept from {mode:?}");
            st.stop_match_internal();
        }
    }

    #[test]
    fn play_in_tournament_starts_fresh_series_from_startpos() {
        let mut st = prepare_play_test_state();
        st.mode = Mode::Tournament;
        st.match_games = 4;
        let m = test_move(&st.board, "e2e4");
        assert!(st.play_recorded(m, true));
        st.trigger_play();
        assert_eq!(st.mode, Mode::Tournament, "Tournament Play stays in Tournament");
        assert!(st.match_running);
        assert_eq!(st.match_total, 4, "series length from the Games selector");
        assert_eq!(st.match_owner_mode, Mode::Tournament);
        assert!(!st.preserve_history_for_next_game);
        assert_eq!(st.board.to_fen(), AppBoard::startpos().to_fen());
        assert!(st.history.is_empty(), "fresh series starts from a clean board");
        st.stop_match_internal();
    }

    #[test]
    fn match_engine_change_restarts_running_single_game() {
        let mut st = prepare_play_test_state();
        st.settings.multicore = false;
        st.settings.match_white = "qwen4sc".into();
        st.settings.match_black = "glimmersc".into();
        st.mode = Mode::EngineMatch;
        st.trigger_play();
        assert!(st.match_running);
        assert_eq!(st.match_owner_mode, Mode::EngineMatch);
        assert_eq!(st.match_total, 1);
        let old_counter = st.match_counter;
        let old_cancel = st.match_cancel.clone().expect("runner cancel token");
        assert!(!old_cancel.load(Ordering::Relaxed));
        // Simulate an in-progress game and stale series state.
        st.history = vec!["e2e4".into()];
        st.san_history = vec!["e4".into()];
        st.fen_stack = vec![AppBoard::startpos().to_fen()];
        st.match_records = vec![test_record("1-0")];
        st.preserve_history_for_next_game = true;
        st.board = AppBoard::from_fen(
            "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1",
        )
        .unwrap();
        let new_white_idx = engine_index("argon", false);
        st.match_white_changed(new_white_idx);
        assert_eq!(st.settings.match_white, "argon");
        assert!(st.match_running);
        assert_eq!(st.match_owner_mode, Mode::EngineMatch);
        assert_eq!(st.match_total, 1);
        assert_eq!(st.match_white_id, "argon");
        assert_eq!(st.match_black_id, "glimmersc");
        assert!(st.match_counter > old_counter);
        assert!(old_cancel.load(Ordering::Relaxed), "old runner cancelled");
        assert!(!st.match_paused, "restarted match runs unpaused");
        assert!(!st.preserve_history_for_next_game);
        assert_eq!(st.board.to_fen(), AppBoard::startpos().to_fen());
        assert!(st.history.is_empty());
        assert!(st.san_history.is_empty());
        assert!(st.fen_stack.is_empty());
        assert!(st.match_records.is_empty());
        // Stale events from the cancelled runner are discarded after a
        // restart (old match id).
        st.on_match_event(MatchEventMsg::MovePlayed {
            match_id: old_counter,
            game_index: 0,
            ply: 99,
            uci: "a2a3".into(),
            engine_id: "qwen4sc".into(),
            nodes: 0,
            score: Score::Cp(0),
            book: false,
        });
        st.on_match_event(MatchEventMsg::Ended {
            match_id: old_counter,
            games: vec![test_record("0-1")],
        });
        assert!(st.match_running, "live restarted match still running");
        assert_eq!(st.board.to_fen(), AppBoard::startpos().to_fen());
        assert!(st.history.is_empty(), "stale move ignored");
        assert!(st.match_records.is_empty(), "stale series end ignored");
        // Re-selecting the active engine does not restart again.
        let counter_after_restart = st.match_counter;
        let current_cancel = st.match_cancel.clone().expect("new cancel token");
        st.match_white_changed(new_white_idx);
        assert_eq!(st.match_counter, counter_after_restart, "same selection is a no-op");
        assert!(!current_cancel.load(Ordering::Relaxed), "live runner untouched");
        st.stop_match_internal();

        // Idle EngineMatch (no runner): selection updates settings only.
        let mut idle = prepare_play_test_state();
        idle.settings.multicore = false;
        idle.settings.match_white = "qwen4sc".into();
        idle.settings.match_black = "glimmersc".into();
        idle.mode = Mode::EngineMatch;
        idle.match_running = false;
        idle.match_counter = 0;
        idle.match_cancel = None;
        idle.match_white_changed(new_white_idx);
        assert_eq!(idle.settings.match_white, "argon");
        assert!(!idle.match_running, "idle match is not started");
        assert_eq!(idle.match_counter, 0, "no runner launched");
    }

    #[test]
    fn match_engine_change_restarts_running_tournament() {
        let mut st = prepare_play_test_state();
        st.settings.multicore = false;
        st.settings.match_white = "qwen4sc".into();
        st.settings.match_black = "glimmersc".into();
        st.mode = Mode::Tournament;
        st.match_games = 4;
        st.trigger_play();
        assert!(st.match_running);
        assert_eq!(st.match_owner_mode, Mode::Tournament);
        assert_eq!(st.match_total, 4);
        let old_counter = st.match_counter;
        let old_cancel = st.match_cancel.clone().expect("runner cancel token");
        // Stale series progress before the change.
        st.match_records = vec![test_record("1-0")];
        st.match_current = 2;
        st.history = vec!["e2e4".into()];
        let new_black_idx = engine_index("argon", false);
        st.match_black_changed(new_black_idx);
        assert_eq!(st.settings.match_black, "argon");
        assert!(st.match_running);
        assert_eq!(st.match_owner_mode, Mode::Tournament);
        assert_eq!(st.match_total, 4, "fresh series keeps the configured Games count");
        assert_eq!(st.match_black_id, "argon");
        assert_eq!(st.match_white_id, "qwen4sc");
        assert!(st.match_counter > old_counter);
        assert!(old_cancel.load(Ordering::Relaxed), "old series cancelled");
        assert!(!st.match_paused);
        assert!(!st.preserve_history_for_next_game);
        assert_eq!(st.board.to_fen(), AppBoard::startpos().to_fen());
        assert!(st.history.is_empty());
        assert!(st.match_records.is_empty(), "standings reset");
        assert_eq!(st.match_current, 0);
        st.stop_match_internal();
    }

    #[test]
    fn match_engine_change_leaves_background_frozen_tournament_alone() {
        let mut st = prepare_play_test_state();
        st.settings.multicore = false;
        st.settings.match_white = "qwen4sc".into();
        st.settings.match_black = "glimmersc".into();
        st.mode = Mode::Tournament;
        st.match_games = 4;
        st.trigger_play();
        st.set_mode(Mode::Analysis);
        assert!(st.match_running && st.match_paused);
        assert_eq!(st.mode, Mode::Analysis);
        assert_eq!(st.match_owner_mode, Mode::Tournament);
        assert!(st.match_background_frozen());
        let counter = st.match_counter;
        let pause = st.match_pause.clone().expect("pause flag");
        let old_cancel = st.match_cancel.clone().expect("cancel token");
        let new_white_idx = engine_index("argon", false);
        st.match_white_changed(new_white_idx);
        assert_eq!(st.settings.match_white, "argon", "setting still updates");
        assert_eq!(st.match_counter, counter, "background runner not restarted");
        assert_eq!(st.match_white_id, "qwen4sc", "live runner keeps old engine");
        assert_eq!(st.match_owner_mode, Mode::Tournament);
        assert!(st.match_running && st.match_paused);
        assert!(pause.load(Ordering::Relaxed), "pause flag untouched");
        assert!(!old_cancel.load(Ordering::Relaxed), "runner not cancelled");
        st.cancel_searches();
        st.stop_match_internal();
    }

    #[test]
    fn opponent_engine_change_restarts_pending_search_only_on_opponent_turn() {
        let mut st = prepare_play_test_state();
        st.settings.multicore = false;
        st.settings.analysis_engine = "auto".into();
        st.settings.analysis_on = false;
        st.settings.coach_on = false;
        st.settings.opponent_engine = "qwen4sc".into();
        st.mode = Mode::VsEngine;
        st.player_color = PieceColor::White;
        st.board = AppBoard::from_fen(
            "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1",
        )
        .unwrap();
        st.after_position_change();
        let old = st.opponent_pending.as_ref().expect("pending opponent search");
        let old_id = old.id;
        let old_cancel = old.cancel.clone();
        assert_eq!(old.engine_id, "qwen4sc");
        let second_idx = engine_index("argon", false);
        st.opponent_changed(second_idx);
        assert_eq!(st.settings.opponent_engine, "argon");
        assert!(old_cancel.load(Ordering::Relaxed), "old opponent search cancelled");
        let new = st.opponent_pending.as_ref().expect("restarted opponent search");
        assert_ne!(new.id, old_id);
        assert_eq!(new.engine_id, "argon");
        assert!(!new.cancel.load(Ordering::Relaxed));
        assert!(st.request_counter >= new.id);
        // Re-selecting the same Analysis engine does not restart the
        // pending opponent search.
        let pending_id = new.id;
        let pending_cancel = new.cancel.clone();
        st.analysis_engine_changed(-1);
        assert_eq!(
            st.opponent_pending.as_ref().map(|p| p.id),
            Some(pending_id),
            "same analysis engine keeps pending search"
        );
        assert!(!pending_cancel.load(Ordering::Relaxed));
        st.cancel_searches();

        // Human's turn: selection updates settings without a search.
        st.board = AppBoard::startpos();
        let third_idx = engine_index("glimmersc", false);
        st.opponent_changed(third_idx);
        assert_eq!(st.settings.opponent_engine, "glimmersc");
        assert!(st.opponent_pending.is_none(), "no search on human turn");

        // Terminal position with the opponent side to move: no search either.
        st.board = AppBoard::from_fen("4R1k1/5ppp/8/8/8/8/8/6K1 b - - 1 1").unwrap();
        assert!(st.is_game_over());
        assert_ne!(st.board.turn(), st.player_color);
        let fourth_idx = engine_index("qwen4basaltsc", false);
        st.opponent_changed(fourth_idx);
        assert_eq!(st.settings.opponent_engine, "qwen4basaltsc");
        assert!(st.opponent_pending.is_none(), "no search on a finished game");
        st.cancel_searches();
    }

    #[test]
    fn analysis_engine_change_updates_live_match_evaluator() {
        let mut st = prepare_play_test_state();
        st.settings.multicore = false;
        st.settings.match_white = "qwen4sc".into();
        st.settings.match_black = "glimmersc".into();
        st.settings.analysis_engine = "auto".into();
        st.mode = Mode::EngineMatch;
        st.trigger_play();
        let arc = st.match_eval_engine.clone().expect("live evaluator Arc");
        assert_eq!(
            *arc.lock().unwrap(),
            "glimmersc",
            "auto resolves to match_black in a match"
        );
        let idx = engine_index("argon", false);
        st.analysis_engine_changed(idx);
        assert_eq!(st.settings.analysis_engine, "argon");
        assert_eq!(*arc.lock().unwrap(), "argon", "live evaluator switched");
        st.analysis_engine_changed(-1);
        assert_eq!(st.settings.analysis_engine, "auto");
        assert_eq!(
            *arc.lock().unwrap(),
            "glimmersc",
            "auto resolves to match_black again"
        );
        assert!(st.match_running);
        st.stop_match_internal();
        assert!(st.match_eval_engine.is_none(), "stopped runner clears the evaluator Arc");
    }

    #[test]
    fn multicore_toggle_restarts_running_match_and_syncs_evaluator() {
        let mut st = prepare_play_test_state();
        st.settings.multicore = true;
        st.settings.match_white = "qwen4".into();
        st.settings.match_black = "glimmer".into();
        st.settings.analysis_engine = "auto".into();
        st.mode = Mode::EngineMatch;
        st.trigger_play();
        assert!(st.match_running);
        assert_eq!(st.match_white_id, "qwen4");
        assert_eq!(st.match_black_id, "glimmer");
        let old_counter = st.match_counter;
        let old_cancel = st.match_cancel.clone().expect("runner cancel token");
        st.set_multicore(false);
        assert_eq!(st.settings.match_white, "qwen4sc");
        assert_eq!(st.settings.match_black, "glimmersc");
        assert!(st.match_running);
        assert_eq!(st.match_owner_mode, Mode::EngineMatch);
        assert_eq!(st.match_total, 1);
        assert_eq!(st.match_white_id, "qwen4sc");
        assert_eq!(st.match_black_id, "glimmersc");
        assert!(st.match_counter > old_counter);
        assert!(old_cancel.load(Ordering::Relaxed));
        let arc = st.match_eval_engine.clone().expect("fresh evaluator Arc");
        assert_eq!(
            *arc.lock().unwrap(),
            "glimmersc",
            "auto evaluator follows the new match_black"
        );
        st.stop_match_internal();
    }

    #[test]
    fn background_paused_tournament_evaluator_stays_on_runner_black_engine() {
        let mut st = prepare_play_test_state();
        st.settings.multicore = false;
        st.settings.match_white = "qwen4sc".into();
        st.settings.match_black = "glimmersc".into();
        st.settings.analysis_engine = "auto".into();
        st.mode = Mode::Tournament;
        st.match_games = 4;
        st.trigger_play();
        st.set_mode(Mode::Analysis);
        assert!(st.match_running && st.match_paused);
        assert!(st.match_background_frozen());
        assert_eq!(st.match_black_id, "glimmersc");
        let arc = st.match_eval_engine.clone().expect("live evaluator Arc");
        assert_eq!(*arc.lock().unwrap(), "glimmersc", "auto follows runner black");
        // Re-selecting Auto while background-paused keeps the runner's black.
        st.analysis_engine_changed(-1);
        assert_eq!(st.settings.analysis_engine, "auto");
        assert_eq!(*arc.lock().unwrap(), "glimmersc", "Auto keeps runner black");
        // Explicit analysis engine still applies globally.
        let argon_idx = engine_index("argon", false);
        st.analysis_engine_changed(argon_idx);
        assert_eq!(st.settings.analysis_engine, "argon");
        assert_eq!(*arc.lock().unwrap(), "argon", "explicit engine applies");
        st.analysis_engine_changed(-1);
        assert_eq!(*arc.lock().unwrap(), "glimmersc", "back to runner black");
        // Toggling Multi-core while frozen keeps auto on the old runner pair.
        st.set_multicore(true);
        assert_eq!(st.settings.match_white, "qwen4");
        assert_eq!(st.settings.match_black, "glimmer");
        assert_eq!(st.match_black_id, "glimmersc", "frozen runner keeps old pair");
        assert_eq!(*arc.lock().unwrap(), "glimmersc", "auto still follows runner black");
        assert!(st.match_background_frozen());
        st.set_mode(Mode::Tournament);
        assert!(!st.match_background_frozen());
        assert_eq!(*arc.lock().unwrap(), "glimmersc", "still runner black on return");
        st.toggle_match_pause();
        assert!(!st.match_paused);
        assert_eq!(*arc.lock().unwrap(), "glimmersc");
        st.cancel_searches();
        st.stop_match_internal();
    }

    #[test]
    fn turn_highlight_and_cpu_spinner_predicates() {
        let mut st = UiState::new();
        st.settings.analysis_on = false;
        st.settings.coach_on = false;
        st.player_color = PieceColor::White;
        st.board = AppBoard::startpos();
        // Startpos, White to move: only White is highlighted.
        st.mode = Mode::VsEngine;
        assert!(st.turn_highlight(PieceColor::White));
        assert!(!st.turn_highlight(PieceColor::Black));
        // VsEngine: Black is the CPU but not thinking on White's turn.
        assert!(st.side_is_cpu(PieceColor::Black));
        assert!(!st.side_is_cpu(PieceColor::White));
        assert!(!st.cpu_thinking(PieceColor::Black));
        // EngineMatch running unpaused: side to move spins.
        st.mode = Mode::EngineMatch;
        st.match_running = true;
        st.match_paused = false;
        assert!(st.cpu_thinking(PieceColor::White));
        assert!(!st.cpu_thinking(PieceColor::Black));
        st.match_paused = true;
        assert!(!st.cpu_thinking(PieceColor::White), "paused match never spins");
        // Human modes: no CPU side at all.
        st.mode = Mode::Analysis;
        st.match_paused = false;
        assert!(!st.side_is_cpu(PieceColor::White));
        assert!(!st.cpu_thinking(PieceColor::White));
        // Spinner step always lands in 0..8.
        let s = st.spinner_step();
        assert!((0..8).contains(&s), "step {s} in range");
    }

    #[test]
    fn pinned_eval_cp_shows_signed_centipawns() {
        let mut st = UiState::new();
        st.settings.analysis_on = false;
        st.settings.coach_on = false;
        st.mode = Mode::VsEngine;
        assert_eq!(st.pinned_eval_cp(), None, "no candidates, no match eval");
        let cand = |cp: i32| Candidate {
            rank: 1,
            score: Score::Cp(cp),
            depth: 4,
            move_uci: "e2e4".to_string(),
            pv: vec!["e2e4".to_string()],
        };
        st.candidates = vec![cand(45)];
        assert_eq!(st.pinned_eval_cp().as_deref(), Some("+45"));
        st.candidates = vec![cand(-120)];
        assert_eq!(st.pinned_eval_cp().as_deref(), Some("-120"));
        st.candidates = vec![Candidate {
            rank: 1,
            score: Score::Mate(5),
            depth: 4,
            move_uci: "e2e4".to_string(),
            pv: vec!["e2e4".to_string()],
        }];
        assert_eq!(st.pinned_eval_cp().as_deref(), Some("M5"));
        // Match mode falls back to the runner eval.
        st.candidates.clear();
        st.mode = Mode::EngineMatch;
        st.match_eval = Some(Score::Cp(30));
        assert_eq!(st.pinned_eval_cp().as_deref(), Some("+30"));
    }

    #[test]
    fn hint_uses_the_header_budget_except_in_two_players() {
        let mut st = UiState::new();
        st.settings.analysis_on = false;
        st.settings.coach_on = false;
        st.player_color = PieceColor::White;
        st.board = AppBoard::startpos();
        // Depth budget: the Hint searches exactly that depth
        // (10s ceiling from the runner mapping).
        st.opp_budget_time = false;
        st.opp_depth = 8;
        for mode in [Mode::VsEngine, Mode::Analysis, Mode::EngineMatch] {
            st.mode = mode;
            assert_eq!(st.hint_params(), (8, 10_000), "budget depth in {mode:?}");
            assert_eq!(st.budget(), MatchBudget::FixedDepth(8));
        }
        // Time budget: depth cap 64 with the chosen deadline.
        st.opp_budget_time = true;
        st.opp_time_ms = 2000;
        st.mode = Mode::Analysis;
        assert_eq!(st.hint_params(), (64, 2000));
        // TwoPlayers has no budget UI: fixed suggestion budget.
        st.mode = Mode::TwoPlayers;
        assert_eq!(st.hint_params(), (4, 1500));
    }

    #[test]
    fn square_coord_labels_edges_only() {
        assert_eq!(square_coord(0, 7, true, false), "8");
        assert_eq!(square_coord(3, 0, false, true), "d");
        assert_eq!(square_coord(0, 0, true, true), "a1");
        assert_eq!(square_coord(7, 7, true, true), "h8");
        assert_eq!(square_coord(4, 4, false, false), "");
    }

    #[test]
    fn analysis_mode_always_searches_regardless_of_analysis_toggle() {
        let mut st = UiState::new();
        st.settings.analysis_on = false;
        st.settings.coach_on = false;
        st.player_color = PieceColor::White;
        st.match_running = false;
        st.match_paused = false;
        st.board = AppBoard::startpos();
        st.history.clear();
        st.san_history.clear();
        st.fen_stack.clear();
        st.mode = Mode::TwoPlayers;
        // Entering Analysis starts analysis even with the toggle off.
        st.set_mode(Mode::Analysis);
        assert!(st.analysis_pending.is_some(), "set_mode(Analysis) starts analysis");
        assert!(st.thinking_engine.is_some(), "Analysis publishes its thinking engine");
        // Any position change restarts analysis unconditionally.
        st.cancel_searches();
        st.after_position_change();
        assert!(st.analysis_pending.is_some(), "position change starts analysis");
        assert!(st.thinking_engine.is_some());
        // User moves in Analysis mode also restart it with the toggle off.
        st.apply_user_move(test_move(&st.board, "e2e4"));
        assert!(st.analysis_pending.is_some(), "user move starts analysis");
        assert!(st.thinking_engine.is_some());
        // Each new search resets nodes, book flag, timer and depth cap.
        st.thinking_nodes = 1234;
        st.book_active = true;
        st.thinking_started = None;
        st.apply_user_move(test_move(&st.board, "e7e5"));
        assert_eq!(st.thinking_nodes, 0, "node count resets on a new search");
        assert!(!st.book_active, "book flag resets on a new search");
        assert!(st.thinking_started.is_some(), "elapsed timer restarts");
        assert_eq!(st.thinking_max_depth, 64, "continuous analysis depth cap");
        // VsEngine on the human's turn respects analysis_on == false.
        st.set_mode(Mode::VsEngine);
        st.board = AppBoard::startpos();
        st.player_color = PieceColor::White;
        st.cancel_searches();
        st.after_position_change();
        assert!(st.analysis_pending.is_none(), "VsEngine human turn: no analysis");
        assert!(st.thinking_engine.is_none(), "VsEngine human turn: no thinking state");
        // TwoPlayers never starts automatic analysis.
        st.board = AppBoard::startpos();
        st.set_mode(Mode::TwoPlayers);
        st.cancel_searches();
        st.after_position_change();
        assert!(st.analysis_pending.is_none(), "TwoPlayers: no automatic analysis");
        assert!(st.thinking_engine.is_none());
    }

    #[test]
    fn mode_and_position_changes_clear_stale_thinking_state() {
        let mut st = UiState::new();
        st.settings.analysis_on = false;
        st.settings.coach_on = false;
        st.player_color = PieceColor::White;
        st.match_running = false;
        st.match_paused = false;
        let poison = |st: &mut UiState| {
            st.mode = Mode::EngineMatch;
            st.board = AppBoard::startpos();
            st.thinking_engine = Some("argon");
            st.thinking_nodes = 1_632_256;
            st.thinking_max_depth = 5;
            st.search_depth = 5;
            st.thinking_started = None;
            st.book_active = true;
        };
        let assert_cleared = |st: &UiState, label: &str| {
            assert_eq!(st.thinking_engine, None, "{label}: thinking engine");
            assert_eq!(st.thinking_nodes, 0, "{label}: node count");
            assert_eq!(st.search_depth, 0, "{label}: search depth");
            assert_eq!(st.thinking_max_depth, 0, "{label}: max depth");
            assert!(!st.book_active, "{label}: book flag");
            assert!(st.thinking_started.is_none(), "{label}: timer");
        };
        // Leaving a finished match for TwoPlayers clears the leftovers.
        poison(&mut st);
        st.set_mode(Mode::TwoPlayers);
        assert_cleared(&st, "to TwoPlayers");
        // VsEngine on the human's turn with analysis off is idle too.
        poison(&mut st);
        st.set_mode(Mode::VsEngine);
        assert_cleared(&st, "to VsEngine");
        // Analysis on a terminal position starts no search and clears.
        poison(&mut st);
        st.board = AppBoard::from_fen("4R1k1/5ppp/8/8/8/8/8/6K1 b - - 1 1").unwrap();
        st.set_mode(Mode::Analysis);
        assert!(st.analysis_pending.is_none());
        assert_cleared(&st, "to Analysis on checkmate");
        // A checkmating move cancels the running analysis and clears it.
        st.board = AppBoard::from_fen("6k1/5ppp/8/8/8/8/8/4R1K1 w - - 0 1").unwrap();
        st.cancel_searches();
        st.after_position_change();
        assert!(st.analysis_pending.is_some(), "analysis active before mate");
        assert!(st.thinking_engine.is_some());
        let cancel = st.analysis_pending.as_ref().unwrap().cancel.clone();
        st.apply_user_move(test_move(&st.board, "e1e8"));
        assert!(st.board.is_checkmate());
        assert!(st.analysis_pending.is_none(), "checkmating move cancels analysis");
        assert!(cancel.load(Ordering::Relaxed), "in-flight search cancelled");
        assert_eq!(st.thinking_engine, None, "thinking panel cleared after mate");
        assert_eq!(st.thinking_nodes, 0);
    }

    #[test]
    fn search_cancel_tokens_are_per_request_not_shared() {
        let mut st = UiState::new();
        st.settings.analysis_on = false;
        st.settings.coach_on = false;
        st.mode = Mode::TwoPlayers;
        st.cancel_searches();
        st.start_search(
            JobKind::Analysis { hint: false },
            "qwen4sc",
            SearchPurpose::Analysis,
            3,
            64,
            3_600_000,
        );
        let tok_a = st.analysis_pending.as_ref().unwrap().cancel.clone();
        st.start_search(
            JobKind::Opponent,
            "qwen4sc",
            SearchPurpose::Opponent { level: 5 },
            1,
            2,
            2000,
        );
        let tok_o = st.opponent_pending.as_ref().unwrap().cancel.clone();
        assert!(!Arc::ptr_eq(&tok_a, &tok_o), "each request gets its own token");
        assert!(
            !tok_a.load(Ordering::Relaxed),
            "starting an opponent search leaves the analysis token cleared"
        );
        assert!(!tok_o.load(Ordering::Relaxed), "fresh opponent token starts cleared");
        assert_eq!(
            st.latest_analysis.load(Ordering::Relaxed),
            st.analysis_pending.as_ref().unwrap().id
        );
        assert_eq!(
            st.latest_opponent.load(Ordering::Relaxed),
            st.opponent_pending.as_ref().unwrap().id
        );
        st.cancel_searches();
        assert!(tok_a.load(Ordering::Relaxed), "cancel_searches flips analysis token");
        assert!(tok_o.load(Ordering::Relaxed), "cancel_searches flips opponent token");
        assert_eq!(st.latest_analysis.load(Ordering::Relaxed), 0);
        assert_eq!(st.latest_opponent.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn stale_engine_fault_ignores_newer_pending_and_other_kind() {
        let mut st = UiState::new();
        st.settings.analysis_on = false;
        st.mode = Mode::TwoPlayers;
        st.cancel_searches();
        let fake = |id: u64| {
            Some(PendingSearch {
                id,
                engine_id: "qwen4sc",
                hint: false,
                cancel: Arc::new(AtomicBool::new(false)),
                progress: Arc::new(Mutex::new(ProgressSnap {
                    depth: 0,
                    nodes: 0,
                    top: Vec::new(),
                })),
            })
        };
        st.analysis_pending = fake(42);
        st.opponent_pending = fake(41);
        st.on_engine_fault(99, "qwen4sc", "", "stale", SearchPurpose::Analysis);
        assert!(st.analysis_pending.is_some(), "stale id ignored");
        assert!(st.opponent_pending.is_some(), "stale id ignored");
        assert!(st.forfeited.is_none());
        assert!(st.error_dialog.is_none());
        st.on_engine_fault(
            42,
            "qwen4sc",
            "",
            "wrong kind",
            SearchPurpose::Opponent { level: 3 },
        );
        assert!(
            st.analysis_pending.is_some(),
            "opponent fault must not clear the analysis slot"
        );
        assert!(
            st.opponent_pending.is_some(),
            "request id 42 does not match the opponent slot id 41"
        );
        assert!(st.forfeited.is_none());
        st.on_engine_fault(
            42,
            "qwen4sc",
            "",
            "real analysis fault",
            SearchPurpose::Analysis,
        );
        assert!(st.analysis_pending.is_none(), "matching fault clears analysis slot");
        assert!(
            st.opponent_pending.is_some(),
            "other pending search stays untouched"
        );
        assert_eq!(st.opponent_pending.as_ref().unwrap().id, 41);
        st.cancel_searches();
    }

    #[test]
    fn square_bg_tints_and_legacy_target() {
        let mut st = UiState::new();
        st.board = AppBoard::startpos();
        st.last_move = None;
        st.view_ply = None;
        st.selected = Some(AppSquare::from_uci("e2").unwrap());
        st.targets = vec![test_move(&st.board, "e2e4")];
        let e4 = AppSquare::from_uci("e4").unwrap();
        let e5 = AppSquare::from_uci("e5").unwrap();
        // e4 is a light square ((file + rank) odd), e5 is dark.
        let light = slint::Color::from_rgb_u8(232, 216, 176);
        let dark = slint::Color::from_rgb_u8(138, 90, 51);
        let legacy_target = blend(light, slint::Color::from_argb_u8(110, 46, 125, 91));

        st.settings.move_colors = false;
        assert_eq!(
            square_bg(&st, e4, None),
            legacy_target,
            "move_colors off: target gets the exact legacy blend"
        );
        assert_eq!(square_bg(&st, e5, None), dark, "non-target unchanged");
        assert_eq!(
            square_bg(&st, e4, Some(analysis::DestTint::Safe)),
            legacy_target,
            "move_colors off ignores destination tints"
        );

        st.settings.move_colors = true;
        let safe = square_bg(&st, e4, Some(analysis::DestTint::Safe));
        let attacked = square_bg(&st, e4, Some(analysis::DestTint::Attacked));
        let illegal = square_bg(&st, e4, Some(analysis::DestTint::Illegal));
        assert_ne!(safe, attacked, "safe and attacked distinct");
        assert_ne!(safe, illegal, "safe and illegal distinct");
        assert_ne!(attacked, illegal, "attacked and illegal distinct");
        assert_eq!(square_bg(&st, e4, None), light, "no tint leaves base color");
        assert_eq!(square_bg(&st, e5, None), dark, "non-target unchanged");
    }

    #[test]
    fn pv_san_line_numbers_the_variation() {
        let pv = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let start = AppBoard::startpos();
        assert_eq!(
            pv_san_line(&start, &pv(&["e2e4", "e7e5", "g1f3", "b8c6", "f1b5"])),
            "1. e4 e5 2. Nf3 Nc6 3. Bb5"
        );
        // Black to move first: numbered with ellipsis.
        let after_e4 = AppBoard::from_fen(
            "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1",
        )
        .unwrap();
        assert_eq!(
            pv_san_line(&after_e4, &pv(&["e7e5", "g1f3"])),
            "1... e5 2. Nf3"
        );
        // Stops at the first illegal ply instead of panicking.
        assert_eq!(pv_san_line(&start, &pv(&["e2e4", "a2a3"])), "1. e4 a2a3");
    }

    fn test_record(result: &'static str) -> GameRecord {
        GameRecord {
            game_index: 0,
            white: "qwen4sc",
            black: "glimmersc",
            result,
            reason: match_mod::EndReason::Checkmate,
            moves_uci: vec!["e2e4".into()],
            start_fen: AppBoard::startpos().to_fen(),
            fault_engine: None,
            fault_move: None,
        }
    }

    #[test]
    fn undo_after_continuation_matches_history() {
        let mut st = UiState::new();
        st.settings.analysis_on = false;
        st.settings.coach_on = false;
        st.mode = Mode::TwoPlayers;
        st.cancel_searches();
        st.board = AppBoard::startpos();
        st.game_start_fen = AppBoard::startpos().to_fen();
        st.game_start_fullmove = 1;
        st.history.clear();
        st.san_history.clear();
        st.fen_stack.clear();
        for uci in ["e2e4", "e7e5"] {
            let m = test_move(&st.board, uci);
            assert!(st.play_recorded(m, true), "played {uci}");
        }
        // Simulate the UI state right after starting a continuation.
        st.match_counter = 7;
        st.mode = Mode::EngineMatch;
        st.match_running = true;
        st.match_paused = false;
        st.match_owner_mode = Mode::EngineMatch;
        st.match_total = 1;
        st.preserve_history_for_next_game = true;
        let fen = st.board.to_fen();
        st.on_match_event(MatchEventMsg::GameStarted {
            match_id: 7,
            game_index: 0,
            white: "qwen4sc",
            black: "glimmersc",
            fen,
        });
        for (i, uci) in ["g1f3", "b8c6", "f1b5", "a7a6"].iter().enumerate() {
            st.on_match_event(MatchEventMsg::MovePlayed {
                match_id: 7,
                game_index: 0,
                ply: i as u32 + 1,
                uci: (*uci).to_string(),
                engine_id: if i % 2 == 0 { "qwen4sc" } else { "glimmersc" },
                nodes: 0,
                score: Score::Cp(0),
                book: false,
            });
        }
        assert_eq!(st.history.len(), 6, "human plus continuation plies");
        assert_eq!(
            st.fen_stack.len(),
            st.history.len(),
            "fen_stack stays aligned with history after match moves"
        );
        // Undo stays disabled while a match-like mode is active.
        let before = st.history.len();
        st.undo();
        assert_eq!(st.history.len(), before, "undo ignored in EngineMatch");
        // After switching to a human mode (runner stopped) Undo restores
        // the exact position matching the remaining history.
        st.stop_match_internal();
        st.set_mode(Mode::TwoPlayers);
        st.undo();
        assert_eq!(st.history.len(), 5);
        let (expected, _) =
            board_after_ply(&st.game_start_fen, &st.history, st.history.len());
        assert_eq!(st.board.to_fen(), expected.to_fen());
        assert_eq!(st.fen_stack.len(), st.history.len());
    }

    #[test]
    fn reset_and_load_clear_stale_match_records() {
        let mut st = UiState::new();
        st.settings.analysis_on = false;
        st.settings.coach_on = false;
        st.mode = Mode::TwoPlayers;
        st.cancel_searches();
        st.mode = Mode::EngineMatch;
        st.match_counter = 3;
        st.match_total = 1;
        st.match_handover = true;
        st.on_match_event(MatchEventMsg::GameEnded {
            match_id: 3,
            record: test_record("1-0"),
        });
        assert_eq!(st.match_records.len(), 1);
        assert!(st.current_pgn().contains("[Result \"1-0\"]"));
        st.new_game();
        assert!(st.match_records.is_empty(), "new game clears standings");
        assert_eq!(st.match_current, 0);
        assert_eq!(st.match_total, 0);
        assert!(st.match_eval.is_none());
        assert!(st.eval_trace.is_empty());
        assert!(st.material_trace.is_empty());
        assert!(!st.match_handover, "new game clears handover provenance");
        let pgn = st.current_pgn();
        assert!(pgn.contains("[Result \"*\"]"), "{pgn}");
        assert!(!pgn.contains("1-0"), "no stale result after new game: {pgn}");
        // Loading a FEN likewise clears any stale match state.
        st.match_records.push(test_record("1-0"));
        st.match_total = 1;
        st.match_current = 1;
        st.match_eval = Some(Score::Cp(5));
        st.eval_trace.push(7);
        st.material_trace.push(3);
        st.match_handover = true;
        st.load_fen("rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2");
        assert!(st.match_records.is_empty(), "load_fen clears standings");
        assert_eq!(st.match_current, 0);
        assert_eq!(st.match_total, 0);
        assert!(st.match_eval.is_none());
        assert!(st.eval_trace.is_empty());
        assert!(st.material_trace.is_empty());
        assert!(!st.match_handover);
        let pgn = st.current_pgn();
        assert!(pgn.contains("[Result \"*\"]"), "{pgn}");
        assert!(!pgn.contains("1-0"), "no stale result after load: {pgn}");
    }

    #[test]
    fn pgn_emits_setup_and_fen_for_custom_start() {
        let mut st = UiState::new();
        st.settings.analysis_on = false;
        st.settings.coach_on = false;
        st.mode = Mode::TwoPlayers;
        st.cancel_searches();
        // A startpos game has no SetUp/FEN headers.
        assert!(!st.current_pgn().contains("[SetUp"), "startpos has no SetUp");
        // White to move at move 2.
        st.game_start_fen =
            "rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2".into();
        st.game_start_fullmove = 2;
        st.board = AppBoard::from_fen(&st.game_start_fen).unwrap();
        st.history = vec!["g1f3".into()];
        st.san_history = vec!["Nf3".into()];
        st.fen_stack = vec![st.game_start_fen.clone()];
        let pgn = st.current_pgn();
        assert!(pgn.contains("[SetUp \"1\"]"), "{pgn}");
        assert!(
            pgn.contains(
                "[FEN \"rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2\"]"
            ),
            "{pgn}"
        );
        let movetext = pgn.lines().last().unwrap();
        assert!(movetext.starts_with("2. "), "{movetext}");
        // Black to move at move 2.
        st.game_start_fen =
            "rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 2".into();
        st.game_start_fullmove = 2;
        st.board = AppBoard::from_fen(&st.game_start_fen).unwrap();
        st.history = vec!["e7e5".into()];
        st.san_history = vec!["e5".into()];
        st.fen_stack = vec![st.game_start_fen.clone()];
        let pgn = st.current_pgn();
        assert!(pgn.contains("[SetUp \"1\"]"), "{pgn}");
        let movetext = pgn.lines().last().unwrap();
        assert!(movetext.starts_with("2... "), "{movetext}");
    }

    #[test]
    fn pgn_labels_continuation_as_handover() {
        let mut st = UiState::new();
        st.settings.analysis_on = false;
        st.settings.coach_on = false;
        st.mode = Mode::EngineMatch;
        st.cancel_searches();
        st.game_start_fen = AppBoard::startpos().to_fen();
        st.board = AppBoard::startpos();
        st.history = vec!["e2e4".into()];
        st.san_history = vec!["e4".into()];
        st.match_handover = true;
        st.match_records.push(test_record("1-0"));
        let pgn = st.current_pgn();
        assert!(pgn.contains("[Event \"SimpleChess handover\"]"), "{pgn}");
        assert!(pgn.contains("[Result \"1-0\"]"), "{pgn}");
        // A fresh game keeps the plain event name and its own result.
        st.match_handover = false;
        st.match_records.clear();
        let pgn = st.current_pgn();
        assert!(pgn.contains("[Event \"SimpleChess\"]"), "{pgn}");
        assert!(!pgn.contains("SimpleChess handover"), "{pgn}");
    }

    #[test]
    fn stale_match_failed_does_not_stop_new_match() {
        let mut st = UiState::new();
        st.settings.analysis_on = false;
        st.settings.coach_on = false;
        st.mode = Mode::EngineMatch;
        st.cancel_searches();
        st.match_running = true;
        st.match_counter = 50;
        st.match_cancel = Some(Arc::new(AtomicBool::new(false)));
        st.engine_status.clear();
        st.on_engine_event(EngineEvent::MatchFailed {
            match_id: 49,
            message: "old crash".into(),
        });
        assert!(st.match_running, "stale failure must not stop the runner");
        assert!(st.error_dialog.is_none(), "stale failure shows no dialog");
        assert!(st.engine_status.is_empty(), "stale failure leaves status");
        assert!(
            !st.match_cancel.as_ref().unwrap().load(Ordering::Relaxed),
            "stale failure must not cancel the current token"
        );
        st.on_engine_event(EngineEvent::MatchFailed {
            match_id: 50,
            message: "crash".into(),
        });
        assert!(!st.match_running, "matching failure stops the runner");
        assert!(st.error_dialog.is_some(), "matching failure shows the dialog");
        assert_eq!(st.engine_status, "crash");
    }

    #[test]
    fn stale_search_failure_is_ignored_without_dialog() {
        let mut st = UiState::new();
        st.settings.analysis_on = false;
        st.mode = Mode::TwoPlayers;
        st.cancel_searches();
        st.start_search(
            JobKind::Analysis { hint: false },
            "qwen4sc",
            SearchPurpose::Analysis,
            3,
            2,
            2000,
        );
        let id = st.analysis_pending.as_ref().unwrap().id;
        st.on_engine_event(EngineEvent::SearchFailed {
            request_id: id + 100,
            message: "old failure".into(),
        });
        assert!(st.analysis_pending.is_some(), "stale failure keeps the slot");
        assert!(st.error_dialog.is_none(), "stale failure shows no dialog");
        assert!(st.engine_status.is_empty());
        st.on_engine_event(EngineEvent::SearchFailed {
            request_id: id,
            message: "bad position".into(),
        });
        assert!(st.analysis_pending.is_none(), "matching failure clears its slot");
        assert_eq!(st.engine_status, "bad position");
        assert!(st.error_dialog.is_some());
        st.cancel_searches();
    }
}
