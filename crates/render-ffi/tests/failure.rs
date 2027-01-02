//! Failure-injection tests (Issue #4): the FFI boundary must return status
//! codes (never panic, never unwind) for null args, short buffers, huge
//! geometry values, and injected panics. The `err` out-param always mirrors
//! the return value.

use render_core::{AcBuffer, AcGeometry, AcParams, AcStatus, AcTrace};
use std::ptr;

fn base_params(trace: *mut AcTrace) -> AcParams {
    AcParams {
        strength: 800.0,
        radius: 10.0,
        threshold: 80.0,
        quality: 1,
        bloom_intensity: 150.0,
        knee: 10.0,
        blend_mode: 1,
        tint_r: 1.0,
        tint_g: 1.0,
        tint_b: 1.0,
        par_num: 1,
        par_den: 1,
        field: 0,
        trace,
    }
}

fn buffers(
    w: u32,
    h: u32,
    depth: u8,
    in_rb: usize,
    out_rb: usize,
) -> (Vec<u8>, Vec<u8>, AcBuffer, AcBuffer) {
    let mut in_buf = vec![0u8; in_rb * h as usize];
    let mut out_buf = vec![0u8; out_rb * h as usize];
    for (i, b) in in_buf.iter_mut().enumerate() {
        *b = (i % 251) as u8;
    }
    let in_ac = AcBuffer {
        ptr: in_buf.as_mut_ptr(),
        geom: AcGeometry {
            width: w,
            height: h,
            row_bytes: in_rb,
        },
        depth,
    };
    let out_ac = AcBuffer {
        ptr: out_buf.as_mut_ptr(),
        geom: AcGeometry {
            width: w,
            height: h,
            row_bytes: out_rb,
        },
        depth,
    };
    (in_buf, out_buf, in_ac, out_ac)
}

/// Raw wrapper: call liteglow_render_frame with explicit raw pointers.
fn call(
    params: *const AcParams,
    input: *const AcBuffer,
    output: *mut AcBuffer,
) -> (AcStatus, AcStatus) {
    let mut err = AcStatus::Internal;
    // SAFETY: tests pass either null pointers or pointers valid for the
    // duration of the call (the buffers are alive in the test scope).
    let st = unsafe { render_ffi::liteglow_render_frame(params, input, output, &mut err) };
    (st, err)
}

#[test]
fn null_params_is_rejected() {
    let (_in_buf, _out_buf, in_ac, out_ac) = buffers(8, 4, 8, 32, 32);
    let (st, err) = call(ptr::null(), &in_ac, &mut { out_ac });
    assert_eq!(st, AcStatus::NullArgument);
    assert_eq!(err, st, "err out-param must mirror the return value");
}

#[test]
fn null_input_is_rejected() {
    let params = base_params(ptr::null_mut());
    let (_in_buf, _out_buf, _in_ac, mut out_ac) = buffers(8, 4, 8, 32, 32);
    let (st, err) = call(&params, ptr::null(), &mut out_ac);
    assert_eq!((st, err), (AcStatus::NullArgument, AcStatus::NullArgument));
}

#[test]
fn null_output_is_rejected() {
    let params = base_params(ptr::null_mut());
    let (_in_buf, _out_buf, in_ac, _out_ac) = buffers(8, 4, 8, 32, 32);
    let (st, err) = call(&params, &in_ac, ptr::null_mut());
    assert_eq!((st, err), (AcStatus::NullArgument, AcStatus::NullArgument));
}

#[test]
fn null_err_pointer_is_accepted() {
    let params = base_params(ptr::null_mut());
    let (_in_buf, _out_buf, in_ac, mut out_ac) = buffers(8, 4, 8, 32, 32);
    // SAFETY: valid pointers; null err is allowed by the contract.
    let st =
        unsafe { render_ffi::liteglow_render_frame(&params, &in_ac, &mut out_ac, ptr::null_mut()) };
    assert_eq!(st, AcStatus::Ok);
}

#[test]
fn short_buffer_is_rejected_without_touching_output() {
    let params = base_params(ptr::null_mut());
    let (_in_buf, _out_buf, in_ac, out_ac) = buffers(8, 4, 8, 32, 32);
    let mut bad = AcBuffer {
        ptr: out_ac.ptr,
        geom: AcGeometry {
            width: 8,
            height: 4,
            row_bytes: 31,
        }, // < width*px
        depth: 8,
    };
    let sentinel = vec![0xABu8; 32 * 4];
    unsafe { std::ptr::copy_nonoverlapping(sentinel.as_ptr(), bad.ptr, sentinel.len()) };
    let (st, err) = call(&params, &in_ac, &mut bad);
    assert_eq!(
        (st, err),
        (AcStatus::BufferTooSmall, AcStatus::BufferTooSmall)
    );
    let mut check = vec![0u8; 32 * 4];
    unsafe { std::ptr::copy_nonoverlapping(bad.ptr, check.as_mut_ptr(), check.len()) };
    assert_eq!(check, sentinel, "rejected call must not touch the output");
}

#[test]
fn huge_values_are_rejected_as_overflow() {
    let params = base_params(ptr::null_mut());
    // A geometry whose row_bytes*height would exceed addressable memory:
    // row_bytes near usize::MAX, height large. Validation must reject it
    // before any allocation or pointer arithmetic.
    let mut in_buf = vec![0u8; 4096];
    let in_ac = AcBuffer {
        ptr: in_buf.as_mut_ptr(),
        geom: AcGeometry {
            width: u32::MAX,
            height: u32::MAX,
            row_bytes: usize::MAX,
        },
        depth: 32,
    };
    let mut out_buf = vec![0u8; 4096];
    let mut out_ac = AcBuffer {
        ptr: out_buf.as_mut_ptr(),
        geom: AcGeometry {
            width: u32::MAX,
            height: u32::MAX,
            row_bytes: usize::MAX,
        },
        depth: 32,
    };
    let (st, err) = call(&params, &in_ac, &mut out_ac);
    assert_eq!((st, err), (AcStatus::Overflow, AcStatus::Overflow));

    // width * pixel size overflows usize.
    let mut out2 = AcBuffer {
        ptr: out_buf.as_mut_ptr(),
        geom: AcGeometry {
            width: 4,
            height: 2,
            row_bytes: 64,
        },
        depth: 32,
    };
    let (st, _) = call(
        &params,
        &AcBuffer {
            ptr: in_buf.as_mut_ptr(),
            geom: AcGeometry {
                width: u32::MAX,
                height: 2,
                row_bytes: usize::MAX,
            },
            depth: 32,
        },
        &mut out2,
    );
    assert_eq!(st, AcStatus::Overflow);
}

#[test]
fn zero_dimensions_are_rejected() {
    let params = base_params(ptr::null_mut());
    let mut in_buf = vec![0u8; 64];
    let in_ac = AcBuffer {
        ptr: in_buf.as_mut_ptr(),
        geom: AcGeometry {
            width: 0,
            height: 4,
            row_bytes: 64,
        },
        depth: 8,
    };
    let mut out_buf = vec![0u8; 64];
    let mut out_ac = AcBuffer {
        ptr: out_buf.as_mut_ptr(),
        geom: AcGeometry {
            width: 2,
            height: 2,
            row_bytes: 64,
        },
        depth: 8,
    };
    let (st, err) = call(&params, &in_ac, &mut out_ac);
    assert_eq!(
        (st, err),
        (AcStatus::InvalidGeometry, AcStatus::InvalidGeometry)
    );
}

#[test]
fn injected_panic_is_contained_at_the_boundary() {
    // SAFETY: probe takes no arguments and must not unwind.
    let st = render_ffi::liteglow_render_frame_panic_probe();
    assert_eq!(st, AcStatus::Panic);
    // The process is still alive and further renders work — proof the
    // boundary did not abort.
    let params = base_params(ptr::null_mut());
    let (_in_buf, _out_buf, in_ac, mut out_ac) = buffers(8, 4, 8, 32, 32);
    let (st, err) = call(&params, &in_ac, &mut out_ac);
    assert_eq!((st, err), (AcStatus::Ok, AcStatus::Ok));
}

#[test]
fn aliased_buffers_are_rejected() {
    let params = base_params(ptr::null_mut());
    let mut buf = vec![0u8; 32 * 4];
    let in_ac = AcBuffer {
        ptr: buf.as_mut_ptr(),
        geom: AcGeometry {
            width: 8,
            height: 4,
            row_bytes: 32,
        },
        depth: 8,
    };
    let mut out_ac = AcBuffer {
        ptr: buf.as_mut_ptr(),
        geom: AcGeometry {
            width: 8,
            height: 4,
            row_bytes: 32,
        },
        depth: 8,
    };
    let (st, err) = call(&params, &in_ac, &mut out_ac);
    assert_eq!((st, err), (AcStatus::Aliased, AcStatus::Aliased));
}

#[test]
fn unsupported_depth_is_rejected() {
    let params = base_params(ptr::null_mut());
    let mut in_buf = vec![0u8; 4096];
    let in_ac = AcBuffer {
        ptr: in_buf.as_mut_ptr(),
        geom: AcGeometry {
            width: 8,
            height: 4,
            row_bytes: 32,
        },
        depth: 7,
    };
    let mut out_buf = vec![0u8; 4096];
    let mut out_ac = AcBuffer {
        ptr: out_buf.as_mut_ptr(),
        geom: AcGeometry {
            width: 8,
            height: 4,
            row_bytes: 32,
        },
        depth: 7,
    };
    let (st, err) = call(&params, &in_ac, &mut out_ac);
    assert_eq!(
        (st, err),
        (AcStatus::UnsupportedDepth, AcStatus::UnsupportedDepth)
    );

    let in_ac = AcBuffer { depth: 8, ..in_ac };
    let (st, _) = call(&params, &in_ac, &mut out_ac);
    assert_eq!(
        st,
        AcStatus::UnsupportedDepth,
        "input/output depth mismatch"
    );
}
