//! Engine registry (PLAN.md §5.9): the single registration point.
//! Add an engine = one module under `multicore/` or `singlecore/`
//! (matching its `multicore` flag) + one line in
//! `all_engines`/`create_engine`.

pub mod multicore;
pub mod singlecore;

// No grouped imports: `multicore/` and `singlecore/` intentionally
// share file base names (e.g. qwen4, glimmer), so the folder
// prefix is part of every path below.

use crate::engine::{ChessEngine, EngineId, EngineInfo};

pub const DEFAULT_ENGINE: EngineId = "qwen4";

/// Every registered engine, in UI selector order.
pub fn all_engines() -> Vec<EngineInfo> {
    vec![
        multicore::qwen4::create().info(),
        singlecore::qwen4::create().info(),
        singlecore::qwen4mxfp8::create().info(),
        multicore::qwen4basalt::create().info(),
        singlecore::qwen4basaltsc::create().info(),
        multicore::deepseekv41flash1214::create().info(),
        singlecore::deepseekv41flash1214sc::create().info(),
        singlecore::argon::create().info(),
        multicore::glimmer::create().info(),
        singlecore::glimmer::create().info(),
        multicore::mistral5nano::create().info(),
        singlecore::mistral5nanosc::create().info(),
        multicore::mistral5nanopyroclast::create().info(),
        singlecore::mistral5nanopyroclastsc::create().info(),
        multicore::museember11::create().info(),
        singlecore::museember11sc::create().info(),
        singlecore::random::create().info(),
    ]
}

/// Instantiate an engine by id. `None` for unknown ids (ids are stable
/// forever: settings, CLI and match PGNs cite them).
pub fn create_engine(id: EngineId) -> Option<Box<dyn ChessEngine>> {
    match id {
        "qwen4" => Some(Box::new(multicore::qwen4::create())),
        "qwen4sc" => Some(Box::new(singlecore::qwen4::create())),
        "qwen4mxfp8sc" => Some(Box::new(singlecore::qwen4mxfp8::create())),
        "qwen4basalt" => Some(Box::new(multicore::qwen4basalt::create())),
        "qwen4basaltsc" => Some(Box::new(singlecore::qwen4basaltsc::create())),
        "deepseekv41flash1214" => {
            Some(Box::new(multicore::deepseekv41flash1214::create()))
        }
        "deepseekv41flash1214sc" => {
            Some(Box::new(singlecore::deepseekv41flash1214sc::create()))
        }
        "argon" => Some(Box::new(singlecore::argon::create())),
        "glimmer" => Some(Box::new(multicore::glimmer::create())),
        "glimmersc" => Some(Box::new(singlecore::glimmer::create())),
        "mistral5nano" => Some(Box::new(multicore::mistral5nano::create())),
        "mistral5nanosc" => Some(Box::new(singlecore::mistral5nanosc::create())),
        "mistral5nanopyroclast" => {
            Some(Box::new(multicore::mistral5nanopyroclast::create()))
        }
        "mistral5nanopyroclastsc" => {
            Some(Box::new(singlecore::mistral5nanopyroclastsc::create()))
        }
        "museember11" => Some(Box::new(multicore::museember11::create())),
        "museember11sc" => Some(Box::new(singlecore::museember11sc::create())),
        "random" => Some(Box::new(singlecore::random::create())),
        _ => None,
    }
}

/// Stable text ids of every registered engine (for CLI/settings validation).
pub fn engine_ids() -> Vec<EngineId> {
    all_engines().into_iter().map(|i| i.id).collect()
}

/// Engines selectable for the requested core mode (UI filter checkbox):
/// `true` lists the multi-core variants, `false` the single-core ones.
pub fn engines_for_mode(multicore: bool) -> Vec<EngineInfo> {
    all_engines()
        .into_iter()
        .filter(|i| i.multicore == multicore)
        .collect()
}

/// Keep `id` when it belongs to the requested core mode, otherwise
/// fall back to the first engine of that mode (`DEFAULT_ENGINE` only if
/// the mode list were ever empty).
pub fn normalize_engine_id(id: &str, multicore: bool) -> String {
    let pool = engines_for_mode(multicore);
    if pool.iter().any(|i| i.id == id) {
        return id.to_string();
    }
    // Prefer the same engine's twin in the target pool over falling
    // back to the pool's first engine (qwen4 <-> qwen4sc, glimmer <->
    // glimmersc, ...), so toggling Multi-core keeps a live pair distinct.
    let twin = if multicore {
        id.strip_suffix("sc").map(str::to_string)
    } else {
        Some(format!("{id}sc"))
    };
    if let Some(twin) = twin {
        if pool.iter().any(|i| i.id == twin) {
            return twin;
        }
    }
    pool.first()
        .map(|i| i.id.to_string())
        .unwrap_or_else(|| DEFAULT_ENGINE.to_string())
}

/// Display name for UI lists/labels: multi-core engines carry a
/// ⚡ suffix so parallel engines are recognizable at a glance.
/// Single-core twins share the same base name with no suffix and
/// no `SC` marker (owner request 2026-12-18); ids, PGNs and
/// settings keep citing the stable `…sc` ids.
pub fn display_name(info: &EngineInfo) -> String {
    if info.multicore {
        format!("{} ⚡", info.name)
    } else {
        info.name.to_string()
    }
}

/// Technique tags (l10n `feat.*` keys) an engine actually implements,
/// audited against its search/evaluation code: PVS only where a
/// null-window probe with re-search exists, a transposition table only
/// where one is probed/stored. Twins share the base list; the
/// multi-core variant adds the deterministic parallel root search.
pub fn feature_keys(info: &EngineInfo) -> Vec<&'static str> {
    let base = info.id.strip_suffix("sc").unwrap_or(info.id);
    let mut keys: Vec<&'static str> = match base {
        "qwen4" => vec!["feat.id", "feat.ab", "feat.qs", "feat.checkq", "feat.pst"],
        "qwen4mxfp8" => vec![
            "feat.id", "feat.ab", "feat.qs", "feat.delta", "feat.mvv", "feat.order",
            "feat.lmr", "feat.ext", "feat.tapered", "feat.pst", "feat.pawn",
            "feat.mobility", "feat.king",
        ],
        "qwen4basalt" => vec![
            "feat.id", "feat.pvs", "feat.qs", "feat.checkq", "feat.tt", "feat.mvv",
            "feat.order", "feat.tapered", "feat.pst", "feat.pawn", "feat.king",
        ],
        "deepseekv41flash1214" => vec![
            "feat.id", "feat.pvs", "feat.qs", "feat.order", "feat.lmr", "feat.ext",
            "feat.tapered", "feat.pst", "feat.pawn", "feat.mobility", "feat.king",
        ],
        "argon" => vec![
            "feat.id", "feat.pvs", "feat.qs", "feat.delta", "feat.checkq", "feat.mvv",
            "feat.order", "feat.tapered", "feat.pst", "feat.pawn", "feat.mobility", "feat.king",
        ],
        "glimmer" => vec![
            "feat.id", "feat.ab", "feat.qs", "feat.checkq", "feat.mvv", "feat.order",
            "feat.lmr", "feat.tapered", "feat.pst", "feat.pawn", "feat.mobility", "feat.king",
        ],
        "mistral5nano" => vec![
            "feat.id", "feat.ab", "feat.qs", "feat.checkq", "feat.mvv", "feat.tapered",
            "feat.pst", "feat.mobility", "feat.king",
        ],
        "mistral5nanopyroclast" => vec![
            "feat.id", "feat.ab", "feat.qs", "feat.checkq", "feat.mvv", "feat.tapered",
            "feat.pst", "feat.pawn", "feat.mobility", "feat.king",
        ],
        "museember11" => vec![
            "feat.id", "feat.ab", "feat.qs", "feat.checkq", "feat.order", "feat.ext",
            "feat.tapered", "feat.pst", "feat.pawn", "feat.mobility", "feat.king",
        ],
        _ => vec![], // random: seeded legal moves, no search or evaluation
    };
    if info.multicore {
        keys.push("feat.parallel");
    }
    keys
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::Board;
    use crate::engine::{
        validate_ranked, SearchContext, SearchPurpose, SearchRequest,
    };
    use std::sync::atomic::AtomicBool;
    use std::time::{Duration, Instant};

    fn run_search(engine_id: EngineId, board: &Board, depth: u32, time_ms: u64) -> Option<crate::engine::SearchOutput> {
        let mut engine = create_engine(engine_id)?;
        let cancel = AtomicBool::new(false);
        let req = SearchRequest {
            engine_id,
            fen: board.to_fen(),
            request_id: 1,
            purpose: SearchPurpose::Analysis,
            multipv: 1,
            max_depth: depth,
            time_ms,
            seed: 1,
        };
        let mut ctx = SearchContext::new(Instant::now() + Duration::from_millis(time_ms.max(1)), &cancel);
        engine.search(board, &req, &mut ctx)
    }

    #[test]
    fn core_mode_lists_and_normalization() {
        let multi = engines_for_mode(true);
        let single = engines_for_mode(false);
        assert!(!multi.is_empty() && !single.is_empty());
        assert!(multi.iter().all(|i| i.multicore));
        assert!(single.iter().all(|i| !i.multicore));
        assert_eq!(multi.len() + single.len(), all_engines().len());
        assert_eq!(normalize_engine_id("qwen4", true), "qwen4");
        assert_eq!(normalize_engine_id("qwen4", false), "qwen4sc");
        assert_eq!(normalize_engine_id("qwen4sc", true), "qwen4");
        assert_eq!(normalize_engine_id("glimmer", false), "glimmersc");
        assert_eq!(normalize_engine_id("glimmersc", true), "glimmer");
        assert_eq!(normalize_engine_id("mistral5nano", false), "mistral5nanosc");
        assert_eq!(normalize_engine_id("museember11sc", true), "museember11");
        assert_eq!(normalize_engine_id("mistral5nanopyroclast", false), "mistral5nanopyroclastsc");
        assert_eq!(normalize_engine_id("mistral5nanopyroclastsc", true), "mistral5nanopyroclast");
        assert_eq!(
            normalize_engine_id("deepseekv41flash1214", false),
            "deepseekv41flash1214sc"
        );
        assert_eq!(normalize_engine_id("qwen4basalt", false), "qwen4basaltsc");
        assert_eq!(normalize_engine_id("qwen4basaltsc", true), "qwen4basalt");
        // Non-twins keep the fallback to the first engine of the target pool.
        assert_eq!(normalize_engine_id("random", true), multi[0].id);
        assert_eq!(normalize_engine_id("argon", true), multi[0].id);
        assert_eq!(normalize_engine_id("qwen4mxfp8", true), multi[0].id);
        assert_eq!(normalize_engine_id("ghost", false), single[0].id);
    }

    #[test]
    fn registry_ids_are_unique_and_known_ids_create() {
        let ids = engine_ids();
        let mut sorted = ids.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(ids.len(), sorted.len(), "duplicate engine ids: {ids:?}");
        assert!(create_engine(DEFAULT_ENGINE).is_some());
        assert!(create_engine("nonexistent-engine").is_none());
        for id in &ids {
            assert!(create_engine(id).is_some(), "id {id} listed but not creatable");
        }
    }

    #[test]
    fn display_names_mark_only_multicore() {
        let by_id = |id: &str| all_engines().into_iter().find(|i| i.id == id).unwrap();
        for info in all_engines() {
            assert!(!info.name.contains(" SC"), "{} name keeps an SC suffix", info.id);
            assert_eq!(
                display_name(&info).ends_with(" ⚡"),
                info.multicore,
                "{} display name ⚡ marker disagrees with its multicore flag",
                info.id
            );
        }
        // Single-core twins show the plain base name; ⚡ alone tells
        // them apart from their multi-core counterparts.
        for (multi, single) in [("qwen4", "qwen4sc"), ("glimmer", "glimmersc"), ("mistral5nano", "mistral5nanosc"), ("mistral5nanopyroclast", "mistral5nanopyroclastsc"), ("museember11", "museember11sc"), ("deepseekv41flash1214", "deepseekv41flash1214sc"), ("qwen4basalt", "qwen4basaltsc")] {
            assert!(by_id(multi).multicore && !by_id(single).multicore);
            assert_eq!(by_id(multi).name, by_id(single).name, "{multi}/{single} base names differ");
            assert_eq!(display_name(&by_id(single)), by_id(single).name);
        }
    }

    #[test]
    fn feature_keys_cover_every_engine_and_match_twins() {
        let by_id = |id: &str| all_engines().into_iter().find(|i| i.id == id).unwrap();
        for info in all_engines() {
            for key in feature_keys(&info) {
                assert_ne!(
                    crate::l10n::tr("en", key, &[]),
                    key,
                    "{}: unknown feature key {key}",
                    info.id
                );
            }
        }
        for (multi, single) in [("qwen4", "qwen4sc"), ("qwen4basalt", "qwen4basaltsc"), ("deepseekv41flash1214", "deepseekv41flash1214sc"), ("glimmer", "glimmersc"), ("mistral5nano", "mistral5nanosc"), ("mistral5nanopyroclast", "mistral5nanopyroclastsc"), ("museember11", "museember11sc")] {
            let m = feature_keys(&by_id(multi));
            let s = feature_keys(&by_id(single));
            assert_eq!(&m[..m.len() - 1], s.as_slice(), "{multi}/{single} base features differ");
            assert_eq!(m.last(), Some(&"feat.parallel"), "{multi} must carry the parallel tag");
        }
        assert!(feature_keys(&by_id("qwen4basalt")).contains(&"feat.pvs"));
        assert!(feature_keys(&by_id("qwen4basalt")).contains(&"feat.tt"));
        assert!(!feature_keys(&by_id("mistral5nano")).contains(&"feat.pvs"));
        assert!(feature_keys(&by_id("mistral5nano")).contains(&"feat.checkq"));
        assert!(!feature_keys(&by_id("mistral5nanopyroclast")).contains(&"feat.pvs"));
        assert!(feature_keys(&by_id("mistral5nanopyroclast")).contains(&"feat.pawn"));
        assert!(!feature_keys(&by_id("qwen4")).contains(&"feat.tt"));
        assert!(feature_keys(&by_id("random")).is_empty());
    }

    #[test]
    fn conformance_loop_over_all_engines() {
        let mate_board = Board::from_fen("6k1/5ppp/8/8/8/8/8/4R1K1 w - - 0 1").unwrap();
        let queen_board = Board::from_fen("4k3/8/8/3q4/8/8/8/3RK3 w - - 0 1").unwrap();
        for info in all_engines() {
            if info.id == "random" {
                // The test engine only promises legal moves and fast abort.
                let out = run_search(info.id, &mate_board, 1, 5_000).expect("random must answer");
                assert!(
                    validate_ranked(&mate_board, &out.ranked).is_ok(),
                    "{} ranked output must validate (legal moves, ranks, PVs)",
                    info.id
                );
            } else {
                let mate = run_search(info.id, &mate_board, 3, 10_000).expect("playing engine must answer");
                assert!(
                    validate_ranked(&mate_board, &mate.ranked).is_ok(),
                    "{} ranked output must validate (legal moves, ranks, PVs)",
                    info.id
                );
                assert_eq!(mate.ranked[0].move_uci, "e1e8", "{} must find mate in 1", info.id);
                let queen = run_search(info.id, &queen_board, 3, 10_000).expect("playing engine must answer");
                assert!(
                    validate_ranked(&queen_board, &queen.ranked).is_ok(),
                    "{} ranked output must validate (legal moves, ranks, PVs)",
                    info.id
                );
                assert_eq!(queen.ranked[0].move_uci, "d1d5", "{} must capture the free queen", info.id);
            }
            // Tiny deadline: deadline expiry must return a complete valid
            // ranking promptly (never None, never hang).
            let started = Instant::now();
            let out = run_search(info.id, &Board::startpos(), 4, 1)
                .unwrap_or_else(|| panic!("{} returned None on a deadline abort", info.id));
            assert!(
                validate_ranked(&Board::startpos(), &out.ranked).is_ok(),
                "{} must return a complete legal ranking on a tiny deadline",
                info.id
            );
            assert!(started.elapsed() < Duration::from_secs(2), "{} ignored its deadline", info.id);
        }
    }

    // Owner Tournament game 31, ply 79 (deepseekv41flash1214sc vs
    // qwen4mxfp8sc, BudgetTimeMs=250): the position where the fixed-time
    // deadline aborted before depth 1 and the engine returned None,
    // forfeiting with an empty move. Deadline expiry must now return a
    // complete legal ranking; only cancellation returns None.
    const PLY79_FEN: &str = "2bq2r1/1p6/r1kNp3/1R1Rn3/2p5/5BP1/pQ5P/6K1 w - - 0 40";

    #[test]
    fn past_deadline_returns_complete_ranking_and_cancel_returns_none_at_ply79() {
        let board = Board::from_fen(PLY79_FEN).expect("ply-79 FEN must parse");
        let legal = board.legal_moves().len();
        assert_eq!(legal, 48, "sanity: ply-79 position has 48 legal moves");
        for info in all_engines() {
            let mut engine = create_engine(info.id).expect("registered engine");
            let req = SearchRequest {
                engine_id: info.id,
                fen: PLY79_FEN.to_string(),
                request_id: 1,
                purpose: SearchPurpose::Match,
                multipv: 1,
                max_depth: 4,
                time_ms: 1,
                seed: 1,
            };
            let cancel = AtomicBool::new(false);
            let past = Instant::now() - Duration::from_millis(5);
            let mut ctx = SearchContext::new(past, &cancel);
            let out = engine
                .search(&board, &req, &mut ctx)
                .unwrap_or_else(|| panic!("{} returned None on an expired deadline", info.id));
            validate_ranked(&board, &out.ranked)
                .unwrap_or_else(|e| panic!("{} invalid fallback ranking: {e:?}", info.id));
            assert_eq!(
                out.ranked.len(),
                legal,
                "{} must return every legal root move",
                info.id
            );

            let cancelled = AtomicBool::new(true);
            let mut ctx = SearchContext::new(Instant::now() + Duration::from_secs(10), &cancelled);
            assert!(
                engine.search(&board, &req, &mut ctx).is_none(),
                "{} must still return None when cancelled",
                info.id
            );

            let both = AtomicBool::new(true);
            let mut ctx = SearchContext::new(past, &both);
            assert!(
                engine.search(&board, &req, &mut ctx).is_none(),
                "{} must return None when cancelled even with an expired deadline",
                info.id
            );
        }
    }
}
