//! Slint UI (PLAN.md section 12): the default window since the
//! 0.9.0 flip (increments 1–3 reached egui parity); the egui window
//! remains available behind `--egui`.
//! Searches and the match runner run on worker threads; a Slint
//! `Timer` drains their channels, the feedback console channel and
//! refreshes the view (mirrors egui's poll_console pattern).

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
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
    choose_candidate, validate_ranked, Candidate, EngineId, Score, SearchContext, SearchPurpose,
    SearchRequest, SearchOutput,
};
use crate::engines;
use crate::l10n;
use crate::log;
use crate::pieces;
use crate::r#match::{self as match_mod, GameRecord, MatchBudget, MatchProgress, MatchRequest};
use crate::settings::Settings;

slint::include_modules!();

#[derive(Debug, Clone)]
struct DoneData {
    ranked: Vec<Candidate>,
    top: Vec<Candidate>,
    depth: u32,
    nodes: u64,
    chosen: String,
}

#[derive(Debug, Clone)]
enum MatchEventMsg {
    GameStarted { match_id: u64, game_index: u32, white: EngineId, black: EngineId, fen: String },
    MovePlayed { match_id: u64, game_index: u32, ply: u32, uci: String, engine_id: EngineId, nodes: u64, score: Score, book: bool },
    SearchProgress { match_id: u64, engine_id: EngineId, depth: u32, nodes: u64, candidates: Vec<Candidate> },
    GameEnded { match_id: u64, record: GameRecord },
    Ended { match_id: u64, games: Vec<GameRecord> },
}

#[derive(Debug, Clone)]
enum UiEvent {
    SearchDone {
        id: u64,
        kind: JobKind,
        data: Option<DoneData>,
    },
    Match(MatchEventMsg),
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
    cancel: Arc<AtomicBool>,
    progress: Arc<Mutex<ProgressSnap>>,
}

/// What the error dialog's primary button does (mirrors egui's
/// `ErrorAction`): reason + solution hint with a primary fix action.
#[derive(Debug, Clone, Copy, PartialEq)]
enum SlintErrorAction {
    ResetPosition,
    FocusFen,
    Dismiss,
}

/// Primary-button label for an error action (`None` = no primary
/// button, the egui `Dismiss` case).
fn error_action_label(
    lang: &str,
    action: &SlintErrorAction,
    _match_white: &str,
) -> Option<String> {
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

fn games_dir() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("SIMPLECHESS_GAMES_DIR") {
        if !p.trim().is_empty() {
            return Some(PathBuf::from(p));
        }
    }
    Settings::data_dir().map(|d| d.join("games"))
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
    match_eval: Option<Score>,
    eval_trace: Vec<i32>,
    human_eval: Vec<i32>,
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
    event_tx: mpsc::Sender<UiEvent>,
    event_rx: mpsc::Receiver<UiEvent>,
    console_rx: Option<Arc<Mutex<mpsc::Receiver<crate::feedback::ConsoleMsg>>>>,
    snapshot_sig_stored: String,
    last_snapshot_check: Option<Instant>,
    squares_sig: RefCell<String>,
    thinking_sig: RefCell<String>,
    thinking_at: RefCell<Option<Instant>>,
    thinking_depth: RefCell<u32>,
    promo_sig: RefCell<String>,
    about_open: std::cell::Cell<bool>,
    last_bounds_check: Option<Instant>,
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

/// Display-order square index from board-overlay pixel coords
/// (64 px cells on a 512 px board), `None` outside the board.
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

fn square_idx_at(x: f32, y: f32) -> Option<i32> {
    if x < 0.0 || y < 0.0 || x >= 512.0 || y >= 512.0 {
        return None;
    }
    Some(((y / 64.0) as i32) * 8 + (x / 64.0) as i32)
}

fn static_id(id: &str) -> EngineId {
    engines::all_engines()
        .into_iter()
        .find(|i| i.id == id)
        .map(|i| i.id)
        .unwrap_or(engines::DEFAULT_ENGINE)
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

fn fmt_half(v: f64) -> String {
    if (v - v.round()).abs() < 1e-9 {
        format!("{}", v.round() as i64)
    } else {
        format!("{v:.1}")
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

/// Fresh-launch mode from the persisted setting. A persisted
/// `"match"` deliberately starts in VsEngine: no match is running at
/// launch, so EngineMatch would leave the board frozen with dead
/// clicks (the user switches to match mode and presses Play).
fn initial_mode(persisted: &str) -> Mode {
    match persisted {
        "analysis" => Mode::Analysis,
        "two" => Mode::TwoPlayers,
        _ => Mode::VsEngine,
    }
}

impl UiState {
    fn new() -> Self {
        let settings = Settings::load();
        let lang = l10n::resolve(&settings.language, l10n::system_locale().as_deref()).to_string();
        let mode = initial_mode(&settings.mode);
        let player_color = if settings.player_color == "black" {
            PieceColor::Black
        } else {
            PieceColor::White
        };
        let (event_tx, event_rx) = mpsc::channel();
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
            match_eval: None,
            eval_trace: Vec::new(),
            human_eval: Vec::new(),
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
            event_tx,
            event_rx,
            console_rx: None,
            snapshot_sig_stored: String::new(),
            last_snapshot_check: None,
            squares_sig: RefCell::new(String::new()),
            thinking_sig: RefCell::new(String::new()),
            thinking_at: RefCell::new(None),
            thinking_depth: RefCell::new(0),
            promo_sig: RefCell::new(String::new()),
            about_open: std::cell::Cell::new(false),
            last_bounds_check: None,
            images: load_piece_images(),
            match_games: 2,
            match_delay_ms: 0,
            opp_budget_time: false,
            opp_depth: 2,
            opp_time_ms: 1000,
            opp_budget_sig: RefCell::new(String::new()),
            match_records: Vec::new(),
            match_running: false,
            match_paused: false,
            match_current: 0,
            match_total: 0,
            match_seed: 1,
            match_counter: 0,
            match_white_id: "ember",
            match_black_id: "random",
            match_cancel: None,
            match_pause: None,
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
        self.settings.save();
    }

    fn set_language(&mut self, setting: &str) {
        self.settings.language = setting.to_string();
        self.lang = l10n::resolve(setting, l10n::system_locale().as_deref()).to_string();
        self.save_settings();
    }

    fn is_game_over(&self) -> bool {
        self.board.is_checkmate() || self.board.is_stalemate() || self.board.is_draw()
    }

    fn is_eval_engine(&self, id: &str) -> bool {
        id == self.settings.analysis_engine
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

    /// A match paused in the background (mode switched away)
    /// freezes the shared board until it is resumed or stopped.
    fn match_background_frozen(&self) -> bool {
        self.match_running && self.mode != Mode::EngineMatch
    }

    fn can_user_move(&self) -> bool {
        if self.match_background_frozen()
            || self.view_ply.is_some()
            || self.is_game_over()
            || self.mode == Mode::EngineMatch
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
        if self.match_background_frozen() {
            return false;
        }
        let board = self.display_board();
        if board.is_checkmate() || board.is_stalemate() || board.is_draw() {
            return false;
        }
        match self.mode {
            Mode::EngineMatch => false,
            Mode::VsEngine => board.turn() == self.player_color,
            _ => true,
        }
    }

    /// Play (start/resume the match) is a match-only transport,
    /// mirroring the egui match panel: in Analysis/VsEngine/Two
    /// it must stay disabled so it can never start the
    /// engine-vs-engine runner on the shared board.
    fn play_enabled(&self) -> bool {
        self.mode == Mode::EngineMatch && (!self.match_running || self.match_paused)
    }

    /// Pause/Stop control a match that exists, in any mode: a
    /// match paused in the background by a mode change must stay
    /// pausable/resumable and stoppable from Analysis/VsEngine
    /// too (owner report) — only starting one is match-only.
    fn pause_enabled(&self) -> bool {
        self.match_running
    }

    fn stop_enabled(&self) -> bool {
        self.match_running
    }

    fn can_hint(&self) -> bool {
        !self.match_background_frozen()
            && !self.is_game_over()
            && self.mode != Mode::EngineMatch
            && self.opponent_pending.is_none()
            && (self.mode != Mode::VsEngine || self.board.turn() == self.player_color)
    }

    fn thinking_best(&self) -> Option<&Candidate> {
        if self.mode == Mode::EngineMatch {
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

    fn board_side_labels(&self) -> [(PieceColor, String); 2] {
        let name_for = |color: PieceColor| -> String {
            match self.mode {
                Mode::EngineMatch => {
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
            Mode::EngineMatch => true,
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
            Mode::EngineMatch => self.match_running && !self.match_paused,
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
                if self.mode == Mode::EngineMatch {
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

    fn cancel_searches(&mut self) {
        if let Some(p) = &self.analysis_pending {
            p.cancel.store(true, Ordering::Relaxed);
        }
        if let Some(p) = &self.opponent_pending {
            p.cancel.store(true, Ordering::Relaxed);
        }
        self.analysis_pending = None;
        self.opponent_pending = None;
        self.thinking_started = None;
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
        self.request_counter += 1;
        let id = self.request_counter;
        let cancel = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(Mutex::new(ProgressSnap {
            depth: 0,
            nodes: 0,
            top: Vec::new(),
        }));
        if self.thinking_started.is_none() || self.thinking_engine != Some(engine_id) {
            self.thinking_started = Some(Instant::now());
        }
        self.thinking_engine = Some(engine_id);
        self.thinking_max_depth = depth;
        let pending = PendingSearch {
            id,
            engine_id,
            cancel: cancel.clone(),
            progress: progress.clone(),
        };
        match kind {
            JobKind::Opponent => self.opponent_pending = Some(pending),
            JobKind::Analysis { .. } => self.analysis_pending = Some(pending),
        }
        let fen = self.board.to_fen();
        let seed = seed_now(id);
        let tx = self.event_tx.clone();
        std::thread::spawn(move || {
            let data = blocking_search(fen, engine_id, purpose, multipv, depth, time_ms, seed, cancel, progress);
            let _ = tx.send(UiEvent::SearchDone {
                id,
                kind,
                data,
            });
        });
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
        let engine_id = static_id(&self.settings.analysis_engine.clone());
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
        let engine_id = static_id(&self.settings.opponent_engine.clone());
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
        if self.match_background_frozen() || self.is_game_over() || self.mode == Mode::EngineMatch {
            return;
        }
        match self.mode {
            Mode::VsEngine => {
                if self.board.turn() != self.player_color {
                    let same_engine = self.settings.opponent_engine == self.settings.analysis_engine;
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
                if self.settings.analysis_on {
                    self.start_analysis(false);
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
        if self.view_ply.is_some() || self.mode == Mode::EngineMatch || self.is_game_over() {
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

    fn reset_board(&mut self) {
        self.forfeited = None;
        self.clear_view();
        self.coach_message = None;
        self.pending_coach = None;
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
        if self.match_paused && self.mode != Mode::EngineMatch {
            self.set_mode(Mode::EngineMatch);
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
        self.thinking_started = None;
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
        if self.mode == Mode::EngineMatch || self.match_background_frozen() {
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
        // Mode changes pause a running match instead of cancelling
        // it: the runner stays alive (paused) and Play resumes it.
        if self.match_running && !self.match_paused {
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
        };
        self.save_settings();
        log::add(&format!("mode -> {:?}", self.mode));
        self.selected = None;
        self.targets.clear();
        self.hint_move = None;
        self.after_position_change();
    }

    fn load_fen(&mut self, fen: &str) {
        match AppBoard::from_fen(fen) {
            Ok(b) => {
                self.cancel_searches();
                self.stop_match_internal();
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
    /// mirrors egui's `show_error` (AGENTS.md §Error dialogs). Every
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
        let action_label =
            error_action_label(&self.lang, &action, &self.settings.match_white.clone());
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
        text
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
        if self.mode == Mode::EngineMatch && !self.match_records.is_empty() {
            let label = self.budget().label();
            return match_mod::match_pgn(&self.match_records, &label, self.match_seed);
        }
        let mut out = String::new();
        out.push_str("[Event \"SimpleChess\"]\n");
        let (white_lbl, black_lbl) = match self.mode {
            Mode::VsEngine => {
                let opp = engine_name_of(&self.settings.opponent_engine);
                if self.player_color == PieceColor::White {
                    ("White".to_string(), opp)
                } else {
                    (opp, "White".to_string())
                }
            }
            Mode::EngineMatch => (
                engine_name_of(&self.settings.match_white),
                engine_name_of(&self.settings.match_black),
            ),
            _ => ("White".to_string(), "Black".to_string()),
        };
        out.push_str(&format!("[White \"{white_lbl}\"]\n"));
        out.push_str(&format!("[Black \"{black_lbl}\"]\n"));
        out.push_str(&format!("[Result \"{}\"]\n\n", self.result_token()));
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
        out.push_str(&format!("{line}{}\n", self.result_token()));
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
        let Some(dir) = games_dir() else {
            return Vec::new();
        };
        let Ok(entries) = std::fs::read_dir(&dir) else {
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
                .and_then(|t| GameSave::parse(&t).ok())
                .map(|g| g.history_uci.len())
                .unwrap_or(0);
            let stem = path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            rows.push((stem, log::format_timestamp(modified), plies, modified));
        }
        rows.sort_by(|a, b| b.3.cmp(&a.3));
        rows.into_iter().map(|(s, d, p, _)| (s, d, p)).collect()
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
                PieceColor::White => "white".into(),
                PieceColor::Black => "black".into(),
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
        log::add(&format!(
            "saved game {name} ({} plies) to {}",
            save.history_uci.len(),
            path.display()
        ));
        Ok(path)
    }

    /// Save button flow (egui parity): an existing file first asks
    /// for overwrite confirmation inside the same dialog.
    fn save_game_flow(&mut self) {
        let sanitized = sanitize_game_name(&self.game_name.clone());
        let exists = games_dir()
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
        let dir = games_dir().ok_or_else(|| "data directory unavailable".to_string())?;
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
        if let Some(dir) = games_dir() {
            let path = dir.join(format!("{}.json", sanitize_game_name(stem)));
            let _ = std::fs::remove_file(&path);
            log::add(&format!("deleted saved game {stem}"));
            self.refresh_game_files_window();
        }
    }

    /// Arrow to draw on the board (egui parity): the Hint move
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
        if self.mode == Mode::EngineMatch {
            self.last_move
        } else {
            None
        }
    }

    /// Record the analyzed evaluation for the current ply (human
    /// modes): pads with the last value when analysis was off for
    /// some positions, replaces on re-analysis of the same ply.
    fn record_human_eval(&mut self, score: Score) {
        if self.mode == Mode::EngineMatch {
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
    }

    fn current_eval_trace(&self) -> &[i32] {
        if self.mode == Mode::EngineMatch {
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
        if self.mode != Mode::EngineMatch || self.match_total == 0 {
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
        eval_commands(self.current_eval_trace(), 328.0, 110.0)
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
        let now = Instant::now();
        if let Some(t) = self.last_bounds_check {
            if now.duration_since(t) < Duration::from_secs(1) {
                return;
            }
        }
        self.last_bounds_check = Some(now);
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
        if (w, h, x, y)
            != (
                self.settings.window_width,
                self.settings.window_height,
                self.settings.window_x,
                self.settings.window_y,
            )
        {
            self.settings.window_width = w;
            self.settings.window_height = h;
            self.settings.window_x = x;
            self.settings.window_y = y;
            self.save_settings();
        }
    }

    fn state_signature(&self) -> String {
        format!(
            "{}|{:?}|{}|{}|{}|{}|{:?}|{}|{}|{}",
            self.board.to_fen(),
            self.mode,
            self.history.len(),
            self.candidates.first().map(|c| c.move_uci.as_str()).unwrap_or(""),
            self.search_depth,
            self.opponent_pending.is_some() || self.analysis_pending.is_some(),
            self.selected,
            self.match_records.len(),
            self.match_running,
            self.engine_status,
        )
    }

    fn snapshot_json(&self) -> String {
        let mode = match self.mode {
            Mode::VsEngine => "engine",
            Mode::EngineMatch => "match",
            Mode::Analysis => "analysis",
            Mode::TwoPlayers => "two",
        };
        let esc = crate::app::json_escape;
        let mut cands = String::new();
        for c in &self.candidates {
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
        let history: Vec<String> = self
            .history
            .iter()
            .map(|u| format!("\"{}\"", esc(u)))
            .collect();
        let standings: Vec<String> = match_mod::standings(&self.match_records)
            .iter()
            .map(|s| {
                format!(
                    "{{\"engine\":\"{}\",\"played\":{},\"wins\":{},\"draws\":{},\"losses\":{},\"points_x2\":{}}}",
                    esc(s.engine_id), s.played, s.wins, s.draws, s.losses, s.points_x2
                )
            })
            .collect();
        let records: Vec<String> = self
            .match_records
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
        let targets: Vec<String> = self
            .targets
            .iter()
            .map(|m| format!("\"{}\"", esc(&m.uci)))
            .collect();
        format!(
            "{{\n  \"timestamp_unix\": {},\n  \"version\": \"{}\",\n  \"mode\": \"{}\",\n  \"board_fen\": \"{}\",\n  \"turn\": \"{:?}\",\n  \"is_check\": {},\n  \"is_checkmate\": {},\n  \"is_stalemate\": {},\n  \"is_draw\": {},\n  \"status_text\": \"{}\",\n  \"history_uci\": [{}],\n  \"san_history\": [{}],\n  \"last_move\": {},\n  \"selected\": {},\n  \"legal_targets\": [{}],\n  \"hint_move\": {},\n  \"search_depth\": {},\n  \"opponent_pending\": {},\n  \"analysis_pending\": {},\n  \"player_color\": \"{:?}\",\n  \"flipped\": {},\n  \"candidates\": [{}],\n  \"thinking\": {{\"engine\": {}, \"nodes\": {}, \"max_depth\": {}, \"running\": {}, \"best_move\": {}, \"pv\": [{}]}},\n  \"coach_message\": {},\n  \"hanging\": [{}],\n  \"engine_status\": \"{}\",\n  \"settings\": {{\"level\": {}, \"language\": \"{}\", \"theme\": \"{}\", \"opponent_engine\": \"{}\", \"analysis_engine\": \"{}\", \"analysis_on\": {}, \"coach_on\": {}, \"show_hints\": {}, \"match_white\": \"{}\", \"match_black\": \"{}\"}},\n  \"match\": {{\"running\": {}, \"current\": {}, \"total\": {}, \"records\": [{}], \"standings\": [{}]}},\n  \"log_file\": {}\n}}\n",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0),
            crate::version::FULL,
            mode,
            esc(&self.board.to_fen()),
            self.board.turn(),
            self.board.is_check(),
            self.board.is_checkmate(),
            self.board.is_stalemate(),
            self.board.is_draw(),
            esc(&self.status_text()),
            history.join(","),
            self.san_history
                .iter()
                .map(|u| format!("\"{}\"", esc(u)))
                .collect::<Vec<_>>()
                .join(","),
            self.last_move
                .map(|(f, t)| format!("\"{}-{}\"", f.to_uci(), t.to_uci()))
                .unwrap_or_else(|| "null".into()),
            self.selected
                .map(|s| format!("\"{}\"", s.to_uci()))
                .unwrap_or_else(|| "null".into()),
            targets.join(","),
            self.hint_move
                .as_ref()
                .map(|h| format!("\"{}\"", esc(h)))
                .unwrap_or_else(|| "null".into()),
            self.search_depth,
            self.opponent_pending.is_some(),
            self.analysis_pending.is_some(),
            self.player_color,
            self.settings.flipped,
            cands,
            self.thinking_engine
                .map(|e| format!("\"{}\"", esc(e)))
                .unwrap_or_else(|| "null".into()),
            self.thinking_nodes,
            self.thinking_max_depth,
            self.thinking_started.is_some(),
            self.thinking_best()
                .map(|c| format!("\"{}\"", esc(&c.move_uci)))
                .unwrap_or_else(|| "null".into()),
            self.thinking_best()
                .map(|c| {
                    c.pv.iter()
                        .map(|m| format!("\"{}\"", esc(m)))
                        .collect::<Vec<_>>()
                        .join(",")
                })
                .unwrap_or_default(),
            self.coach_message
                .as_ref()
                .map(|m| format!("\"{}\"", esc(m)))
                .unwrap_or_else(|| "null".into()),
            self.hanging
                .iter()
                .map(|h| format!("\"{}\"", h.square.to_uci()))
                .collect::<Vec<_>>()
                .join(","),
            esc(&self.engine_status),
            self.settings.level,
            esc(&self.settings.language),
            esc(&self.settings.theme),
            esc(&self.settings.opponent_engine),
            esc(&self.settings.analysis_engine),
            self.settings.analysis_on,
            self.settings.coach_on,
            self.settings.show_hints,
            esc(&self.settings.match_white),
            esc(&self.settings.match_black),
            self.match_running,
            self.match_current,
            self.match_total,
            records.join(","),
            standings.join(","),
            match crate::log::file_path() {
                Some(p) => format!("\"{}\"", esc(&p)),
                None => "null".into(),
            },
        )
    }

    fn write_state_if_changed(&mut self) {
        if let Some(t) = self.last_snapshot_check {
            if t.elapsed() < Duration::from_millis(200) {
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

    fn board_ascii(&self) -> String {
        let mut out = String::new();
        for rank in (0..8u8).rev() {
            out.push_str(&format!("{} ", rank + 1));
            for file in 0..8u8 {
                let sq = AppSquare::from_coords(file, rank);
                match self.board.piece_at(sq) {
                    Some((PieceColor::White, kind)) => out.push(kind.letter()),
                    Some((PieceColor::Black, kind)) => {
                        out.push_str(&kind.letter().to_lowercase().to_string())
                    }
                    None => out.push('.'),
                }
                out.push(' ');
            }
            out.push('\n');
        }
        out.push_str("  a b c d e f g h");
        out
    }

    /// Execute one console/feedback command; returns (reply, quit).
    fn execute_console(&mut self, raw: &str) -> (String, bool) {
        let line = raw.trim();
        if line.is_empty() {
            return (String::new(), false);
        }
        log::add(&format!("console: {line}"));
        let (cmd, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let rest = rest.trim();
        let mut out = String::new();
        match cmd {
            "help" => out.push_str(
                "commands: ping | state | fen | board | moves | eval | engines | settings | log [N] | new [white|black|random] | undo | hint | mode <vs|match|analysis|two> | load <FEN> | matchengines <white> <black> | startmatch | stopmatch | quit\n",
            ),
            "ping" => out.push_str("pong\n"),
            "state" => {
                out.push_str(&self.snapshot_json());
                if !out.ends_with('\n') {
                    out.push('\n');
                }
            }
            "fen" => out.push_str(&format!("{}\n", self.board.to_fen())),
            "board" => out.push_str(&format!("{}\n", self.board_ascii())),
            "moves" => out.push_str(&format!(
                "{}\n",
                if self.history.is_empty() {
                    "(none)".to_string()
                } else {
                    self.history.join(" ")
                }
            )),
            "eval" => {
                if self.candidates.is_empty() {
                    out.push_str(&format!(
                        "no candidates yet (pending: opponent={} analysis={})\n",
                        self.opponent_pending.is_some(),
                        self.analysis_pending.is_some()
                    ));
                } else {
                    for c in &self.candidates {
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
                        self.tr(info.description_key, &[])
                    ));
                }
            }
            "settings" => out.push_str(&format!("{}\n", self.settings.to_json().trim())),
            "log" => {
                let n: usize = rest.parse().unwrap_or(20);
                let lines = crate::log::lines();
                for l in lines.iter().rev().take(n.max(1)).rev() {
                    out.push_str(&format!("{l}\n"));
                }
            }
            "new" => match rest {
                "white" | "black" | "random" => self.new_game_as(rest),
                _ => self.new_game(),
            },
            "undo" => self.undo(),
            "hint" => {
                let before = self.hint_move.clone();
                if self.can_hint() {
                    self.start_analysis(true);
                }
                out.push_str(&format!(
                    "hint: {}\n",
                    self.hint_move.clone().or(before).unwrap_or_else(|| "(searching)".into())
                ));
            }
            "mode" => match rest {
                "vs" => self.set_mode(Mode::VsEngine),
                "match" => self.set_mode(Mode::EngineMatch),
                "analysis" => self.set_mode(Mode::Analysis),
                "two" => self.set_mode(Mode::TwoPlayers),
                _ => out.push_str("usage: mode <vs|match|analysis|two>\n"),
            },
            "load" => {
                self.fen_input = rest.to_string();
                self.load_fen(rest);
                if self.engine_status.is_empty() {
                    out.push_str(&format!("loaded {}\n", self.board.to_fen()));
                } else {
                    out.push_str(&format!("error: {}\n", self.engine_status.clone()));
                }
            }
            "matchengines" => {
                let parts: Vec<&str> = rest.split_whitespace().collect();
                let ids = engines::engine_ids();
                if parts.len() == 2
                    && ids.contains(&parts[0])
                    && ids.contains(&parts[1])
                {
                    self.settings.match_white = parts[0].to_string();
                    self.settings.match_black = parts[1].to_string();
                    self.save_settings();
                    out.push_str(&format!(
                        "match engines: white={} black={}\n",
                        self.settings.match_white, self.settings.match_black
                    ));
                } else {
                    out.push_str("error: usage: matchengines <white-id> <black-id> (two registered engines)\n");
                }
            }
            "startmatch" => {
                self.set_mode(Mode::EngineMatch);
                self.start_match();
                if self.match_running {
                    out.push_str(&format!(
                        "match started: {} vs {} games={}\n",
                        self.settings.match_white, self.settings.match_black, self.match_games
                    ));
                } else {
                    out.push_str(&format!("error: {}\n", self.engine_status.clone()));
                }
            }
            "stopmatch" => {
                log::add("match stopped by user");
                self.stop_match_internal();
                out.push_str("match stopped\n");
            }
            "quit" | "exit" => {
                out.push_str("bye\n");
                return (out, true);
            }
            other => out.push_str(&format!("unknown command '{other}' — type 'help'\n")),
        }
        (out, false)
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
        self.eval_trace.clear();
        self.reset_board();
        let budget = self.budget();
        let seed = seed_now(77).max(1);
        self.match_seed = seed;
        self.match_white_id = static_id(&self.settings.match_white.clone());
        self.match_black_id = static_id(&self.settings.match_black.clone());
        let eval_engine = Arc::new(Mutex::new(static_id(&self.settings.analysis_engine.clone())));
        let pause = Arc::new(AtomicBool::new(false));
        let cancel = Arc::new(AtomicBool::new(false));
        let req = MatchRequest {
            match_id,
            engine_a: self.match_white_id,
            engine_b: self.match_black_id,
            games: self.match_games,
            start_fen: self.board.to_fen(),
            budget,
            max_plies: 200,
            seed,
            delay_ms: self.match_delay_ms,
            pause: pause.clone(),
            eval_engine,
        };
        log::add(&format!(
            "match start {} vs {} games={} budget={}",
            req.engine_a,
            req.engine_b,
            req.games,
            req.budget.label()
        ));
        self.match_cancel = Some(cancel.clone());
        self.match_pause = Some(pause);
        let tx = self.event_tx.clone();
        std::thread::spawn(move || {
            let tx2 = tx.clone();
            let games = match_mod::run_match(&req, &cancel, move |p| {
                let ev = match p {
                    MatchProgress::GameStarted { game_index, white, black, fen } => {
                        MatchEventMsg::GameStarted { match_id, game_index, white, black, fen }
                    }
                    MatchProgress::MovePlayed { game_index, ply, uci, engine_id, nodes, score, book } => {
                        MatchEventMsg::MovePlayed { match_id, game_index, ply, uci, engine_id, nodes, score, book }
                    }
                    MatchProgress::SearchProgress { engine_id, depth, nodes, candidates } => {
                        MatchEventMsg::SearchProgress { match_id, engine_id, depth, nodes, candidates }
                    }
                    MatchProgress::GameEnded { record } => {
                        MatchEventMsg::GameEnded { match_id, record }
                    }
                };
                let _ = tx2.send(UiEvent::Match(ev));
            });
            let _ = tx.send(UiEvent::Match(MatchEventMsg::Ended { match_id, games }));
        });
    }

    fn on_match_event(&mut self, ev: MatchEventMsg) {
        match ev {
            MatchEventMsg::GameStarted { match_id, game_index, white, black, fen } => {
                if match_id != self.match_counter {
                    return;
                }
                self.match_current = game_index + 1;
                if let Ok(b) = AppBoard::from_fen(&fen) {
                    self.board = b;
                }
                self.history.clear();
                self.san_history.clear();
                self.game_start_fullmove = self.board.fullmove_number();
                self.game_start_fen = fen;
                self.fen_stack.clear();
                self.last_move = None;
                self.selected = None;
                self.targets.clear();
                self.match_white_id = white;
                self.match_black_id = black;
                self.thinking_engine = Some(if self.board.turn() == PieceColor::White { white } else { black });
                self.thinking_nodes = 0;
                self.search_depth = 0;
                self.match_eval = None;
                self.eval_trace.clear();
                self.clear_view();
                self.human_eval.clear();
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
                    self.play_recorded(m, false);
                }
                log::add(&format!("match g{} ply{} {} {}", game_index + 1, ply, engine_id, uci));
                self.thinking_engine = Some(if engine_id == self.match_white_id {
                    self.match_black_id
                } else {
                    self.match_white_id
                });
                self.thinking_nodes = nodes;
                self.book_active = book;
                self.match_eval = Some(score);
                if !book {
                    self.eval_trace.push(score.white_value().clamp(-1500, 1500));
                }
                self.match_candidates.clear();
                self.thinking_started = Some(Instant::now());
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
        if let Err((bad_uci, why)) = validate_ranked(&self.board, &data.ranked) {
            let engine_id = match kind {
                JobKind::Opponent => self.settings.opponent_engine.clone(),
                JobKind::Analysis { .. } => self.settings.analysis_engine.clone(),
            };
            log::add(&format!("engine fault {engine_id}: {why} move='{bad_uci}'"));
            let msg = self.tr(
                "error.illegal_move_message",
                &[&engine_name_of(&engine_id), &bad_uci],
            );
            if kind == JobKind::Opponent {
                self.forfeited = Some(msg.clone());
            }
            self.engine_status = msg.clone();
            self.show_error(
                self.tr("error.illegal_move", &[]),
                msg,
                self.tr("error.illegal_hint", &[]),
                if kind == JobKind::Opponent {
                    SlintErrorAction::ResetPosition
                } else {
                    SlintErrorAction::Dismiss
                },
            );
            return;
        }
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
                    self.apply_engine_uci(&data.chosen.clone());
                }
                if !self.is_game_over() && self.settings.analysis_on && self.mode == Mode::VsEngine {
                    self.start_analysis(false);
                }
            }
            JobKind::Analysis { hint } => {
                let engine_id = self.settings.analysis_engine.clone();
                let after_cands = data.top.clone();
                if self.is_eval_engine(&engine_id) {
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
        let port_spec = resolve_port_spec(port_override);
        if console_enabled || port_spec.is_some() {
            let (tx, rx) = mpsc::channel::<crate::feedback::ConsoleMsg>();
            self.console_rx = Some(Arc::new(Mutex::new(rx)));
            if console_enabled {
                spawn_stdin_console(tx.clone());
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
    }
}

fn resolve_port_spec(override_arg: Option<String>) -> Option<String> {
    if let Some(v) = override_arg {
        return if v == "off" { None } else { Some(v) };
    }
    if let Ok(v) = std::env::var("SIMPLECHESS_BIND") {
        return if v == "off" { None } else { Some(v) };
    }
    if let Ok(v) = std::env::var("SIMPLECHESS_PORT") {
        if v == "off" {
            return None;
        }
        return if v.contains(':') {
            Some(v)
        } else {
            Some(format!("0.0.0.0:{v}"))
        };
    }
    Some("127.0.0.1:8765".to_string())
}

fn spawn_stdin_console(tx: mpsc::Sender<crate::feedback::ConsoleMsg>) {
    std::thread::spawn(move || {
        use std::io::BufRead;
        let stdin = std::io::stdin();
        for line in stdin.lock().lines() {
            match line {
                Ok(l) => {
                    if tx.send(crate::feedback::ConsoleMsg::Line(l)).is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    });
}

fn snapshot_path() -> Option<PathBuf> {
    match std::env::var("SIMPLECHESS_STATE_FILE") {
        Ok(v) if v == "off" => None,
        Ok(p) => Some(PathBuf::from(p)),
        Err(_) => Settings::data_dir().map(|d| d.join("state.json")),
    }
}

fn blocking_search(
    fen: String,
    engine_id: EngineId,
    purpose: SearchPurpose,
    multipv: u32,
    depth: u32,
    time_ms: u64,
    seed: u64,
    cancel: Arc<AtomicBool>,
    progress: Arc<Mutex<ProgressSnap>>,
) -> Option<DoneData> {
    let mut eng = engines::create_engine(engine_id)?;
    let board = AppBoard::from_fen(&fen).ok()?;
    let req = SearchRequest {
        engine_id,
        fen,
        request_id: 1,
        purpose,
        multipv,
        max_depth: depth,
        time_ms,
        seed,
    };
    let progress_cb = move |d: u32, c: &[Candidate], n: u64| {
        if let Ok(mut g) = progress.lock() {
            *g = ProgressSnap {
                depth: d,
                nodes: n,
                top: c.iter().take(3).cloned().collect(),
            };
        }
    };
    let mut ctx = SearchContext::with_progress(
        Instant::now() + Duration::from_millis(time_ms.max(1)),
        &cancel,
        &progress_cb,
    );
    let out: SearchOutput = eng.search(&board, &req, &mut ctx)?;
    let chosen = if out.ranked.is_empty() {
        String::new()
    } else {
        let idx = choose_candidate(&out.ranked, &purpose, seed);
        out.ranked.get(idx).map(|c| c.move_uci.clone()).unwrap_or_default()
    };
    let top: Vec<Candidate> = out
        .ranked
        .iter()
        .take(multipv.max(1) as usize)
        .cloned()
        .collect();
    Some(DoneData {
        ranked: out.ranked,
        top,
        depth: out.depth,
        nodes: out.nodes,
        chosen,
    })
}

fn blend(base: slint::Color, over: slint::Color) -> slint::Color {
    let a = over.alpha() as f32 / 255.0;
    slint::Color::from_rgb_u8(
        ((base.red() as f32) * (1.0 - a) + (over.red() as f32) * a) as u8,
        ((base.green() as f32) * (1.0 - a) + (over.green() as f32) * a) as u8,
        ((base.blue() as f32) * (1.0 - a) + (over.blue() as f32) * a) as u8,
    )
}

fn square_bg(state: &UiState, sq: AppSquare) -> slint::Color {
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
    let is_target = state
        .targets
        .iter()
        .any(|m| m.to == sq && state.selected == Some(m.from));
    if is_target {
        c = blend(c, slint::Color::from_argb_u8(110, 46, 125, 91));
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
    // legend (top), mirroring egui's draw_score_chart margins.
    // Y scales to the current max points (egui), X to total games.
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

/// SVG path for the per-ply eval trace (White perspective, clamped
/// to ±1500 cp by the caller), zero line at vertical centre.
/// Eval-chart axis scale (egui parity): trace max rounded up to
/// the next 100, at least 100, capped at 1500. Shared by the line
/// geometry and the +/0/- labels so they always agree.
fn eval_chart_max(trace: &[i32]) -> i32 {
    ((trace.iter().map(|v| v.abs()).max().unwrap_or(100).max(100) + 99) / 100 * 100).min(1500)
}

fn eval_commands(trace: &[i32], width: f32, height: f32) -> String {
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
        let y = mid - (*v as f32 / eval_chart_max(trace) as f32) * (mid - pad);
        out.push_str(&format!(" L {x:.1} {y:.1}"));
    }
    out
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

fn refresh(ui: &AppWindow, state: &UiState) {
    // Squares in display order (row 0 = top of the window).
    let disp_board = state.display_board();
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
                bg: square_bg(state, sq),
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
    // Only reset the squares model when the board/selection actually
    // changed: rebuilding it on every 50 ms poll would recreate the
    // square elements under the mouse and cancel TouchArea clicks.
    let sig = format!(
        "{}|{}|{}|{}|{}|{}",
        state.display_board().to_fen(),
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
    );
    {
        let mut cached = state.squares_sig.borrow_mut();
        if *cached != sig {
            *cached = sig;
            ui.set_squares(slint::ModelRc::new(slint::VecModel::from(squares)));
        }
    }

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
    ui.set_status(status.into());

    let labels = state.board_side_labels();
    ui.set_top_label(
        format!("{}: {}", state.color_name(labels[0].0), labels[0].1).into(),
    );
    ui.set_bottom_label(
        format!("{}: {}", state.color_name(labels[1].0), labels[1].1).into(),
    );
    ui.set_top_turn(state.turn_highlight(labels[0].0));
    ui.set_bottom_turn(state.turn_highlight(labels[1].0));
    ui.set_top_spinner(state.cpu_thinking(labels[0].0));
    ui.set_bottom_spinner(state.cpu_thinking(labels[1].0));
    ui.set_spinner_step(state.spinner_step());

    let share = state.eval_white_share().clamp(0.01, 0.99);
    let white_px = (share * 512.0) as f32;
    // Segment heights are color shares; the .slint layout swaps
    // their order when flipped so white stays on White's side.
    ui.set_eval_white_h(white_px);
    ui.set_eval_black_h(512.0 - white_px);

    ui.set_mode(mode_index(state.mode));
    ui.set_level(state.settings.level as i32);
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
    ui.set_opponent_index(engine_index(&state.settings.opponent_engine));
    ui.set_analysis_index(engine_index(&state.settings.analysis_engine));
    ui.set_language_index(language_index(&state.settings.language));
    ui.set_theme_index(theme_index(&state.settings.theme));
    ui.set_win_theme(state.settings.theme.as_str().into());
    ui.set_analysis_on(state.settings.analysis_on);
    ui.set_coach_on(state.settings.coach_on);
    ui.set_show_hints(state.settings.show_hints);
    ui.set_can_hint(state.can_hint());
    // Match charts (pinned block above the panel scroll area,
    // egui parity): score series + per-ply eval trace.
    // Charts: score-by-game in match mode; the eval trace shows in
    // every mode (match trace in EngineMatch, per-ply analysis
    // values in human modes).
    let show_charts = state.mode == Mode::EngineMatch && state.match_total > 0;
    let eval_trace = state.current_eval_trace();
    ui.set_show_eval_chart(!eval_trace.is_empty());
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
                    fmt_half(fin(&series.points_a))
                )
                .into(),
            );
            ui.set_score_chart_legend_b(
                format!(
                    "{} {}",
                    engine_name_of(series.engine_b),
                    fmt_half(fin(&series.points_b))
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
    let max_abs = eval_chart_max(eval_trace);
    ui.set_eval_chart_top_label(format!("+{max_abs}").into());
    ui.set_eval_chart_bottom_label(format!("-{max_abs}").into());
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
    ui.set_match_white_index(engine_index(&state.settings.match_white));
    ui.set_match_black_index(engine_index(&state.settings.match_black));
    ui.set_match_games_index(
        MATCH_GAME_PRESETS
            .iter()
            .position(|g| *g == state.match_games)
            .unwrap_or(0) as i32,
    );

    // Side-panel sections (egui disposition): pinned score above,
    // scrollable opening/material/coach/thinking/history/match/
    // FEN/engines sections below.
    let score_text = state
        .candidates
        .first()
        .map(|best| (best.score, state.search_depth))
        .or_else(|| {
            if state.mode == Mode::EngineMatch {
                state.match_eval.map(|s| (s, state.search_depth))
            } else {
                None
            }
        })
        .map(|(score, depth)| {
            format!(
                "{} · {} {}",
                score.format(),
                state.tr("app.depth_label", &[]),
                depth
            )
        });
    ui.set_show_score(score_text.is_some());
    ui.set_score_text(score_text.unwrap_or_default().into());
    // Green board arrow (Hint or last match move, egui geometry:
    // 64px cells, tail/tip inset 0.18 cell, head 0.22 x 0.13 cell).
    let (arrow_line, arrow_head) = match state.arrow_move() {
        Some((from, to)) => {
            let center = |sq: AppSquare| {
                let col = if state.settings.flipped {
                    7 - sq.file()
                } else {
                    sq.file()
                };
                let row = if state.settings.flipped {
                    sq.rank()
                } else {
                    7 - sq.rank()
                };
                ((col as f32 + 0.5) * 64.0, (row as f32 + 0.5) * 64.0)
            };
            let (ax, ay) = center(from);
            let (bx, by) = center(to);
            let dx = bx - ax;
            let dy = by - ay;
            let len = (dx * dx + dy * dy).sqrt().max(1.0);
            let (ux, uy) = (dx / len, dy / len);
            let tip = (bx - ux * 64.0 * 0.18, by - uy * 64.0 * 0.18);
            let tail = (ax + ux * 64.0 * 0.18, ay + uy * 64.0 * 0.18);
            let perp = (-uy, ux);
            let h1 = (
                tip.0 - ux * 64.0 * 0.22 + perp.0 * 64.0 * 0.13,
                tip.1 - uy * 64.0 * 0.22 + perp.1 * 64.0 * 0.13,
            );
            let h2 = (
                tip.0 - ux * 64.0 * 0.22 - perp.0 * 64.0 * 0.13,
                tip.1 - uy * 64.0 * 0.22 - perp.1 * 64.0 * 0.13,
            );
            (
                format!("M {:.1} {:.1} L {:.1} {:.1}", tail.0, tail.1, tip.0, tip.1),
                format!(
                    "M {:.1} {:.1} L {:.1} {:.1} L {:.1} {:.1} Z",
                    tip.0, tip.1, h1.0, h1.1, h2.0, h2.1
                ),
            )
        }
        None => (String::new(), String::new()),
    };
    ui.set_board_arrow(arrow_line.into());
    ui.set_board_arrow_head(arrow_head.into());
    ui.set_opening_text(
        analysis::opening_key(&state.history)
            .map(|key| state.tr(key, &[]))
            .unwrap_or_default()
            .into(),
    );
    let mat = analysis::material_info(&state.board);
    let caps = |v: &[PieceKind]| -> String {
        v.iter().map(|k| k.letter().to_string()).collect::<Vec<_>>().join("")
    };
    let caps_text = if mat.captured_by_white.is_empty() && mat.captured_by_black.is_empty() {
        String::new()
    } else {
        format!(" · {}/{}", caps(&mat.captured_by_white), caps(&mat.captured_by_black))
    };
    ui.set_material_text(
        format!(
            "{}: {:+.1}{}",
            state.tr("app.material", &[]),
            mat.diff_cp as f64 / 100.0,
            caps_text
        )
        .into(),
    );
    ui.set_show_coach(state.coach_message.is_some());
    ui.set_coach_text(state.coach_message.clone().unwrap_or_default().into());
    let mut thinking = String::new();
    if let Some(eid) = state.thinking_engine {
        let depth_text = if state.search_depth == 0 && state.thinking_max_depth > 0 {
            format!("<={}", state.thinking_max_depth)
        } else if state.thinking_max_depth > 0 {
            format!("{}/{}", state.search_depth, state.thinking_max_depth)
        } else if state.search_depth > 0 {
            state.search_depth.to_string()
        } else {
            "…".to_string()
        };
        if state.book_active {
            thinking.push_str(&format!("{} · {}\n", engine_name_of(eid), depth_text));
        } else {
            thinking.push_str(&format!(
                "{} · {} {}\n",
                engine_name_of(eid),
                state.tr("app.depth_label", &[]),
                depth_text
            ));
        }
        let elapsed = state
            .thinking_started
            .map(|t| t.elapsed().as_secs_f64())
            .unwrap_or(0.0);
        thinking.push_str(&format!(
            "{}: {} · {}: {:.1}s\n",
            state.tr("app.nodes", &[]),
            crate::app::format_nodes(state.thinking_nodes),
            state.tr("app.elapsed", &[]),
            elapsed
        ));
        if let Some(best) = state.thinking_best() {
            let san = state
                .board
                .legal_moves()
                .into_iter()
                .find(|m| m.uci == best.move_uci)
                .map(|m| state.board.san_of(&m))
                .unwrap_or_else(|| best.move_uci.clone());
            thinking.push_str(&format!(
                "{}: {} {}\n",
                state.tr("app.best_so_far", &[]),
                san,
                best.score.format()
            ));
            thinking.push_str(&format!("pv: {}\n", pv_san_line(&state.board, &best.pv)));
        }
    }
    ui.set_show_thinking(state.thinking_engine.is_some());
    // Publish the thinking text at intervals (owner request):
    // at most every 400ms, but immediately on a depth change or
    // when the search ends, so the PV line stays readable
    // instead of being rewritten on every 50ms poll.
    let mut sig = state.thinking_sig.borrow_mut();
    let mut at = state.thinking_at.borrow_mut();
    let mut last_depth = state.thinking_depth.borrow_mut();
    let due = state.thinking_engine.is_none()
        || sig.is_empty()
        || *last_depth != state.search_depth
        || at.map_or(true, |t| {
            t.elapsed() >= std::time::Duration::from_millis(400)
        });
    if due {
        *sig = thinking;
        *at = Some(Instant::now());
        *last_depth = state.search_depth;
    }
    let published = sig.clone();
    drop(sig);
    drop(at);
    drop(last_depth);
    ui.set_thinking_text(published.into());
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
    let in_match = state.mode == Mode::EngineMatch;
    ui.set_match_progress_text(
        if in_match && state.match_total > 0 {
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
    let standings_text = if in_match {
        match_mod::standings(&state.match_records)
            .iter()
            .map(|s| {
                let pts = fmt_half(s.points_x2 as f64 / 2.0);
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
    ui.set_standings_text(standings_text.into());
    let mark = |active: bool, label: String| {
        if active {
            format!("✓ {label}")
        } else {
            label
        }
    };
    ui.set_speed_instant_label(
        mark(state.match_delay_ms == 0, state.tr("app.speed_instant", &[])).into(),
    );
    ui.set_speed_watch_label(
        mark(state.match_delay_ms == 500, state.tr("app.speed_watch", &[])).into(),
    );
    ui.set_speed_calm_label(
        mark(state.match_delay_ms == 1500, state.tr("app.speed_calm", &[])).into(),
    );
    ui.set_play_enabled(state.play_enabled());
    ui.set_pause_enabled(state.pause_enabled());
    ui.set_stop_enabled(state.stop_enabled());
    ui.set_tip_pause(
        state
            .tr(if state.match_paused { "tip.resume" } else { "tip.pause" }, &[])
            .into(),
    );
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
            && state.mode != Mode::EngineMatch
            && !state.is_game_over()
            && !state.consistent_book_lines().is_empty(),
    );
    ui.set_board_flipped(state.settings.flipped);
    let engines_text = engines::all_engines()
        .iter()
        .map(|info| {
            format!(
                "{} {} — {}",
                engines::display_name(&info),
                info.version,
                state.tr(info.description_key, &[])
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    ui.set_engines_text(engines_text.into());
}

fn mode_index(m: Mode) -> i32 {
    match m {
        Mode::VsEngine => 0,
        Mode::EngineMatch => 1,
        Mode::Analysis => 2,
        Mode::TwoPlayers => 3,
    }
}

fn mode_from_index(i: i32) -> Mode {
    match i {
        1 => Mode::EngineMatch,
        2 => Mode::Analysis,
        3 => Mode::TwoPlayers,
        _ => Mode::VsEngine,
    }
}

fn engine_index(id: &str) -> i32 {
    engines::all_engines()
        .iter()
        .position(|i| i.id == id)
        .map(|i| i as i32)
        .unwrap_or(0)
}

fn engine_name_at(idx: i32) -> EngineId {
    engines::all_engines()
        .get(idx.max(0) as usize)
        .map(|i| i.id)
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

fn apply_labels(ui: &AppWindow, state: &UiState) {
    ui.set_new_game_label(state.tr("app.new_game", &[]).into());
    ui.set_undo_label(state.tr("app.undo", &[]).into());
    ui.set_flip_label(state.tr("app.flip", &[]).into());
    ui.set_hint_label(state.tr("app.hint", &[]).into());
    ui.set_difficulty_label(state.tr("app.difficulty", &[]).into());
    ui.set_opponent_label(state.tr("app.opponent_engine", &[]).into());
    ui.set_analysis_label(state.tr("app.analysis_engine", &[]).into());
    ui.set_language_label(state.tr("app.language", &[]).into());
    ui.set_theme_label(state.tr("app.theme", &[]).into());
    ui.set_load_label(state.tr("app.load_position", &[]).into());
    ui.set_mode_labels(slint::ModelRc::new(slint::VecModel::from(vec![
        slint::SharedString::from(state.tr("app.mode_vs", &[])),
        slint::SharedString::from(state.tr("app.mode_match", &[])),
        slint::SharedString::from(state.tr("app.mode_analysis", &[])),
        slint::SharedString::from(state.tr("app.mode_two", &[])),
    ])));
    ui.set_level_labels(slint::ModelRc::new(slint::VecModel::from(
        (1..=5u8)
            .map(|lvl| slint::SharedString::from(state.tr(&format!("app.level{lvl}"), &[])))
            .collect::<Vec<_>>(),
    )));
    ui.set_color_labels(slint::ModelRc::new(slint::VecModel::from(vec![
        slint::SharedString::from(state.tr("app.white", &[])),
        slint::SharedString::from(state.tr("app.black", &[])),
    ])));
    ui.set_engines(slint::ModelRc::new(slint::VecModel::from(
        engines::all_engines()
            .into_iter()
            .map(|i| slint::SharedString::from(engines::display_name(&i)))
            .collect::<Vec<_>>(),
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
    ui.set_opp_budget_kind_options(slint::ModelRc::new(slint::VecModel::from(vec![
        slint::SharedString::from(state.tr("app.budget_depth", &[])),
        slint::SharedString::from(state.tr("app.budget_time", &[])),
    ])));
    refresh_opp_budget_values(ui, state);
    ui.set_match_play_label(state.tr("app.play", &[]).into());
    ui.set_match_pause_label(state.tr("app.pause", &[]).into());
    ui.set_match_stop_label(state.tr("app.stop_match", &[]).into());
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
    ui.set_help_about_label(state.tr("help.about", &[]).into());
    ui.set_help_log_label(state.tr("help.show_log", &[]).into());
    ui.set_promotion_cancel_label(state.tr("dialog.close", &[]).into());
    ui.set_coach_heading_label(state.tr("view.coach", &[]).into());
    ui.set_thinking_label(state.tr("app.thinking", &[]).into());
    ui.set_history_label(state.tr("app.history", &[]).into());
    ui.set_games_label(state.tr("app.games", &[]).into());
    ui.set_budget_label(state.tr("app.budget", &[]).into());
    ui.set_standings_label(state.tr("app.standings", &[]).into());
    ui.set_engines_heading_label(state.tr("app.engines", &[]).into());
    ui.set_tip_new_game(state.tr("tip.new_game", &[]).into());
    ui.set_tip_undo(state.tr("tip.undo", &[]).into());
    ui.set_tip_flip(state.tr("tip.flip", &[]).into());
    ui.set_tip_hint(state.tr("tip.hint", &[]).into());
    ui.set_tip_play(state.tr("tip.play", &[]).into());
    ui.set_tip_pause(state.tr("tip.pause", &[]).into());
    ui.set_tip_stop(state.tr("tip.stop", &[]).into());
    ui.set_tip_history_back(state.tr("tip.history_back", &[]).into());
    ui.set_tip_history_forward(state.tr("tip.history_forward", &[]).into());
    ui.set_tip_opening_end(state.tr("tip.opening_end", &[]).into());
    ui.set_tip_random_opening(state.tr("tip.random_opening", &[]).into());
}

fn refresh_opp_budget_values(ui: &AppWindow, state: &UiState) {
    let opts: Vec<slint::SharedString> = if state.opp_budget_time {
        MATCH_TIME_PRESETS_MS
            .iter()
            .map(|v| slint::SharedString::from(format!("{v} ms")))
            .collect()
    } else {
        MATCH_DEPTH_PRESETS
            .iter()
            .map(|v| slint::SharedString::from(v.to_string()))
            .collect()
    };
    ui.set_opp_budget_value_options(slint::ModelRc::new(slint::VecModel::from(opts)));
}

fn poll(ui_weak: &slint::Weak<AppWindow>, state: &Rc<RefCell<UiState>>) {
    let Some(ui) = ui_weak.upgrade() else {
        return;
    };
    let mut st = state.borrow_mut();
    // Drain worker events.
    let mut events = Vec::new();
    loop {
        match st.event_rx.try_recv() {
            Ok(ev) => events.push(ev),
            Err(_) => break,
        }
    }
    for ev in events {
        match ev {
            UiEvent::SearchDone { id, kind, data, .. } => st.on_search_done(id, kind, data),
            UiEvent::Match(ev) => st.on_match_event(ev),
        }
    }
    // Drain feedback console commands.
    if let Some(rx) = st.console_rx.clone() {
        loop {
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

    let ui_weak = ui.as_weak();
    let st_press = state.clone();
    ui.on_square_pressed_at(move |x, y| {
        if let Some(ui) = ui_weak.upgrade() {
            if let Some(idx) = square_idx_at(x, y) {
                st_press.borrow_mut().press_square(idx);
            }
            refresh(&ui, &st_press.borrow());
        }
    });
    let ui_weak = ui.as_weak();
    let st_rel = state.clone();
    ui.on_square_released_at(move |x, y| {
        if let Some(ui) = ui_weak.upgrade() {
            if let Some(idx) = square_idx_at(x, y) {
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
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_mode_changed(move |idx| {
        if let Some(ui) = ui_weak.upgrade() {
            st.borrow_mut().set_mode(mode_from_index(idx));
            refresh(&ui, &st.borrow());
        }
    });
    let st = state.clone();
    ui.on_level_changed(move |lvl| {
        let mut s = st.borrow_mut();
        s.settings.level = lvl.clamp(1, 5) as u8;
        s.save_settings();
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
        s.settings.opponent_engine = engine_name_at(idx).to_string();
        s.save_settings();
    });
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_analysis_changed(move |idx| {
        if let Some(ui) = ui_weak.upgrade() {
            let mut s = st.borrow_mut();
            s.settings.analysis_engine = engine_name_at(idx).to_string();
            s.save_settings();
            s.after_position_change();
            drop(s);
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
            drop(s);
            apply_labels(&ui, &st.borrow());
            refresh(&ui, &st.borrow());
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
    });
    let st = state.clone();
    ui.on_focus_fen(move || {
        st.borrow().open_fen_dialog();
    });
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
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_match_play(move || {
        if let Some(ui) = ui_weak.upgrade() {
            let mut s = st.borrow_mut();
            if !s.play_enabled() {
                drop(s);
                refresh(&ui, &st.borrow());
                return;
            }
            if s.match_running {
                if s.match_paused {
                    if let Some(p) = &s.match_pause {
                        p.store(false, Ordering::Relaxed);
                    }
                    s.match_paused = false;
                    log::add("match resumed by user");
                }
            } else {
                s.start_match();
            }
            drop(s);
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
    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_match_stop(move || {
        if let Some(ui) = ui_weak.upgrade() {
            let mut s = st.borrow_mut();
            log::add("match stopped by user");
            s.stop_match_internal();
            drop(s);
            refresh(&ui, &st.borrow());
        }
    });
    let st = state.clone();
    ui.on_match_white_changed(move |idx| {
        let mut s = st.borrow_mut();
        s.settings.match_white = engine_name_at(idx).to_string();
        s.save_settings();
    });
    let st = state.clone();
    ui.on_match_black_changed(move |idx| {
        let mut s = st.borrow_mut();
        s.settings.match_black = engine_name_at(idx).to_string();
        s.save_settings();
    });
    let st = state.clone();
    ui.on_match_games_changed(move |idx| {
        let mut s = st.borrow_mut();
        s.match_games = MATCH_GAME_PRESETS.get(idx.max(0) as usize).copied().unwrap_or(2);
    });

    // Menu actions (AGENTS.md §Menus parity with the egui bar).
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
                s.after_position_change();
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
        st.borrow_mut().match_delay_ms = match idx {
            1 => 500,
            2 => 1500,
            _ => 0,
        };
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
            {
                let mut s = st.borrow_mut();
                s.opp_budget_time = idx == 1;
                s.opp_budget_sig.replace(String::new());
            }
            refresh_opp_budget_values(&ui, &st.borrow());
            refresh(&ui, &st.borrow());
        }
    });
    let st = state.clone();
    ui.on_opp_budget_value_changed(move |idx| {
        let mut s = st.borrow_mut();
        let i = idx.max(0) as usize;
        if s.opp_budget_time {
            s.opp_time_ms = MATCH_TIME_PRESETS_MS.get(i).copied().unwrap_or(1000);
        } else {
            s.opp_depth = MATCH_DEPTH_PRESETS.get(i).copied().unwrap_or(2);
        }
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

    let timer = slint::Timer::default();
    let ui_weak_poll = ui.as_weak();
    let st_poll = state.clone();
    timer.start(slint::TimerMode::Repeated, Duration::from_millis(50), move || {
        poll(&ui_weak_poll, &st_poll);
    });

    ui.run()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initial_mode_never_starts_frozen_match() {
        assert_eq!(initial_mode("match"), Mode::VsEngine);
        assert_eq!(initial_mode("analysis"), Mode::Analysis);
        assert_eq!(initial_mode("two"), Mode::TwoPlayers);
        assert_eq!(initial_mode("engine"), Mode::VsEngine);
        assert_eq!(initial_mode("bogus"), Mode::VsEngine);
    }

    #[test]
    fn error_action_labels_match_egui_sites() {
        assert_eq!(
            error_action_label("en", &SlintErrorAction::Dismiss, "ember"),
            None
        );
        assert_eq!(
            error_action_label("en", &SlintErrorAction::ResetPosition, "ember"),
            Some(l10n::tr("en", "app.new_game", &[]))
        );
        assert_eq!(
            error_action_label("en", &SlintErrorAction::FocusFen, "ember"),
            Some(l10n::tr("en", "dialog.focus_fen", &[]))
        );
    }

    #[test]
    fn chart_commands_shape() {
        assert_eq!(score_commands(&[], 4, 1.0, 328.0, 104.0), "");
        let s = score_commands(&[1.0, 1.5], 4, 2.0, 328.0, 104.0);
        assert!(s.starts_with("M "), "origin move: {s}");
        assert_eq!(s.matches(" L ").count(), 2, "one point per game: {s}");
        assert!(eval_commands(&[100], 328.0, 84.0).starts_with("M 40.0 42.0"));
        let e = eval_commands(&[0, 1500, -1500], 328.0, 84.0);
        assert_eq!(e.matches(" L ").count(), 3, "origin plus trace points: {e}");
        // Zero value sits at vertical centre (84/2 = 42).
        assert!(e.contains(" 42.0"), "zero at centre: {e}");
    }

    #[test]
    fn square_idx_at_bounds() {
        assert_eq!(square_idx_at(0.0, 0.0), Some(0));
        assert_eq!(square_idx_at(63.9, 63.9), Some(0));
        assert_eq!(square_idx_at(64.0, 0.0), Some(1));
        assert_eq!(square_idx_at(511.0, 511.0), Some(63));
        assert_eq!(square_idx_at(512.0, 0.0), None);
        assert_eq!(square_idx_at(-1.0, 5.0), None);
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
        st.mode = Mode::EngineMatch;
        st.set_mode(Mode::VsEngine);
        assert!(st.match_running, "runner must stay alive (paused, not cancelled)");
        assert!(st.match_paused);
        assert!(pause.load(Ordering::Relaxed));
        assert!(st.match_background_frozen());
        st.set_mode(Mode::EngineMatch);
        assert!(st.match_paused, "switching back keeps the pause");
        assert!(!st.match_background_frozen());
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
    fn play_is_match_mode_only() {
        let mut st = UiState::new();
        st.match_running = false;
        st.match_paused = false;
        for mode in [Mode::VsEngine, Mode::Analysis, Mode::TwoPlayers] {
            st.mode = mode;
            assert!(
                !st.play_enabled(),
                "Play must stay disabled outside EngineMatch ({mode:?})"
            );
        }
        st.mode = Mode::EngineMatch;
        assert!(st.play_enabled(), "Play starts the match in EngineMatch");
        st.match_running = true;
        assert!(!st.play_enabled(), "disabled while running unpaused");
        st.match_paused = true;
        assert!(st.play_enabled(), "enabled to resume when paused");
    }

    #[test]
    fn pause_stop_stay_active_for_background_match() {
        let mut st = UiState::new();
        // Idle human mode: the whole transport is off.
        st.mode = Mode::Analysis;
        st.match_running = false;
        assert!(!st.pause_enabled());
        assert!(!st.stop_enabled());
        // Paused background match (mode switched away): Pause
        // (toggle) and Stop stay active, Play stays match-only.
        st.match_running = true;
        st.match_paused = true;
        assert!(st.pause_enabled(), "Pause toggles a paused match");
        assert!(st.stop_enabled());
        assert!(!st.play_enabled(), "Play cannot resume from Analysis");
        st.match_paused = false;
        assert!(st.pause_enabled());
        assert!(st.stop_enabled());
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
        st.toggle_match_pause();
        assert_eq!(st.mode, Mode::EngineMatch, "resume returns to the match view");
        assert!(!st.match_paused, "toggle resumes");
        assert!(!pause.load(Ordering::Relaxed));
        st.toggle_match_pause();
        assert!(st.match_paused, "second toggle pauses again");
        assert!(pause.load(Ordering::Relaxed));
        st.match_running = false;
        st.toggle_match_pause();
        assert!(st.match_paused, "no-op without a running match");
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
}
