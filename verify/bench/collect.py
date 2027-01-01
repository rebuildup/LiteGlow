#!/usr/bin/env python3
"""Collect criterion bench results into verify/bench/results-<date>.json.

Reads core/target/criterion/<group>/<bench_fn>/new/sample.json (criterion 0.5
layout), computes median and p95 per bench function, groups rust-vs-ref pairs,
and records environment, command and sample counts (Issue #4 acceptance 3).

Usage: python3 verify/bench/collect.py [--out results-<date>.json]
"""

import glob
import json
import pathlib
import platform
import statistics
import subprocess
import sys
from datetime import date


def main() -> int:
    root = pathlib.Path(__file__).resolve().parents[2]
    crit = root / "core" / "target" / "criterion"
    out_name = sys.argv[sys.argv.index("--out") + 1] if "--out" in sys.argv else f"results-{date.today().isoformat()}.json"
    out = root / "verify" / "bench" / out_name

    rows = {}
    for sample_path in sorted(crit.glob("*/*/new/sample.json")):
        group = sample_path.parts[-4]
        func = sample_path.parts[-3]
        data = json.loads(sample_path.read_text())
        times = data.get("times", [])
        if not times:
            continue
        key = f"{group}/{func}"
        # criterion sample.json "times" are in NANOSECONDS.
        secs = [t / 1e9 for t in times]
        rows[key] = {
            "bench": group,
            "impl": func,
            "samples": len(secs),
            "median_s": statistics.median(secs),
            "p95_s": sorted(secs)[int(0.95 * (len(secs) - 1))],
        }

    # Pair rust vs ref per bench group.
    pairs = {}
    for key, row in rows.items():
        pairs.setdefault(row["bench"], {})[row["impl"]] = row
    summary = []
    for bench, impls in sorted(pairs.items()):
        rust = impls.get("rust_core_ffi")
        ref = impls.get("ref_kernel_ffi")
        entry = {"bench": bench, "rust_core_ffi": rust, "ref_kernel_ffi": ref}
        if rust and ref:
            speedup = ref["median_s"] / rust["median_s"]
            entry["median_speedup_ref_over_rust"] = speedup
            entry["improvement_pct"] = (speedup - 1.0) * 100.0
        summary.append(entry)

    try:
        rustc = subprocess.run(["rustc", "--version"], capture_output=True, text=True, check=False).stdout.strip()
    except OSError:
        rustc = "unknown"
    doc = {
        "date": date.today().isoformat(),
        "environment": {
            "machine": platform.machine(),
            "system": platform.system(),
            "python": platform.python_version(),
            "rustc": rustc,
            "note": "shared CI-style runner; other benches may run concurrently (noise)",
        },
        "command": "cd core && cargo bench -p render-ffi --bench kernel",
        "measurement": {
            "warm_up_time_s": 1,
            "measurement_time_s": 3,
            "sample_size": 10,
            "impls": {
                "rust_core_ffi": "core/render-ffi via liteglow_render_frame (C ABI)",
                "ref_kernel_ffi": "ref/ legacy kernel via ref_liteglow_render_frame (cc -O2, same ABI)",
            },
        },
        "benches": summary,
    }
    out.write_text(json.dumps(doc, indent=2) + "\n")
    print(f"wrote {out} ({len(summary)} bench groups)")
    for e in summary:
        if "improvement_pct" in e:
            print(f"  {e['bench']}: ref={e['ref_kernel_ffi']['median_s']*1000:.1f}ms rust={e['rust_core_ffi']['median_s']*1000:.1f}ms improvement={e['improvement_pct']:+.1f}%")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
