//! Engine registry (PLAN.md §5.9): the single registration point.
//! Add an engine = one module here + one line in `all_engines`/`create_engine`.

pub mod argon;
pub mod deepseek;
pub mod ember;
pub mod orion;
pub mod qwen4;
pub mod qwen4sc;
pub mod random;
pub mod spark;
pub mod sparksc;

use crate::engine::{ChessEngine, EngineId, EngineInfo};

pub const DEFAULT_ENGINE: EngineId = "ember";

/// Every registered engine, in UI selector order.
pub fn all_engines() -> Vec<EngineInfo> {
    vec![
        ember::create().info(),
        qwen4::create().info(),
        qwen4sc::create().info(),
        deepseek::create().info(),
        argon::create().info(),
        spark::create().info(),
        sparksc::create().info(),
        orion::create().info(),
        random::create().info(),
    ]
}

/// Instantiate an engine by id. `None` for unknown ids (ids are stable
/// forever: settings, CLI and match PGNs cite them).
pub fn create_engine(id: EngineId) -> Option<Box<dyn ChessEngine>> {
    match id {
        "ember" => Some(Box::new(ember::create())),
        "qwen4" => Some(Box::new(qwen4::create())),
        "qwen4sc" => Some(Box::new(qwen4sc::create())),
        "deepseek" => Some(Box::new(deepseek::create())),
        "argon" => Some(Box::new(argon::create())),
        "spark" => Some(Box::new(spark::create())),
        "sparksc" => Some(Box::new(sparksc::create())),
        "orion" => Some(Box::new(orion::create())),
        "random" => Some(Box::new(random::create())),
        _ => None,
    }
}

/// Stable text ids of every registered engine (for CLI/settings validation).
pub fn engine_ids() -> Vec<EngineId> {
    all_engines().into_iter().map(|i| i.id).collect()
}

/// Display name for UI lists/labels: multi-core engines carry a
/// ⚡ suffix so parallel engines are recognizable at a glance.
/// Raw `EngineInfo::name` (and ids, PGNs, settings) stay untouched.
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
        SearchContext, SearchPurpose, SearchRequest,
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
    fn conformance_loop_over_all_engines() {
        let mate_board = Board::from_fen("6k1/5ppp/8/8/8/8/8/4R1K1 w - - 0 1").unwrap();
        let queen_board = Board::from_fen("4k3/8/8/3q4/8/8/8/3RK3 w - - 0 1").unwrap();
        for info in all_engines() {
            if info.id == "random" {
                // The test engine only promises legal moves and fast abort.
                let out = run_search(info.id, &mate_board, 1, 5_000).expect("random must answer");
                let legal: Vec<String> = mate_board.legal_moves().into_iter().map(|m| m.uci).collect();
                assert!(legal.contains(&out.ranked[0].move_uci));
            } else {
                let mate = run_search(info.id, &mate_board, 3, 10_000).expect("playing engine must answer");
                assert_eq!(mate.ranked[0].move_uci, "e1e8", "{} must find mate in 1", info.id);
                let queen = run_search(info.id, &queen_board, 3, 10_000).expect("playing engine must answer");
                assert_eq!(queen.ranked[0].move_uci, "d1d5", "{} must capture the free queen", info.id);
            }
            // Tiny-deadline abort: must return (Some or None), never hang.
            let started = Instant::now();
            let _ = run_search(info.id, &Board::startpos(), 4, 1);
            assert!(started.elapsed() < Duration::from_secs(2), "{} ignored its deadline", info.id);
        }
    }
}
