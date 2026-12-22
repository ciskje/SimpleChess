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
        multicore::deepseekv41flash1214::create().info(),
        singlecore::deepseekv41flash1214sc::create().info(),
        singlecore::argon::create().info(),
        multicore::glimmer::create().info(),
        singlecore::glimmer::create().info(),
        multicore::mistral5nano::create().info(),
        singlecore::mistral5nanosc::create().info(),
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
    if all_engines()
        .iter()
        .any(|i| i.id == id && i.multicore == multicore)
    {
        return id.to_string();
    }
    engines_for_mode(multicore)
        .first()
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
        assert_eq!(normalize_engine_id("qwen4sc", true), multi[0].id);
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
        for (multi, single) in [("qwen4", "qwen4sc"), ("glimmer", "glimmersc"), ("mistral5nano", "mistral5nanosc"), ("museember11", "museember11sc"), ("deepseekv41flash1214", "deepseekv41flash1214sc")] {
            assert!(by_id(multi).multicore && !by_id(single).multicore);
            assert_eq!(by_id(multi).name, by_id(single).name, "{multi}/{single} base names differ");
            assert_eq!(display_name(&by_id(single)), by_id(single).name);
        }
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
            // Tiny-deadline abort: must return (Some or None), never hang.
            let started = Instant::now();
            let _ = run_search(info.id, &Board::startpos(), 4, 1);
            assert!(started.elapsed() < Duration::from_secs(2), "{} ignored its deadline", info.id);
        }
    }
}
