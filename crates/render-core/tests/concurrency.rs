//! Concurrency tests (Issue #4): no global mutable state; rendering the same
//! input on many threads produces identical outputs, and disjoint outputs
//! render concurrently without interference.

use render_core::{AcBuffer, AcGeometry, AcParams, AcStatus};
use std::sync::Arc;

/// AcParams carries a raw trace pointer, which makes it !Send by default; the
/// null-trace params used here are read-only during the render (the core has
/// no global mutable state), so wrapping them is sound.
struct SendParams(AcParams);
unsafe impl Send for SendParams {}
unsafe impl Sync for SendParams {}

fn params() -> AcParams {
    AcParams {
        strength: 800.0,
        radius: 12.0,
        threshold: 80.0,
        quality: 1,
        bloom_intensity: 150.0,
        knee: 10.0,
        blend_mode: 1,
        tint_r: 1.0,
        tint_g: 0.9,
        tint_b: 0.8,
        par_num: 1,
        par_den: 1,
        field: 0,
        trace: std::ptr::null_mut(),
    }
}

fn make_input(w: u32, h: u32, depth: u8) -> Vec<u8> {
    let px = render_core::abi::pixel_size(depth).unwrap();
    let rb = w as usize * px;
    let mut buf = vec![0u8; rb * h as usize];
    for y in 0..h {
        for x in 0..w {
            let off = y as usize * rb + x as usize * px;
            let v = ((x * 31 + y * 17) % 256) as u8;
            match depth {
                8 => {
                    buf[off..off + 4].copy_from_slice(&[255, v, v / 2, v / 3]);
                }
                16 => {
                    for k in 0..4 {
                        let val = (v as u16) * (100 + k as u16 * 7);
                        buf[off + k * 2..off + k * 2 + 2].copy_from_slice(&val.to_le_bytes());
                    }
                }
                _ => {
                    for k in 0..4 {
                        let val = (v as f32 / (k as f32 + 1.0)) * 1.5;
                        buf[off + k * 4..off + k * 4 + 4].copy_from_slice(&val.to_le_bytes());
                    }
                }
            }
        }
    }
    buf
}

#[test]
fn concurrent_renders_are_identical() {
    let (w, h) = (64u32, 48u32);
    for depth in [8u8, 16, 32] {
        let px = render_core::abi::pixel_size(depth).unwrap();
        let rb = w as usize * px;
        let input = Arc::new(make_input(w, h, depth));
        let params = Arc::new(SendParams(params()));
        let threads = 8;
        let mut handles = Vec::new();
        for _ in 0..threads {
            let input = Arc::clone(&input);
            let params = Arc::clone(&params);
            handles.push(std::thread::spawn(move || {
                // SAFETY: AcBuffer is repr(C) with no drop; the raw pointer
                // borrows the Arc-owned Vec, which outlives the thread join.
                let in_ac = AcBuffer {
                    ptr: input.as_ptr() as *mut u8,
                    geom: AcGeometry {
                        width: w,
                        height: h,
                        row_bytes: rb,
                    },
                    depth,
                };
                let mut out = vec![0u8; rb * h as usize];
                let mut out_ac = AcBuffer {
                    ptr: out.as_mut_ptr(),
                    geom: AcGeometry {
                        width: w,
                        height: h,
                        row_bytes: rb,
                    },
                    depth,
                };
                let st = render_core::render_frame(&params.0, &in_ac, &mut out_ac);
                assert_eq!(st, AcStatus::Ok);
                out
            }));
        }
        let first = handles.remove(0).join().unwrap();
        for h in handles {
            assert_eq!(
                h.join().unwrap(),
                first,
                "depth {} outputs differ across threads",
                depth
            );
        }
    }
}

#[test]
fn concurrent_disjoint_outputs_do_not_interfere() {
    let (w, h) = (32u32, 32u32);
    let px = 4;
    let rb = w as usize * px;
    let input = Arc::new(make_input(w, h, 8));
    let params = Arc::new(SendParams(params()));

    // Reference single-threaded result.
    let in_ac = AcBuffer {
        ptr: input.as_ptr() as *mut u8,
        geom: AcGeometry {
            width: w,
            height: h,
            row_bytes: rb,
        },
        depth: 8,
    };
    let mut single = vec![0u8; rb * h as usize];
    let mut out_ac = AcBuffer {
        ptr: single.as_mut_ptr(),
        geom: AcGeometry {
            width: w,
            height: h,
            row_bytes: rb,
        },
        depth: 8,
    };
    assert_eq!(
        render_core::render_frame(&params.0, &in_ac, &mut out_ac),
        AcStatus::Ok
    );

    let mut handles = Vec::new();
    for _ in 0..16 {
        let input = Arc::clone(&input);
        let params = Arc::clone(&params);
        handles.push(std::thread::spawn(move || {
            let in_ac = AcBuffer {
                ptr: input.as_ptr() as *mut u8,
                geom: AcGeometry {
                    width: w,
                    height: h,
                    row_bytes: rb,
                },
                depth: 8,
            };
            let mut out = vec![0u8; rb * h as usize];
            let mut out_ac = AcBuffer {
                ptr: out.as_mut_ptr(),
                geom: AcGeometry {
                    width: w,
                    height: h,
                    row_bytes: rb,
                },
                depth: 8,
            };
            assert_eq!(
                render_core::render_frame(&params.0, &in_ac, &mut out_ac),
                AcStatus::Ok
            );
            out
        }));
    }
    for h in handles {
        assert_eq!(h.join().unwrap(), single);
    }
}
