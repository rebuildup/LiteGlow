//! Criterion benches (Issue #4 acceptance 3): Rust core (via the C ABI,
//! `liteglow_render_frame`) vs the legacy reference kernel (`ref/`, built
//! with cc at -O2, same ABI). Identical inputs, warmup + repeats, criterion
//! medians/p95. Results are post-processed into verify/bench/results-*.json
//! (see verify/bench/README.md).
//!
//! Pre-specified main loads (docs/adr/ADR-0005-optimization-targets.md):
//! - heavy: 3840x2160 (4K), quality popup 1 (Low, ds=2 — the only CPU quality
//!   with a working glow in the legacy implementation), radius 50 (max,
//!   ds_radius clamps to 24).
//! - light: 1920x1080, quality 1, radius 1.

use criterion::{criterion_group, criterion_main, Criterion, Throughput};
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

/// Deterministic synthetic frame (same content for both implementations).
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
    _rb: usize,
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
            geom: AcGeometry {
                width: w,
                height: h,
                row_bytes: rb,
            },
            depth,
        };
        Self {
            _input: input,
            _out_buf: out_buf,
            in_ac,
            out_ac,
            _rb: rb,
        }
    }
}

fn bench_one(c: &mut Criterion, name: &str, fx: &mut Fixture, params: &AcParams) {
    let pixels = fx.in_ac.geom.width as u64 * fx.in_ac.geom.height as u64;
    let mut group = c.benchmark_group(name);
    group.throughput(Throughput::Elements(pixels));
    group.sample_size(10);
    group.warm_up_time(std::time::Duration::from_secs(1));
    group.measurement_time(std::time::Duration::from_secs(3));

    group.bench_function("rust_core_ffi", |b| {
        b.iter(|| {
            // SAFETY: buffers valid for the whole benchmark, no aliasing.
            let st = unsafe {
                render_ffi::liteglow_render_frame(
                    params,
                    &fx.in_ac,
                    &mut fx.out_ac,
                    std::ptr::null_mut(),
                )
            };
            assert_eq!(st, AcStatus::Ok);
        })
    });
    group.bench_function("ref_kernel_ffi", |b| {
        b.iter(|| {
            // SAFETY: same contract as above.
            let st = unsafe {
                ref_ffi::ref_liteglow_render_frame(
                    params as *const AcParams,
                    &fx.in_ac as *const AcBuffer,
                    &mut fx.out_ac as *mut AcBuffer,
                    std::ptr::null_mut(),
                )
            };
            assert_eq!(st, AcStatus::Ok);
        })
    });
    group.finish();
}

fn kernel_bench(c: &mut Criterion) {
    // 1080p, 8bpp
    let mut fx = Fixture::new(1920, 1080, 8);
    bench_one(c, "kernel_1080p_d8_light", &mut fx, &bench_params(1.0));
    bench_one(c, "kernel_1080p_d8_heavy", &mut fx, &bench_params(50.0));

    // 1080p, 32bpp
    let mut fx = Fixture::new(1920, 1080, 32);
    bench_one(c, "kernel_1080p_d32_light", &mut fx, &bench_params(1.0));
    bench_one(c, "kernel_1080p_d32_heavy", &mut fx, &bench_params(50.0));

    // 4K, 8bpp
    let mut fx = Fixture::new(3840, 2160, 8);
    bench_one(c, "kernel_4k_d8_light", &mut fx, &bench_params(1.0));
    bench_one(c, "kernel_4k_d8_heavy", &mut fx, &bench_params(50.0));

    // 4K, 32bpp
    let mut fx = Fixture::new(3840, 2160, 32);
    bench_one(c, "kernel_4k_d32_light", &mut fx, &bench_params(1.0));
    bench_one(c, "kernel_4k_d32_heavy", &mut fx, &bench_params(50.0));

    // Radius sweep (intermediate-buffer / radius-scaled work measurement).
    let mut fx = Fixture::new(1920, 1080, 8);
    for r in [5.0f32, 10.0, 24.0] {
        bench_one(
            c,
            &format!("kernel_1080p_d8_radius{r}"),
            &mut fx,
            &bench_params(r),
        );
    }
}

criterion_group!(benches, kernel_bench);
criterion_main!(benches);
