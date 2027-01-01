//! Contract tests (Issue #4 acceptance: pin the pre-change contract).
//!
//! 1. `core/fixtures/contract.json` (the extraction record, human-reviewed)
//!    must equal `params.rs` (what the code actually declares).
//! 2. The C ABI layout must match `LiteGlowRenderFFI.h` static_asserts.
//! 3. The golden manifest baseline must be the Issue #4 comparison SHA.

use render_core::abi::{AcBuffer, AcGeometry, AcParams, AcStatus, AcTrace};
use render_core::params::{ParamKind, PARAMS, REGISTRATION};
use serde_json::Value;
use std::{fs, mem, path::PathBuf};

fn repo_path(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(rel)
}

#[test]
fn fixture_json_matches_code_contract() {
    let fixture: Value =
        serde_json::from_str(&fs::read_to_string(repo_path("../fixtures/contract.json")).unwrap())
            .unwrap();

    let reg = &fixture["registration"];
    assert_eq!(reg["name"].as_str().unwrap(), REGISTRATION.name);
    assert_eq!(reg["match_name"].as_str().unwrap(), REGISTRATION.match_name);
    assert_eq!(reg["category"].as_str().unwrap(), REGISTRATION.category);
    assert_eq!(
        reg["entry_point"].as_str().unwrap(),
        REGISTRATION.entry_point
    );
    assert_eq!(
        reg["support_url"].as_str().unwrap(),
        REGISTRATION.support_url
    );
    assert_eq!(
        reg["pipl_resource_id"].as_u64().unwrap(),
        REGISTRATION.pipl_resource_id as u64
    );
    assert_eq!(
        reg["version_value"].as_u64().unwrap(),
        REGISTRATION.version_value as u64
    );
    assert_eq!(
        reg["global_out_flags"].as_u64().unwrap(),
        REGISTRATION.global_out_flags as u64
    );
    assert_eq!(
        reg["global_out_flags2"].as_u64().unwrap(),
        REGISTRATION.global_out_flags2 as u64
    );

    let params = fixture["params"].as_array().unwrap();
    assert_eq!(params.len(), PARAMS.len(), "param count");
    for (j, p) in params.iter().enumerate() {
        let spec = &PARAMS[j];
        assert_eq!(
            p["internal"].as_str().unwrap(),
            spec.internal,
            "param[{}]",
            j
        );
        if spec.kind != ParamKind::Layer {
            assert_eq!(p["name"].as_str().unwrap(), spec.name, "param[{}] name", j);
        }
        assert_eq!(
            p["disk_id"].as_u64().unwrap(),
            spec.disk_id as u64,
            "param[{}] disk id must never change",
            j
        );
        let kind = p["kind"].as_str().unwrap();
        let expected_kind = match spec.kind {
            ParamKind::Layer => "layer",
            ParamKind::FloatSlider => "float_slider",
            ParamKind::Popup => "popup",
            ParamKind::Color => "color",
        };
        assert_eq!(kind, expected_kind, "param[{}] kind", j);
        if let Some(m) = spec.min {
            assert_eq!(p["min"].as_f64().unwrap(), m, "param[{}] min", j);
            assert_eq!(
                p["max"].as_f64().unwrap(),
                spec.max.unwrap(),
                "param[{}] max",
                j
            );
            assert_eq!(
                p["default"].as_f64().unwrap(),
                spec.default,
                "param[{}] default",
                j
            );
        }
        if let Some(choices) = spec.choices {
            assert_eq!(
                p["choices"].as_str().unwrap(),
                choices,
                "param[{}] choices",
                j
            );
        }
        if let Some(cd) = spec.color_default {
            let got = p["default"].as_array().unwrap();
            for (k, v) in cd.iter().enumerate() {
                assert_eq!(
                    got[k].as_u64().unwrap(),
                    *v as u64,
                    "param[{}] color default",
                    j
                );
            }
        }
        if let Some(prec) = spec.precision {
            assert_eq!(
                p["precision"].as_str().unwrap(),
                prec,
                "param[{}] precision",
                j
            );
        }
    }
    assert_eq!(fixture["num_params"].as_i64().unwrap(), PARAMS.len() as i64);

    let depths = fixture["depths"]["cpu"].as_array().unwrap();
    assert_eq!(
        depths
            .iter()
            .map(|d| d.as_u64().unwrap())
            .collect::<Vec<_>>(),
        vec![8, 16, 32]
    );
}

/// Layout pins matching the static_asserts in LiteGlowRenderFFI.h.
#[test]
fn c_abi_layout_matches_header() {
    assert_eq!(mem::size_of::<AcGeometry>(), 16);
    assert_eq!(mem::size_of::<AcBuffer>(), 32);
    assert_eq!(mem::size_of::<AcTrace>(), 64);
    assert_eq!(mem::size_of::<AcParams>(), 64);
    assert_eq!(mem::align_of::<AcBuffer>(), 8);
    assert_eq!(mem::offset_of!(AcBuffer, depth), 24);
    assert_eq!(mem::offset_of!(AcParams, trace), 56);
    assert_eq!(mem::offset_of!(AcTrace, intermediate_bytes), 48);
    assert_eq!(mem::offset_of!(AcParams, quality), 12);
    assert_eq!(mem::offset_of!(AcParams, field), 48);

    // Status codes are ABI.
    assert_eq!(AcStatus::Ok as i32, 0);
    assert_eq!(AcStatus::NullArgument as i32, 1);
    assert_eq!(AcStatus::InvalidGeometry as i32, 2);
    assert_eq!(AcStatus::BufferTooSmall as i32, 3);
    assert_eq!(AcStatus::UnsupportedDepth as i32, 4);
    assert_eq!(AcStatus::Misaligned as i32, 5);
    assert_eq!(AcStatus::Aliased as i32, 6);
    assert_eq!(AcStatus::Overflow as i32, 7);
    assert_eq!(AcStatus::Panic as i32, 8);
    assert_eq!(AcStatus::Internal as i32, 9);
}

/// The C header committed in the repo must contain the static_assert pins —
/// guards against hand-edits drifting from the Rust side.
#[test]
fn c_header_static_asserts_present() {
    let h = fs::read_to_string(repo_path("../../LiteGlowRenderFFI.h")).unwrap();
    for needle in [
        "sizeof(AcGeometry) == 16",
        "sizeof(AcBuffer) == 32",
        "sizeof(AcTrace) == 64",
        "sizeof(AcParams) == 64",
        "offsetof(AcBuffer, depth) == 24",
        "offsetof(AcParams, trace) == 56",
    ] {
        assert!(
            h.contains(needle),
            "LiteGlowRenderFFI.h lost pin: {}",
            needle
        );
    }
}

/// Known legacy behaviors must stay pinned in the fixture (they are the
/// contract; fixes belong to separate issues with their own expectations).
#[test]
fn known_legacy_behaviors_documented() {
    let fixture: Value =
        serde_json::from_str(&fs::read_to_string(repo_path("../fixtures/contract.json")).unwrap())
            .unwrap();
    let notes = fixture["known_legacy_behaviors_preserved"]
        .as_array()
        .unwrap();
    assert!(notes.len() >= 6, "legacy behavior notes went missing");
}

/// Verify the harness determinism record: every golden entry must be flagged
/// repeat-identical (this is the "reference repeat jitter == 0" precondition
/// for the 32bpp tolerance definition).
#[test]
fn golden_manifest_records_zero_repeat_jitter() {
    let dir = repo_path("../../verify/golden/manifest.json");
    let manifest: Value = serde_json::from_str(&fs::read_to_string(dir).unwrap()).unwrap();
    assert_eq!(manifest["baseline_sha"].as_str().unwrap(), "a0a4d89");
    for c in manifest["cases"].as_array().unwrap() {
        assert!(
            c["repeat_identical"].as_bool().unwrap(),
            "case {}",
            c["case"]
        );
    }
    let tol = &manifest["tolerance"]["depth32"];
    assert_eq!(tol["max_abs_err"].as_f64().unwrap(), 1e-6);
}
