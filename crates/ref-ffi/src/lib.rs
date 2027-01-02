//! Rust-side bindings for the legacy reference kernel built from `ref/` by
//! cc at -O2 (see build.rs). Exposes `ref_liteglow_render_frame` with the
//! exact same ABI as `liteglow_render_frame` (LiteGlowRenderFFI.h), so
//! criterion benches and cross-checks compare apples to apples.

use render_core::{AcBuffer, AcParams, AcStatus};

extern "C" {
    /// Implemented in ref/legacy_entry.cpp over the verbatim legacy kernel
    /// extract. Same contract as liteglow_render_frame.
    pub fn ref_liteglow_render_frame(
        params: *const AcParams,
        input: *const AcBuffer,
        output: *mut AcBuffer,
        err: *mut AcStatus,
    ) -> AcStatus;
}

/// Safe-ish wrapper mirroring `render_core::render_frame`'s shape.
///
/// # Safety
/// Same contract as `liteglow_render_frame`: valid buffers for the whole
/// call, no aliasing, no concurrent mutation.
pub unsafe fn render(params: &AcParams, input: &AcBuffer, output: &mut AcBuffer) -> AcStatus {
    let mut err = AcStatus::Internal;
    // SAFETY: caller upholds the contract documented above.
    unsafe { ref_liteglow_render_frame(params, input, output, &mut err) }
}
