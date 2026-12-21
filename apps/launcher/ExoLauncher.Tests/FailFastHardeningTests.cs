using System.Text.RegularExpressions;

namespace ExoLauncher.Tests;

public sealed class FailFastHardeningTests
{


    [Fact]
    public void CrashBreadcrumbScrubsPersonalDataToSingleLineAndFeedsPipelineWithoutThrowing()
    {
        var previousLog = CrashBreadcrumb.LogWriter;
        var previousReport = CrashBreadcrumb.ReportRecorder;
        var logs = new List<string>();
        var reports = new List<Exception>();
        try
        {
            CrashBreadcrumb.LogWriter = line => logs.Add(line);
            CrashBreadcrumb.ReportRecorder = (ex, _) => reports.Add(ex);

            var secretEx = new InvalidOperationException(
                "Failed reading C:\\Users\\Alice\\secret.txt\nwith Bearer eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.abc123def456 for alice@example.com on https://private.example.com/tok?k=1");
            var formatted = CrashBreadcrumb.FormatLine(
                "ui-callback",
                secretEx,
                threadId: 7);

            Assert.DoesNotContain('\n', formatted);
            Assert.DoesNotContain('\r', formatted);
            Assert.DoesNotContain("Alice", formatted, StringComparison.OrdinalIgnoreCase);
            Assert.DoesNotContain("alice@example.com", formatted, StringComparison.OrdinalIgnoreCase);
            Assert.DoesNotContain("eyJhbGciOiJIUzI1NiJ9", formatted, StringComparison.Ordinal);
            Assert.DoesNotContain("private.example.com", formatted, StringComparison.OrdinalIgnoreCase);
            Assert.Contains("source=ui-callback", formatted, StringComparison.Ordinal);
            Assert.Contains("type=InvalidOperationException", formatted, StringComparison.Ordinal);
            Assert.True(formatted.Length <= 512);

            CrashBreadcrumb.Record("ui-callback", secretEx);
            Assert.Single(logs);
            Assert.Single(reports);
            Assert.Same(secretEx, reports[0]);

            var nativeLine = CrashBreadcrumb.FormatNativeLine(
                0xC0000005,
                @"C:\Users\Alice\AppData\Local\ExoLauncher\app\exo_apm.dll",
                0x1A2B,
                42);
            Assert.DoesNotContain("Alice", nativeLine, StringComparison.OrdinalIgnoreCase);
            Assert.DoesNotContain("AppData", nativeLine, StringComparison.OrdinalIgnoreCase);
            Assert.Contains("code=0xC0000005", nativeLine, StringComparison.Ordinal);
            Assert.Contains("mod=?", nativeLine, StringComparison.Ordinal);
            Assert.Contains("off=0x1A2B", nativeLine, StringComparison.Ordinal);

            CrashBreadcrumb.LogWriter = _ => throw new IOException("disk full");
            CrashBreadcrumb.ReportRecorder = (_, _) => throw new UnauthorizedAccessException("denied");
            CrashBreadcrumb.Record("ui-callback", secretEx);
        }
        finally
        {
            CrashBreadcrumb.LogWriter = previousLog;
            CrashBreadcrumb.ReportRecorder = previousReport;
        }
    }

    [Fact]
    public void EveryUnmanagedCallersOnlyMethodHasTopLevelTryCatch()
    {
        var unguarded = new List<string>();
        foreach (var rootName in new[] { "ExoLauncher" })
        {
            var root = Repo.PathOf(rootName);
            foreach (var file in Directory.EnumerateFiles(root, "*.cs", SearchOption.AllDirectories))
            {
                var rel = Path.GetRelativePath(root, file).Replace('\\', '/');
                if (rel.StartsWith("obj/", StringComparison.Ordinal) || rel.StartsWith("bin/", StringComparison.Ordinal))
                    continue;
                var text = File.ReadAllText(file);
                foreach (Match match in Regex.Matches(text, @"\[UnmanagedCallersOnly[^\]]*\]"))
                {
                    var brace = text.IndexOf('{', match.Index + match.Length);
                    if (brace < 0)
                    {
                        unguarded.Add($"{rootName}/{rel}: missing method body");
                        continue;
                    }
                    var afterBrace = text[(brace + 1)..].TrimStart();
                    if (!afterBrace.StartsWith("try", StringComparison.Ordinal))
                        unguarded.Add($"{rootName}/{rel}: UnmanagedCallersOnly method must open with try/catch");
                }
            }
        }

        Assert.Empty(unguarded);
    }

}
