//! The "Random" engine: no search at all, every legal move ranked by a
//! seeded shuffle. Exists only to smoke-test matches and the CLI fast;
//! excluded from `--diag` benches and from playing-engine conformance.

use std::sync::atomic::Ordering;

use crate::board::Board;
use crate::engine::{
    Candidate, ChessEngine, EngineInfo, Score, SearchContext, SearchOutput, SearchRequest,
    XorShift64Star,
};

pub struct RandomEngine;

pub fn info() -> EngineInfo {
    EngineInfo {
        id: "random",
        name: "Random",
        author: "SimpleChess (dev)",
        version: "0.1.1",
        description_key: "engine.random.desc",
        multicore: false,
    }
}

pub fn create() -> RandomEngine {
    RandomEngine
}

impl ChessEngine for RandomEngine {
    fn info(&self) -> EngineInfo {
        info()
    }

    fn search(
        &mut self,
        board: &Board,
        req: &SearchRequest,
        ctx: &mut SearchContext<'_>,
    ) -> Option<SearchOutput> {
        if ctx.cancel.load(Ordering::Relaxed) {
            return None;
        }
        let mut moves = board.legal_moves();
        let mut rng = XorShift64Star::new(req.seed);
        // Fisher-Yates shuffle driven by the request seed.
        for i in (1..moves.len()).rev() {
            let j = (rng.next_u64() % (i as u64 + 1)) as usize;
            moves.swap(i, j);
        }
        let ranked: Vec<Candidate> = moves
            .into_iter()
            .enumerate()
            .map(|(idx, m)| Candidate {
                rank: (idx + 1) as u32,
                score: Score::Cp(0),
                depth: 0,
                move_uci: m.uci.clone(),
                pv: vec![m.uci],
            })
            .collect();
        let nodes = ranked.len() as u64;
        Some(SearchOutput { depth: 0, nodes, ranked })
    }
}
