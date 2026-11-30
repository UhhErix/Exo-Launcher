using System.Globalization;
using System.Reflection;
using System.Text.RegularExpressions;
using ExoLauncher.Services;
using static ExoLauncher.Services.SystemTuning;

namespace ExoLauncher.Tests;

public sealed class TuningPolicyTests
{
    private static readonly string[] ExoAiIds =
    [
        TuningCatalog.NvidiaPart, TuningCatalog.RadeonPart, TuningCatalog.RyzenPart,
        "gpu.drs-lowlatency", "gpu.dlss-presets", "gpu.shader-cache", "gpu.undervolt", "gpu.npi-import",
        "cpu.power-plan", "cpu.msi", "memory.standby-purge", "network.doh", "network.nic", "network.qos",
        "apps.gamebar-dvr", "display.hdr-calibration", TuningCatalog.VbsVmpKey,
    ];

    private static readonly string[] ForbiddenNames =
    [
        "vgk", "vgc", "vanguard", "easyanticheat", "eac_launcher", "beservice", "battleye",
        "faceit", "punkbuster", "xigncode", "gameguard", "anticheat",
    ];

    private static readonly Regex ShortForbiddenName = new(@"\b(vgk|vgc|eac)\b", RegexOptions.IgnoreCase | RegexOptions.CultureInvariant);

    [Fact]
    public void Every_system_tuning_mutation_key_has_a_catalog_entry()
    {
        var keys = new HashSet<string>(Keys.Concat(RetiredKeys), StringComparer.OrdinalIgnoreCase);
        foreach (var field in typeof(SystemTuning).GetFields(BindingFlags.Static | BindingFlags.Public | BindingFlags.NonPublic))
        {
            if (field.FieldType != typeof(string) || !field.IsLiteral || !field.Name.EndsWith("Key", StringComparison.Ordinal)) continue;
            var value = (string?)field.GetRawConstantValue();
            if (value is not null && (IsDeepPlaybookKey(value) || keys.Contains(value))) keys.Add(value);
        }
        Assert.DoesNotContain(keys, key => TuningCatalog.Find(key) is null);
        Assert.DoesNotContain(ExoAiIds, id => TuningCatalog.Find(id) is null);
        Assert.Equal(TuningCatalog.All.Count, TuningCatalog.All.Select(m => m.Id).Distinct(StringComparer.OrdinalIgnoreCase).Count());
    }

    [Fact]
    public void Every_catalog_entry_declares_every_field()
    {
        foreach (var mutation in TuningCatalog.All)
        {
            Assert.False(string.IsNullOrWhiteSpace(mutation.Id));
            Assert.False(string.IsNullOrWhiteSpace(mutation.Undo));
            Assert.True(Enum.IsDefined(mutation.Evidence));
            Assert.True(Enum.IsDefined(mutation.Scope));
            Assert.True(Enum.IsDefined(mutation.Decision));
            Assert.True(Enum.IsDefined(mutation.Restart));
            Assert.True(Enum.IsDefined(mutation.AntiCheat));
        }
        Assert.Equal(TuningAntiCheat.VGate, TuningCatalog.Find(IntegrityKey)!.AntiCheat);
        Assert.Equal(TuningAntiCheat.VGate, TuningCatalog.Find(CpuMitigationsKey)!.AntiCheat);
        Assert.Equal(TuningAntiCheat.VGate, TuningCatalog.Find(TuningCatalog.VbsVmpKey)!.AntiCheat);
        Assert.Equal(TuningAntiCheat.VGate, TuningCatalog.Find(TuningCatalog.RyzenPart)!.AntiCheat);
    }

    [Fact]
    public void Anti_cheat_answers_block_only_v_gated_mutations()
    {
        var answers = new[]
        {
            new AntiCheatCheck.Answer(AntiCheatCheck.Kind.Found, DlssSwapService.RiotVanguard, "service"),
            new AntiCheatCheck.Answer(AntiCheatCheck.Kind.Found, "FACEIT", "service"),
            new AntiCheatCheck.Answer(AntiCheatCheck.Kind.Unknown, [], AntiCheatCheck.Unreadable),
            new AntiCheatCheck.Answer(AntiCheatCheck.Kind.Found, "an anti-cheat", "steam"),
            new AntiCheatCheck.Answer(AntiCheatCheck.Kind.Found, AntiCheatCheck.PossiblyVacName, "steam"),
        };
        foreach (var answer in answers.Take(4))
        {
            Assert.NotNull(TuningPolicy.Refusal(IntegrityKey, answer));
            Assert.NotNull(TuningPolicy.Refusal(CpuMitigationsKey, answer));
            Assert.NotNull(TuningPolicy.Refusal(TuningCatalog.VbsVmpKey, answer));
            Assert.Null(TuningPolicy.Refusal(TimerKey, answer));
            Assert.False(TuningPolicy.Eligible(CpuMitigationsKey, answer, false));
        }
        Assert.Null(TuningPolicy.Refusal(IntegrityKey, AntiCheatCheck.Answer.Clean));
        Assert.True(TuningPolicy.Eligible(CpuMitigationsKey, AntiCheatCheck.Answer.Clean, false));
        Assert.False(TuningPolicy.Eligible(CpuMitigationsKey, AntiCheatCheck.Answer.Clean, true));
        Assert.Null(TuningPolicy.Refusal(CpuMitigationsKey, answers[4]));
        Assert.Null(TuningPolicy.Refusal(TuningCatalog.VbsVmpKey, AntiCheatCheck.Answer.Clean));
        Assert.True(TuningPolicy.IsRefused(TuningCatalog.VbsVmpKey));
        Assert.False(TuningPolicy.Eligible(TuningCatalog.VbsVmpKey, AntiCheatCheck.Answer.Clean, false));
    }

    [Fact]
    public async Task Vanguard_fixture_blocks_hvci_off_and_spectre_off_and_never_offers_vbs_off()
    {
        using var fixture = new Fixture();
        fixture.System.Dwords[(Hvci, "Enabled")] = 1;
        fixture.System.Keys.Add(@"SYSTEM\CurrentControlSet\Services\vgk");
        fixture.System.SupportsDeepPlaybook = true;
        var tuning = fixture.Make();
        var items = tuning.Read().Items;
        Assert.NotNull(items.Single(i => i.Key == IntegrityKey).Blocked);
        Assert.NotNull(items.Single(i => i.Key == CpuMitigationsKey).Blocked);
        Assert.Null(items.SingleOrDefault(i => i.Key == TuningCatalog.VbsVmpKey));
        Assert.NotNull(await tuning.ApplyAsync([IntegrityKey]));
        Assert.NotNull(await tuning.ApplyAsync([CpuMitigationsKey]));
        Assert.NotNull(TuningPolicy.Refusal(TuningCatalog.VbsVmpKey,
            new AntiCheatCheck.Answer(AntiCheatCheck.Kind.Found, DlssSwapService.RiotVanguard, "service")));
        Assert.Empty(fixture.System.Runs);
        Assert.Equal(1, fixture.System.Dwords[(Hvci, "Enabled")]);
        Assert.False(fixture.System.Dwords.ContainsKey((MemoryManagement, FeatureOverrideValue)));
    }

    [Fact]
    public async Task No_anti_cheat_fixture_offers_hvci_off_and_spectre_off_as_opt_ins()
    {
        using var fixture = new Fixture();
        fixture.System.Dwords[(Hvci, "Enabled")] = 1;
        fixture.System.SupportsDeepPlaybook = true;
        fixture.System.OnRun = fixture.System.Take;
        var tuning = fixture.Make();
        var items = tuning.Read().Items;
        Assert.Null(items.Single(i => i.Key == IntegrityKey).Blocked);
        Assert.True(items.Single(i => i.Key == IntegrityKey).OptIn);
        Assert.Null(items.Single(i => i.Key == CpuMitigationsKey).Blocked);
        Assert.True(items.Single(i => i.Key == CpuMitigationsKey).OptIn);
        Assert.Null(await tuning.ApplyAsync([IntegrityKey]));
        Assert.Null(await tuning.ApplyAsync([CpuMitigationsKey]));
        Assert.Contains(fixture.System.Runs, run => run.Any(line => line.Contains("HypervisorEnforcedCodeIntegrity", StringComparison.Ordinal)));
        Assert.Contains(fixture.System.Runs, run => run.Any(line => line.Contains(FeatureOverrideValue, StringComparison.Ordinal)));
        Assert.Equal(0, fixture.System.Dwords[(Hvci, "Enabled")]);
        Assert.Equal(3, fixture.System.Dwords[(MemoryManagement, FeatureOverrideValue)]);
    }

    [Fact]
    public void No_catalog_entry_or_playbook_mutation_target_names_an_anti_cheat()
    {
        var texts = new List<string>();
        foreach (var mutation in TuningCatalog.All)
        {
            texts.Add(mutation.Id);
            texts.Add(mutation.Undo);
        }
        texts.AddRange(Trimmed.Select(s => s.Name));
        texts.AddRange(TrimmedTasks.Select(t => t.Path));
        object[] targets =
        [
            KernelLatencySpecs, RetiredKernelLatencySpecs, AiTelemetrySpecs, StorageFsSpecs, HagsSpecs, MpoOffSpecs,
            CpuMitigationsSpecs, GamingUxDwordSpecs, GamingUxStringSpecs, BackgroundAppsSpecs, EdgeBackgroundSpecs,
            BootLatencyFlags, OsOverheadSettings, LegacyOsOverheadSettings, PrivacySettings,
        ];
        foreach (var target in targets) texts.AddRange(Texts(target));
        foreach (var text in texts)
        {
            foreach (var name in ForbiddenNames)
                Assert.DoesNotContain(name, text, StringComparison.OrdinalIgnoreCase);
            Assert.False(ShortForbiddenName.IsMatch(text), text);
        }
    }

    private static IEnumerable<string> Texts(object? value)
    {
        if (value is string text)
        {
            yield return text;
            yield break;
        }
        if (value is System.Collections.IEnumerable list)
        {
            foreach (var item in list)
                foreach (var part in Texts(item))
                    yield return part;
            yield break;
        }
        if (value is null) yield break;
        foreach (var property in value.GetType().GetProperties())
        {
            if (property.GetIndexParameters().Length > 0) continue;
            foreach (var part in Texts(property.GetValue(value)))
                yield return part;
        }
    }

    private sealed class Fixture : IDisposable
    {
        internal readonly FakeSystem System = new();
        private readonly string _folder = Directory.CreateTempSubdirectory("exo-tuning-policy-").FullName;

        internal SystemTuning Make() => new(System, Path.Combine(_folder, "exo-system-tuning.json"),
            () => new DateTimeOffset(2026, 11, 19, 12, 0, 0, TimeSpan.Zero));

        public void Dispose() => DeletionGate.DeleteDirectory(_folder, recursive: true);
    }

    private sealed class FakeSystem : ISystem
    {
        internal readonly Dictionary<(string Key, string Name), int> Dwords = new();
        internal readonly HashSet<string> Keys = new(StringComparer.OrdinalIgnoreCase);
        internal readonly List<IReadOnlyList<string>> Runs = [];
        public bool SupportsDeepPlaybook { get; set; }
        internal Action<IReadOnlyList<string>>? OnRun { get; set; }
        private readonly Dictionary<string, string?> _answers = [];

        public long Frequency() => 10_000_000;
        public int? Dword(string key, string name) => Dwords.TryGetValue((key, name), out var value) ? value : null;
        public string[]? Strings(string key, string name) => null;
        public bool Exists(string key) => Keys.Contains(key);
        public (int Start, bool Delayed)? Service(string name) => null;
        public bool? IntegrityRunning() => false;
        public DateTimeOffset Boot() => new(2026, 11, 19, 8, 0, 0, TimeSpan.Zero);
        public bool PointStanding => true;
        public void PointMade(RestorePoint.Outcome outcome) { }
        public Task<LatencyTrace.Answer?> Latency() => Task.FromResult<LatencyTrace.Answer?>(null);
        public string Answer() => Path.Combine(Path.GetTempPath(), $"exo-policy-{Guid.NewGuid():N}.answer");
        public string? ReadAnswer(string answer, bool keep = false) => keep ? _answers.GetValueOrDefault(answer) : _answers.Remove(answer, out var text) ? text : null;

        public Task<bool> Admin(IReadOnlyList<string> lines)
        {
            Runs.Add(lines);
            Take(lines);
            OnRun?.Invoke(lines);
            return Task.FromResult(true);
        }

        internal void Take(IReadOnlyList<string> lines)
        {
            foreach (var line in lines)
            {
                if (!line.Contains("REG_DWORD", StringComparison.Ordinal) || !line.Contains(" /d ", StringComparison.Ordinal)) continue;
                var first = line.IndexOf('"');
                var second = first < 0 ? -1 : line.IndexOf('"', first + 1);
                if (second < 0) continue;
                var key = line[(first + 1)..second];
                if (key.StartsWith(@"HKLM\", StringComparison.OrdinalIgnoreCase)) key = key[5..];
                var rest = line[(second + 1)..];
                var valueAt = rest.IndexOf(" /v ", StringComparison.Ordinal);
                if (valueAt < 0) continue;
                var afterValue = rest[(valueAt + 4)..];
                var name = afterValue.Split(' ', 2)[0].Trim('"');
                var dataAt = afterValue.IndexOf(" /d ", StringComparison.Ordinal);
                if (dataAt < 0) continue;
                var raw = afterValue[(dataAt + 4)..].Split(' ', 2)[0];
                var parsed = raw.StartsWith("0x", StringComparison.OrdinalIgnoreCase)
                    ? unchecked((int)uint.Parse(raw[2..], NumberStyles.HexNumber, CultureInfo.InvariantCulture))
                    : int.Parse(raw, CultureInfo.InvariantCulture);
                Dwords[(key, name)] = parsed;
            }
        }
    }
}
