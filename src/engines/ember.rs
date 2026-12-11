//! The "Ember" engine: the plan's baseline configuration (PLAN.md §5.9).
//! Author: Muse Ember. This file is Ember's; other AIs own theirs.

use crate::engine::{AlphaBetaEngine, EngineConfig, EngineInfo};

pub fn info() -> EngineInfo {
    EngineInfo {
        id: "ember",
        name: "Ember",
        author: "Muse Ember",
        version: "0.1.0",
        description_key: "engine.ember.desc",
        multicore: false,
    }
}

pub fn create() -> AlphaBetaEngine {
    AlphaBetaEngine::new(EngineConfig::ember(), info())
}
