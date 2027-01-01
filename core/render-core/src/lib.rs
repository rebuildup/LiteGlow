//! LiteGlow render core (Issue #4).
//!
//! Bit-exact reimplementation of the legacy CPU pipeline in
//! `LiteGlow.cpp@baseline` (bright pass with soft knee -> 4-pass box blur ->
//! screen blend with tint), extracted verbatim into `ref/` as the reference
//! harness. The legacy behavior — including its defects — is the contract:
//! see `docs/spec/render-core-contract.md`.
//!
//! Layout:
//! - [`abi`]: C ABI types (AcStatus/AcGeometry/AcBuffer/AcParams/AcTrace) and
//!   buffer validation (SUPERVISION.md 5.2 idioms).
//! - [`params`]: the fixed effect contract (registration/params/depths) used
//!   by tests/contract.rs against fixtures/contract.json.
//! - [`kernel`]: per-depth pixel math, replicating the legacy float/integer
//!   operation order exactly (see the C-cast helpers for the x86 UB cases).
//! - [`render`]: frame orchestration (plan computation + staging + trace).

pub mod abi;
pub mod kernel;
pub mod params;
pub mod render;

pub use abi::{
    AcBuffer, AcGeometry, AcParams, AcStatus, AcTrace, AC_DEPTH_16, AC_DEPTH_32, AC_DEPTH_8,
};
pub use render::{render_frame, trace_plan, Plan};
