using System.Diagnostics;
using System.Globalization;
using System.Net;
using System.Net.Http;
using System.Net.Sockets;
using ExoLauncher.Services;
using ExoLauncher.Services.DiscordClient;

namespace ExoLauncher.Tests;

public sealed class HistoricalBugHostIpcPropertyTests
{
    [Fact(DisplayName = "Prop [2b30e265/243c3d68] AppLog.Redact scrubs tokens, secrets, emails in linear time and preserves SHA-256 hex")]
    public void AppLogRedactLinearAndSecretFreeProperty()
    {
        PropTest.ForAll(
            new PropertySpec(
                "2b30e265 (#251) / 243c3d68 (#232)",
                "Host/AppLog",
                "Catastrophic regex backtracking & leaked tokens/emails in logs",
                "AppLog.Redact strips Bearer tokens, JWTs, secret assignments, and emails across arbitrary log lines, preserves 64-char lowercase SHA-256 hashes, and runs in bounded linear time"),
            trials: 800,
            seed: 0x484F_5301UL,
            gen: rng => (
                JwtPartA: "eyJhbGciOiJIUzI1NiJ9" + rng.NextInt(9999).ToString(CultureInfo.InvariantCulture),
                JwtPartB: "cGF5bG9hZA" + rng.NextInt(9999).ToString(CultureInfo.InvariantCulture),
                JwtPartC: "c2lnbmF0dXJlMTIzNDU2Nzg" + rng.NextInt(9999).ToString(CultureInfo.InvariantCulture),
                Email: $"player{rng.NextInt(9999)}@domain{rng.NextInt(99)}.com",
                Secret: $"S3cr3tVal_{rng.NextUInt32():X8}",
                Sha256: $"{rng.NextUInt64():x16}{rng.NextUInt64():x16}{rng.NextUInt64():x16}{rng.NextUInt64():x16}"),
            shrink: PropShrink.None,
            check: c =>
            {
                var jwt = $"{c.JwtPartA}.{c.JwtPartB}.{c.JwtPartC}";
                var line = $"auth: Bearer {c.Secret} token={c.Secret} mail={c.Email} jwt={jwt} sha256={c.Sha256}";
                var sw = Stopwatch.StartNew();
                var redacted = AppLog.Redact(line);
                sw.Stop();
                if (sw.ElapsedMilliseconds > 500) return $"AppLog.Redact took {sw.ElapsedMilliseconds}ms";
                if (redacted.Contains(c.Secret, StringComparison.Ordinal)) return "secret value leaked";
                if (redacted.Contains(c.Email, StringComparison.OrdinalIgnoreCase)) return "email leaked";
                if (redacted.Contains(jwt, StringComparison.Ordinal)) return "JWT leaked";
                if (!redacted.Contains(c.Sha256, StringComparison.Ordinal)) return "lowercase SHA-256 was over-redacted";
                return null;
            });

        var adversarial = new string('a', 60_000) + " token=" + new string('X', 2000) + " " + string.Concat(Enumerable.Repeat("authorization: ", 500));
        var swAdv = Stopwatch.StartNew();
        var res = AppLog.Redact(adversarial);
        swAdv.Stop();
        Assert.True(swAdv.ElapsedMilliseconds < 1500, $"Backtracking regression: took {swAdv.ElapsedMilliseconds}ms");
        Assert.DoesNotContain(new string('X', 2000), res, StringComparison.Ordinal);
    }

    [Fact(DisplayName = "Prop [2b30e265/3dd0992a] CrashReport.Build & FitExcerpt cap length, keep Error header, and scrub PII")]
    public void CrashReportScrubAndExcerptProperty()
    {
        PropTest.ForAll(
            new PropertySpec(
                "2b30e265 (#251) / 3dd0992a (#138)",
                "Host/CrashReport",
                "Over-length crash reports, dropped Error header on truncation, and PII leakage",
                "CrashReport.Build always outputs Excerpt.Length <= MaxExcerpt, scrubs username/profile/machine/email/URL/Windows paths, and FitExcerpt preserves the Error (...) header when truncating"),
            trials: 400,
            seed: 0x484F_5302UL,
            gen: rng => (
                User: $"User{rng.NextInt(99999)}",
                Machine: $"DESKTOP-{rng.NextInt(99999)}",
                ErrorName: rng.Choose<string>(["InvalidOperationException", "IOException", "ArgumentException"]),
                PaddingLines: rng.RangeInt(5, 80)),
            shrink: PropShrink.None,
            check: c =>
            {
                var profile = $@"C:\Users\{c.User}";
                var logLines = new List<string>
                {
                    "Exo Launcher 4.0.0",
                    $"Error ({c.ErrorName}): failed opening {profile}\\AppData\\file.dat on {c.Machine} for {c.User}@example.org https://secret.example.com/p?k=1",
                };
                for (var i = 0; i < c.PaddingLines; i++)
                {
                    logLines.Add($"[2026-11-29T10:00:{i % 60:00}Z] INFO event {i} payload " + new string('z', 140));
                }
                var report = string.Join('\n', logLines);
                var payload = CrashReport.Build(c.ErrorName, report, "4.0.0", "10.0.26100", c.User, profile, c.Machine);
                if (payload.Excerpt.Length > CrashReport.MaxExcerpt)
                {
                    return $"excerpt len {payload.Excerpt.Length} > {CrashReport.MaxExcerpt}";
                }
                if (payload.Excerpt.Contains(c.User, StringComparison.OrdinalIgnoreCase)) return "username leaked";
                if (payload.Excerpt.Contains(c.Machine, StringComparison.OrdinalIgnoreCase)) return "machine name leaked";
                if (payload.Excerpt.Contains("secret.example.com", StringComparison.OrdinalIgnoreCase)) return "URL host leaked";
                if (!payload.Excerpt.Contains("Error (", StringComparison.Ordinal) && !payload.Excerpt.Contains("Error:", StringComparison.Ordinal))
                {
                    return "Error header was lost during FitExcerpt truncation";
                }
                return null;
            });
    }

    [Fact(DisplayName = "Prop [4393619c/35faa81e/41e9f6fd] FailureReportRules excludes expected notices/exceptions and strips URL secrets")]
    public void FailureReportRulesAndSafeUpdateUrlProperty()
    {
        PropTest.ForAll(
            new PropertySpec(
                "4393619c (#142) / 35faa81e (#243) / 41e9f6fd (#214)",
                "Host/FailureReportRules",
                "Expected guard notices filed as crash bugs & updater query-token leakage",
                "SafeUpdateUrl never contains userinfo (@), query (?), or fragment (#); expected guard notices and UserFacingException never trigger crash reports; CaptureGpuUnavailableExitCode is never a crash"),
            trials: 1500,
            seed: 0x484F_5303UL,
            gen: rng => (
                Host: rng.Choose<string>(["updates.getexo.app", "github.com", "cdn.example.org"]),
                PathSeg: $"v4/{rng.NextInt(999)}/file.pack",
                UserInfo: $"u{rng.NextInt(999)}:p{rng.NextInt(999)}",
                QuerySecret: $"token=SECRET_{rng.NextUInt32():X8}",
                Fragment: $"frag_{rng.NextInt(999)}",
                AppName: $"Game{rng.NextInt(999)}"),
            shrink: PropShrink.None,
            check: c =>
            {
                var url = $"https://{c.UserInfo}@{c.Host}/{c.PathSeg}?{c.QuerySecret}#{c.Fragment}";
                var safe = FailureReportRules.SafeUpdateUrl(url);
                if (safe is null) return $"SafeUpdateUrl returned null for {url}";
                if (safe.Contains('@') || safe.Contains('?') || safe.Contains('#')) return $"SafeUpdateUrl leaked delimiter: {safe}";
                if (safe.Contains(c.QuerySecret, StringComparison.Ordinal) || safe.Contains(c.UserInfo, StringComparison.Ordinal))
                {
                    return $"SafeUpdateUrl leaked secret: {safe}";
                }
                var reason = FailureReportRules.UpdateDownloadReason(
                    new HttpRequestException("fail", null, HttpStatusCode.NotFound),
                    new Uri(url));
                if (reason.Contains(c.QuerySecret, StringComparison.Ordinal) || reason.Contains(c.UserInfo, StringComparison.Ordinal))
                {
                    return $"UpdateDownloadReason leaked secret: {reason}";
                }
                if (!FailureReportRules.IsExpectedUserNotice($"Close {c.AppName} first.")) return "missed Close X first notice";
                if (!FailureReportRules.IsExpectedUserNotice($"A {c.AppName} is running, so the update waits")) return "missed update waits notice";
                if (FailureReportRules.IsCaptureCrash(FailureReportRules.CaptureGpuUnavailableExitCode, false)) return "GPU unavailable code counted as crash";
                if (FailureReportRules.IsCaptureCrash(1, stoppedByExo: true)) return "stoppedByExo counted as crash";
                if (FailureReportRules.IsHostCallBug(new UserFacingException("expected"))) return "UserFacingException counted as host bug";
                if (FailureReportRules.IsHostCallBug(new InvalidOperationException("expected"))) return "InvalidOperationException counted as host bug";
                if (FailureReportRules.IsHostCallBug(new OperationCanceledException())) return "OperationCanceledException counted as host bug";
                if (FailureReportRules.IsHostCallBug(new SocketException())) return "SocketException counted as host bug";
                return null;
            });
    }

    [Fact(DisplayName = "Prop [dc328fb0] RuneHostSession.TryParse never throws on malformed args or throwing env/FS probes")]
    public void RuneHostSessionTryParseNeverThrowsProperty()
    {
        PropTest.ForAll(
            new PropertySpec(
                "dc328fb0 (#238)",
                "Host/IPC/RuneHostSession",
                "Unhandled ArgumentException crash (Event 1026) on malformed CLI args or env vars",
                "RuneHostSession.TryParse never throws on arbitrary/dangling/control-char args or failing env/file callbacks, and rejects any unsafe --host-pipe name"),
            trials: 1500,
            seed: 0x484F_5304UL,
            gen: rng =>
            {
                var n = rng.RangeInt(0, 8);
                var args = new string[n];
                for (var i = 0; i < n; i++)
                {
                    args[i] = rng.NextInt(5) switch
                    {
                        0 => "--host-pipe",
                        1 => "--host-pipe=" + rng.AdversarialString(40),
                        2 => "--ui=" + rng.AdversarialString(20),
                        3 => "--rune-ui-path=" + rng.AdversarialString(40),
                        _ => rng.AdversarialString(32),
                    };
                }
                return (Args: args, ThrowEnv: rng.NextBool(), AllowClassic: rng.NextBool());
            },
            shrink: c => PropShrink.ArrayShrink(c.Args).Select(a => (a, c.ThrowEnv, c.AllowClassic)),
            edgeCases:
            [
                (["--host-pipe"], false, true),
                (["--host-pipe=../evil/pipe"], false, false),
                (["--host-pipe=bad pipe with spaces"], false, true),
                (["--host-pipe=" + new string('a', 200)], false, false),
                (["--ui", "--rune-ui-path"], true, true),
            ],
            format: c => $"[{string.Join(", ", c.Args.Select(a => $"\"{a}\""))}] throwEnv={c.ThrowEnv}",
            check: c =>
            {
                var opts = RuneHostSession.TryParse(
                    c.Args,
                    readEnv: c.ThrowEnv ? _ => throw new InvalidOperationException("env fail") : _ => null,
                    fileExists: c.ThrowEnv ? _ => throw new IOException("fs fail") : _ => false,
                    onWarning: _ => { },
                    allowClassic: c.AllowClassic);

                if (opts is not null && !opts.SpawnUi)
                {
                    if (!RuneHostSession.IsSafePipeName(opts.PipeName) || opts.PipeName.Length > 120 || opts.PipeName.Contains('\\') || opts.PipeName.Contains('/') || opts.PipeName.Any(char.IsWhiteSpace) || opts.PipeName.Any(char.IsControl))
                    {
                        return $"unsafe explicit pipe name accepted: {opts.PipeName}";
                    }
                }
                return null;
            });
    }

    [Fact(DisplayName = "Prop [dc328fb0] ExoWireFrameHeader & ExoWireHello round-trip and reject corrupt/oversized frames")]
    public void ExoWireCodecHeaderAndHelloProperty()
    {
        PropTest.ForAll(
            new PropertySpec(
                "dc328fb0 (#184)",
                "IPC/ExoWireCodec",
                "Binary wire framing header corruption & oversized payload acceptance",
                "Valid ExoWireFrameHeader round-trips losslessly; payloadLen > MaxFrameBytes, bad magic/version/kind, and arbitrary truncated buffers are always rejected without throwing"),
            trials: 2000,
            seed: 0x484F_5305UL,
            gen: rng => (
                Kind: (byte)rng.RangeInt(0, 10),
                MethodId: (ushort)rng.NextInt(65536),
                ReqId: rng.NextUInt64(),
                PayloadLen: rng.NextInt(5) == 0
                    ? ExoWireCodec.MaxFrameBytes + 1u + (rng.NextUInt32() % 1_000_000u)
                    : rng.NextUInt32() % (ExoWireCodec.MaxFrameBytes + 1u),
                Fuzz: rng.Bytes(48)),
            shrink: PropShrink.None,
            check: c =>
            {
                Span<byte> buf = stackalloc byte[ExoWireCodec.HeaderLen];
                var hdr = new ExoWireFrameHeader(ExoWireCodec.WireVersion, (ExoWireFrameKind)c.Kind, c.MethodId, c.ReqId, c.PayloadLen);
                hdr.WriteTo(buf);
                var ok = ExoWireFrameHeader.TryRead(buf, out var parsed);
                var shouldSucceed = c.Kind is >= 1 and <= 7 && c.PayloadLen <= ExoWireCodec.MaxFrameBytes;
                if (ok != shouldSucceed)
                {
                    return $"TryRead={ok}, expected {shouldSucceed} for kind={c.Kind}, len={c.PayloadLen}";
                }
                if (ok && (parsed.Kind != hdr.Kind || parsed.MethodId != hdr.MethodId || parsed.ReqId != hdr.ReqId || parsed.PayloadLen != hdr.PayloadLen))
                {
                    return "header round-trip field mismatch";
                }
                _ = ExoWireFrameHeader.TryRead(c.Fuzz, out _);
                var helloOk = ExoWireHello.TryRead(c.Fuzz, out _);
                if (helloOk && c.Fuzz.Length != ExoWireCodec.HelloPayloadLen)
                {
                    return $"ExoWireHello accepted wrong length {c.Fuzz.Length}";
                }
                return null;
            });
    }

    [Fact(DisplayName = "Prop [3dd0992a] DiscordRest.IsId accepts only 1..20 ASCII digits and rejects injection payloads")]
    public void DiscordSnowflakeValidationProperty()
    {
        PropTest.ForAll(
            new PropertySpec(
                "3dd0992a (#138)",
                "IPC/DiscordRest",
                "HostCallFailed discord.members on invalid/non-snowflake IDs interpolated into REST URLs",
                "DiscordRest.IsId returns true iff input has length 1..20 and consists solely of ASCII digits '0'-'9'"),
            trials: 2000,
            seed: 0x484F_5306UL,
            gen: rng => rng.NextInt(3) switch
            {
                0 => rng.NextUInt64().ToString(CultureInfo.InvariantCulture),
                1 => new string('9', rng.RangeInt(21, 35)),
                _ => rng.AdversarialString(28),
            },
            shrink: PropShrink.String,
            edgeCases:
            [
                "",
                " ",
                "0",
                "123456789012345678",
                "12345678901234567890",
                "123456789012345678901",
                "123456789012345678/../../me",
                "12345?foo=bar",
                "-123456789012345678",
                "١٢٣٤٥٦٧٨٩٠",
            ],
            check: id =>
            {
                var expected = id.Length is > 0 and <= 20 && id.All(ch => ch is >= '0' and <= '9');
                var actual = DiscordRest.IsId(id);
                return actual == expected
                    ? null
                    : $"DiscordRest.IsId(\"{id}\")={actual}, expected {expected}";
            });
    }
}
