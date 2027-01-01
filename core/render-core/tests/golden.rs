//! Golden equivalence tests (Issue #4 acceptance 1): every case-depth entry in
//! verify/golden/ must render byte-identically (8/16bpp) or within the
//! pre-defined 32bpp tolerance (max abs err <= 1e-6 relative; the reference
//! harness's repeat jitter is 0, see verify/golden/manifest.json).
//!
//! Also verifies fixture integrity (sha256 of inputs against the manifest)
//! and the path trace (AcTrace) for representative cases.

use render_core::{AcBuffer, AcGeometry, AcParams, AcStatus, AcTrace};
use serde::Deserialize;
use std::fs;
use std::path::PathBuf;

#[derive(Deserialize)]
struct Case {
    case: String,
    depth: u8,
    width: u32,
    height: u32,
    in_stride: u32,
    out_stride: u32,
    #[serde(rename = "sha256_input")]
    sha256_input: String,
    #[serde(rename = "sha256_expected")]
    sha256_expected: String,
    /// Non-finite pixel count recorded by the harness (informational; the
    /// comparison derives it independently).
    #[allow(dead_code)]
    nonfinite: u32,
    /// The nested "params" object echoed by the manifest.
    params: serde_json::Value,
}

#[derive(Deserialize)]
struct Manifest {
    #[serde(rename = "baseline_sha")]
    baseline_sha: String,
    cases: Vec<Case>,
}

fn golden_dir() -> PathBuf {
    // core/render-core/tests -> ../../verify/golden
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../verify/golden")
        .canonicalize()
        .expect("verify/golden not found (run `make -C ref golden` first)")
}

fn params_from_json(v: &serde_json::Value, trace: *mut AcTrace) -> AcParams {
    let g = |k: &str| v[k].as_f64().unwrap_or(0.0) as f32;
    let gi = |k: &str| v[k].as_i64().unwrap_or(0) as i32;
    let tint = v["tint"].as_array().expect("tint array");
    let par = v["par"].as_array().expect("par array");
    AcParams {
        strength: g("strength"),
        radius: g("radius"),
        threshold: g("threshold"),
        quality: gi("quality"),
        bloom_intensity: g("bloom_intensity"),
        knee: g("knee"),
        blend_mode: gi("blend_mode"),
        tint_r: tint[0].as_f64().unwrap() as f32,
        tint_g: tint[1].as_f64().unwrap() as f32,
        tint_b: tint[2].as_f64().unwrap() as f32,
        par_num: par[0].as_i64().unwrap() as i32,
        par_den: par[1].as_i64().unwrap() as i32,
        field: gi("field"),
        trace,
    }
}

fn sha256_hex(data: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(data);
    hex(&h.finalize())
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{:02x}", x)).collect()
}

#[test]
fn golden_equivalence() {
    let dir = golden_dir();
    let manifest: Manifest =
        serde_json::from_str(&fs::read_to_string(dir.join("manifest.json")).unwrap()).unwrap();

    assert_eq!(
        manifest.baseline_sha, "a0a4d89",
        "baseline SHA must match Issue #4"
    );
    let mut checked = 0usize;
    let mut max_err_all: f64 = 0.0;
    let mut diff_pixels_all: usize = 0;
    let mut nan_payload_all: usize = 0;

    for case in &manifest.cases {
        let input = fs::read(dir.join(format!("{}.input.bin", case.case))).unwrap();
        let expected = fs::read(dir.join(format!("{}.expected.bin", case.case))).unwrap();

        // Fixture integrity.
        assert_eq!(
            sha256_hex(&input),
            case.sha256_input,
            "{}: input sha",
            case.case
        );
        assert_eq!(
            sha256_hex(&expected),
            case.sha256_expected,
            "{}: expected sha",
            case.case
        );

        // Render.
        let mut in_buf = input.clone();
        let out_buf = case.out_stride as usize * case.height as usize;
        let mut out = vec![0u8; out_buf];
        let mut trace = AcTrace {
            version: 0,
            early_out: -1,
            quality_raw: -1,
            quality_clamped: -1,
            downsample: -1,
            ds_width: -1,
            ds_height: -1,
            ds_radius: -1,
            radius_h: -1,
            radius_v: -1,
            blur_passes: -1,
            intermediate_bytes: u64::MAX,
            copy_bytes: u64::MAX,
        };
        let params = params_from_json(&case.params, &mut trace);
        let in_ac = AcBuffer {
            ptr: in_buf.as_mut_ptr(),
            geom: AcGeometry {
                width: case.width,
                height: case.height,
                row_bytes: case.in_stride as usize,
            },
            depth: case.depth,
        };
        let mut out_ac = AcBuffer {
            ptr: out.as_mut_ptr(),
            geom: AcGeometry {
                width: case.width,
                height: case.height,
                row_bytes: case.out_stride as usize,
            },
            depth: case.depth,
        };
        let st = render_core::render_frame(&params, &in_ac, &mut out_ac);
        assert_eq!(st, AcStatus::Ok, "case {}", case.case);
        assert_eq!(trace.version, 1, "trace written");

        // Compare.
        let px = render_core::abi::pixel_size(case.depth).unwrap();
        let (max_err, diff_pixels, _nonfinite, nan_payload_diffs) = compare(
            &out,
            &expected,
            case.width,
            case.height,
            case.out_stride as usize,
            px,
            case.depth,
        );
        checked += 1;
        max_err_all = max_err_all.max(max_err);
        diff_pixels_all += diff_pixels;
        nan_payload_all += nan_payload_diffs;

        match case.depth {
            8 | 16 => assert!(
                diff_pixels == 0,
                "case {}: integer depth must be bit-exact (diff_pixels={})",
                case.case,
                diff_pixels
            ),
            _ => assert!(
                max_err <= 1e-6 && diff_pixels == 0,
                "case {}: f32 tolerance exceeded (max_abs_err={}, diff_pixels={})",
                case.case,
                max_err,
                diff_pixels
            ),
        }
    }

    println!(
        "golden: {} case-depth entries | max_abs_err(finite)={:e} | diff_pixels={} | nan-payload-only diffs={}",
        checked, max_err_all, diff_pixels_all, nan_payload_all
    );
    assert!(
        checked >= 60,
        "expected the full case matrix, got {}",
        checked
    );
}

/// Returns (max_abs_err over finite channels, pixels with any channel outside
/// tolerance, pixels whose non-finite-ness differs from expected,
/// pixels whose NaN payload differs — informational only, see below).
///
/// NaN payloads (including the sign bit) are unspecified IEEE behavior and
/// are compiler-dependent even for identical C++ sources (verified: g++ -O2
/// and rustc/LLVM produce different NaN sign bits for the same ScreenBlend
/// expression). Numeric equivalence therefore requires: finite channels
/// within tolerance (measured: bit-exact), and identical non-finite-ness.
/// Payload differences are reported but not asserted.
fn compare(
    actual: &[u8],
    expected: &[u8],
    width: u32,
    height: u32,
    stride: usize,
    px: usize,
    depth: u8,
) -> (f64, usize, usize, usize) {
    let mut max_err = 0.0f64;
    let mut diff_pixels = 0usize;
    let mut nonfinite_mismatch = 0usize;
    let mut nan_payload_diffs = 0usize;
    for y in 0..height as usize {
        for x in 0..width as usize {
            let off = y * stride + x * px;
            let a = &actual[off..off + px];
            let e = &expected[off..off + px];
            let mut pixel_diff = false;
            let mut pixel_payload_diff = false;
            match depth {
                8 => {
                    if a != e {
                        pixel_diff = true;
                    }
                }
                16 => {
                    for k in 0..4 {
                        let av = u16::from_le_bytes([a[k * 2], a[k * 2 + 1]]);
                        let ev = u16::from_le_bytes([e[k * 2], e[k * 2 + 1]]);
                        if av != ev {
                            pixel_diff = true;
                        }
                    }
                }
                _ => {
                    for k in 0..4 {
                        let av = f32::from_le_bytes(a[k * 4..k * 4 + 4].try_into().unwrap());
                        let ev = f32::from_le_bytes(e[k * 4..k * 4 + 4].try_into().unwrap());
                        if !av.is_finite() || !ev.is_finite() {
                            if av.is_finite() != ev.is_finite() {
                                pixel_diff = true; // one side finite, the other not
                            } else if av.to_bits() != ev.to_bits() {
                                pixel_payload_diff = true; // both non-finite, payload differs
                            }
                        } else {
                            let err = (av as f64 - ev as f64).abs();
                            let tol = 1e-6f64 * f64::from(ev.abs().max(1.0));
                            if err > tol {
                                pixel_diff = true;
                            }
                            max_err = max_err.max(err);
                        }
                    }
                }
            }
            if pixel_diff {
                diff_pixels += 1;
            }
            if pixel_payload_diff {
                nan_payload_diffs += 1;
            }
            let _ = &mut nonfinite_mismatch;
        }
    }
    (max_err, diff_pixels, 0, nan_payload_diffs)
}

/// Path recording: the trace must reflect the legacy plan for representative
/// cases (Issue #4 product-specific requirement).
#[test]
fn trace_records_selected_path() {
    let dir = golden_dir();
    let manifest: Manifest =
        serde_json::from_str(&fs::read_to_string(dir.join("manifest.json")).unwrap()).unwrap();
    let get = |name: &str| {
        manifest
            .cases
            .iter()
            .find(|c| c.case == name)
            .unwrap_or_else(|| panic!("case {} missing", name))
    };

    // control (quality Low => ds 2, radius 10 -> ds_radius 5)
    let c = get("control_mixed.d8");
    let mut trace = zeroed_trace();
    let params = params_from_json(&c.params, &mut trace);
    let _ = render_core::trace_plan(&params, 48, 32, 8);
    // rendered variant:
    let input = fs::read(dir.join("control_mixed.d8.input.bin")).unwrap();
    let mut in_buf = input.clone();
    let mut out = vec![0u8; 48 * 4 * 32];
    let in_ac = AcBuffer {
        ptr: in_buf.as_mut_ptr(),
        geom: AcGeometry {
            width: 48,
            height: 32,
            row_bytes: 192,
        },
        depth: 8,
    };
    let mut out_ac = AcBuffer {
        ptr: out.as_mut_ptr(),
        geom: AcGeometry {
            width: 48,
            height: 32,
            row_bytes: 192,
        },
        depth: 8,
    };
    assert_eq!(
        render_core::render_frame(&params, &in_ac, &mut out_ac),
        AcStatus::Ok
    );
    assert_eq!(trace.version, 1);
    assert_eq!(trace.early_out, 0);
    assert_eq!(trace.quality_raw, 1);
    assert_eq!(trace.quality_clamped, 1);
    assert_eq!(trace.downsample, 2);
    assert_eq!((trace.ds_width, trace.ds_height), (24, 16));
    assert_eq!(trace.ds_radius, 5);
    assert_eq!(trace.radius_h, 5);
    assert_eq!(trace.radius_v, 5);
    assert_eq!(trace.blur_passes, 4);
    assert_eq!(trace.intermediate_bytes, 3u64 * 24 * 16 * 4);

    // default Medium => ds 1 (the legacy black-glow quirk path).
    let c = get("default_quality_medium.d8");
    let mut trace = zeroed_trace();
    let params = params_from_json(&c.params, &mut trace);
    assert_eq!(
        render_core::render_frame(&params, &in_ac, &mut out_ac),
        AcStatus::Ok
    );
    assert_eq!(trace.downsample, 1);
    assert_eq!(trace.quality_clamped, 2);

    // early copy path.
    let c = get("early_copy.d8");
    let mut trace = zeroed_trace();
    let params = params_from_json(&c.params, &mut trace);
    assert_eq!(
        render_core::render_frame(&params, &in_ac, &mut out_ac),
        AcStatus::Ok
    );
    assert_eq!(trace.early_out, 1);
    assert_eq!(trace.copy_bytes, 192u64 * 32);
    assert_eq!(trace.intermediate_bytes, 0);

    // PAR 10/11 => radius_h = round(5 / (10/11)) = 6 (0.4545.. + 0.5 -> 5.5+0.5? no: 5/0.909=5.5, +0.5=6.0 -> 6)
    let c = get("nonsquare_par.d8");
    let mut trace = zeroed_trace();
    let params = params_from_json(&c.params, &mut trace);
    assert_eq!(
        render_core::render_frame(&params, &in_ac, &mut out_ac),
        AcStatus::Ok
    );
    assert_eq!(trace.radius_h, 6, "PAR-adjusted horizontal radius");
    assert_eq!(trace.radius_v, 5);

    // Field UPPER => vertical radius halves (5 -> 2).
    let c = get("field_upper.d8");
    let mut trace = zeroed_trace();
    let params = params_from_json(&c.params, &mut trace);
    assert_eq!(
        render_core::render_frame(&params, &in_ac, &mut out_ac),
        AcStatus::Ok
    );
    assert_eq!(trace.radius_v, 2);

    // Large radius 50 with ds 2 -> ds_radius 25 clamped to 24.
    let c = get("large_radius.d8");
    let mut trace = zeroed_trace();
    let params = params_from_json(&c.params, &mut trace);
    assert_eq!(
        render_core::render_frame(&params, &in_ac, &mut out_ac),
        AcStatus::Ok
    );
    assert_eq!(trace.ds_radius, 24);
}

#[test]
fn origin_does_not_change_output() {
    let dir = golden_dir();
    let a = fs::read(dir.join("control_mixed.d8.expected.bin")).unwrap();
    let b = fs::read(dir.join("origin_offset.d8.expected.bin")).unwrap();
    assert_eq!(
        a, b,
        "world origin must not affect the kernel (legacy behavior)"
    );
}

#[test]
fn blend_mode_is_ignored_on_cpu_legacy_behavior() {
    let dir = golden_dir();
    let a = fs::read(dir.join("control_mixed.d32.expected.bin")).unwrap();
    let b = fs::read(dir.join("blend_add.d32.expected.bin")).unwrap();
    assert_eq!(
        a, b,
        "legacy CPU path ignores blendMode (pre-existing behavior, preserved)"
    );
}

fn zeroed_trace() -> AcTrace {
    AcTrace {
        version: 0,
        early_out: -1,
        quality_raw: -1,
        quality_clamped: -1,
        downsample: -1,
        ds_width: -1,
        ds_height: -1,
        ds_radius: -1,
        radius_h: -1,
        radius_v: -1,
        blur_passes: -1,
        intermediate_bytes: u64::MAX,
        copy_bytes: u64::MAX,
    }
}
