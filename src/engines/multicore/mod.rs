//! Multi-core engines (`multicore: true`): deterministic parallel
//! root search across the available CPU cores (ENGINE_SPEC §3.11).
//! Their display names carry a ⚡ suffix in the UI.

pub mod deepseekv41flash1214;
pub mod glimmer;
pub mod mistral5nano;
pub mod mistral5nanopyroclast;
pub mod museember11;
pub mod qwen4;
pub mod qwen4basalt;
