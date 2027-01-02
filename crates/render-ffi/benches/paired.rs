//! Paired (interleaved) A/B bench: Rust core vs the legacy reference kernel
//! (FFI), both via the same C ABI and identical inputs.
//!
//! Motivation (Issue #6 / ADR-0005 §6, cross-product notice from the
//! supervisor): the criterion layout in `benches/kernel.rs` measures the
//! rust block first and the ref block second within each group process, and
//! the groups themselves run minutes apart. Machine drift between those
//! windows shows up as an implementation difference — the quiet-CI run
//! 53130681031 recorded physically impossible orderings (rust 1080p heavy
//! slower than rust 4K heavy, which does strictly more work). This bench
//! interleaves the two implementations sample-by-sample: every rust sample
//! is immediately followed by a ref sample, so multiplicative drift cancels
//! out of the per-pair rust/ref ratio.
//!
//! Cases are exactly the ADR-0005 loads (heavy/light at 1080p/4K in d8/d32,
//! plus the 1080p d8 radius sweep), with the same inputs/params as
//! `benches/kernel.rs`.
//!
//! Run: cargo bench -p render-ffi --bench paired
//! The tail of the output is a `PAIRED_RESULTS` JSON line for
//! `verify/bench/results_ci_<run>_paired.json`.

use std::hint::black_box;
use std::time::Instant;

use render_core::{AcBuffer, AcGeometry, AcParams, AcStatus};

fn bench_params(radius: f32) -> AcParams {
    AcParams {
        strength: 800.0,
        radius,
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
        trace: std::ptr::null_mut(),
    }
}

/// Deterministic synthetic frame — byte-identical to `benches/kernel.rs`
/// (`make_frame`) so the paired numbers are comparable with the criterion
/// groups.
fn make_frame(w: u32, h: u32, depth: u8) -> Vec<u8> {
    let px = render_core::abi::pixel_size(depth).unwrap();
    let rb = w as usize * px;
    let mut buf = vec![0u8; rb * h as usize];
    for y in 0..h {
        for x in 0..w {
            let off = y as usize * rb + x as usize * px;
            let v = ((x * 13 + y * 7) % 256) as u8;
            let hot = (x % 7 == 0 && y % 5 == 0) || x == 0 || y == 0;
            match depth {
                8 => {
                    buf[off] = 255;
                    buf[off + 1] = if hot { 250 } else { v };
                    buf[off + 2] = if hot { 240 } else { v / 2 };
                    buf[off + 3] = if hot { 90 } else { v / 3 };
                }
                16 => {
                    fn u16put(buf: &mut [u8], o: usize, val: u16) {
                        buf[o..o + 2].copy_from_slice(&val.to_le_bytes());
                    }
                    let vv = (v as u16) * 128;
                    u16put(&mut buf, off, 32768);
                    u16put(&mut buf, off + 2, if hot { 32000 } else { vv });
                    u16put(&mut buf, off + 4, if hot { 30000 } else { vv / 2 });
                    u16put(&mut buf, off + 6, if hot { 12000 } else { vv / 3 });
                }
                _ => {
                    fn f32put(buf: &mut [u8], o: usize, val: f32) {
                        buf[o..o + 4].copy_from_slice(&val.to_le_bytes());
                    }
                    f32put(&mut buf, off, 1.0);
                    f32put(&mut buf, off + 4, if hot { 0.9 } else { v as f32 / 255.0 });
                    f32put(&mut buf, off + 8, if hot { 0.85 } else { v as f32 / 510.0 });
                    f32put(&mut buf, off + 12, if hot { 0.3 } else { v as f32 / 765.0 });
                }
            }
        }
    }
    buf
}

struct Fixture {
    /// Keeps the input alive for the raw pointer in `in_ac`.
    _input: Vec<u8>,
    /// Keeps the output storage alive for the raw pointer in `out_ac`.
    _out_buf: Vec<u8>,
    in_ac: AcBuffer,
    out_ac: AcBuffer,
}

impl Fixture {
    fn new(w: u32, h: u32, depth: u8) -> Self {
        let px = render_core::abi::pixel_size(depth).unwrap();
        let rb = w as usize * px;
        let mut input = make_frame(w, h, depth);
        let mut out_buf = vec![0u8; rb * h as usize];
        let in_ac = AcBuffer {
            ptr: input.as_mut_ptr(),
            geom: AcGeometry {
                width: w,
                height: h,
                row_bytes: rb,
            },
            depth,
        };
        let out_ac = AcBuffer {
            ptr: out_buf.as_mut_ptr(),
            geom: in_ac.geom,
            depth,
        };
        Self {
            _input: input,
            _out_buf: out_buf,
            in_ac,
            out_ac,
        }
    }
}

fn median(sorted: &[f64]) -> f64 {
    sorted[sorted.len() / 2]
}

fn main() {
    // (label, width, height, depth, radius) — the ADR-0005 loads, identical
    // to the criterion groups in `benches/kernel.rs`.
    let cases: [(&str, u32, u32, u8, f32); 11] = [
        ("kernel_1080p_d8_light", 1920, 1080, 8, 1.0),
        ("kernel_1080p_d8_heavy", 1920, 1080, 8, 50.0),
        ("kernel_1080p_d32_light", 1920, 1080, 32, 1.0),
        ("kernel_1080p_d32_heavy", 1920, 1080, 32, 50.0),
        ("kernel_4k_d8_light", 3840, 2160, 8, 1.0),
        ("kernel_4k_d8_heavy", 3840, 2160, 8, 50.0),
        ("kernel_4k_d32_light", 3840, 2160, 32, 1.0),
        ("kernel_4k_d32_heavy", 3840, 2160, 32, 50.0),
        ("kernel_1080p_d8_radius5", 1920, 1080, 8, 5.0),
        ("kernel_1080p_d8_radius10", 1920, 1080, 8, 10.0),
        ("kernel_1080p_d8_radius24", 1920, 1080, 8, 24.0),
    ];
    let rows: Vec<(String, f64, f64, f64, f64, f64)> = cases
        .iter()
        .map(|&(label, w, h, depth, radius)| run_case(label, w, h, depth, radius))
        .collect();

    let mut json = String::from("{\"cases\":[");
    for (i, (id, rm, rmin, dm, fmin, ratio)) in rows.iter().enumerate() {
        if i > 0 {
            json.push(',');
        }
        json.push_str(&format!(
            "{{\"id\":\"{id}\",\"rust_median_ms\":{rm:.6},\"rust_min_ms\":{rmin:.6},\"ref_median_ms\":{dm:.6},\"ref_min_ms\":{fmin:.6},\"paired_ratio_median\":{ratio:.6}}}"
        ));
    }
    json.push_str("]}");
    println!("PAIRED_RESULTS {json}");
}

/// One paired case: (label, rust_med_ms, rust_min_ms, ref_med_ms, ref_min_ms,
/// paired_ratio_median). rust/ref are interleaved sample-by-sample; the
/// per-pair ratio median is the drift-robust verdict number
/// (< 1.0 = rust faster).
fn run_case(
    label: &str,
    w: u32,
    h: u32,
    depth: u8,
    radius: f32,
) -> (String, f64, f64, f64, f64, f64) {
    let mut fx = Fixture::new(w, h, depth);
    let params = bench_params(radius);

    // Interleaved timing: one rust sample immediately followed by one ref
    // sample ("pair"), repeated. Both sides of a pair see the same machine
    // state; the per-pair ratio t_rust/t_ref cancels multiplicative drift
    // (a slower machine inflates both sides equally).
    let pairs = 40;
    let mut t_rust: Vec<f64> = Vec::with_capacity(pairs);
    let mut t_ref: Vec<f64> = Vec::with_capacity(pairs);
    // Warmup both paths (page faults, caches, branch predictors).
    for k in 0..6 {
        if k % 2 == 0 {
            // SAFETY: buffers valid for the whole benchmark, no aliasing.
            let st = unsafe {
                render_ffi::liteglow_render_frame(
                    &params,
                    &fx.in_ac,
                    &mut fx.out_ac,
                    std::ptr::null_mut(),
                )
            };
            assert_eq!(st, AcStatus::Ok, "rust render failed");
        } else {
            // SAFETY: same contract as above.
            let st = unsafe {
                ref_ffi::ref_liteglow_render_frame(
                    &params as *const AcParams,
                    &fx.in_ac as *const AcBuffer,
                    &mut fx.out_ac as *mut AcBuffer,
                    std::ptr::null_mut(),
                )
            };
            assert_eq!(st, AcStatus::Ok, "ref render failed");
        }
    }
    for k in 0..2 * pairs {
        if k % 2 == 0 {
            let t = Instant::now();
            // SAFETY: as above.
            let st = unsafe {
                black_box(render_ffi::liteglow_render_frame(
                    black_box(&params),
                    &fx.in_ac,
                    &mut fx.out_ac,
                    std::ptr::null_mut(),
                ))
            };
            assert_eq!(st, AcStatus::Ok, "rust render failed");
            t_rust.push(black_box(t.elapsed()).as_secs_f64() * 1e3);
        } else {
            let t = Instant::now();
            // SAFETY: as above.
            black_box(unsafe {
                ref_ffi::ref_liteglow_render_frame(
                    &params as *const AcParams,
                    &fx.in_ac as *const AcBuffer,
                    &mut fx.out_ac as *mut AcBuffer,
                    std::ptr::null_mut(),
                )
            });
            t_ref.push(black_box(t.elapsed()).as_secs_f64() * 1e3);
        }
    }
    // Pair k is (t_rust[k], t_ref[k]) in time order (rust sample immediately
    // followed by its ref sample); compute the paired ratios BEFORE sorting,
    // then sort for the marginal medians/minima.
    let mut ratios: Vec<f64> = t_rust
        .iter()
        .zip(t_ref.iter())
        .map(|(&r, &f)| r / f)
        .collect();
    ratios.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let ratio_med = median(&ratios);
    t_rust.sort_by(|a, b| a.partial_cmp(b).unwrap());
    t_ref.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let rm = median(&t_rust);
    let dm = median(&t_ref);
    let rmin = t_rust[0];
    let fmin = t_ref[0];
    println!(
        "{label}: rust med {rm:.3} min {rmin:.3} | ref med {dm:.3} min {fmin:.3} | paired rust/ref ratio median {ratio_med:.4}"
    );
    (label.to_string(), rm, rmin, dm, fmin, ratio_med)
}
