//! C ABI boundary for the LiteGlow render core (Issue #4).
//!
//! Materializes the common FFI skeleton (SUPERVISION.md 5.2 /
//! templates/render-ffi-skeleton.rs): null checks, buffer validation, the
//! catch_unwind panic boundary (never unwinds across FFI, never aborts), and
//! status codes. `AcParams` and the dispatch are product-specific; the
//! idioms are kept identical across products.

use std::panic::{catch_unwind, AssertUnwindSafe};

/// Entry point. `err`, when non-null, always receives the same status as the
/// return value.
///
/// # Safety
/// - `params` must be null or point to a valid `AcParams` for the whole call.
/// - `input`/`output` must be null or point to valid `AcBuffer`s whose `ptr`
///   is valid for `row_bytes * height` bytes (aligned per depth) for the
///   whole call.
/// - Buffers must not be mutated concurrently from other threads.
/// - `output` and `input` must not alias.
/// - `params.trace`, when non-null, must point to a valid `AcTrace` for the
///   whole call (written only on success).
#[no_mangle]
pub unsafe extern "C" fn liteglow_render_frame(
    params: *const render_core::AcParams,
    input: *const render_core::AcBuffer,
    output: *mut render_core::AcBuffer,
    err: *mut render_core::AcStatus,
) -> render_core::AcStatus {
    let set_err = |status| {
        if !err.is_null() {
            // SAFETY: `err` is null or a valid out-param (contract above).
            unsafe { *err = status };
        }
        status
    };
    if params.is_null() || input.is_null() || output.is_null() {
        return set_err(render_core::AcStatus::NullArgument);
    }
    // SAFETY: validated non-null above; the pointees live for the whole call
    // per the contract in the doc comment.
    let params = unsafe { &*params };
    let in_buf = unsafe { &*input };
    let out_buf = unsafe { &mut *output };

    // Panic containment: never unwind across the FFI boundary. Validation
    // returns statuses; the kernel stages are the only code that could panic
    // (index math is bounds-checked against the validated geometry first).
    let result = catch_unwind(AssertUnwindSafe(|| {
        render_core::render_frame(params, in_buf, out_buf)
    }));

    match result {
        Ok(status) => set_err(status),
        Err(_) => set_err(render_core::AcStatus::Panic),
    }
}

/// Test-only probe demonstrating the panic boundary: forces a panic inside
/// the same catch_unwind idiom and must return AcStatus_Panic without
/// unwinding. Never called by After Effects.
#[doc(hidden)]
#[no_mangle]
pub extern "C" fn liteglow_render_frame_panic_probe() -> render_core::AcStatus {
    let result = catch_unwind(AssertUnwindSafe(|| {
        panic!("probe");
    }));
    match result {
        Ok(()) => render_core::AcStatus::Ok,
        Err(_) => render_core::AcStatus::Panic,
    }
}
