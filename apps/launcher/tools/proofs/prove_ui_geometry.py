"""Boundary models for Exo Kit zoom and normalized slider values.

The actual f32 functions are exercised in zoom.rs and slider.rs. The model
checks integral window dimensions, the six reachable zooms and IEEE edges.
"""

from __future__ import annotations

import math
from pathlib import Path
from struct import pack, unpack

KIT = Path(__file__).resolve().parents[2] / "native-ui" / "crates" / "exo-kit" / "src"


def f32(value: float) -> float:
    return unpack("<f", pack("<f", value))[0]


def boundary_values():
    for sign in (0, 1):
        for exponent in range(256):
            for fraction in (0, 1, 0x3FFFFF, 0x400000, 0x7FFFFF):
                bits = (sign << 31) | (exponent << 23) | fraction
                yield unpack("<f", pack("<I", bits))[0]


def zoom_for(w: float, h: float) -> float:
    if not (math.isfinite(w) and math.isfinite(h)) or w <= 0 or h <= 0:
        return 1.0
    ratio = min(f32(w / 1920), f32(h / 1080))
    value = f32(1 + f32(f32(0.8) * f32(ratio - 1)))
    return min(1.25, max(1.0, value))


def check_zoom() -> dict:
    source = (KIT / "zoom.rs").read_text(encoding="utf-8").split("#[cfg(test)]")[0]
    for fragment in (
        "const HOLD: f32 = 0.03;", "(width / 1920.0).min(height / 1080.0)",
        "(1.0 + 0.8 * (ratio - 1.0)).clamp(1.0, 1.25)", "(1.0..=1.25).contains(&current)",
        "(wanted - current).abs() <= HOLD", "(wanted * 20.0).round() / 20.0",
    ):
        assert fragment in source, fragment
    levels = [f32(step / 20) for step in range(20, 26)]
    hold = f32(0.03)
    checked = 0
    for axis in range(2):
        previous = 1.0
        for size in range(8193):
            z = zoom_for(size, 8192) if axis == 0 else zoom_for(8192, size)
            assert previous <= z <= 1.25
            previous = z
            rounded = f32(math.floor(f32(z * 20) + 0.5) / 20)
            for applied in levels:
                next_level = applied if abs(f32(z - applied)) <= hold else rounded
                assert next_level in levels
                assert abs(f32(next_level - z)) <= hold
                checked += 1
    for value in boundary_values():
        for z in (zoom_for(value, 2160), zoom_for(3840, value)):
            assert 1.0 <= z <= 1.25
            if value <= 0 or not math.isfinite(value):
                assert z == 1
            checked += 1
    return {
        "id": "P-13", "name": "Kit window zoom, step bounds and stability",
        "cases": checked, "status": "MODEL_CHECKED",
    }


def check_slider_unit() -> dict:
    source = (KIT / "slider.rs").read_text(encoding="utf-8").split("#[cfg(test)]")[0]
    assert "fraction.is_finite()" in source and "fraction.clamp(0.0, 1.0)" in source
    assert "!pos.is_finite() || !len.is_finite()" in source
    checked = 0
    for x in boundary_values():
        value = min(1.0, max(0.0, x)) if math.isfinite(x) else 0.0
        assert math.isfinite(value) and 0.0 <= value <= 1.0
        if 0.0 <= x <= 1.0:
            assert value == x
        checked += 1
    return {
        "id": "P-14", "name": "Kit slider normalization at IEEE-754 boundaries",
        "cases": checked, "status": "MODEL_CHECKED",
    }


def run_all() -> list[dict]:
    if not __debug__:
        raise RuntimeError("The model checks require Python assertions; remove -O")
    return [check_zoom(), check_slider_unit()]


if __name__ == "__main__":
    for result in run_all():
        print(f"[{result['status']}] {result['id']}: {result['name']}")
