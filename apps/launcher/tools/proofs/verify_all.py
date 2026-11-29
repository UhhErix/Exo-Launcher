"""Run all machine-checked formal invariant proofs for Exo (origin/main).

Usage:
    python tools/proofs/verify_all.py
"""

from __future__ import annotations

import json
import sys

import prove_security
import prove_state_machines
import prove_ui_geometry
import prove_voice_dsp


def main() -> int:
    results = []
    for mod in (prove_voice_dsp, prove_security, prove_state_machines, prove_ui_geometry):
        results.extend(mod.run_all())

    proved = [r for r in results if r["status"] == "PROVED"]
    cx = [r for r in results if r["status"] == "COUNTEREXAMPLE_CONFIRMED"]

    print("=" * 78)
    print(f"Exo Formal Invariant Verification Suite: {len(proved)} PROVED, {len(cx)} COUNTEREXAMPLES CONFIRMED")
    print("=" * 78)
    for r in results:
        print(f"  [{r['status']:24s}] {r['id']:5s}  {r['name']}")
    print("=" * 78)
    if "--json" in sys.argv:
        print(json.dumps(results, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
