"""Update flow, artwork writer interleavings and poster threshold checks."""

from __future__ import annotations

from collections import defaultdict
from itertools import product
from pathlib import Path
import re

SERVICES = Path(__file__).resolve().parents[2] / "ExoLauncher" / "Services"


def reachable(start: str, edges: dict[str, set[str]]) -> set[str]:
    seen = set()
    todo = [start]
    while todo:
        node = todo.pop()
        if node not in seen:
            seen.add(node)
            todo.extend(edges[node] - seen)
    return seen


def prove_p15_update_flow_and_startup_game_guard() -> dict:
    source = (SERVICES / "UpdateFlow.cs").read_text(encoding="utf-8")
    staged = (SERVICES / "AppUpdateService.Staged.cs").read_text(encoding="utf-8")
    assert "ApplyKeptAtStartAsync" in source and "!GameRunningAtStart()" in source
    flow = re.sub(r"//[^\n]*", "", source)

    def members(name: str) -> set[str]:
        body = flow.split(f"enum {name}", 1)[1].split("{", 1)[1].split("}", 1)[0]
        return {token.strip() for token in body.split(",") if token.strip()}

    states, steps = members("State"), members("Step")
    table = flow.split("Table =", 1)[1].split("[", 1)[1].split("]", 1)[0]
    row = re.compile(r"\(\s*State\.(\w+)\s*,\s*Step\.(\w+)\s*,\s*(null|true|false)\s*,\s*State\.(\w+)\s*\)")
    rows = row.findall(table)
    assert len(rows) >= 15 and not row.sub("", table).replace(",", "").strip(), "Unparsed update rows"
    transitions = {}
    edges = defaultdict(set)
    reverse = defaultdict(set)
    for before, on, guard, after in rows:
        assert before in states and after in states and on in steps
        for game in (False, True):
            if guard != "null" and game != (guard == "true"):
                continue
            key = before, on, game
            assert key not in transitions, f"Overlapping guards: {key}"
            transitions[key] = after
        edges[before].add(after)
        reverse[after].add(before)
    assert reachable("Idle", edges) == states, "Unreachable update state"
    assert reachable("Idle", reverse) == states, "No path back to Idle"
    assert all(edges[s] - {s} for s in states), "Trapped update state"

    for state, step, game in product(states, steps, (False, True)):
        dest = transitions.get((state, step, game), state)
        if dest == "Applying" and state != dest:
            assert state in {"Ready", "WaitingForGame"} and step in {"Apply", "Install"}
        if state in {"Ready", "WaitingForGame"} and step in {"Install", "Apply"}:
            assert dest == "Applying"
        if dest == "Restarting" and state != dest:
            assert state == "Applying" and step == "InstallerStarted"
        if dest == "Ready" and state != dest:
            assert (state, step) in {("Downloading", "Verified"), ("WaitingForGame", "GameEnded")}

    # This is a structural check. AppUpdateSafetyTests runs the actual method
    # with the game state changing during the asynchronous release check.
    startup = staged.split("internal async Task<bool> ApplyKeptAtStartAsync(", 1)[1].split("\n    }", 1)[0]
    startup = re.sub(r"//[^\n]*", "", startup)
    check = "if (await GameRunningAtStart().ConfigureAwait(false))"
    assert startup.count(check) == 2 and startup.count("StartInstaller(") == 1
    offset = 0
    for marker in (
        "staged.Starts >= MaxStarts", check, "return false;", "await ReleaseSha256(",
        "ReadStaged(_updatesDirectory) != staged", "FileShare.Read,", "SHA256.HashDataAsync(",
        "!TimingSafeHashEquals(hash, staged.Sha256)", "!IsInstaller(path)", check, "return false;",
        "ct.ThrowIfCancellationRequested()", "ReadStaged(_updatesDirectory) != staged",
        "!CountStart(_updatesDirectory, staged)", "if (!StartInstaller(path))",
    ):
        offset = startup.index(marker, offset) + len(marker)
    return {
        "id": "P-15", "name": "Update graph, explicit install and automatic startup check order",
        "states": len(states), "steps": len(steps), "transitions": len(rows),
        "combinations": len(states) * len(steps) * 2, "status": "MODEL_AND_SOURCE_CHECKED",
    }


def check_artwork_writers(source: str) -> dict:
    """P-17: register before waiting; only a writer hands off a permit."""
    source = re.sub(r"//[^\n]*", "", source)
    flat = " ".join(source.split())
    assert flat.count("lock (WriterLock)") == 2
    assert flat.count("EnterArtworkAsync(") == 4 and flat.count("LeaveArtwork(") == 5
    assert "ArtworkWriters = new(StringComparer.OrdinalIgnoreCase);" in flat
    assert "if (ArtworkWriters.TryAdd(gameId, (1, null))) return Task.CompletedTask;" in flat
    assert "current.Queue ?? new SemaphoreSlim(0, 1);" in flat
    assert "ArtworkWriters[gameId] = (current.Users + 1, queue); } return WaitAsync(" in flat
    assert "catch { LeaveArtwork(id, entered: false); throw; }" in flat
    assert "if (!ArtworkWriters.Remove(gameId, out var current))" in flat
    assert "if (current.Users == 1) { current.Queue?.Dispose(); return; }" in flat
    assert "ArtworkWriters.Add(gameId, (current.Users - 1, current.Queue)); if (entered) current.Queue!.Release();" in flat
    assert "byId.Values.OrderBy(row => row.Id, StringComparer.OrdinalIgnoreCase)" in flat
    assert "finally { while (acquired > 0) LeaveArtwork(rows[--acquired].Id); }" in flat
    assert "lock (RecoveryGate) { if (_refetchesRunning > 0) return 0; return RecoverOrphans(cacheRoot); }" in flat
    assert "lock (RecoveryGate) _refetchesRunning++; try { var stashed = StashComputedCacheFiles(" in flat
    assert "finally { lock (RecoveryGate) _refetchesRunning--; }" in flat

    # Waiters include registered calls before WaitAsync and cancellation callbacks
    # before they drop their reference. An assigned permit is already a writer.
    idle = (0, 0, 0, 0, False)
    todo, seen = [idle], set()
    edges = 0
    while todo:
        state = todo.pop()
        if state in seen:
            continue
        seen.add(state)
        users, writers, waiting, permits, queue = state
        assert users == writers + waiting and min(writers, waiting, permits) >= 0, state
        assert writers + permits == int(users > 0), state
        assert (not waiting and not permits) or queue, state
        assert users or state == idle, state
        after = []
        if users < 8:
            after.append((1, 1, 0, 0, False) if not users else
                         (users + 1, writers, waiting + 1, permits, True))
        if waiting and permits:
            after.append((users, writers + 1, waiting - 1, permits - 1, queue))
        for entered, count in ((True, writers), (False, waiting)):
            if count:
                after.append(idle if users == 1 else
                             (users - 1, writers - entered, waiting - (not entered), permits + entered, queue))
        assert after, state
        edges += len(after)
        todo.extend(after)
    return {
        "id": "P-17", "name": "Artwork writer handoff, cancellation and recovery exclusion",
        "states": len(seen), "transitions": edges, "users": 8, "status": "MODEL_AND_SOURCE_CHECKED",
    }


def check_poster_threshold(source: str) -> dict:
    """P-18: compare the old backward flat-run threshold and the forward scan."""
    side = re.search(r"const int MaximumDecodedImageSide = ([0-9_]+);", source)
    assert side
    maximum = int(side[1])
    assert 160 <= maximum <= 65535
    detect = source.split("private static bool DetectBannerFill(", 1)[1].split("\n    }", 1)[0]
    assert "height < 160" in detect and "DimensionsAreSafe(width, height, MaximumDecodedImageSide)" in detect
    assert "for (var row = height - (height + 3) / 4; row < height; row++)" in detect
    assert "if (delta > 24) return false;" in detect
    for height in range(160, maximum + 1):
        required = (height + 3) // 4
        assert 0 < required <= height - height // 2
        assert 4 * (required - 1) < height <= 4 * required
    return {
        "id": "P-18", "name": "JPEG smooth suffix threshold for every supported height",
        "heights": maximum - 159, "status": "SOURCE_AND_BOUNDARY_CHECKED",
    }


def run_all() -> list[dict]:
    if not __debug__:
        raise RuntimeError("The model checks require Python assertions; remove -O")
    artwork = (SERVICES / "CoverArtService.cs").read_text(encoding="utf-8")
    return [prove_p15_update_flow_and_startup_game_guard(), check_artwork_writers(artwork), check_poster_threshold(artwork)]


if __name__ == "__main__":
    for result in run_all():
        print(f"[{result['status']}] {result['id']}: {result['name']}")
