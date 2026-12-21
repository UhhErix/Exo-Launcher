"""Run the bounded models and source checks. Requires Python 3.10+, standard library only."""

from __future__ import annotations

import json
from pathlib import Path
import sys

import prove_security
import prove_state_machines
import prove_ui_geometry

RETIRED = {
    "P-08": ("ExoLauncher/Services/Hid/HidService.cs", "ExoLauncher/Services/Hid/HidWriteGuard.cs"),
    "P-09": ("shaders/proxy/admission.h",),
    "P-12": ("native-ui/crates/exo-thermal/src/curve.rs",),
    "P-13-old": ("ExoLauncher/Helpers/PageScale.cs",),
    "P-14-old": ("native-ui/crates/exo-present/src/hud.rs",),
}


def main() -> int:
    results = []
    for module in (prove_security, prove_state_machines, prove_ui_geometry):
        results.extend(module.run_all())

    root = Path(__file__).resolve().parents[2]
    count = len(results)
    for key, paths in RETIRED.items():
        for path in paths:
            if (root / path).exists():
                raise RuntimeError(f"{key}: {path} returned; restore and revalidate its checks")
        results.append({"id": key, "status": "RETIRED", "name": ", ".join(paths)})

    print(f"Exo: {count} current model/source checks passed, {len(RETIRED)} retired components")
    for result in results:
        print(f"  [{result['status']}] {result['id']}  {result['name']}")
    if "--json" in sys.argv:
        print(json.dumps(results, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
