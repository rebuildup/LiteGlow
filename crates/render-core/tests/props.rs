//! Buffer property tests (Issue #4): stride padding, alignment, aliasing,
//! overflow, untouched regions, and the overlap semantics.

use render_core::{AcBuffer, AcGeometry, AcParams, AcStatus, AcTrace};
use std::vec;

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

/// Deterministic content independent of stride: a gradient with bright blobs.
fn fill(buf: &mut [u8], w: u32, h: u32, depth: u8) {
    let px = render_core::abi::pixel_size(depth).unwrap();
    for y in 0..h {
        for x in 0..w {
            let off = (y as usize) * (buf.len() / h as usize) + (x as usize) * px;
            let v = ((x * 13 + y * 7) % 256) as u8;
            let hot = x % 5 == 0 && y % 3 == 0;
            match depth {
                8 => {
                    buf[off] = 255;
                    buf[off + 1] = if hot { 250 } else { v };
                    buf[off + 2] = if hot { 240 } else { v / 2 };
                    buf[off + 3] = if hot { 90 } else { v / 3 };
                }
                16 => {
                    let u = |b: &mut [u8], o: usize, val: u16| {
                        b[o..o + 2].copy_from_slice(&val.to_le_bytes())
                    };
                    let vv = (v as u16) * 128;
                    u(buf, off, 32768);
                    u(buf, off + 2, if hot { 32000 } else { vv });
                    u(buf, off + 4, if hot { 30000 } else { vv / 2 });
                    u(buf, off + 6, if hot { 12000 } else { vv / 3 });
                }
                _ => {
                    let f = |b: &mut [u8], o: usize, val: f32| {
                        b[o..o + 4].copy_from_slice(&val.to_le_bytes())
                    };
                    f(buf, off, 1.0);
                    f(buf, off + 4, if hot { 0.9 } else { v as f32 / 255.0 });
                    f(buf, off + 8, if hot { 0.85 } else { v as f32 / 510.0 });
                    f(buf, off + 12, if hot { 0.3 } else { v as f32 / 765.0 });
                }
            }
        }
    }
}

fn render(w: u32, h: u32, in_pad: usize, out_pad: usize, depth: u8, params: &AcParams) -> Vec<u8> {
    let px = render_core::abi::pixel_size(depth).unwrap();
    let in_rb = w as usize * px + in_pad;
    let out_rb = w as usize * px + out_pad;
    let mut in_buf = vec![0u8; in_rb * h as usize];
    fill(&mut in_buf, w, h, depth);
    let mut out = vec![0u8; out_rb * h as usize];
    let in_ac = AcBuffer {
        ptr: in_buf.as_mut_ptr(),
        geom: AcGeometry {
            width: w,
            height: h,
            row_bytes: in_rb,
        },
        depth,
    };
    let mut out_ac = AcBuffer {
        ptr: out.as_mut_ptr(),
        geom: AcGeometry {
            width: w,
            height: h,
            row_bytes: out_rb,
        },
        depth,
    };
    assert_eq!(
        render_core::render_frame(params, &in_ac, &mut out_ac),
        AcStatus::Ok
    );
    out
}

fn pixel_region(buf: &[u8], w: u32, h: u32, stride: usize, px: usize) -> Vec<u8> {
    let mut v = Vec::with_capacity(w as usize * h as usize * px);
    for y in 0..h as usize {
        v.extend_from_slice(&buf[y * stride..y * stride + w as usize * px]);
    }
    v
}

#[test]
fn stride_padding_does_not_change_pixels() {
    for depth in [8u8, 16, 32] {
        let params = base_params(std::ptr::null_mut());
        let tight = render(37, 11, 0, 0, depth, &params);
        let padded = render(37, 11, 8, 16, depth, &params);
        let px = render_core::abi::pixel_size(depth).unwrap();
        assert_eq!(
            pixel_region(&tight, 37, 11, 37 * px, px),
            pixel_region(&padded, 37, 11, 37 * px + 16, px),
            "depth {} pixel data must not depend on stride padding",
            depth
        );
    }
}

#[test]
fn output_padding_is_preserved() {
    let depth = 8u8;
    let px = 4;
    let (w, h) = (17u32, 5u32);
    let out_rb = w as usize * px + 7;
    let params = base_params(std::ptr::null_mut());
    let in_rb = w as usize * px;
    let mut in_buf = vec![0u8; in_rb * h as usize];
    fill(&mut in_buf, w, h, depth);
    let mut out = vec![0xCDu8; out_rb * h as usize]; // sentinel padding
    let in_ac = AcBuffer {
        ptr: in_buf.as_mut_ptr(),
        geom: AcGeometry {
            width: w,
            height: h,
            row_bytes: in_rb,
        },
        depth,
    };
    let mut out_ac = AcBuffer {
        ptr: out.as_mut_ptr(),
        geom: AcGeometry {
            width: w,
            height: h,
            row_bytes: out_rb,
        },
        depth,
    };
    assert_eq!(
        render_core::render_frame(&params, &in_ac, &mut out_ac),
        AcStatus::Ok
    );
    for y in 0..h as usize {
        for k in w as usize * px..out_rb {
            assert_eq!(
                out[y * out_rb + k],
                0xCD,
                "padding byte ({},{}) must be untouched",
                y,
                k
            );
        }
    }
}

#[test]
fn misaligned_buffers_are_rejected() {
    let (w, h) = (8u32, 4u32);
    let params = base_params(std::ptr::null_mut());
    for (depth, bad_off, expect) in [(16u8, 1usize, true), (32, 2, true), (8, 1, false)] {
        let px = render_core::abi::pixel_size(depth).unwrap();
        let rb = w as usize * px;
        let mut in_buf = vec![0u8; rb * h as usize + 8];
        let mut out = vec![0u8; rb * h as usize + 8];
        let in_ac = AcBuffer {
            ptr: unsafe { in_buf.as_mut_ptr().add(bad_off) },
            geom: AcGeometry {
                width: w,
                height: h,
                row_bytes: rb,
            },
            depth,
        };
        let mut out_ac = AcBuffer {
            ptr: out.as_mut_ptr(),
            geom: AcGeometry {
                width: w,
                height: h,
                row_bytes: rb,
            },
            depth,
        };
        let st = render_core::render_frame(&params, &in_ac, &mut out_ac);
        if expect {
            assert_eq!(st, AcStatus::Misaligned, "depth {} off {}", depth, bad_off);
        } else {
            assert_eq!(st, AcStatus::Ok, "depth 8 needs only 1-byte alignment");
        }
    }
}

#[test]
fn aliased_buffers_are_rejected() {
    let (w, h) = (8u32, 4u32);
    let px = 4;
    let rb = w as usize * px;
    let params = base_params(std::ptr::null_mut());
    let mut buf = vec![0u8; rb * h as usize];
    let in_ac = AcBuffer {
        ptr: buf.as_mut_ptr(),
        geom: AcGeometry {
            width: w,
            height: h,
            row_bytes: rb,
        },
        depth: 8,
    };
    let mut out_ac = AcBuffer {
        ptr: buf.as_mut_ptr(),
        geom: AcGeometry {
            width: w,
            height: h,
            row_bytes: rb,
        },
        depth: 8,
    };
    assert_eq!(
        render_core::render_frame(&params, &in_ac, &mut out_ac),
        AcStatus::Aliased
    );

    // Overlapping but not identical buffers are also rejected.
    let mut buf2 = vec![0u8; rb * h as usize + px];
    let in_ac = AcBuffer {
        ptr: buf2.as_mut_ptr(),
        geom: AcGeometry {
            width: w,
            height: h,
            row_bytes: rb,
        },
        depth: 8,
    };
    let mut out_ac = AcBuffer {
        ptr: unsafe { buf2.as_mut_ptr().add(px) },
        geom: AcGeometry {
            width: w,
            height: h,
            row_bytes: rb,
        },
        depth: 8,
    };
    assert_eq!(
        render_core::render_frame(&params, &in_ac, &mut out_ac),
        AcStatus::Aliased
    );
}

#[test]
fn overflow_geometry_is_rejected() {
    let params = base_params(std::ptr::null_mut());
    let mut buf = vec![0u8; 64];
    // row_bytes * height overflows u64.
    let in_ac = AcBuffer {
        ptr: buf.as_mut_ptr(),
        geom: AcGeometry {
            width: 4,
            height: u32::MAX,
            row_bytes: usize::MAX,
        },
        depth: 8,
    };
    let mut out_ac = AcBuffer {
        ptr: buf.as_mut_ptr(),
        geom: AcGeometry {
            width: 4,
            height: u32::MAX,
            row_bytes: usize::MAX,
        },
        depth: 8,
    };
    assert_eq!(
        render_core::render_frame(&params, &in_ac, &mut out_ac),
        AcStatus::Overflow
    );

    // width * pixel size overflows usize.
    let in_ac = AcBuffer {
        ptr: buf.as_mut_ptr(),
        geom: AcGeometry {
            width: u32::MAX,
            height: 2,
            row_bytes: usize::MAX,
        },
        depth: 8,
    };
    let mut out_ac = AcBuffer {
        ptr: buf.as_mut_ptr(),
        geom: AcGeometry {
            width: u32::MAX,
            height: 2,
            row_bytes: usize::MAX,
        },
        depth: 8,
    };
    assert_eq!(
        render_core::render_frame(&params, &in_ac, &mut out_ac),
        AcStatus::Overflow
    );
}

#[test]
fn short_buffers_are_rejected() {
    let params = base_params(std::ptr::null_mut());
    let mut buf = vec![0u8; 4096];
    let in_ac = AcBuffer {
        ptr: buf.as_mut_ptr(),
        geom: AcGeometry {
            width: 64,
            height: 4,
            row_bytes: 64 * 4 - 1,
        },
        depth: 8,
    };
    let mut out_ac = AcBuffer {
        ptr: buf.as_mut_ptr(),
        geom: AcGeometry {
            width: 64,
            height: 4,
            row_bytes: 256,
        },
        depth: 8,
    };
    assert_eq!(
        render_core::render_frame(&params, &in_ac, &mut out_ac),
        AcStatus::BufferTooSmall
    );
}

#[test]
fn invalid_geometry_is_rejected() {
    let params = base_params(std::ptr::null_mut());
    let mut buf = vec![0u8; 64];
    let in_ac = AcBuffer {
        ptr: buf.as_mut_ptr(),
        geom: AcGeometry {
            width: 0,
            height: 4,
            row_bytes: 64,
        },
        depth: 8,
    };
    let mut out_ac = AcBuffer {
        ptr: buf.as_mut_ptr(),
        geom: AcGeometry {
            width: 4,
            height: 0,
            row_bytes: 64,
        },
        depth: 8,
    };
    assert_eq!(
        render_core::render_frame(&params, &in_ac, &mut out_ac),
        AcStatus::InvalidGeometry
    );
}

#[test]
fn depth_mismatch_is_rejected() {
    let params = base_params(std::ptr::null_mut());
    let mut buf = vec![0u8; 4096];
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
            row_bytes: 64,
        },
        depth: 16,
    };
    assert_eq!(
        render_core::render_frame(&params, &in_ac, &mut out_ac),
        AcStatus::UnsupportedDepth
    );

    let in_ac = AcBuffer {
        ptr: buf.as_mut_ptr(),
        geom: AcGeometry {
            width: 8,
            height: 4,
            row_bytes: 32,
        },
        depth: 12,
    };
    let mut out_ac = AcBuffer {
        ptr: buf.as_mut_ptr(),
        geom: AcGeometry {
            width: 8,
            height: 4,
            row_bytes: 32,
        },
        depth: 12,
    };
    assert_eq!(
        render_core::render_frame(&params, &in_ac, &mut out_ac),
        AcStatus::UnsupportedDepth
    );
}

/// Legacy iterate semantics: only the overlap of input and output worlds is
/// written; the rest of the output stays untouched.
#[test]
fn output_larger_than_input_leaves_outside_untouched() {
    let (w, h) = (6u32, 4u32);
    let (ow, oh) = (10u32, 6u32);
    let px = 4;
    let in_rb = w as usize * px;
    let out_rb = ow as usize * px;
    let params = base_params(std::ptr::null_mut());
    let mut in_buf = vec![0u8; in_rb * h as usize];
    fill(&mut in_buf, w, h, 8);
    let mut out = vec![0xEEu8; out_rb * oh as usize];
    let in_ac = AcBuffer {
        ptr: in_buf.as_mut_ptr(),
        geom: AcGeometry {
            width: w,
            height: h,
            row_bytes: in_rb,
        },
        depth: 8,
    };
    let mut out_ac = AcBuffer {
        ptr: out.as_mut_ptr(),
        geom: AcGeometry {
            width: ow,
            height: oh,
            row_bytes: out_rb,
        },
        depth: 8,
    };
    assert_eq!(
        render_core::render_frame(&params, &in_ac, &mut out_ac),
        AcStatus::Ok
    );
    for y in 0..oh as usize {
        for x in 0..ow as usize {
            let untouched = x >= w as usize || y >= h as usize;
            if untouched {
                assert_eq!(
                    out[y * out_rb + x * 4..y * out_rb + x * 4 + 4],
                    [0xEE; 4],
                    "({},{})",
                    x,
                    y
                );
            }
        }
    }
    // And alpha of untouched pixels is untouched too (checked above bytewise).
}

/// A wide range of small frames must render without panics and produce
/// deterministic results (property-ish sweep over geometry/depth/quality).
#[test]
fn geometry_sweep_is_deterministic() {
    for depth in [8u8, 16, 32] {
        for (w, h) in [(1u32, 1u32), (2, 3), (5, 4), (13, 7), (16, 16), (33, 9)] {
            for quality in [1i32, 2] {
                let mut params = base_params(std::ptr::null_mut());
                params.quality = quality;
                params.radius = if w % 2 == 0 { 10.0 } else { 7.0 };
                let a = render(w, h, 0, 0, depth, &params);
                let b = render(w, h, 0, 0, depth, &params);
                assert_eq!(a, b, "d{} {}x{} q{}", depth, w, h, quality);
            }
        }
    }
}

#[test]
fn unaligned_row_stride_is_rejected_for_typed_depths() {
    // AE worlds always keep row_bytes a multiple of the pixel alignment; the
    // kernel performs typed u16/f32 access, so anything else is rejected.
    let params = base_params(std::ptr::null_mut());
    for (depth, pad) in [(16u8, 1usize), (32, 2)] {
        let px = render_core::abi::pixel_size(depth).unwrap();
        let w = 8u32;
        let mut in_buf = vec![0u8; (w as usize * px + pad) * 4];
        let mut out_buf = vec![0u8; w as usize * px * 4];
        let in_ac = AcBuffer {
            ptr: in_buf.as_mut_ptr(),
            geom: AcGeometry {
                width: w,
                height: 4,
                row_bytes: w as usize * px + pad,
            },
            depth,
        };
        let mut out_ac = AcBuffer {
            ptr: out_buf.as_mut_ptr(),
            geom: AcGeometry {
                width: w,
                height: 4,
                row_bytes: w as usize * px,
            },
            depth,
        };
        assert_eq!(
            render_core::render_frame(&params, &in_ac, &mut out_ac),
            AcStatus::Misaligned
        );
    }
    // Depth 8 tolerates any row stride >= width*4.
    let mut in_buf = vec![0u8; (8 * 4 + 1) * 4];
    let mut out_buf = vec![0u8; 8 * 4 * 4];
    let in_ac = AcBuffer {
        ptr: in_buf.as_mut_ptr(),
        geom: AcGeometry {
            width: 8,
            height: 4,
            row_bytes: 8 * 4 + 1,
        },
        depth: 8,
    };
    let mut out_ac = AcBuffer {
        ptr: out_buf.as_mut_ptr(),
        geom: AcGeometry {
            width: 8,
            height: 4,
            row_bytes: 8 * 4,
        },
        depth: 8,
    };
    assert_eq!(
        render_core::render_frame(&params, &in_ac, &mut out_ac),
        AcStatus::Ok
    );
}
