//! Single-core engines (`multicore: false`): sequential search on
//! the calling thread, polling `SearchContext::tick()`. Holds the
//! sequential engines plus the owner-assigned single-core
//! derivations of multi-core engines (same file base names as
//! their twins in `multicore/`; only the registry ids keep the
//! `…sc` suffix). Display names carry no `SC` suffix.

pub mod argon;
pub mod deepseekv41flash1214sc;
pub mod glimmer;
pub mod mistral5nanosc;
pub mod mistral5nanopyroclastsc;
pub mod museember11sc;
pub mod qwen4;
pub mod qwen4basaltsc;
pub mod qwen4mxfp8;
pub mod random;
