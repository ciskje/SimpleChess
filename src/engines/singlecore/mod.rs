//! Single-core engines (`multicore: false`): sequential search on
//! the calling thread, polling `SearchContext::tick()`. Holds the
//! sequential engines plus the owner-assigned single-core
//! derivations of multi-core engines (same file base names as
//! their twins in `multicore/`; only the registry ids keep the
//! `…sc` suffix). Display names carry no `SC` suffix.

pub mod argon;
pub mod deepseek;
pub mod deepseek1214;
pub mod ember;
pub mod glimmer;
pub mod mistral5nanosc;
pub mod qwen4;
pub mod qwen4mxfp8;
pub mod random;
pub mod spark;
