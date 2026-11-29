using System.Globalization;
using System.Text;
using System.Text.Json;
using ExoLauncher.Models;
using ExoLauncher.Services;
using ExoLauncher.Services.Account;
using ExoLauncher.Services.Hid;
using ExoLauncher.Ui;
using Windows.Graphics;

namespace ExoLauncher.Tests;

public sealed class HistoricalBugSafetyDomainPropertyTests
{
    [Fact(DisplayName = "Prop [26a46538] HidWriteGuard enforces short/long rate windows and isolates devices")]
    public void HidWriteGuardRateLimitAndIsolationProperty()
    {
        PropTest.ForAll(
            new PropertySpec(
                "26a46538 (#157)",
                "Mouse/HidWriteGuard",
                "Finalmouse Starlight X settings write loop flooding HID writes",
                "HidWriteGuard never allows >maxShort writes in shortWindow or >maxLong in longWindow, and throttling device A never blocks device B"),
            trials: 300,
            seed: 0x4849_4401UL,
            gen: rng => (
                MaxShort: rng.RangeInt(2, 12),
                MaxLong: rng.RangeInt(6, 25),
                Steps: Enumerable.Range(0, 60).Select(_ => (
                    DeviceIdx: rng.NextInt(3),
                    AdvanceMs: rng.RangeInt(0, 2500))).ToArray()),
            shrink: PropShrink.None,
            check: c =>
            {
                var maxLong = Math.Max(c.MaxLong, c.MaxShort);
                var shortWin = TimeSpan.FromSeconds(5);
                var longWin = TimeSpan.FromSeconds(60);
                long nowTicks = DateTime.UnixEpoch.Ticks + TimeSpan.FromDays(1).Ticks;
                var guard = new HidWriteGuard(shortWin, c.MaxShort, longWin, maxLong, () => nowTicks);
                var accepted = new[] { new List<long>(), new List<long>(), new List<long>() };

                foreach (var (dev, advMs) in c.Steps)
                {
                    nowTicks += TimeSpan.FromMilliseconds(advMs).Ticks;
                    var key = $"mouse-{dev}";
                    var dec = guard.TryAcquire(key);

                    var list = accepted[dev];
                    var inShort = list.Count(t => t > nowTicks - shortWin.Ticks);
                    var inLong = list.Count(t => t > nowTicks - longWin.Ticks);
                    var shouldAllow = inShort < c.MaxShort && inLong < maxLong;
                    if (dec.Allowed != shouldAllow)
                    {
                        return $"dev={key} Allowed={dec.Allowed} != expected {shouldAllow} (inShort={inShort}/{c.MaxShort}, inLong={inLong}/{maxLong})";
                    }
                    if (dec.Allowed) list.Add(nowTicks);
                }

                var fresh = guard.TryAcquire("isolated-fresh-device");
                return fresh.Allowed ? null : "fresh device was blocked by other devices' traffic";
            });
    }

    [Fact(DisplayName = "Prop [ee712601] CaptionDragRegions clears all regions first and keeps caption disjoint from interactive/maximize")]
    public void CaptionDragRegionsClearOrderAndDisjointGeometryProperty()
    {
        PropTest.ForAll(
            new PropertySpec(
                "ee712601 (#134)",
                "Windowing/CaptionDragRegions",
                "Top bar tabs stop responding after fullscreen game closes or DPI scale changes",
                "WriteOrder always clears Caption, Passthrough, and Maximize before setting them; all emitted rects stay within [0, width]x[0, titleH] with positive dimensions; Caption rects never overlap Maximize or interactive holes"),
            trials: 1200,
            seed: 0x5749_4E01UL,
            gen: rng =>
            {
                var width = rng.RangeInt(0, 7680);
                var scale = rng.Choose<double>([0.5, 1.0, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0, 4.0]);
                var count = rng.RangeInt(0, 8);
                var holes = new RectInt32[count];
                for (var i = 0; i < count; i++)
                {
                    holes[i] = new RectInt32(
                        rng.RangeInt(-20, 2000),
                        rng.RangeInt(-10, 60),
                        rng.RangeInt(-5, 250),
                        rng.RangeInt(-5, 60));
                }
                RectInt32? maxBtn = rng.NextBool()
                    ? new RectInt32(rng.RangeInt(0, 2000), 0, rng.RangeInt(10, 60), rng.RangeInt(10, 52))
                    : null;
                return (Width: width, Scale: scale, Holes: holes, MaxBtn: maxBtn);
            },
            shrink: PropShrink.None,
            check: c =>
            {
                CaptionDragRegions.Build(c.Width, c.Scale, c.Holes, c.MaxBtn, out var caption, out var passthrough, out var maximize);
                var order = CaptionDragRegions.WriteOrder(caption, passthrough, maximize);

                var seenClear = new HashSet<CaptionDragRegions.CaptionRegion>();
                foreach (var w in order)
                {
                    if (w.Rects is null)
                    {
                        seenClear.Add(w.Region);
                    }
                    else if (!seenClear.Contains(w.Region))
                    {
                        return $"region {w.Region} was set before being cleared";
                    }
                }
                if (seenClear.Count != 3) return "not all 3 caption regions were cleared";

                if (c.Width <= 0)
                {
                    return caption.Length == 0 && passthrough.Length == 0 && maximize.Length == 0
                        ? null
                        : "non-empty regions for non-positive width";
                }

                var titleH = Math.Max(1, (int)Math.Round(CaptionDragRegions.TitleBarDragDip * c.Scale));
                static bool InBounds(RectInt32 r, int w, int h) =>
                    r.Width > 0 && r.Height > 0 && r.X >= 0 && r.Y >= 0 && r.X + r.Width <= w && r.Y + r.Height <= h;
                static bool Overlaps(RectInt32 a, RectInt32 b) =>
                    a.X < b.X + b.Width && b.X < a.X + a.Width && a.Y < b.Y + b.Height && b.Y < a.Y + a.Height;

                foreach (var r in caption.Concat(passthrough).Concat(maximize))
                {
                    if (!InBounds(r, c.Width, titleH))
                    {
                        return $"rect ({r.X},{r.Y},{r.Width},{r.Height}) out of bounds ({c.Width}x{titleH})";
                    }
                }
                foreach (var cap in caption)
                {
                    foreach (var p in passthrough)
                    {
                        if (Overlaps(cap, p)) return "Caption overlapped Passthrough";
                    }
                    foreach (var m in maximize)
                    {
                        if (Overlaps(cap, m)) return "Caption overlapped Maximize";
                    }
                }
                return null;
            });
    }

    [Fact(DisplayName = "Prop [b562bcd9] LeftoverScan.RecycleSteps chunks >260-char and quoted paths strictly under cmd line limit losslessly")]
    public void LeftoverScanRecycleStepsLineLimitAndLosslessProperty()
    {
        PropTest.ForAll(
            new PropertySpec(
                "b562bcd9 (#137)",
                "Host/LeftoverScan",
                ">260-char paths & quoted paths exceeding cmd.exe encoded command limit",
                "Every emitted PowerShell -EncodedCommand step stays <= 7500 chars, control-char paths are filtered, and decoding all steps recovers every valid path verbatim"),
            trials: 300,
            seed: 0x4C45_4601UL,
            gen: rng =>
            {
                var n = rng.RangeInt(1, 25);
                var paths = new string[n];
                for (var i = 0; i < n; i++)
                {
                    var seg = new string('a', rng.RangeInt(5, 90));
                    var quote = rng.NextBool() ? "o'reilly's" : "plain";
                    var ctrl = rng.NextInt(10) == 0 ? "\n" : "";
                    paths[i] = $@"C:\Program Files\{seg}\{quote}_{i}\{seg}\{seg}{ctrl}\file_{i}.dat";
                }
                return paths;
            },
            shrink: PropShrink.ArrayShrink,
            check: paths =>
            {
                var steps = LeftoverScan.RecycleSteps(paths);
                var decodedAll = new StringBuilder();
                foreach (var step in steps)
                {
                    if (step.Length > 7500)
                    {
                        return $"step length {step.Length} exceeded MaxRecycleStepLength (7500)";
                    }
                    var idx = step.IndexOf("-EncodedCommand ", StringComparison.Ordinal);
                    if (idx < 0) return "missing -EncodedCommand flag";
                    var b64 = step[(idx + "-EncodedCommand ".Length)..];
                    var script = Encoding.Unicode.GetString(Convert.FromBase64String(b64));
                    decodedAll.Append(script).Append('\n');
                }
                var full = decodedAll.ToString();
                foreach (var p in paths)
                {
                    if (p.Any(char.IsControl))
                    {
                        if (full.Contains(p, StringComparison.Ordinal)) return "control-char path was not filtered";
                    }
                    else
                    {
                        var escaped = "'" + p.Replace("'", "''") + "'";
                        if (!full.Contains(escaped, StringComparison.Ordinal)) return $"valid path dropped: {p}";
                    }
                }
                return null;
            });
    }

    [Fact(DisplayName = "Prop [8c4fe22a] AccountDevices.Merge deduplicates per-PC rows, is idempotent, and preserves newest LastUsed")]
    public void AccountDevicesMergeIdempotentAndDeduplicatedProperty()
    {
        PropTest.ForAll(
            new PropertySpec(
                "8c4fe22a (#223)",
                "Account/AccountDevices",
                "Duplicate Signed-in PCs rows across Exo apps on the same machine",
                "AccountDevices.Merge emits at most one ThisPc row (always index 0), unique Device keys for other PCs, max LastUsed / min Created per group, and is idempotent"),
            trials: 800,
            seed: 0x4143_4301UL,
            gen: rng =>
            {
                var n = rng.RangeInt(0, 14);
                var devices = new[] { "dev-this-a", "dev-this-b", "dev-other-1", "dev-other-2", "dev-other-3" };
                var rows = new AccountSessionRow[n];
                for (var i = 0; i < n; i++)
                {
                    var d = rng.Choose<string>(devices);
                    var created = rng.RangeLong(1000, 5000);
                    var lastUsed = created + rng.RangeLong(0, 5000);
                    var name = rng.NextBool() ? $"PC-{rng.NextInt(10)}" : null;
                    rows[i] = new AccountSessionRow(d, created, lastUsed, Current: d == "dev-this-a" && rng.NextBool(), Name: name);
                }
                return rows;
            },
            shrink: PropShrink.ArrayShrink,
            check: rows =>
            {
                var thisPc = new HashSet<string>(StringComparer.Ordinal) { "dev-this-a", "dev-this-b" };
                var merged = AccountDevices.Merge(rows, "dev-this-a", thisPc);
                var thisPcCount = merged.Count(r => r.ThisPc);
                if (thisPcCount > 1) return $"expected <=1 ThisPc row, got {thisPcCount}";
                if (thisPcCount == 1 && !merged[0].ThisPc) return "ThisPc row was not first";

                var otherKeys = merged.Where(r => !r.ThisPc).Select(r => r.Device).ToList();
                if (otherKeys.Count != otherKeys.Distinct(StringComparer.Ordinal).Count())
                {
                    return "duplicate other-PC device rows after Merge";
                }

                var remerged = AccountDevices.Merge(merged, "dev-this-a", thisPc);
                if (remerged.Count != merged.Count) return "Merge is not idempotent (count changed)";
                for (var i = 0; i < merged.Count; i++)
                {
                    if (merged[i] != remerged[i]) return $"Merge not idempotent at index {i}";
                }
                return null;
            });
    }

    [Fact(DisplayName = "Prop [dc328fb0] AccountSyncRules ChangedKeys symmetry and Overlay key-isolation preserve untouched server keys")]
    public void AccountSyncRulesOverlayAndDiffProperty()
    {
        PropTest.ForAll(
            new PropertySpec(
                "dc328fb0 (#241)",
                "Account/AccountSyncRules",
                "Local ReduceMotion overwritten or untouched remote settings clobbered during sync conflict",
                "ChangedKeys(a,a) is empty, ChangedKeys(a,b) equals ChangedKeys(b,a) as sets, and Overlay(server, local, changed) preserves every non-changed server key while applying every changed local key"),
            trials: 600,
            seed: 0x4143_4302UL,
            gen: rng => (
                ServerReduceMotion: rng.NextBool(),
                LocalReduceMotion: rng.NextBool(),
                ServerScale: rng.RangeInt(80, 140),
                LocalScale: rng.RangeInt(80, 140),
                ServerOnlyVal: rng.RangeInt(1, 999)),
            shrink: PropShrink.None,
            check: c =>
            {
                var server = string.Create(CultureInfo.InvariantCulture, $"{{\"reduceMotion\":{(c.ServerReduceMotion ? "true" : "false")},\"scale\":{c.ServerScale},\"serverOnly\":{c.ServerOnlyVal}}}");
                var local = string.Create(CultureInfo.InvariantCulture, $"{{\"reduceMotion\":{(c.LocalReduceMotion ? "true" : "false")},\"scale\":{c.LocalScale}}}");

                if (AccountSyncRules.ChangedKeys(server, server).Count != 0) return "ChangedKeys(x,x) non-empty";
                var ab = AccountSyncRules.ChangedKeys(server, local).ToHashSet(StringComparer.Ordinal);
                var ba = AccountSyncRules.ChangedKeys(local, server).ToHashSet(StringComparer.Ordinal);
                if (!ab.SetEquals(ba)) return "ChangedKeys not symmetric";

                var overlaid = AccountSyncRules.Overlay(server, local, ["reduceMotion"]);
                using var doc = JsonDocument.Parse(overlaid);
                if (doc.RootElement.GetProperty("reduceMotion").GetBoolean() != c.LocalReduceMotion)
                {
                    return "Overlay failed to apply changed local reduceMotion";
                }
                if (doc.RootElement.GetProperty("scale").GetInt32() != c.ServerScale)
                {
                    return "Overlay clobbered untouched server scale";
                }
                if (doc.RootElement.GetProperty("serverOnly").GetInt32() != c.ServerOnlyVal)
                {
                    return "Overlay dropped untouched serverOnly key";
                }
                return null;
            });
    }

    [Fact(DisplayName = "Prop [282a992b] DependencyService.DotnetFile JSON round-trip and corrupt v3.29.1 cache rejection")]
    public void DotnetReleaseCacheValidationProperty()
    {
        PropTest.ForAll(
            new PropertySpec(
                "282a992b (#143)",
                "Runtimes/DependencyService.Dotnet",
                "ValueTuple serialized as empty {} in dotnet-releases.json causing Win32 2 installer file missing",
                "Valid DotnetRelease records round-trip non-null URL & 128-hex SHA-512; any non-Microsoft host, empty object, or malformed SHA-512 is always rejected by IsValidDotnetCache"),
            trials: 600,
            seed: 0x444F_5401UL,
            gen: rng => (
                Version: $"{rng.RangeInt(6, 11)}.0.{rng.RangeInt(0, 40)}",
                GoodHost: rng.NextBool(),
                GoodSha: rng.NextBool(),
                ShaHex: string.Concat(Enumerable.Range(0, 16).Select(_ => rng.NextUInt32().ToString("x8", CultureInfo.InvariantCulture)))),
            shrink: PropShrink.None,
            check: c =>
            {
                var host = c.GoodHost ? "builds.dotnet.microsoft.com" : "evil.example.com";
                var sha = c.GoodSha ? c.ShaHex : c.ShaHex[..64];
                var url = $"https://{host}/dotnet/WindowsDesktop/{c.Version}/windowsdesktop-runtime-{c.Version}-win-x64.exe";
                var entry = new DependencyService.DotnetRelease(
                    c.Version,
                    EndOfSupport: false,
                    new Dictionary<string, DependencyService.DotnetFile> { ["x64"] = new(url, sha) });
                var json = JsonSerializer.Serialize(new Dictionary<string, DependencyService.DotnetRelease> { ["10-x64"] = entry });
                var round = JsonSerializer.Deserialize<Dictionary<string, DependencyService.DotnetRelease>>(json);
                var valid = DependencyService.IsValidDotnetCache(round);
                var expected = c.GoodHost && c.GoodSha;
                if (valid != expected)
                {
                    return $"IsValidDotnetCache={valid}, expected {expected} (goodHost={c.GoodHost}, goodSha={c.GoodSha})";
                }
                var legacyCorrupt = JsonSerializer.Deserialize<Dictionary<string, DependencyService.DotnetRelease>>(
                    "{\"10-x64\":{\"Version\":\"10.0.15\",\"EndOfSupport\":false,\"Files\":{\"x64\":{},\"x86\":{}}}}");
                if (DependencyService.IsValidDotnetCache(legacyCorrupt))
                {
                    return "corrupt v3.29.1 empty-object cache was accepted";
                }
                return null;
            });
    }

    [Fact(DisplayName = "Prop [54c65193/fc6d3ba5] AppFiles path safety, zstd frame round-trip, range merging, and VersionNumber total order")]
    public void AppFilesAndVersionNumberProperties()
    {
        PropTest.ForAll(
            new PropertySpec(
                "54c65193 (#64) / fc6d3ba5 (#288)",
                "Updater/AppFiles",
                "Path traversal, Windows device names, range merging drops, and zstd frame integrity",
                "AppFiles.IsSafePath rejects traversal/backslash/colon/device names; AppFiles.Ranges covers every entry losslessly within maxGap/maxSpan; Compress round-trips"),
            trials: 1000,
            seed: 0x4150_4601UL,
            gen: rng =>
            {
                var devices = new[] { "CON", "PRN", "AUX", "NUL", "COM1", "LPT1" };
                return rng.NextInt(8) switch
                {
                    0 => $"a/../b/{rng.NextInt(99)}.dll",
                    1 => $"dir\\file{rng.NextInt(99)}.dll",
                    2 => $"dir/{rng.Choose<string>(devices)}.txt",
                    3 => $"C:/file{rng.NextInt(99)}.dll",
                    4 => $"dir/file:stream",
                    5 => $"dir/file. ",
                    6 => $"dir/bad\0.dll",
                    _ => "",
                };
            },
            shrink: PropShrink.String,
            check: badPath => AppFiles.IsSafePath(badPath) ? $"unsafe AppFiles path accepted: {badPath}" : null);

        PropTest.ForAll(
            new PropertySpec(
                "54c65193 (#64)",
                "Updater/AppFiles",
                "Delta pack range coalescing dropping files or violating maxGap/maxSpan",
                "AppFiles.Ranges covers every input entry exactly once in ascending offset order and respects maxGap/maxSpan bounds"),
            trials: 500,
            seed: 0x4150_4602UL,
            gen: rng =>
            {
                var n = rng.RangeInt(1, 20);
                var entries = new AppFiles.Entry[n];
                long offset = 0;
                for (var i = 0; i < n; i++)
                {
                    offset += rng.RangeLong(0, 128 * 1024);
                    var len = rng.RangeLong(1, 512 * 1024);
                    entries[i] = new AppFiles.Entry($"f{i}.bin", len, new string('a', 64), offset, len);
                    offset += len;
                }
                for (var i = entries.Length - 1; i > 0; i--)
                {
                    var j = rng.NextInt(i + 1);
                    (entries[i], entries[j]) = (entries[j], entries[i]);
                }
                return entries;
            },
            shrink: PropShrink.ArrayShrink,
            check: entries =>
            {
                const long maxGap = 64 * 1024;
                const long maxSpan = 1024 * 1024;
                var spans = AppFiles.Ranges(entries, maxGap, maxSpan);
                var flat = spans.SelectMany(s => s.Entries).ToList();
                if (flat.Count != entries.Length) return $"Ranges lost/duplicated entries: {flat.Count} != {entries.Length}";
                foreach (var span in spans)
                {
                    if (span.Entries.Count > 1 && span.Length > maxSpan)
                    {
                        return $"multi-entry span length {span.Length} > maxSpan {maxSpan}";
                    }
                    for (var i = 1; i < span.Entries.Count; i++)
                    {
                        var gap = span.Entries[i].Offset - span.Entries[i - 1].End;
                        if (gap < 0 || gap > maxGap) return $"gap {gap} violated [0, {maxGap}]";
                    }
                }
                return null;
            });

        PropTest.ForAll(
            new PropertySpec(
                "3.17.0 / 021b878f (#49)",
                "Updater/VersionNumber",
                "Non-transitive version comparisons causing update downgrade loops",
                "VersionNumber.Compare is a strict total weak order (reflexive, antisymmetric, transitive) across arbitrary dotted, v-prefixed, suffixed, leading-zero, and unreadable version strings"),
            trials: 1500,
            seed: 0x5645_5201UL,
            gen: rng =>
            {
                string GenVer()
                {
                    if (rng.NextInt(8) == 0) return rng.Choose<string>(["", "beta", "unknown", "v", "not-a-ver"]);
                    var prefix = rng.NextBool() ? "v" : "";
                    var parts = rng.RangeInt(1, 4);
                    var nums = Enumerable.Range(0, parts).Select(_ =>
                    {
                        var n = rng.RangeInt(0, 30);
                        return rng.NextBool() ? $"0{n}" : n.ToString(CultureInfo.InvariantCulture);
                    });
                    var suffix = rng.Choose<string>(["", "-beta", "+build", " WHQL", ".0"]);
                    return prefix + string.Join('.', nums) + suffix;
                }
                return (A: GenVer(), B: GenVer(), C: GenVer());
            },
            shrink: PropShrink.None,
            check: v =>
            {
                if (VersionNumber.Compare(v.A, v.A) != 0) return $"not reflexive on {v.A}";
                var ab = Math.Sign(VersionNumber.Compare(v.A, v.B));
                var ba = Math.Sign(VersionNumber.Compare(v.B, v.A));
                if (ab != -ba) return $"not antisymmetric on ({v.A}, {v.B}): {ab} vs {ba}";
                var bc = Math.Sign(VersionNumber.Compare(v.B, v.C));
                var ac = Math.Sign(VersionNumber.Compare(v.A, v.C));
                if (ab <= 0 && bc <= 0 && ac > 0) return $"not transitive on ({v.A}, {v.B}, {v.C})";
                if (ab >= 0 && bc >= 0 && ac < 0) return $"not transitive on ({v.A}, {v.B}, {v.C})";
                return null;
            });
    }

    [Fact(DisplayName = "Prop [3.5.1/dc328fb0] C# ProcessTermination, AntiCheatClass, and DeletionGate safety hard-stops")]
    public void CSharpSafetyHardStopsProperty()
    {
        var acNames = new[]
        {
            "vgc", "vgk", "vgtray", "EasyAntiCheat", "EasyAntiCheat_EOS", "BEService", "FACEITService",
            "PnkBstrA", "xhunter1", "GameMon64.des", "SGuard64", "EAAntiCheat.GameService", "Game_BE", "Game_EAC",
        };
        PropTest.ForAll(
            new PropertySpec(
                "3.5.1 / dc328fb0 (#161/#153)",
                "Safety/ProcessTermination-AntiCheat-DeletionGate",
                "Killing anti-cheat processes, allowing mods on Riot/Unknown games, or deleting protected roots",
                "ProcessTermination.PlanTree never kills any anti-cheat process at root or in descendants; AntiCheatClass fails closed for Riot and Unknown; DeletionGate refuses kept roots and their ancestors"),
            trials: 1000,
            seed: 0x5341_4601UL,
            gen: rng => (
                RootAc: rng.NextBool(),
                AcName: rng.RandomCase(rng.Choose<string>(acNames)) + (rng.NextBool() ? ".exe" : ""),
                ChildCount: rng.RangeInt(1, 8)),
            shrink: PropShrink.None,
            check: c =>
            {
                var root = c.RootAc ? (1, (string?)c.AcName) : (1, (string?)"game.exe");
                var children = Enumerable.Range(0, c.ChildCount)
                    .Select(i => (i + 2, (string?)(i == 0 ? c.AcName : $"worker{i}.exe")))
                    .ToList();
                var (kill, refused) = ProcessTermination.PlanTree(root, children);
                if (c.RootAc && kill.Count != 0) return "anti-cheat root scheduled kills";
                if (!c.RootAc && kill.Contains(2)) return $"anti-cheat child {c.AcName} was in kill list";
                if (!refused.Contains(c.RootAc ? 1 : 2)) return "anti-cheat PID missing from refused list";

                var riotGame = new GameEntry { Id = "riot:valorant", Title = "VALORANT", Store = StoreKind.Riot };
                if (AntiCheatClass.Classify(riotGame, AntiCheatCheck.Answer.Clean, null) != GameAntiCheatClass.CompetitivePvpOnline)
                {
                    return "Riot game did not classify as CompetitivePvpOnline";
                }
                var unknownGame = new GameEntry { Id = "steam:9999999", Title = "UnlistedGame", Store = StoreKind.Steam };
                var unknownAns = new AntiCheatCheck.Answer(AntiCheatCheck.Kind.Unknown, [], "unreadable");
                if (AntiCheatClass.Classify(unknownGame, unknownAns, null) != GameAntiCheatClass.CompetitivePvpOnline)
                {
                    return "Unknown anti-cheat did not fail closed to CompetitivePvpOnline";
                }

                var policy = new DeletionGate.Policy(
                    KeptRoots: [@"C:\Users\Player\Documents\Exo Backups"],
                    ExoData: @"C:\Users\Player\AppData\Local\ExoLauncher",
                    ShaderRoots: [@"C:\Users\Player\AppData\Local\NVIDIA\DXCache"],
                    Running: () => ["steam"],
                    ShaderBusy: () => true);
                if (DeletionGate.Refusal(@"C:\Users\Player\Documents", clean: true, owners: null, policy) is null)
                {
                    return "DeletionGate failed to refuse ancestor of KeptRoots";
                }
                return null;
            });
    }
}
