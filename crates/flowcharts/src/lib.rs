//! Control-flow flowcharts and call graphs from source code.
//!
//! ```text
//! source file ─► frontend (per language) ─► cfg (shared engine) ─► ir::Document ─► output
//! ```
//!
//! [`calls::link`] connects the calls of every document in a run before output.

pub mod calls;
pub mod cfg;
pub mod frontends;
pub mod ir;
pub mod labels;
pub mod serialize;
pub mod text;
