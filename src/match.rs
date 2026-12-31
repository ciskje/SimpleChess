//! Engine-vs-engine matches (PLAN.md §6.6): pure synchronous runner
//! shared by the UI thread, the `--match` CLI and tests. Fairness
//! invariants (§5.9): identical budgets, alternating colors, fresh
//! engine instances per game, deterministic seed per move.

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::board::{Board, Color};
use crate::engine::{
    choose_candidate, equal_best_count, Candidate, EngineId, Score, SearchContext,
    SearchPurpose, SearchRequest, XorShift64Star,
};
use crate::engines;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatchBudget {
    FixedDepth(u32),
    FixedTimeMs(u64),
}

/// Human-readable time budget in seconds (`0.25s`, `0.5s`,
/// `2s`, `16s`); sub-second values render as fractional seconds
/// (`250` -> `0.25s`). Shared by the budget selectors (both UIs)
/// and `MatchBudget::label`.
pub fn format_time_budget(ms: u64) -> String {
    if ms % 1000 == 0 {
        format!("{}s", ms / 1000)
    } else if ms % 100 == 0 {
        format!("{}.{}s", ms / 1000, (ms % 1000) / 100)
    } else if ms < 1000 {
        let digits = format!("{ms:03}");
        let frac = digits.trim_end_matches('0');
        if frac.is_empty() {
            "0s".to_string()
        } else {
            format!("0.{frac}s")
        }
    } else {
        format!("{ms}ms")
    }
}

impl MatchBudget {
    pub fn label(&self) -> String {
        match self {
            MatchBudget::FixedDepth(d) => format!("depth {d}"),
            MatchBudget::FixedTimeMs(ms) => {
                format!("time {} per move", format_time_budget(*ms))
            }
        }
    }
    pub(crate) fn search_params(&self) -> (u32, u64) {
        match *self {
            MatchBudget::FixedDepth(d) => (d.max(1), 10_000),
            MatchBudget::FixedTimeMs(ms) => (64, ms.max(1)),
        }
    }
}

#[derive(Clone, Debug)]
pub struct MatchRequest {
    pub match_id: u64,
    pub engine_a: EngineId,
    pub engine_b: EngineId,
    pub games: u32,
    pub start_fen: String,
    /// Move budget shared with the GUI: re-read before every ply, so
    /// a budget change made while the runner is paused for it (owner
    /// decision 2026-12-28) applies from the next move on resume.
    /// Identical for both engines at any ply (§5.9); CLI/tests never
    /// update it after launch.
    pub budget: Arc<std::sync::Mutex<MatchBudget>>,
    pub max_plies: u32,
    pub seed: u64,
    pub delay_ms: u64,
    /// Transport pause flag shared with the UI: while set, the runner
    /// waits between moves (a search already running finishes first).
    /// CLI/tests leave it cleared.
    pub pause: Arc<AtomicBool>,
    /// Designated evaluation engine (shared with the GUI selector, so it
    /// can be switched mid-match): the runner searches the position
    /// after every played move with this engine and reports only its
    /// score. Evaluation searches never affect the moves played.
    /// `None` skips evaluation searches entirely (the mover's own
    /// score is reported); the CLI does this because it discards the
    /// evaluated scores.
    pub eval_engine: Option<Arc<std::sync::Mutex<EngineId>>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndReason {
    Checkmate,
    Stalemate,
    DrawByRules,
    Repetition,
    MaxPlies,
    /// A side's engine produced illegal/absent output or panicked:
    /// that side loses the game by forfeit (see GameRecord fault fields).
    IllegalMove,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GameRecord {
    pub game_index: u32,
    pub white: EngineId,
    pub black: EngineId,
    pub result: &'static str,
    pub reason: EndReason,
    pub moves_uci: Vec<String>,
    pub start_fen: String,
    /// Set when reason == IllegalMove: the faulting engine and its
    /// offending move ("" when it produced no output / panicked).
    pub fault_engine: Option<EngineId>,
    pub fault_move: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Standing {
    pub engine_id: EngineId,
    pub played: u32,
    pub wins: u32,
    pub draws: u32,
    pub losses: u32,
    pub points_x2: u32,
}

pub enum MatchProgress {
    GameStarted { game_index: u32, white: EngineId, black: EngineId, fen: String },
    MovePlayed { game_index: u32, ply: u32, uci: String, engine_id: EngineId, nodes: u64, score: Score, book: bool },
    /// Designated-evaluator score for the move just reported via
    /// `MovePlayed` (emitted after the evaluation search that
    /// follows the move; `score` in `MovePlayed` is the mover's
    /// provisional value until this lands). Searched moves only.
    MoveEvaluated { game_index: u32, ply: u32, score: Score },
    /// Per-depth progress during a search (mover or evaluator), with the
    /// current ranked candidates (best move + PV for the Thinking panel).
    SearchProgress { engine_id: EngineId, depth: u32, nodes: u64, candidates: Vec<Candidate> },
    GameEnded { record: GameRecord },
}

/// Colors for one game: even games engine_a is White, odd games swapped.
pub fn pair_colors(game_index: u32, a: EngineId, b: EngineId) -> (EngineId, EngineId) {
    if game_index % 2 == 0 {
        (a, b)
    } else {
        (b, a)
    }
}

/// Opening book for startpos matches (UCI lines): deterministic engines
/// would otherwise replay the identical game every other game, because
/// match play always takes the genuine best move and searches are
/// seed-independent. Each game starts from a seeded book line instead.
pub(crate) const OPENING_BOOK: &[&[&str]] = &[
    &["e2e4", "e7e5", "g1f3", "b8c6", "f1b5", "a7a6"],
    &["e2e4", "c7c5", "g1f3", "d7d6", "d2d4", "c5d4", "f3d4", "g8f6"],
    &["d2d4", "g8f6", "c2c4", "e7e6", "b1c3", "d7d5"],
    &["e2e4", "e7e6", "d2d4", "d7d5", "b1c3", "g8f6"],
    &["c2c4", "e7e5", "b1c3", "g8f6", "g2g3", "d7d5"],
    &["e2e4", "c7c6", "d2d4", "d7d5", "b1c3", "d5e4", "c3e4"],
    &["d2d4", "f7f5", "g2g3", "g7g6", "f1g2", "f8g7"],
    &["g1f3", "d7d5", "d2d4", "c7c6", "c2c4", "g8f6"],
];

/// Book line for a game: a seeded permutation of the book, reshuffled
/// every full cycle, so early games all differ and later cycles do not
/// simply repeat the first. Same (seed, game_index) = same line.
fn opening_line(seed: u64, game_index: u32) -> &'static [&'static str] {
    let n = OPENING_BOOK.len();
    let cycle = (game_index as usize) / n;
    let idx = (game_index as usize) % n;
    let mut rng = XorShift64Star::new(
        seed ^ (cycle as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15),
    );
    let mut order: Vec<usize> = (0..n).collect();
    for i in (1..n).rev() {
        let j = (rng.next_u64() % (i as u64 + 1)) as usize;
        order.swap(i, j);
    }
    OPENING_BOOK[order[idx]]
}

/// Ply count of the opening phase in `history`: the longest prefix
/// that is also a prefix of some book line (0 when the first move
/// already diverges, `history.len()` while still in the book).
pub(crate) fn opening_end_ply(history: &[String]) -> usize {
    let mut best = 0;
    for line in OPENING_BOOK {
        let mut n = 0;
        for (h, b) in history.iter().zip(line.iter()) {
            if h == b {
                n += 1;
            } else {
                break;
            }
        }
        best = best.max(n);
    }
    best
}

/// Adjudicate a position. `history_fens` includes the current FEN last;
/// `ply` is the number of plies already played. Kept as the reference
/// adjudicator (tests); the runner uses the counted variant.
#[allow(dead_code)]
pub fn adjudicate(
    board: &Board,
    history_fens: &[String],
    ply: u32,
    max_plies: u32,
) -> Option<(&'static str, EndReason)> {
    let repetitions = history_fens.last().map(|last| {
        let key = fen_key(last);
        history_fens.iter().filter(|f| fen_key(f) == key).count() as u32
    });
    adjudicate_counted(board, repetitions, ply, max_plies)
}

/// Same adjudication with a precomputed repetition count for the
/// current position (the runner maintains counts incrementally, so
/// checking a position is O(1) instead of rescanning the history).
fn adjudicate_counted(
    board: &Board,
    repetitions: Option<u32>,
    ply: u32,
    max_plies: u32,
) -> Option<(&'static str, EndReason)> {
    if board.is_checkmate() {
        // The side to move is mated.
        return Some((
            if board.turn() == Color::White { "0-1" } else { "1-0" },
            EndReason::Checkmate,
        ));
    }
    if board.is_stalemate() {
        return Some(("1/2-1/2", EndReason::Stalemate));
    }
    if board.is_draw() {
        return Some(("1/2-1/2", EndReason::DrawByRules));
    }
    if repetitions.unwrap_or(0) >= 3 {
        return Some(("1/2-1/2", EndReason::Repetition));
    }
    if ply >= max_plies {
        return Some(("1/2-1/2", EndReason::MaxPlies));
    }
    None
}

fn ensure(map: &mut BTreeMap<EngineId, Standing>, id: EngineId) -> &mut Standing {
    map.entry(id).or_insert(Standing {
        engine_id: id,
        played: 0,
        wins: 0,
        draws: 0,
        losses: 0,
        points_x2: 0,
    })
}

/// Position identity for repetition: board, turn, castling and en
/// passant fields only — halfmove/fullmove counters must not differ
/// (the same position reached later always has larger counters).
fn fen_key(fen: &str) -> String {
    fen.split_whitespace().take(4).collect::<Vec<_>>().join(" ")
}

/// Match move policy refinement (PLAN §6.6): if the seeded pick among
/// the exact-equal-best candidates would revisit a position already
/// seen in this game, prefer the first equal-best move to a new
/// position. A move completing the threefold repetition is kept only
/// for a losing mover, where the draw is the point. All other cases
/// keep the seeded pick untouched.
fn avoid_repetition(
    board: &Board,
    ranked: &[Candidate],
    idx: usize,
    counts: &HashMap<String, u32>,
) -> usize {
    let pool = equal_best_count(ranked);
    if pool <= 1 || idx >= pool {
        return idx;
    }
    let count_after = |uci: &str| -> u32 {
        let mut probe = board.clone();
        match probe.play_uci(uci) {
            Ok(()) => counts.get(&fen_key(&probe.to_fen())).copied().unwrap_or(0) + 1,
            Err(_) => u32::MAX,
        }
    };
    let chosen = count_after(&ranked[idx].move_uci);
    if chosen <= 1 {
        return idx;
    }
    let best_white = ranked[0].score.white_value();
    let mover_value = if board.turn() == Color::White {
        best_white
    } else {
        -best_white
    };
    if chosen >= 3 && mover_value < 0 {
        return idx;
    }
    for (i, cand) in ranked[..pool].iter().enumerate() {
        if i != idx && count_after(&cand.move_uci) <= 1 {
            return i;
        }
    }
    idx
}

/// Standings sorted by points, then wins, then engine id.
pub fn standings(games: &[GameRecord]) -> Vec<Standing> {
    let mut map: BTreeMap<EngineId, Standing> = BTreeMap::new();
    for g in games {
        ensure(&mut map, g.white).played += 1;
        ensure(&mut map, g.black).played += 1;
        match g.result {
            "1-0" => {
                ensure(&mut map, g.white).wins += 1;
                ensure(&mut map, g.white).points_x2 += 2;
                ensure(&mut map, g.black).losses += 1;
            }
            "0-1" => {
                ensure(&mut map, g.black).wins += 1;
                ensure(&mut map, g.black).points_x2 += 2;
                ensure(&mut map, g.white).losses += 1;
            }
            _ => {
                ensure(&mut map, g.white).draws += 1;
                ensure(&mut map, g.black).draws += 1;
                ensure(&mut map, g.white).points_x2 += 1;
                ensure(&mut map, g.black).points_x2 += 1;
            }
        }
    }
    // Self-play (a == b) would double-count played; matches always pair
    // two distinct ids in practice, and counting is per-side here.
    let mut out: Vec<Standing> = map.into_values().collect();
    out.sort_by(|x, y| {
        y.points_x2
            .cmp(&x.points_x2)
            .then(y.wins.cmp(&x.wins))
            .then(x.engine_id.cmp(y.engine_id))
    });
    out
}

/// Cumulative points after each game, for the score chart.
#[derive(Clone, Debug, PartialEq)]
pub struct ScoreSeries {
    pub engine_a: EngineId,
    pub points_a: Vec<f64>,
    pub engine_b: EngineId,
    pub points_b: Vec<f64>,
}

/// Cumulative score per game for the two engines (`engine_a` = White of
/// game 1; `points_*[i]` is the total after game `i`). `None` only when
/// there are no games. A same-engine pair (`a == b`) is attributed by
/// role instead of id: colors alternate every game, so the White of an
/// even-indexed game is instance A and of an odd-indexed game instance B.
pub fn score_series(games: &[GameRecord]) -> Option<ScoreSeries> {
    let first = games.first()?;
    let (a, b) = (first.white, first.black);
    let mut series = ScoreSeries {
        engine_a: a,
        points_a: Vec::with_capacity(games.len()),
        engine_b: b,
        points_b: Vec::with_capacity(games.len()),
    };
    let (mut pa, mut pb) = (0.0f64, 0.0f64);
    for g in games {
        let white_is_a = if a == b {
            g.game_index % 2 == 0
        } else {
            g.white == a
        };
        match g.result {
            "1-0" => {
                if white_is_a {
                    pa += 1.0;
                } else {
                    pb += 1.0;
                }
            }
            "0-1" => {
                if white_is_a {
                    pb += 1.0;
                } else {
                    pa += 1.0;
                }
            }
            _ => {
                pa += 0.5;
                pb += 0.5;
            }
        }
        series.points_a.push(pa);
        series.points_b.push(pb);
    }
    Some(series)
}

fn engine_label(id: EngineId) -> String {
    match engines::all_engines().into_iter().find(|i| i.id == id) {
        Some(info) => format!("{} {}", info.id, info.version),
        None => id.to_string(),
    }
}

/// PGN text for a whole match (§6.6 headers, SAN moves when possible).
pub fn match_pgn(games: &[GameRecord], budget_label: &str, seed: u64) -> String {
    let mut out = String::new();
    for g in games {
        out.push_str("[Event \"SimpleChess engine match\"]\n");
        out.push_str(&format!("[White \"{}\"]\n", engine_label(g.white)));
        out.push_str(&format!("[Black \"{}\"]\n", engine_label(g.black)));
        out.push_str(&format!("[Result \"{}\"]\n", g.result));
        out.push_str(&format!("[Seed \"{seed}\"]\n"));
        out.push_str(&format!("[Budget \"{budget_label}\"]\n"));
        if g.start_fen != Board::startpos().to_fen() {
            out.push_str("[SetUp \"1\"]\n");
            out.push_str(&format!("[FEN \"{}\"]\n", g.start_fen));
        }
        if let Some(engine) = g.fault_engine {
            let mv = g.fault_move.as_deref().unwrap_or("");
            out.push_str(&format!("[Fault \"{engine} {mv}\"]\n"));
        }
        out.push('\n');
        let mut board = Board::from_fen(&g.start_fen).unwrap_or_else(|_| Board::startpos());
        let mut line = String::new();
        for uci in g.moves_uci.iter() {
            if board.turn() == Color::White {
                line.push_str(&format!("{}. ", board.fullmove_number()));
            } else if line.is_empty() {
                line.push_str(&format!("{}... ", board.fullmove_number()));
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
        out.push_str(&format!("{line}{}\n\n", g.result));
    }
    out
}

fn sleep_interruptible(ms: u64, cancel: &AtomicBool) {
    let deadline = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < deadline {
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Block while the transport pause flag is set, waking promptly on
/// cancel so Stop still discards the current game immediately.
fn wait_while_paused(pause: &AtomicBool, cancel: &AtomicBool) {
    while pause.load(Ordering::Relaxed) && !cancel.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// One evaluation search with the designated eval engine on the
/// position after a played move; returns its best score (White
/// perspective) or None on abort/panic/empty output (caller falls back
/// to the mover's score).
fn eval_score_after(
    board: &Board,
    engine: &mut dyn crate::engine::ChessEngine,
    eval_id: EngineId,
    seed: u64,
    max_depth: u32,
    time_ms: u64,
    cancel: &AtomicBool,
    progress: &dyn Fn(u32, &[Candidate], u64),
) -> Option<Score> {
    let req = SearchRequest {
        engine_id: eval_id,
        fen: board.to_fen(),
        request_id: 0,
        purpose: SearchPurpose::Analysis,
        multipv: 1,
        max_depth,
        time_ms,
        seed,
    };
    let deadline = Instant::now() + Duration::from_millis(time_ms);
    let mut ctx = SearchContext::new(deadline, cancel);
    let progress_cb = |depth: u32, cands: &[crate::engine::Candidate], nodes: u64| {
        progress(depth, cands, nodes);
    };
    ctx.progress = Some(&progress_cb);
    let searched =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| engine.search(board, &req, &mut ctx)));
    match searched {
        Ok(Some(out)) => out.ranked.first().map(|c| c.score),
        _ => None,
    }
}

/// Play the whole match synchronously with the registry engines.
/// Returns completed game records; a game interrupted by cancellation
/// is discarded (not recorded). Illegal engine output forfeits the game.
pub fn run_match(
    req: &MatchRequest,
    cancel: &AtomicBool,
    on_progress: impl FnMut(MatchProgress),
) -> Vec<GameRecord> {
    run_match_with(req, cancel, on_progress, &|id| engines::create_engine(id))
}

/// `run_match` with an explicit engine factory (tests inject faulty
/// engines here; production passes the registry).
pub fn run_match_with<F>(
    req: &MatchRequest,
    cancel: &AtomicBool,
    on_progress: impl FnMut(MatchProgress),
    factory: &F,
) -> Vec<GameRecord>
where
    F: Fn(EngineId) -> Option<Box<dyn crate::engine::ChessEngine>>,
{
    let mut records: Vec<GameRecord> = Vec::new();
    // Interior mutability so search-progress callbacks (Fn, via
    // SearchContext) can forward through the FnMut progress sink.
    let on_progress = std::cell::RefCell::new(on_progress);

    'games: for game_index in 0..req.games {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let (white_id, black_id) = pair_colors(game_index, req.engine_a, req.engine_b);
        let (mut engine_white, mut engine_black) = match (
            factory(white_id),
            factory(black_id),
        ) {
            (Some(w), Some(b)) => (w, b),
            _ => break 'games,
        };
        let mut board = match Board::from_fen(&req.start_fen) {
            Ok(b) => b,
            Err(_) => break 'games,
        };
        let mut history: Vec<String> = vec![req.start_fen.clone()];
        let mut position_counts: HashMap<String, u32> = HashMap::new();
        *position_counts.entry(fen_key(&req.start_fen)).or_insert(0) += 1;
        let mut moves: Vec<String> = Vec::new();
        on_progress.borrow_mut()(MatchProgress::GameStarted {
            game_index,
            white: white_id,
            black: black_id,
            fen: req.start_fen.clone(),
        });

        // Seeded opening book (standard startpos only; custom start FENs
        // skip it): play the game's book line first, reported like any
        // played move so GUI/CLI/PGN all include it. Both engines then
        // play their genuine best moves from the book position.
        if req.start_fen == Board::startpos().to_fen() {
            let line = opening_line(req.seed, game_index);
            let mut probe = board.clone();
            if line.iter().all(|u| probe.play_uci(u).is_ok()) {
                for uci in line {
                    wait_while_paused(&req.pause, cancel);
                    if cancel.load(Ordering::Relaxed) {
                        break 'games;
                    }
                    let mover = board.turn();
                    board.play_uci(uci).expect("book line pre-validated");
                    moves.push(uci.to_string());
                    let fen_after = board.to_fen();
                    *position_counts.entry(fen_key(&fen_after)).or_insert(0) += 1;
                    history.push(fen_after);
                    on_progress.borrow_mut()(MatchProgress::MovePlayed {
                        game_index,
                        ply: moves.len() as u32,
                        uci: uci.to_string(),
                        engine_id: if mover == Color::White { white_id } else { black_id },
                        nodes: 0,
                        score: Score::Cp(0),
                        book: true,
                    });
                    if req.delay_ms > 0 {
                        sleep_interruptible(req.delay_ms, cancel);
                    }
                }
            }
        }

        let mut eval_cache: Option<(EngineId, Box<dyn crate::engine::ChessEngine>)> = None;
        let mut fault: Option<(EngineId, String, String)> = None;
        let finished: Option<(&'static str, EndReason)> = loop {
            if cancel.load(Ordering::Relaxed) {
                break None; // discard this game, stop the match
            }
            wait_while_paused(&req.pause, cancel);
            let ply = moves.len() as u32;
            let repetitions = history
                .last()
                .and_then(|last| position_counts.get(&fen_key(last)).copied())
                .unwrap_or(0);
            if let Some(end) = adjudicate_counted(&board, Some(repetitions), ply, req.max_plies) {
                break Some(end);
            }
            // Re-read the shared budget per ply: a GUI budget change
            // (which pauses the runner first) takes effect here, from
            // this move on, for both engines alike.
            let (max_depth, time_ms) = req
                .budget
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .search_params();
            let turn = board.turn();
            let seed = req.seed
                ^ (game_index as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
                ^ ply as u64;
            let sreq = SearchRequest {
                engine_id: if turn == Color::White { white_id } else { black_id },
                fen: board.to_fen(),
                request_id: 0,
                purpose: SearchPurpose::Match,
                multipv: 1,
                max_depth,
                time_ms,
                seed,
            };
            let deadline = Instant::now() + Duration::from_millis(time_ms);
            let mut ctx = SearchContext::new(deadline, cancel);
            let progress_cell = &on_progress;
            let on_search_progress =
                move |depth: u32, cands: &[crate::engine::Candidate], nodes: u64| {
                    (*progress_cell.borrow_mut())(MatchProgress::SearchProgress {
                        engine_id: sreq.engine_id,
                        depth,
                        nodes,
                        candidates: cands.to_vec(),
                    });
                };
            ctx.progress = Some(&on_search_progress);
            let turn_engine = sreq.engine_id;
            let searched = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match turn {
                Color::White => engine_white.search(&board, &sreq, &mut ctx),
                Color::Black => engine_black.search(&board, &sreq, &mut ctx),
            }));
            let out = match searched {
                Ok(Some(out)) => out,
                Ok(None) => {
                    if !cancel.load(Ordering::Relaxed) {
                        fault = Some((
                            turn_engine,
                            String::new(),
                            "engine returned no output".into(),
                        ));
                    }
                    break None; // cancelled, or fault handled below
                }
                Err(_) => {
                    if !cancel.load(Ordering::Relaxed) {
                        fault = Some((
                            turn_engine,
                            String::new(),
                            "engine panicked during search".into(),
                        ));
                    }
                    break None;
                }
            };
            if let Err((bad_uci, why)) = crate::engine::validate_ranked(&board, &out.ranked) {
                if cancel.load(Ordering::Relaxed) {
                    // Output of a cancelled search is never a forfeit.
                    break None;
                }
                fault = Some((turn_engine, bad_uci, why));
                break None;
            }
            let idx = choose_candidate(&out.ranked, &sreq.purpose, sreq.seed);
            let idx = avoid_repetition(&board, &out.ranked, idx, &position_counts);
            let Some(chosen) = out.ranked.get(idx) else {
                // No legal moves: adjudication at loop top will close it.
                continue;
            };
            let uci = chosen.move_uci.clone();
            if board.play_uci(&uci).is_err() {
                // validate_ranked already ran; belt-and-braces forfeit.
                fault = Some((turn_engine, uci.clone(), "chosen move is illegal".into()));
                break None;
            }
            moves.push(uci.clone());
            let fen_after = board.to_fen();
            *position_counts.entry(fen_key(&fen_after)).or_insert(0) += 1;
            history.push(fen_after.clone());
            // Report the move first (owner request 2026-12-14):
            // the board updates now, with the mover's score as
            // the provisional evaluation.
            on_progress.borrow_mut()(MatchProgress::MovePlayed {
                game_index,
                ply: moves.len() as u32,
                uci,
                engine_id: if turn == Color::White { white_id } else { black_id },
                nodes: out.nodes,
                score: chosen.score,
                book: false,
            });
            // Reported score normally comes from the single designated
            // evaluation engine, but re-searching the resulting position
            // at full budget after every opponent move doubles the
            // evaluator's apparent thinking time (owner decision
            // 2026-12-24): when the designated engine is one of the two
            // playing engines (including `auto`, resolved to the Black
            // player by the UI), reuse the mover's score for both
            // players; only a designated engine outside the pair still
            // gets its own evaluation search (evaluation only — played
            // moves are unaffected either way).
            let mover_id = if turn == Color::White { white_id } else { black_id };
            let opponent_id = if mover_id == white_id { black_id } else { white_id };
            let score = match &req.eval_engine {
                None => chosen.score,
                Some(eval_mutex) => {
                    let eval_id = *eval_mutex.lock().unwrap_or_else(|e| e.into_inner());
                    if eval_id == mover_id || eval_id == opponent_id {
                        chosen.score
                    } else {
                        let stale =
                            eval_cache.as_ref().map_or(true, |(id, _)| *id != eval_id);
                        if stale {
                            eval_cache = factory(eval_id).map(|e| (eval_id, e));
                        }
                        match eval_cache.as_mut() {
                            Some((_, eng)) => eval_score_after(
                                &board,
                                &mut **eng,
                                eval_id,
                                seed ^ 0xE7A1_000D,
                                max_depth,
                                time_ms,
                                cancel,
                                &|depth, cands, nodes| {
                                    (*on_progress.borrow_mut())(
                                        MatchProgress::SearchProgress {
                                            engine_id: eval_id,
                                            depth,
                                            nodes,
                                            candidates: cands.to_vec(),
                                        },
                                    );
                                },
                            )
                            .unwrap_or(chosen.score),
                            None => chosen.score,
                        }
                    }
                }
            };
            on_progress.borrow_mut()(MatchProgress::MoveEvaluated {
                game_index,
                ply: moves.len() as u32,
                score,
            });
            if req.delay_ms > 0 {
                sleep_interruptible(req.delay_ms, cancel);
            }
        };

        let Some((result, reason)) = finished else {
            if let Some((fault_engine, fault_move, why)) = fault {
                crate::log::add(&format!(
                    "match forfeit game {}: {} fault ({why}) move '{fault_move}'",
                    game_index + 1,
                    fault_engine
                ));
                let record = GameRecord {
                    game_index,
                    white: white_id,
                    black: black_id,
                    result: if fault_engine == white_id { "0-1" } else { "1-0" },
                    reason: EndReason::IllegalMove,
                    moves_uci: moves,
                    start_fen: req.start_fen.clone(),
                    fault_engine: Some(fault_engine),
                    fault_move: Some(fault_move),
                };
                records.push(record.clone());
                on_progress.borrow_mut()(MatchProgress::GameEnded { record });
                continue 'games;
            }
            break 'games;
        };
        let record = GameRecord {
            game_index,
            white: white_id,
            black: black_id,
            result,
            reason,
            moves_uci: moves,
            start_fen: req.start_fen.clone(),
            fault_engine: None,
            fault_move: None,
        };
        records.push(record.clone());
        on_progress.borrow_mut()(MatchProgress::GameEnded { record });
    }
    records
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(game_index: u32, white: EngineId, black: EngineId, result: &'static str) -> GameRecord {
        GameRecord {
            game_index,
            white,
            black,
            result,
            reason: EndReason::Checkmate,
            moves_uci: Vec::new(),
            start_fen: Board::startpos().to_fen(),
            fault_engine: None,
            fault_move: None,
        }
    }

    #[test]
    fn pair_colors_alternate() {
        assert_eq!(pair_colors(0, "qwen4basalt", "random"), ("qwen4basalt", "random"));
        assert_eq!(pair_colors(1, "qwen4basalt", "random"), ("random", "qwen4basalt"));
        assert_eq!(pair_colors(2, "qwen4basalt", "random"), ("qwen4basalt", "random"));
    }

    #[test]
    fn opening_book_lines_are_legal_from_startpos() {
        for line in OPENING_BOOK {
            let mut board = Board::startpos();
            for uci in *line {
                board
                    .play_uci(uci)
                    .unwrap_or_else(|e| panic!("book move {uci} must be legal: {e}"));
            }
        }
    }

    #[test]
    fn opening_line_selection_varies_cycles_and_seeds() {
        let n = OPENING_BOOK.len() as u32;
        let first_cycle: Vec<_> = (0..n).map(|g| opening_line(42, g)).collect();
        let unique: std::collections::HashSet<_> = first_cycle.iter().collect();
        assert_eq!(unique.len(), OPENING_BOOK.len(), "first cycle lines all distinct");
        assert_ne!(
            opening_line(42, n),
            opening_line(42, 0),
            "second cycle reshuffles instead of repeating game 1"
        );
        assert_eq!(opening_line(42, 3), opening_line(42, 3), "same seed, same line");
        let other_seed: Vec<_> = (0..n).map(|g| opening_line(43, g)).collect();
        assert_ne!(first_cycle, other_seed, "different seeds permute differently");
    }

    #[test]
    fn match_games_start_from_distinct_book_lines() {
        let cancel = AtomicBool::new(false);
        let req = MatchRequest {
            match_id: 5,
            engine_a: "random",
            engine_b: "random",
            games: 3,
            start_fen: Board::startpos().to_fen(),
            budget: Arc::new(std::sync::Mutex::new(MatchBudget::FixedDepth(1))),
            max_plies: 20,
            seed: 7,
            delay_ms: 0,
            pause: Arc::new(AtomicBool::new(false)),
            eval_engine: Some(Arc::new(std::sync::Mutex::new("qwen4basalt"))),
        };
        let records = run_match(&req, &cancel, |_| {});
        assert_eq!(records.len(), 3);
        for (gi, rec) in records.iter().enumerate() {
            let line = opening_line(7, gi as u32);
            assert!(
                rec.moves_uci.len() >= line.len(),
                "game {gi} must contain its whole book line"
            );
            assert!(
                rec.moves_uci[..line.len()]
                    .iter()
                    .map(String::as_str)
                    .eq(line.iter().copied()),
                "game {gi} must start with its book line {line:?}, got {:?}",
                &rec.moves_uci[..line.len()]
            );
        }
    }

    #[test]
    fn standings_count_points() {
        let games = vec![
            record(0, "qwen4basalt", "random", "1-0"),
            record(1, "random", "qwen4basalt", "1/2-1/2"),
            record(2, "qwen4basalt", "random", "0-1"),
        ];
        let table = standings(&games);
        assert_eq!(table.len(), 2);
        let basalt = table.iter().find(|s| s.engine_id == "qwen4basalt").unwrap();
        assert_eq!((basalt.played, basalt.wins, basalt.draws, basalt.losses, basalt.points_x2), (3, 1, 1, 1, 3));
        // random has more points here? basalt: W+D+L = 3 x2-points; random same 3 -> wins tie,
        // then id order: basalt first.
        assert_eq!(table[0].engine_id, "qwen4basalt");
    }

    #[test]
    fn score_series_accumulates_per_game() {
        assert!(score_series(&[]).is_none());
        let games = vec![
            record(0, "qwen4basalt", "random", "1-0"),
            record(1, "random", "qwen4basalt", "1/2-1/2"),
            record(2, "qwen4basalt", "random", "0-1"),
        ];
        let s = score_series(&games).expect("two engines over three games");
        assert_eq!(s.engine_a, "qwen4basalt");
        assert_eq!(s.engine_b, "random");
        assert_eq!(s.points_a, vec![1.0, 1.5, 1.5]);
        assert_eq!(s.points_b, vec![0.0, 0.5, 1.5]);
        // Same engine on both sides: attributed by role (colors
        // alternate), G1 white instance A wins, G2 white instance
        // B wins, G3 drawn.
        let mirror = vec![
            record(0, "qwen4basalt", "qwen4basalt", "1-0"),
            record(1, "qwen4basalt", "qwen4basalt", "1-0"),
            record(2, "qwen4basalt", "qwen4basalt", "1/2-1/2"),
        ];
        let s2 = score_series(&mirror).expect("same-engine series by role");
        assert_eq!(s2.points_a, vec![1.0, 1.0, 1.5]);
        assert_eq!(s2.points_b, vec![0.0, 1.0, 1.5]);
    }

    #[test]
    fn opening_end_ply_matches_book_prefix() {
        let hist = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(opening_end_ply(&[]), 0);
        assert_eq!(opening_end_ply(&hist(&["e2e4"])), 1);
        assert_eq!(opening_end_ply(&hist(&["e2e4", "e7e5"])), 2);
        // Full Ruy Lopez book line (6 plies), then a non-book move.
        assert_eq!(
            opening_end_ply(&hist(&["e2e4", "e7e5", "g1f3", "b8c6", "f1b5", "a7a6"])),
            6
        );
        assert_eq!(
            opening_end_ply(&hist(&["e2e4", "e7e5", "g1f3", "b8c6", "f1b5", "a7a6", "b5a4"])),
            6
        );
        // Immediate divergence from every book line.
        assert_eq!(opening_end_ply(&hist(&["a2a3"])), 0);
        // Sicilian: diverges from the Ruy line at ply 2, stays in book.
        assert_eq!(opening_end_ply(&hist(&["e2e4", "c7c5", "g1f3"])), 3);
    }

    #[test]
    fn adjudication_mate_repetition_and_max_plies() {
        let mut mate = Board::startpos();
        for u in ["f2f3", "e7e5", "g2g4", "d8h4"] {
            mate.play_uci(u).unwrap();
        }
        let hist = vec![mate.to_fen()];
        assert_eq!(
            adjudicate(&mate, &hist, 4, 200),
            Some(("0-1", EndReason::Checkmate))
        );

        let start = Board::startpos();
        let fen = start.to_fen();
        let hist3 = vec![fen.clone(), fen.clone(), fen.clone()];
        assert_eq!(
            adjudicate(&start, &hist3, 0, 200),
            Some(("1/2-1/2", EndReason::Repetition))
        );
        // Same position with different move counters is still a repetition.
        let base = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq -";
        let hist_counters = vec![
            format!("{base} 0 1"),
            format!("{base} 4 9"),
            format!("{base} 8 13"),
        ];
        assert_eq!(
            adjudicate(&start, &hist_counters, 8, 200),
            Some(("1/2-1/2", EndReason::Repetition))
        );
        assert_eq!(
            adjudicate(&start, &[fen], 200, 200),
            Some(("1/2-1/2", EndReason::MaxPlies))
        );
    }

    #[test]
    fn avoid_repetition_prefers_new_position_among_equal_best() {
        let cand = |rank: u32, uci: &str, cp: i32| Candidate {
            rank,
            score: Score::Cp(cp),
            depth: 2,
            move_uci: uci.to_string(),
            pv: vec![uci.to_string()],
        };
        let board = Board::startpos();
        let ranked = vec![cand(1, "e2e4", 20), cand(2, "d2d4", 20), cand(3, "g1f3", 0)];
        let mut after_e4 = board.clone();
        after_e4.play_uci("e2e4").expect("legal");
        let e4_key = fen_key(&after_e4.to_fen());
        // The seeded pick revisits a seen position: the equal-best move
        // to a new position wins instead.
        let mut counts = HashMap::new();
        counts.insert(e4_key.clone(), 1u32);
        assert_eq!(avoid_repetition(&board, &ranked, 0, &counts), 1);
        // Completing the threefold keeps the draw only when losing.
        counts.insert(e4_key.clone(), 2u32);
        let losing = vec![cand(1, "e2e4", -80), cand(2, "d2d4", -80)];
        assert_eq!(avoid_repetition(&board, &losing, 0, &counts), 0);
        let winning = vec![cand(1, "e2e4", 80), cand(2, "d2d4", 80)];
        assert_eq!(avoid_repetition(&board, &winning, 0, &counts), 1);
        // No repetition involved: the seeded pick is untouched.
        assert_eq!(avoid_repetition(&board, &ranked, 0, &HashMap::new()), 0);
        // A unique best score is never overridden.
        let unique = vec![cand(1, "e2e4", 20), cand(2, "d2d4", 0)];
        assert_eq!(avoid_repetition(&board, &unique, 0, &counts), 0);
    }

    #[test]
    fn pgn_contains_match_headers() {
        let mut g = record(0, "qwen4basalt", "random", "1-0");
        g.moves_uci = vec!["e2e4".into(), "e7e5".into()];
        let pgn = match_pgn(&[g], "depth 3", 1);
        assert!(pgn.contains("[White \"qwen4basalt 0.3.0\"]"), "{pgn}");
        assert!(pgn.contains("[Black \"random 0.1.1\"]"), "{pgn}");
        assert!(pgn.contains("[Seed \"1\"]"));
        assert!(pgn.contains("[Budget \"depth 3\"]"));
        assert!(pgn.contains("1. e4 e5 1-0"), "{pgn}");
        assert!(!pgn.contains("[SetUp"), "startpos games need no SetUp header");
    }

    #[test]
    fn pgn_numbers_moves_from_custom_start_fen() {
        let custom_fen =
            "rnbqkbnr/pppp1ppp/8/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R b KQkq - 1 2";
        let mut g = record(0, "qwen4basalt", "random", "1-0");
        g.start_fen = custom_fen.into();
        g.moves_uci = vec![
            "b8c6".into(),
            "f1b5".into(),
            "a7a6".into(),
            "b5a4".into(),
        ];
        let pgn = match_pgn(&[g], "depth 3", 1);
        assert!(pgn.contains("[SetUp \"1\"]"), "{pgn}");
        assert!(pgn.contains(&format!("[FEN \"{custom_fen}\"]")), "{pgn}");
        assert!(
            pgn.contains("2... Nc6 3. Bb5 a6 4. Ba4 1-0"),
            "movetext numbered from the custom start: {pgn}"
        );
    }

    struct IllegalEngine;
    struct PanicEngine;

    impl crate::engine::ChessEngine for IllegalEngine {
        fn info(&self) -> crate::engine::EngineInfo {
            crate::engine::EngineInfo {
                id: "qwen4basalt",
                name: "Illegal",
                author: "test",
                version: "0",
                description_key: "engine.qwen4basalt.desc",
                multicore: false,
            }
        }
        fn search(
            &mut self,
            _board: &Board,
            _req: &SearchRequest,
            _ctx: &mut SearchContext<'_>,
        ) -> Option<crate::engine::SearchOutput> {
            Some(crate::engine::SearchOutput {
                depth: 1,
                nodes: 1,
                ranked: vec![crate::engine::Candidate {
                    rank: 1,
                    score: crate::engine::Score::Cp(0),
                    depth: 1,
                    move_uci: "a1a1".into(),
                    pv: vec!["a1a1".into()],
                }],
            })
        }
    }

    impl crate::engine::ChessEngine for PanicEngine {
        fn info(&self) -> crate::engine::EngineInfo {
            IllegalEngine.info()
        }
        fn search(
            &mut self,
            _board: &Board,
            _req: &SearchRequest,
            _ctx: &mut SearchContext<'_>,
        ) -> Option<crate::engine::SearchOutput> {
            panic!("test engine explodes");
        }
    }

    #[test]
    fn external_eval_engine_does_not_change_moves() {
        let run = |eval: EngineId| {
            let cancel = AtomicBool::new(false);
            let req = MatchRequest {
                match_id: 1,
                engine_a: "qwen4basalt",
                engine_b: "random",
                games: 1,
                start_fen: Board::startpos().to_fen(),
                budget: Arc::new(std::sync::Mutex::new(MatchBudget::FixedDepth(1))),
                max_plies: 12,
                seed: 7,
                delay_ms: 0,
                pause: Arc::new(AtomicBool::new(false)),
                eval_engine: Some(Arc::new(std::sync::Mutex::new(eval))),
            };
            run_match(&req, &cancel, |_| {})
        };
        let a = run("qwen4basalt");
        let b = run("argon");
        assert_eq!(a.len(), 1);
        assert_eq!(b.len(), 1);
        assert_eq!(
            a[0].moves_uci, b[0].moves_uci,
            "evaluation searches (even by an outside engine) must not change play"
        );
    }

    #[test]
    fn none_evaluator_skips_evaluation_searches() {
        let run = |eval_engine| {
            let cancel = AtomicBool::new(false);
            let req = MatchRequest {
                match_id: 1,
                engine_a: "qwen4basalt",
                engine_b: "random",
                games: 1,
                start_fen: Board::startpos().to_fen(),
                budget: Arc::new(std::sync::Mutex::new(MatchBudget::FixedDepth(1))),
                max_plies: 12,
                seed: 7,
                delay_ms: 0,
                pause: Arc::new(AtomicBool::new(false)),
                eval_engine,
            };
            run_match(&req, &cancel, |_| {})
        };
        let with_eval = run(Some(Arc::new(std::sync::Mutex::new("qwen4basalt"))));
        let without_eval = run(None);
        assert_eq!(with_eval.len(), 1);
        assert_eq!(without_eval.len(), 1);
        assert_eq!(
            with_eval[0].moves_uci, without_eval[0].moves_uci,
            "skipping evaluation searches must not change play"
        );
    }

    struct CountingEngine {
        inner: Box<dyn crate::engine::ChessEngine>,
        analysis_calls: Arc<std::sync::Mutex<Vec<EngineId>>>,
    }

    impl crate::engine::ChessEngine for CountingEngine {
        fn info(&self) -> crate::engine::EngineInfo {
            self.inner.info()
        }
        fn search(
            &mut self,
            board: &Board,
            req: &SearchRequest,
            ctx: &mut SearchContext<'_>,
        ) -> Option<crate::engine::SearchOutput> {
            if req.purpose == crate::engine::SearchPurpose::Analysis {
                self.analysis_calls.lock().unwrap().push(req.engine_id);
            }
            self.inner.search(board, req, ctx)
        }
    }

    #[test]
    fn player_eval_engine_skips_evaluation_searches() {
        // Owner decision 2026-12-24: when the designated evaluator is
        // one of the two playing engines (`auto` resolves to the Black
        // player), the runner reuses each mover's score instead of
        // running a second full-budget evaluation search after every
        // opponent move; only an outside evaluator still searches.
        let run = |eval: EngineId| {
            let analysis_calls = Arc::new(std::sync::Mutex::new(Vec::new()));
            let counter = Arc::clone(&analysis_calls);
            let cancel = AtomicBool::new(false);
            let req = MatchRequest {
                match_id: 1,
                engine_a: "qwen4basalt",
                engine_b: "random",
                games: 1,
                start_fen: Board::startpos().to_fen(),
                budget: Arc::new(std::sync::Mutex::new(MatchBudget::FixedDepth(1))),
                max_plies: 12,
                seed: 7,
                delay_ms: 0,
                pause: Arc::new(AtomicBool::new(false)),
                eval_engine: Some(Arc::new(std::sync::Mutex::new(eval))),
            };
            let mut factory = |id: EngineId| {
                crate::engines::create_engine(id).map(|inner| {
                    Box::new(CountingEngine {
                        inner,
                        analysis_calls: Arc::clone(&counter),
                    }) as Box<dyn crate::engine::ChessEngine>
                })
            };
            let records = run_match_with(&req, &cancel, |_| {}, &mut factory);
            let calls = analysis_calls.lock().unwrap().clone();
            (records, calls)
        };
        let (player_records, player_analysis) = run("random");
        let (outside_records, outside_analysis) = run("argon");
        assert_eq!(player_records.len(), 1);
        assert_eq!(outside_records.len(), 1);
        assert!(
            player_analysis.is_empty(),
            "player evaluator must not run evaluation searches: {player_analysis:?}"
        );
        assert!(
            !outside_analysis.is_empty(),
            "outside evaluator must still run evaluation searches"
        );
        assert_eq!(
            player_records[0].moves_uci, outside_records[0].moves_uci,
            "skipping evaluation searches must not change play"
        );
    }

    #[test]
    fn move_reported_before_its_evaluation() {
        // Owner request 2026-12-14: the move (and board update)
        // must not wait for the evaluator search — MovePlayed
        // precedes MoveEvaluated for every searched ply, even
        // with an outside evaluator.
        use std::cell::RefCell;
        let kinds: RefCell<Vec<&'static str>> = RefCell::new(Vec::new());
        let cancel = AtomicBool::new(false);
        let req = MatchRequest {
            match_id: 1,
            engine_a: "qwen4basalt",
            engine_b: "random",
            games: 1,
            start_fen: Board::startpos().to_fen(),
            budget: Arc::new(std::sync::Mutex::new(MatchBudget::FixedDepth(1))),
            max_plies: 12,
            seed: 7,
            delay_ms: 0,
            pause: Arc::new(AtomicBool::new(false)),
            eval_engine: Some(Arc::new(std::sync::Mutex::new("argon"))),
        };
        let records = run_match(&req, &cancel, |p| {
            kinds.borrow_mut().push(match p {
                MatchProgress::GameStarted { .. } => "started",
                MatchProgress::MovePlayed { book, .. } if book => "book",
                MatchProgress::MovePlayed { .. } => "played",
                MatchProgress::MoveEvaluated { .. } => "evaluated",
                MatchProgress::SearchProgress { .. } => "progress",
                MatchProgress::GameEnded { .. } => "ended",
            });
        });
        assert_eq!(records.len(), 1);
        let kinds = kinds.into_inner();
        let first_played = kinds.iter().position(|k| *k == "played").expect("searched move");
        let first_evaluated =
            kinds.iter().position(|k| *k == "evaluated").expect("evaluation update");
        assert!(
            first_played < first_evaluated,
            "move must be reported before its evaluation: {kinds:?}"
        );
        assert_eq!(
            kinds.iter().filter(|k| **k == "played").count(),
            kinds.iter().filter(|k| **k == "evaluated").count(),
            "every searched ply gets exactly one evaluated update: {kinds:?}"
        );
    }

    #[test]
    fn runner_reports_search_progress_depths() {
        let cancel = AtomicBool::new(false);
        let req = MatchRequest {
            match_id: 1,
            engine_a: "qwen4basalt",
            engine_b: "random",
            games: 1,
            start_fen: Board::startpos().to_fen(),
            budget: Arc::new(std::sync::Mutex::new(MatchBudget::FixedDepth(2))),
            max_plies: 12,
            seed: 7,
            delay_ms: 0,
            pause: Arc::new(AtomicBool::new(false)),
            eval_engine: Some(Arc::new(std::sync::Mutex::new("qwen4basalt"))),
        };
        let seen = std::cell::RefCell::new((0usize, 0u32, false));
        let records = run_match(&req, &cancel, |p| {
            if let MatchProgress::SearchProgress { depth, candidates, .. } = p {
                let mut s = seen.borrow_mut();
                s.0 += 1;
                s.1 = s.1.max(depth);
                if !candidates.is_empty() {
                    s.2 = true;
                }
            }
        });
        assert_eq!(records.len(), 1);
        let (count, max_depth, saw_candidates) = *seen.borrow();
        assert!(count > 0, "per-depth progress must be reported during searches");
        assert!(max_depth >= 1, "progress must include a completed depth");
        assert!(saw_candidates, "progress must carry the current best candidates");
    }

    #[test]
    fn pause_freezes_runner_until_resumed() {
        use std::sync::mpsc;
        let pause = Arc::new(AtomicBool::new(true));
        let req = MatchRequest {
            match_id: 77,
            engine_a: "random",
            engine_b: "qwen4basalt",
            games: 1,
            start_fen: Board::startpos().to_fen(),
            budget: Arc::new(std::sync::Mutex::new(MatchBudget::FixedDepth(1))),
            max_plies: 12,
            seed: 7,
            delay_ms: 0,
            pause: pause.clone(),
            eval_engine: Some(Arc::new(std::sync::Mutex::new("qwen4basalt"))),
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();
        let handle = std::thread::spawn(move || {
            let cancel2 = cancel.clone();
            run_match_with(&req, &cancel2, move |p| {
                let _ = tx.send(p);
            }, &|id: EngineId| engines::create_engine(id))
        });
        match rx.recv_timeout(Duration::from_secs(5)) {
            Ok(MatchProgress::GameStarted { .. }) => {}
            _ => panic!("expected GameStarted first"),
        }
        assert!(
            matches!(rx.recv_timeout(Duration::from_millis(300)), Err(mpsc::RecvTimeoutError::Timeout)),
            "no progress (not even book plies) while paused"
        );
        pause.store(false, Ordering::Relaxed);
        let mut saw_end = false;
        while let Ok(p) = rx.recv_timeout(Duration::from_secs(10)) {
            if matches!(p, MatchProgress::GameEnded { .. }) {
                saw_end = true;
            }
        }
        assert!(saw_end, "match must complete after resume");
        let records = handle.join().expect("runner thread");
        assert_eq!(records.len(), 1);
    }

    #[test]
    fn live_budget_update_applies_from_next_ply_after_resume() {
        use std::sync::mpsc;
        let pause = Arc::new(AtomicBool::new(true));
        let budget = Arc::new(std::sync::Mutex::new(MatchBudget::FixedDepth(1)));
        let req = MatchRequest {
            match_id: 78,
            engine_a: "qwen4basaltsc",
            engine_b: "qwen4basaltsc",
            games: 1,
            // Non-startpos skips the opening book; max_plies ends the
            // game right after the searched moves.
            start_fen: "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1"
                .to_string(),
            budget: budget.clone(),
            max_plies: 2,
            seed: 7,
            delay_ms: 0,
            pause: pause.clone(),
            eval_engine: None,
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();
        let handle = std::thread::spawn(move || {
            let cancel2 = cancel.clone();
            run_match_with(&req, &cancel2, move |p| {
                let _ = tx.send(p);
            }, &|id: EngineId| engines::create_engine(id))
        });
        match rx.recv_timeout(Duration::from_secs(5)) {
            Ok(MatchProgress::GameStarted { .. }) => {}
            _ => panic!("expected GameStarted first"),
        }
        // Budget swap while paused (the GUI pauses first on a budget
        // change, owner decision 2026-12-28): it must govern the very
        // next searched move after resume.
        *budget.lock().unwrap() = MatchBudget::FixedDepth(3);
        pause.store(false, Ordering::Relaxed);
        let mut max_depth = 0;
        let mut saw_end = false;
        while let Ok(p) = rx.recv_timeout(Duration::from_secs(15)) {
            match p {
                MatchProgress::SearchProgress { depth, .. } => {
                    max_depth = max_depth.max(depth);
                }
                MatchProgress::GameEnded { .. } => saw_end = true,
                _ => {}
            }
        }
        assert!(saw_end, "match must complete after resume");
        assert!(
            max_depth >= 3,
            "live budget depth 3 must govern searched moves, saw depth {max_depth}"
        );
        let records = handle.join().expect("runner thread");
        assert_eq!(records.len(), 1);
    }

    #[test]
    fn illegal_move_forfeits_the_game() {
        let cancel = AtomicBool::new(false);
        let req = MatchRequest {
            match_id: 9,
            engine_a: "qwen4basalt",
            engine_b: "random",
            games: 1,
            start_fen: Board::startpos().to_fen(),
            budget: Arc::new(std::sync::Mutex::new(MatchBudget::FixedDepth(1))),
            max_plies: 10,
            seed: 3,
            delay_ms: 0,
            pause: Arc::new(AtomicBool::new(false)),
            eval_engine: Some(Arc::new(std::sync::Mutex::new("qwen4basalt"))),
        };
        let factory = |id: EngineId| {
            if id == "qwen4basalt" {
                Some(Box::new(IllegalEngine) as Box<dyn crate::engine::ChessEngine>)
            } else {
                crate::engines::create_engine(id)
            }
        };
        let records = run_match_with(&req, &cancel, |_| {}, &factory);
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].result, "0-1", "White faulted, Black wins");
        assert_eq!(records[0].reason, EndReason::IllegalMove);
        assert_eq!(records[0].fault_engine, Some("qwen4basalt"));
        assert_eq!(records[0].fault_move.as_deref(), Some("a1a1"));
        // The seeded book line is played before the first engine search,
        // so the forfeited game still starts with it.
        let line = opening_line(3, 0);
        assert!(records[0].moves_uci.len() >= line.len());
        assert!(records[0]
            .moves_uci[..line.len()]
            .iter()
            .map(String::as_str)
            .eq(line.iter().copied()));
    }

    #[test]
    fn panicking_engine_forfeits_the_game() {
        let cancel = AtomicBool::new(false);
        let req = MatchRequest {
            match_id: 10,
            engine_a: "qwen4basalt",
            engine_b: "random",
            games: 1,
            start_fen: Board::startpos().to_fen(),
            budget: Arc::new(std::sync::Mutex::new(MatchBudget::FixedDepth(1))),
            max_plies: 10,
            seed: 3,
            delay_ms: 0,
            pause: Arc::new(AtomicBool::new(false)),
            eval_engine: Some(Arc::new(std::sync::Mutex::new("qwen4basalt"))),
        };
        let factory = |id: EngineId| {
            if id == "qwen4basalt" {
                Some(Box::new(PanicEngine) as Box<dyn crate::engine::ChessEngine>)
            } else {
                crate::engines::create_engine(id)
            }
        };
        let records = run_match_with(&req, &cancel, |_| {}, &factory);
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].result, "0-1");
        assert_eq!(records[0].reason, EndReason::IllegalMove);
        assert_eq!(records[0].fault_move.as_deref(), Some(""));
    }

    #[test]
    fn deterministic_smoke_random_vs_qwen4basalt() {
        let cancel = AtomicBool::new(false);
        let req = MatchRequest {
            match_id: 1,
            engine_a: "random",
            engine_b: "qwen4basalt",
            games: 1,
            start_fen: Board::startpos().to_fen(),
            budget: Arc::new(std::sync::Mutex::new(MatchBudget::FixedDepth(1))),
            max_plies: 12,
            seed: 7,
            delay_ms: 0,
            pause: Arc::new(AtomicBool::new(false)),
            eval_engine: Some(Arc::new(std::sync::Mutex::new("qwen4basalt"))),
        };
        let first = run_match(&req, &cancel, |_| {});
        let second = run_match(&req, &cancel, |_| {});
        assert_eq!(first.len(), 1);
        assert!(first[0].moves_uci.len() <= 12);
        assert_eq!(first, second, "same seed and depth must replay identically");
    }

    #[test]
    fn cancel_during_game_started_aborts_without_moves() {
        use std::cell::RefCell;
        let cancel = AtomicBool::new(false);
        let req = MatchRequest {
            match_id: 12,
            engine_a: "qwen4basaltsc",
            engine_b: "qwen4basaltsc",
            games: 2,
            // Startpos enables the seeded opening book: a post-cancel
            // book ply would otherwise still emit MovePlayed.
            start_fen: Board::startpos().to_fen(),
            budget: Arc::new(std::sync::Mutex::new(MatchBudget::FixedDepth(1))),
            max_plies: 20,
            seed: 5,
            delay_ms: 0,
            pause: Arc::new(AtomicBool::new(false)),
            eval_engine: None,
        };
        let events = RefCell::new(Vec::new());
        let records = run_match_with(
            &req,
            &cancel,
            |p| {
                let is_start = matches!(p, MatchProgress::GameStarted { .. });
                events.borrow_mut().push(p);
                if is_start {
                    cancel.store(true, Ordering::Relaxed);
                }
            },
            &|id: EngineId| engines::create_engine(id),
        );
        assert!(records.is_empty(), "cancelled game must be discarded");
        let events = events.into_inner();
        assert!(
            matches!(events.first(), Some(MatchProgress::GameStarted { .. })),
            "the game started before cancellation"
        );
        assert!(
            !events
                .iter()
                .any(|p| matches!(p, MatchProgress::MovePlayed { .. })),
            "no book or search ply may be emitted after cancel"
        );
        assert!(
            !events
                .iter()
                .any(|p| matches!(p, MatchProgress::GameEnded { .. })),
            "cancelled game is never recorded or ended"
        );
    }
}
