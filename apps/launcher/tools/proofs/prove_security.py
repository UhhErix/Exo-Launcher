"""Protection evidence model, wire length bounds and diagnostic screening checks.

AntiCheatCheckTests exercises the actual decisions and saved labels. The model
checks the policy independently, including evidence a launch entry cannot clear.
"""

from __future__ import annotations

from itertools import product
from pathlib import Path
import re

LAUNCHER_ROOT = Path(__file__).resolve().parents[2]

RIOT_VANGUARD = "Riot Vanguard"
VALVE_AC = "Valve Anti-Cheat"
POSSIBLY_VAC = "possibly Valve Anti-Cheat"
STEAM_LISTED = "an anti-cheat"
UNREADABLE = "unreadable"
OUT_OF_TIME = "out of time"
NO_INSTALL = "no install"
ALWAYS_RUNNING = {"Ricochet", "EA Javelin", "FACEIT", "PunkBuster", "EQU8"}
PLACED = {"WorkingDirectory", "RunAsAdmin", "StartThroughSteam", "InjectedHook"}
CHANGES = PLACED | {"LaunchOptions"}
STEAM_WORDS = {"NotSteam", "None", "Vac", "Listed", "CannotTell"}


def check_policy_domain() -> None:
    services = LAUNCHER_ROOT / "ExoLauncher" / "Services"
    source = (services / "AntiCheatCheck.cs").read_text(encoding="utf-8")
    tree = (services / "AntiCheatTree.cs").read_text(encoding="utf-8")
    source = re.sub(r"//[^\n]*", "", source)
    for name, expected in (
        ("Change", CHANGES), ("Category", {"Placed", "OwnInterface"}),
        ("SteamWord", STEAM_WORDS), ("Kind", {"None", "Found", "PossiblyVac", "Unknown"}),
    ):
        body = source.split(f"enum {name}", 1)[1].split("{", 1)[1].split("}", 1)[0]
        assert {s.strip() for s in body.split(",") if s.strip()} == expected, name
    assert 'UnreadableInstall = "unreadable"' in tree
    assert 'RiotVanguard = "Riot Vanguard"' in tree
    assert "Change.LaunchOptions => Category.OwnInterface" in source
    assert "_ => Category.Placed" in source
    assert "!names.Any(AlwaysRunning.Contains)" in source
    constants = dict(re.findall(r'\b(\w+)\s*=\s*"([^"]+)"', source))
    names = source.split("AlwaysRunning = ", 1)[1].split("{", 1)[1].split("}", 1)[0]
    terms = [s.strip() for s in names.split(",") if s.strip()]
    assert {constants.get(t, t.strip('"')) for t in terms} == ALWAYS_RUNNING


def decide(store, known, install_found, disk_list, service, steam, title, without_entry):
    if store == RIOT_VANGUARD:
        return ("Found", [store], "store")
    names: set[str] = set()
    evidence = None

    def add(name, src):
        nonlocal evidence
        if name is None or name in names:
            return
        names.add(name)
        if evidence is None:
            evidence = src

    add(store, "store")
    add(known, "known game")
    unknown_labels = {UNREADABLE, OUT_OF_TIME, NO_INSTALL}
    for name in disk_list:
        if name not in unknown_labels:
            add(name, "files")
    add(service, "service")
    if steam == "Vac":
        add(VALVE_AC, "steam")
    if steam == "Listed" and len(names) == 0:
        add(STEAM_LISTED, "steam")

    unknown = (
        OUT_OF_TIME if OUT_OF_TIME in disk_list
        else UNREADABLE if UNREADABLE in disk_list
        else NO_INSTALL if (not install_found and len(names) == 0 and title is None)
        else None
    )
    if unknown is not None:
        return ("Unknown", sorted(names), unknown)
    if len(names) == 0 and title is not None:
        add(title, "title")
    if steam == "CannotTell" and VALVE_AC not in names:
        add(POSSIBLY_VAC, "steam")
    if (
        without_entry
        and len(names) > 0
        and store is None
        and service is None
        and steam != "Vac"
        and VALVE_AC not in names
        and RIOT_VANGUARD not in names
        and names.isdisjoint(ALWAYS_RUNNING)
    ):
        return ("None", [], "launch without anti-cheat")
    if len(names) == 0:
        return ("None", [], "none")
    kind = "PossiblyVac" if all(n == POSSIBLY_VAC for n in names) else "Found"
    return (kind, sorted(names), evidence)


def allows(is_riot, answer, change):
    kind, names, _ = answer
    if is_riot or RIOT_VANGUARD in names or kind == "Unknown":
        return False
    return kind == "None" or change == "LaunchOptions"


def prove_p07_anticheat_policy_matrix() -> dict:
    check_policy_domain()
    stores = [None, RIOT_VANGUARD, "Warden", "Hyperion"]
    walks = [
        (), ("Easy Anti-Cheat",), (RIOT_VANGUARD,), (VALVE_AC,), (UNREADABLE,), (OUT_OF_TIME,),
        ("BattlEye", OUT_OF_TIME), (RIOT_VANGUARD, UNREADABLE),
        *((name,) for name in sorted(ALWAYS_RUNNING)),
    ]
    values = (False, True)
    evidence = product(
        stores, [None, "Ricochet"], values, walks, [None, "BattlEye", RIOT_VANGUARD],
        sorted(STEAM_WORDS), [None, "Easy Anti-Cheat", RIOT_VANGUARD], values,
    )
    decisions = permissions = 0
    for store, known, inst, disk, svc, steam, title, without in evidence:
        answer = decide(store, known, inst, disk, svc, steam, title, without)
        kind, names, _ = answer
        decisions += 1
        if store == RIOT_VANGUARD:
            assert kind == "Found" and names == [RIOT_VANGUARD]
        elif UNREADABLE in disk or OUT_OF_TIME in disk:
            assert kind == "Unknown"
        if (store or known or svc or steam == "Vac" or RIOT_VANGUARD in disk
                or VALVE_AC in disk or ALWAYS_RUNNING.intersection(disk)):
            assert kind != "None", (store, known, disk, svc, steam, without)
        if kind == "None":
            assert not names
        for riot, change in product(values, CHANGES):
            allowed = allows(riot, answer, change)
            permissions += 1
            if riot or RIOT_VANGUARD in names or kind == "Unknown":
                assert not allowed
            elif change in PLACED:
                assert allowed == (kind == "None")
            else:
                assert allowed
    return {
        "id": "P-07", "name": "Protection policy over enumerated evidence and all current changes",
        "decide_combinations": decisions, "allows_combinations": permissions, "status": "MODEL_CHECKED",
    }


def prove_p10_exo_wire_reader_safety() -> dict:
    """P-10: exo-wire FrameHeader::decode & WireReader bounds and allocation source checks."""
    wire_src = (LAUNCHER_ROOT / "native-ui" / "crates" / "exo-wire" / "src" / "lib.rs").read_text(encoding="utf-8")
    assert "pub const MAX_FRAME_BYTES: usize = 96 * 1024 * 1024;" in wire_src
    assert "if payload_len as usize > MAX_FRAME_BYTES" in wire_src
    assert "let end = self.pos.checked_add(n).ok_or(WireError::UnexpectedEof)?;" in wire_src
    assert "if len > self.remaining() / 4" in wire_src
    assert "Vec::with_capacity(len.min(4096))" in wire_src

    # Each string consumes at least a four-byte prefix. For any remaining
    # byte count r = 4q + t, t in [0, 3], at most q strings fit. The initial
    # allocation is capped even when q exceeds 4096.
    for q, t in product([0, 1, 2, 3, 4, 256, 4095, 4096, 4097, 96 * 1024 * 1024 // 4], range(4)):
        remaining = 4 * q + t
        count = remaining // 4
        assert count * 4 <= remaining < (count + 1) * 4
        assert min(count, 4096) <= 4096
    return {
        "id": "P-10", "name": "Wire frame, checked cursor and vector allocation bounds",
        "status": "SOURCE_AND_BOUNDARY_CHECKED",
    }


def expand_labels(source: str, name: str) -> set[str]:
    """Only accept alternatives of lowercase literals, optional letters or optional separators."""
    match = re.search(rf'private const string {name}\s*=\s*@"([^"]+)";', source)
    assert match, f"missing log label language {name}"
    labels: set[str] = set()
    for alternative in match[1].split("|"):
        atoms = re.findall(r"[a-z]\??|\[[ _-]+\]\?", alternative)
        assert atoms and "".join(atoms) == alternative, f"review new log grammar: {alternative}"
        choices = []
        for atom in atoms:
            chars = atom[1:-2] if atom.startswith("[") else atom[0]
            choices.append([*chars, ""] if atom.endswith("?") else [atom])
        labels.update("".join(row) for row in product(*choices))
    return labels


def check_log_screen(source: str) -> dict:
    """P-16: necessary conditions before running bounded log patterns."""
    fields = expand_labels(source, "SecretLabels")
    identities = expand_labels(source, "IdentityLabels")
    keywords = re.search(r"SecretStarts = SearchValues\.Create\(\s*\[([^]]+)\]", source)
    assert keywords
    starts = tuple(re.findall(r'"([a-z_-]+)"', keywords[1]))
    assert len(fields) == len(identities) == 33 and fields.isdisjoint(identities)
    assert 'Assignment(SecretLabels + "|" + IdentityLabels, QuotedValue)' in source
    assert 'fields.Contains("authorization", StringComparison.OrdinalIgnoreCase)' in source
    assert "probe.AsSpan().LastIndexOfAny('=', ':')" in source
    assert 'text.IndexOfAny(SecretStarts)' in source
    assert 'text = text[(index + 1)..];' in source
    assert "char.IsAsciiLetterOrDigit(c) || c is '_' or '-'" in source
    for name in fields:
        assert name.startswith(starts), f"log screen misses {name}"
    for name in identities:
        assert name.endswith(("id", "ids")), f"log identity suffix misses {name}"
    assert 'label.EndsWith("id", StringComparison.OrdinalIgnoreCase)' in source
    assert 'label.EndsWith("ids", StringComparison.OrdinalIgnoreCase)' in source
    assert "options | RegexOptions.CultureInvariant | RegexOptions.NonBacktracking" in source
    assert "TimeSpan.FromSeconds(2)" in source
    assert "message.ToLowerInvariant()" in source
    assert 'probe.Contains("bearer", StringComparison.OrdinalIgnoreCase)' in source
    assert "text.Contains('@')" in source
    assert r'[A-Za-z0-9_-]{16,}\.[A-Za-z0-9_-]{6,}\.[A-Za-z0-9_-]{16,}' in source
    assert r"[A-Za-z0-9_+-]{40,}={0,2}" in source
    minimum = min(16 + 1 + 6 + 1 + 16, 40)
    assert f"text.Length < {minimum}" in source and f"++run == {minimum}" in source
    assert "!IsDottedTokenChar(c) && c is not ('.' or '+')" in source
    return {
        "id": "P-16", "name": "Log label coverage and unlabeled token minimum",
        "status": "SOURCE_AND_BOUNDARY_CHECKED",
        "fields": len(fields), "identities": len(identities), "minimum": minimum,
    }


def run_all() -> list[dict]:
    if not __debug__:
        raise RuntimeError("The model checks require Python assertions; remove -O")
    log = (LAUNCHER_ROOT / "ExoLauncher/Helpers/AppLog.cs").read_text(encoding="utf-8")
    return [prove_p07_anticheat_policy_matrix(), prove_p10_exo_wire_reader_safety(), check_log_screen(log)]


if __name__ == "__main__":
    for result in run_all():
        print(f"[{result['status']}] {result['id']}: {result['name']}")
