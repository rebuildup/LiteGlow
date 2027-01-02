#!/usr/bin/env python3
"""Collect criterion bench results into verify/bench/results_<date>.json.

Reads crates/target/criterion/<group>/<bench_fn>/new/sample.json (criterion 0.5
layout), computes median and p95 per bench function, groups rust-vs-ref pairs,
and records environment, command and sample counts (Issue #4 acceptance 3).

Usage: python3 verify/bench/collect.py [--out results_<date>.json]
       [--source local|ci] [--peakmem <peakmem.txt>]

--peakmem lines: "<bench> peak_rss_kb=<int>" (per bench group, both
implementations in one process; produced by /usr/bin/time -v).
"""

import glob
import json
import pathlib
import platform
import statistics
import subprocess
import sys
from datetime import date


def peakmem(path: str) -> dict:
    out = {}
    pp = pathlib.Path(path)
    if not pp.exists():
        return out
    for line in pp.read_text().splitlines():
        parts = line.split()
        if len(parts) == 2 and parts[1].startswith("peak_rss_kb="):
            out[parts[0]] = round(int(parts[1].split("=")[1]) / 1024.0, 1)  # MiB
    return out


def main() -> int:
    root = pathlib.Path(__file__).resolve().parents[2]
    crit = root / "crates" / "target" / "criterion"
    out_arg = sys.argv[sys.argv.index("--out") + 1] if "--out" in sys.argv else f"results_{date.today().isoformat()}.json"
    out_path = pathlib.Path(out_arg)
    if out_path.is_absolute():
        out = out_path
    elif len(out_path.parts) > 1:
        # Repo-root-relative (e.g. "verify/bench/results_ci.json" from CI).
        out = root / out_path
    else:
        # Bare file name: default location next to this script.
        out = root / "verify" / "bench" / out_path
    source = sys.argv[sys.argv.index("--source") + 1] if "--source" in sys.argv else "local"
    peaks = peakmem(sys.argv[sys.argv.index("--peakmem") + 1]) if "--peakmem" in sys.argv else {}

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
        if bench in peaks:
            # Peak RSS of the bench process running BOTH implementations of
            # the group (kernel-level peak memory, Issue #4 review M1).
            entry["peak_rss_mib"] = peaks[bench]
        summary.append(entry)

    try:
        rustc = subprocess.run(["rustc", "--version"], capture_output=True, text=True, check=False).stdout.strip()
    except OSError:
        rustc = "unknown"
    doc = {
        "date": date.today().isoformat(),
        "source": source,
        "environment": {
            "machine": platform.machine(),
            "system": platform.system(),
            "python": platform.python_version(),
            "rustc": rustc,
            "note": (
                "github-hosted runner, no concurrent tenants (quiet; the final "
                "condition for the improvement proof per ADR-0005)"
                if source == "ci"
                else "shared multi-tenant dev machine; other benches may run concurrently (noise; indicative only)"
            ),
        },
        "command": "cd crates && cargo bench -p render-ffi --bench kernel",
        "measurement": {
            "warm_up_time_s": 1,
            "measurement_time_s": 3,
            "sample_size": 10,
            "impls": {
                "rust_core_ffi": "crates/render-ffi via liteglow_render_frame (C ABI)",
                "ref_kernel_ffi": "ref/ legacy kernel via ref_liteglow_render_frame (cc -O2, same ABI)",
            },
        },
        "benches": summary,
    }
    out.write_text(json.dumps(doc, indent=2) + "\n")
    if not summary:
        # A bench job that produced no criterion samples must fail loudly
        # (the first CI dispatch "succeeded" while measuring nothing).
        print("no criterion results found under", crit, file=sys.stderr)
        return 1
    print(f"wrote {out} ({len(summary)} bench groups)")
    for e in summary:
        if "improvement_pct" in e:
            print(f"  {e['bench']}: ref={e['ref_kernel_ffi']['median_s']*1000:.1f}ms rust={e['rust_core_ffi']['median_s']*1000:.1f}ms improvement={e['improvement_pct']:+.1f}%")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
