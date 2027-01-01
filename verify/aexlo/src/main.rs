//! aexlo comparison driver (Issue #4 acceptance 2, SUPERVISION.md 5.5).
//!
//! Loads ONE plugin binary (.aex on Windows / .plugin on macOS) per process
//! via aexlo, renders a golden case at a given depth with the manifest
//! parameters, and dumps the raw output. Run it once for the old SHA binary
//! and once for the candidate, then use `compare` to diff the dumps with the
//! same equivalence policy as the Rust golden tests.
//!
//! Usage:
//!   aexlo-verify render  --plugin <path> --case <name> --depth <8|16|32> \
//!                 --golden <verify/golden> --out <out.bin>
//!   aexlo-verify compare --old <old.bin> --new <new.bin> --case <name> \
//!                 --depth <8|16|32> --width <w> --height <h> --stride <rb>
//!
//! Failure classification (exit codes — see verify/aexlo/README.md):
//!   0 success
//!   2 usage error
//!   3 LOAD_FAILURE     (plugin load / GlobalSetup / ParamsSetup failed:
//!                       includes missing-suite and stubbed-command classes
//!                       reported by aexlo)
//!   4 RENDER_FAILURE   (render command returned an error)
//!   5 TIMEOUT          (observed by the caller; see README watchdog notes)
//!   6 MISMATCH         (compare: outputs differ beyond the policy)
//!
//! This driver itself is NOT_RUN in this environment (Linux, no binaries);
//! it is executed by .github/workflows/verify.yml on windows-latest and
//! macos arm64 runners once the SDK token is restored.

use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(code) => code,
        Err(msg) => {
            eprintln!("error: {msg}");
            usage();
            ExitCode::from(2)
        }
    }
}

fn usage() {
    eprintln!("usage: aexlo-verify render --plugin P --case C --depth D --golden DIR --out F");
    eprintln!("       aexlo-verify compare --old F --new F --case C --depth D --width W --height H --stride S");
}

fn flag(args: &[String], name: &str) -> Result<String, String> {
    let idx = args
        .iter()
        .position(|a| a == name)
        .ok_or_else(|| format!("missing {name}"))?;
    args.get(idx + 1)
        .cloned()
        .ok_or_else(|| format!("missing value for {name}"))
        .map(|v| v.trim_start_matches('=').to_string())
}

fn run(args: &[String]) -> Result<ExitCode, String> {
    match args.first().map(String::as_str) {
        Some("render") => cmd_render(args),
        Some("compare") => cmd_compare(args),
        _ => Err("expected subcommand render|compare".into()),
    }
}

/// Load the case parameters from the golden manifest.
fn load_case(golden: &str, case: &str, depth: u8) -> Result<serde_json::Value, String> {
    let manifest = PathBuf::from(golden).join("manifest.json");
    let m: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&manifest).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    for c in m["cases"].as_array().ok_or("cases")? {
        if c["case"].as_str() == Some(case) && c["depth"].as_u64() == Some(depth as u64) {
            return Ok(c.clone());
        }
    }
    Err(format!("case {case} d{depth} not in {manifest:?}"))
}

#[allow(unused_variables)]
fn cmd_render(args: &[String]) -> Result<ExitCode, String> {
    let plugin = flag(args, "--plugin")?;
    let case = flag(args, "--case")?;
    let depth: u8 = flag(args, "--depth")?.parse().map_err(|_| "bad depth")?;
    let golden = flag(args, "--golden")?;
    let out = flag(args, "--out")?;

    let c = load_case(&golden, &case, depth)?;
    let width = c["width"].as_u64().ok_or("width")? as u32;
    let height = c["height"].as_u64().ok_or("height")? as u32;
    let in_stride = c["in_stride"].as_u64().ok_or("in_stride")? as usize;
    let p = &c["params"];
    let input_file = c["input_file"].as_str().ok_or("input_file")?;

    // Golden input bytes are full rows (in_stride * height) in AE world
    // layout; aexlo layers are tight, so validate the case is tight-strided
    // (all committed cases are; the stride-padding case is exercised by the
    // SDK-free Rust tests instead).
    let px = match depth {
        8 => 4usize,
        16 => 8,
        _ => 16,
    };
    if in_stride != width as usize * px {
        return Err("aexlo driver requires tight-stride cases (padding cases run in the Rust tests)".into());
    }
    let input = std::fs::read(PathBuf::from(&golden).join(input_file)).map_err(|e| e.to_string())?;

    render_with_aexlo(&plugin, depth, width, height, &input, p, &out)
}

/// aexlo-backed render. Kept in one place so the win/mac build compiles the
/// same code path; failure classification is documented in the README.
#[cfg(any(target_os = "windows", target_os = "macos"))]
fn render_with_aexlo(
    plugin: &str,
    depth: u8,
    width: u32,
    height: u32,
    input: &[u8],
    p: &serde_json::Value,
    out_path: &str,
) -> Result<ExitCode, String> {
    use aexlo::{Host, Layer, ParamValue, Time};

    // LOAD_FAILURE class: load + sequence setup + params setup.
    let mut fx = Host::get().load(plugin).map_err(|e| format!("LOAD_FAILURE: {e}"))?;

    let tint = p["tint"].as_array().ok_or("tint array")?;
    let tint_f = |i: usize| tint[i].as_f64().unwrap_or(0.0) as f32;
    let params: Vec<(u32, ParamValue)> = vec![
        (1, ParamValue::Float(p["strength"].as_f64().unwrap_or(0.0))),
        (2, ParamValue::Float(p["radius"].as_f64().unwrap_or(0.0))),
        (3, ParamValue::Float(p["threshold"].as_f64().unwrap_or(0.0))),
        (4, ParamValue::Popup(p["quality"].as_i64().unwrap_or(1) as i32)),
        (5, ParamValue::Float(p["bloom_intensity"].as_f64().unwrap_or(0.0))),
        (6, ParamValue::Float(p["knee"].as_f64().unwrap_or(0.0))),
        (7, ParamValue::Popup(p["blend_mode"].as_i64().unwrap_or(1) as i32)),
        // Tint color from the manifest params (0..1 per channel; opaque).
        (8, ParamValue::Color([tint_f(0), tint_f(1), tint_f(2), 1.0])),
    ];
    for (idx, val) in params.into_iter() {
        fx.set_param(idx, val).map_err(|e| format!("LOAD_FAILURE: set_param({idx}): {e}"))?;
    }

    match depth {
        8 => {
            fx.set_input_layer(Layer::from_argb8_bytes(width, height, input));
        }
        16 => {
            fx.set_input_layer(Layer::from_argb16_bytes(width, height, input));
        }
        _ => {
            fx.set_input_layer(Layer::from_argb128_bytes(width, height, input));
        }
    }
    fx.set_time(Time::frame(0, 30));

    // RENDER_FAILURE class: the render command returns an error status.
    fx.render_frame().map_err(|e| format!("RENDER_FAILURE: {e}"))?;

    let bytes = fx.read_output_bytes();
    std::fs::write(out_path, bytes).map_err(|e| e.to_string())?;
    Ok(ExitCode::SUCCESS)
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn render_with_aexlo(
    _plugin: &str,
    _depth: u8,
    _width: u32,
    _height: u32,
    _input: &[u8],
    _p: &serde_json::Value,
    _out_path: &str,
) -> Result<ExitCode, String> {
    Err("NOT_RUN: aexlo supports Windows x64 / macOS arm64 only (this environment is Linux)".into())
}

fn cmd_compare(args: &[String]) -> Result<ExitCode, String> {
    let old = flag(args, "--old")?;
    let new = flag(args, "--new")?;
    let depth: u8 = flag(args, "--depth")?.parse().map_err(|_| "bad depth")?;
    let width: usize = flag(args, "--width")?.parse().map_err(|_| "bad width")?;
    let height: usize = flag(args, "--height")?.parse().map_err(|_| "bad height")?;
    let stride: usize = flag(args, "--stride")?.parse().map_err(|_| "bad stride")?;
    let px = match depth {
        8 => 4usize,
        16 => 8,
        _ => 16,
    };
    if stride < width * px {
        return Err("stride < width * px".into());
    }
    let a = std::fs::read(&old).map_err(|e| e.to_string())?;
    let b = std::fs::read(&new).map_err(|e| e.to_string())?;
    if a.len() != stride * height || b.len() != stride * height {
        return Err(format!("size mismatch: {} / {} expected {}", a.len(), b.len(), stride * height));
    }
    let (diff, max_err) = diff_policy(&a, &b, width, height, stride, px, depth);
    if diff == 0 {
        println!("MISMATCH check: OK (diff_pixels=0, max_abs_err={max_err:e})");
        Ok(ExitCode::SUCCESS)
    } else {
        println!("MISMATCH: diff_pixels={diff} max_abs_err={max_err:e}");
        Ok(ExitCode::from(6))
    }
}

/// Same policy as core/render-core/tests/golden.rs: 8/16bpp bit-exact; 32bpp
/// finite channels within 1e-6 relative; NaN payloads are not compared.
fn diff_policy(a: &[u8], b: &[u8], w: usize, h: usize, stride: usize, px: usize, depth: u8) -> (usize, f64) {
    let mut diff = 0usize;
    let mut max_err = 0.0f64;
    for y in 0..h {
        for x in 0..w {
            let off = y * stride + x * px;
            let (pa, pb) = (&a[off..off + px], &b[off..off + px]);
            let mut pixel_diff = false;
            match depth {
                8 => pixel_diff = pa != pb,
                16 => {
                    for k in 0..4 {
                        if pa[k * 2..k * 2 + 2] != pb[k * 2..k * 2 + 2] {
                            pixel_diff = true;
                        }
                    }
                }
                _ => {
                    for k in 0..4 {
                        let va = f32::from_le_bytes(pa[k * 4..k * 4 + 4].try_into().unwrap());
                        let vb = f32::from_le_bytes(pb[k * 4..k * 4 + 4].try_into().unwrap());
                        if va.is_finite() != vb.is_finite() {
                            pixel_diff = true;
                        } else if va.is_finite() {
                            let err = (va as f64 - vb as f64).abs();
                            if err > 1e-6f64 * f64::from(va.abs().max(vb.abs()).max(1.0)) {
                                pixel_diff = true;
                            }
                            max_err = max_err.max(err);
                        }
                    }
                }
            }
            if pixel_diff {
                diff += 1;
            }
        }
    }
    (diff, max_err)
}
