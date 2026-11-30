namespace ExoLauncher.Services;

internal enum TuningEvidence
{
    M,
    D,
    B,
    C,
    F,
    N,
}

internal enum TuningScope
{
    System,
    Gpu,
    Cpu,
    Memory,
    Network,
    Display,
    Apps,
    Security,
}

internal enum TuningRestart
{
    None,
    Windows,
    Driver,
    Session,
}

internal enum TuningAntiCheat
{
    Ac0,
    VGate,
}

internal enum TuningDecision
{
    Adopt,
    OptIn,
    Refuse,
}

internal sealed record TuningMutation(
    string Id,
    TuningEvidence Evidence,
    TuningScope Scope,
    TuningDecision Decision,
    bool CapturesOldValue,
    TuningRestart Restart,
    string Undo,
    TuningAntiCheat AntiCheat);

internal static class TuningCatalog
{
    internal const string RyzenPart = "ryzen";
    internal const string NvidiaPart = "nvidia";
    internal const string RadeonPart = "radeon";
    internal const string VbsVmpKey = "security.vbs-vmp";

    private static TuningMutation Row(
        string id,
        TuningEvidence evidence,
        TuningScope scope,
        TuningDecision decision,
        bool capturesOldValue,
        TuningRestart restart,
        string undo,
        TuningAntiCheat antiCheat = TuningAntiCheat.Ac0) =>
        new(id, evidence, scope, decision, capturesOldValue, restart, undo, antiCheat);

    private static readonly TuningMutation[] Rows =
    [
        Row(SystemTuning.TimerKey, TuningEvidence.D, TuningScope.System, TuningDecision.Adopt, true, TuningRestart.Windows,
            "Delete useplatformclock when it was absent, or set back the recorded value."),
        Row(SystemTuning.SchedulingKey, TuningEvidence.D, TuningScope.System, TuningDecision.Adopt, true, TuningRestart.None,
            "Restore the recorded Win32PrioritySeparation DWORD, or delete it when absent."),
        Row(SystemTuning.PagefileKey, TuningEvidence.D, TuningScope.System, TuningDecision.Adopt, true, TuningRestart.Windows,
            "Restore the recorded PagingFiles list, or delete it when absent."),
        Row(SystemTuning.CacheKey, TuningEvidence.D, TuningScope.System, TuningDecision.Adopt, true, TuningRestart.Windows,
            "Restore the recorded LargeSystemCache DWORD, or delete it when absent."),
        Row(SystemTuning.CaptureServiceKey, TuningEvidence.D, TuningScope.System, TuningDecision.Adopt, true, TuningRestart.None,
            "Restore the recorded service start type and delayed flag."),
        Row(SystemTuning.NetworkThrottlingKey, TuningEvidence.C, TuningScope.System, TuningDecision.Adopt, true, TuningRestart.Windows,
            "Restore the recorded NetworkThrottlingIndex DWORD, or delete it when absent."),
        Row(SystemTuning.PagingExecutiveKey, TuningEvidence.F, TuningScope.System, TuningDecision.Adopt, true, TuningRestart.Windows,
            "Restore the recorded DisablePagingExecutive DWORD, or delete it when absent."),
        Row(SystemTuning.TrimEnabledKey, TuningEvidence.D, TuningScope.System, TuningDecision.Adopt, true, TuningRestart.Windows,
            "Restore the recorded DisableDeleteNotify DWORD, or delete it when absent."),
        Row(SystemTuning.VrrLfcKey, TuningEvidence.D, TuningScope.Display, TuningDecision.Adopt, true, TuningRestart.Driver,
            "Restore each recorded adapter DWORD, or delete it when absent; restart the display driver."),
        Row(SystemTuning.PrivacyKey, TuningEvidence.F, TuningScope.Apps, TuningDecision.Adopt, true, TuningRestart.None,
            "Restore every recorded user DWORD, or delete it when absent."),
        Row(SystemTuning.TasksKey, TuningEvidence.D, TuningScope.Apps, TuningDecision.Adopt, true, TuningRestart.None,
            "Enable only the scheduled tasks Exo disabled."),
        Row(SystemTuning.WinFeaturesKey, TuningEvidence.F, TuningScope.System, TuningDecision.Adopt, true, TuningRestart.Windows,
            "Restore each recorded feature flag's boot state and options."),
        Row(SystemTuning.OsOverheadKey, TuningEvidence.D, TuningScope.Apps, TuningDecision.Adopt, true, TuningRestart.Windows,
            "Restore each recorded policy DWORD and the legacy PowerThrottling value."),
        Row(SystemTuning.KernelLatencyKey, TuningEvidence.D, TuningScope.System, TuningDecision.Adopt, true, TuningRestart.Windows,
            "Restore the recorded DWORDs, or delete them when absent, and settle Fault Tolerant Heap."),
        Row(SystemTuning.UsbPowerKey, TuningEvidence.F, TuningScope.System, TuningDecision.Adopt, true, TuningRestart.Windows,
            "Restore every recorded hub power DWORD, or delete it when absent."),
        Row(SystemTuning.AiTelemetryKey, TuningEvidence.D, TuningScope.Apps, TuningDecision.Adopt, true, TuningRestart.Windows,
            "Restore the recorded policy DWORDs, or delete them when absent."),
        Row(SystemTuning.StorageFsKey, TuningEvidence.D, TuningScope.System, TuningDecision.Adopt, true, TuningRestart.Windows,
            "Restore the recorded NTFS DWORDs, or delete them when absent."),
        Row(SystemTuning.EdgeBackgroundKey, TuningEvidence.F, TuningScope.Apps, TuningDecision.Adopt, true, TuningRestart.None,
            "Restore the recorded Edge policy DWORDs, or delete them when absent."),
        Row(SystemTuning.GameIndexingKey, TuningEvidence.F, TuningScope.Apps, TuningDecision.Adopt, true, TuningRestart.None,
            "Clear NotContentIndexed again on exactly the folders Exo marked."),
        Row(SystemTuning.GamingUxKey, TuningEvidence.D, TuningScope.Apps, TuningDecision.Adopt, true, TuningRestart.None,
            "Restore the recorded user values and tokens, or remove them when absent."),
        Row(SystemTuning.AmdGpuPowerKey, TuningEvidence.F, TuningScope.Gpu, TuningDecision.Adopt, true, TuningRestart.Windows,
            "Restore each recorded adapter DWORD, or delete it when absent."),
        Row(SystemTuning.HagsKey, TuningEvidence.C, TuningScope.Display, TuningDecision.Adopt, true, TuningRestart.Windows,
            "Restore the recorded HwSchMode DWORD, or delete it when absent."),
        Row(SystemTuning.HibernateOffKey, TuningEvidence.F, TuningScope.System, TuningDecision.Adopt, true, TuningRestart.Windows,
            "Turn hibernation back on when it was on, then restore both recorded power DWORDs."),
        Row(SystemTuning.BackgroundAppsKey, TuningEvidence.F, TuningScope.Apps, TuningDecision.Adopt, true, TuningRestart.None,
            "Restore the recorded user DWORDs, or delete them when absent."),
        Row(SystemTuning.ServicesKey, TuningEvidence.D, TuningScope.System, TuningDecision.OptIn, true, TuningRestart.Windows,
            "Restore each recorded service's start type and delayed flag."),
        Row(SystemTuning.IntegrityKey, TuningEvidence.F, TuningScope.Security, TuningDecision.OptIn, true, TuningRestart.Windows,
            "Restore the recorded code-integrity DWORD, or delete it when absent, then restart.", TuningAntiCheat.VGate),
        Row(SystemTuning.MpoOffKey, TuningEvidence.N, TuningScope.Display, TuningDecision.OptIn, true, TuningRestart.Windows,
            "Restore the recorded DWM DWORDs, or delete them when absent."),
        Row(SystemTuning.GpuPstateKey, TuningEvidence.F, TuningScope.Gpu, TuningDecision.OptIn, true, TuningRestart.Windows,
            "Restore every recorded GPU adapter DWORD, or delete it when absent."),
        Row(SystemTuning.CpuMitigationsKey, TuningEvidence.C, TuningScope.Security, TuningDecision.OptIn, true, TuningRestart.Windows,
            "Restore both recorded side-channel DWORDs, or delete them when absent, then restart.", TuningAntiCheat.VGate),
        Row(SystemTuning.MemCompressionKey, TuningEvidence.F, TuningScope.Memory, TuningDecision.OptIn, true, TuningRestart.None,
            "Enable Memory Compression again with the vendor command."),
        Row(SystemTuning.VrrKey, TuningEvidence.D, TuningScope.Display, TuningDecision.OptIn, true, TuningRestart.None,
            "Restore the recorded windowed VRR user token, or remove it when absent."),
        Row(SystemTuning.MouseAccelKey, TuningEvidence.D, TuningScope.System, TuningDecision.OptIn, true, TuningRestart.None,
            "Restore the recorded mouse parameters."),
        Row(SystemTuning.BootLatencyKey, TuningEvidence.F, TuningScope.System, TuningDecision.Refuse, false, TuningRestart.Windows,
            "No change is made."),
        Row(SystemTuning.SvcHostSplitKey, TuningEvidence.F, TuningScope.System, TuningDecision.Refuse, false, TuningRestart.Windows,
            "No change is made."),
        Row(NvidiaPart, TuningEvidence.D, TuningScope.Gpu, TuningDecision.OptIn, true, TuningRestart.Session,
            "Restore the recorded clock offset, cap and fan values from the tune record."),
        Row(RadeonPart, TuningEvidence.D, TuningScope.Gpu, TuningDecision.OptIn, true, TuningRestart.Session,
            "Restore the recorded clock and fan values from the tune record."),
        Row(RyzenPart, TuningEvidence.B, TuningScope.Cpu, TuningDecision.OptIn, true, TuningRestart.Windows,
            "Reset the margin to stock and reboot; uninstall the helper if Exo installed it.", TuningAntiCheat.VGate),
        Row("gpu.drs-lowlatency", TuningEvidence.D, TuningScope.Gpu, TuningDecision.Adopt, true, TuningRestart.Session,
            "Restore the recorded NVIDIA profile settings, or remove the Exo values."),
        Row("gpu.dlss-presets", TuningEvidence.M, TuningScope.Gpu, TuningDecision.Adopt, true, TuningRestart.Session,
            "Restore the recorded per-game upscaler settings."),
        Row("gpu.shader-cache", TuningEvidence.D, TuningScope.Gpu, TuningDecision.OptIn, true, TuningRestart.Session,
            "Restore the recorded shader cache size and precompile settings."),
        Row("gpu.undervolt", TuningEvidence.F, TuningScope.Gpu, TuningDecision.OptIn, true, TuningRestart.Windows,
            "Restore the recorded stock voltage/frequency curve and power limit."),
        Row("gpu.npi-import", TuningEvidence.D, TuningScope.Gpu, TuningDecision.OptIn, true, TuningRestart.Session,
            "Restore the exported profile file and the pre-import snapshot."),
        Row("cpu.power-plan", TuningEvidence.D, TuningScope.Cpu, TuningDecision.Adopt, true, TuningRestart.None,
            "Activate the recorded power plan GUID and its previous settings."),
        Row("cpu.msi", TuningEvidence.F, TuningScope.Cpu, TuningDecision.OptIn, true, TuningRestart.Windows,
            "Restore the recorded interrupt mode for that one device."),
        Row("memory.standby-purge", TuningEvidence.F, TuningScope.Memory, TuningDecision.OptIn, false, TuningRestart.None,
            "No change is needed; the standby list refills on its own."),
        Row("network.doh", TuningEvidence.D, TuningScope.Network, TuningDecision.Adopt, true, TuningRestart.None,
            "Restore the recorded DNS servers and encryption flags."),
        Row("network.nic", TuningEvidence.D, TuningScope.Network, TuningDecision.Adopt, true, TuningRestart.Driver,
            "Restore the recorded adapter settings and restart that adapter."),
        Row("network.qos", TuningEvidence.F, TuningScope.Network, TuningDecision.OptIn, true, TuningRestart.None,
            "Remove Exo's policy and restore the recorded NLA state."),
        Row("apps.gamebar-dvr", TuningEvidence.D, TuningScope.Apps, TuningDecision.Adopt, true, TuningRestart.None,
            "Restore the recorded Game Bar and Game Mode values."),
        Row("display.hdr-calibration", TuningEvidence.D, TuningScope.Display, TuningDecision.OptIn, true, TuningRestart.None,
            "Undo the recorded calibration."),
        Row(VbsVmpKey, TuningEvidence.F, TuningScope.Security, TuningDecision.Refuse, false, TuningRestart.Windows,
            "No change is made.", TuningAntiCheat.VGate),
    ];

    private static readonly Dictionary<string, TuningMutation> ById =
        Rows.ToDictionary(row => row.Id, StringComparer.OrdinalIgnoreCase);

    internal static IReadOnlyList<TuningMutation> All => Rows;

    internal static IReadOnlyList<string> Ids => [.. Rows.Select(row => row.Id)];

    internal static TuningMutation? Find(string? id) =>
        id is not null && ById.TryGetValue(id, out var row) ? row : null;

    internal static bool TryGet(string? id, out TuningMutation mutation)
    {
        if (id is not null && ById.TryGetValue(id, out var row))
        {
            mutation = row;
            return true;
        }
        mutation = null!;
        return false;
    }
}
