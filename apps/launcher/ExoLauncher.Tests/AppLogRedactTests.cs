using System.Text.RegularExpressions;

namespace ExoLauncher.Tests;

/// <summary>
/// Ways log redaction can fail (security/attacks/local, attack 5, "unlabeled token"):
/// - a JWT, Discord-style or OAuth token logged with no label reaches app.log;
/// - a SHA-256 hash, a version, a URL or a path that a support log needs is redacted.
/// </summary>
public sealed class AppLogRedactTests
{
    [Theory]
    [InlineData("eyJhbG" + "ciOiJI" + "UzI1Ni" + "J9.eyJ" + "zdWIiO" + "iIxMjM" + "0NTY3O" + "DkwIn0" + ".SflKx" + "wRJSMe" + "KKF2QT" + "4fwpMe" + "Jf36PO" + "k6yJV_" + "adQssw" + "5c")]
    // A synthetic Discord-shaped token, split so secret scanners do not take it for a real one.
    [InlineData("MTA4OTk2NTYyMDM0MDM0MDAzMg" + ".GxYz12." + "abcdefGHIJKLmnopQRSTuvwxYZ0123456789ab")]
    [InlineData("BQDa8xK2fPq7Lm3NzR9vT1wY5uH6jE0cG4iO2sA8dF3kL7pM9nB1vC5xZ6qW")]
    public void UnlabeledTokensAreRedacted(string token)
    {
        var line = AppLog.Redact("reply carried " + token + " then closed");
        Assert.DoesNotContain(token, line);
        Assert.Contains("reply carried [redacted] then closed", line);
    }

    [Theory]
    [InlineData("login key=A1b2C3" + "d4E5f6 done", "A1b2C3" + "d4E5f6")]
    [InlineData("request key: s3cr3t-value", "s3cr3t-value")]
    public void ABareKeyAssignmentIsRedacted(string line, string secret)
    {
        var redacted = AppLog.Redact(line);

        Assert.DoesNotContain(secret, redacted);
        Assert.Contains("[redacted]", redacted);
    }

    [Fact]
    public void EverySensitiveFieldStillMatchesThroughPunctuationAndMixedCase()
    {
        string[] secrets =
        [
            "token", "accessToken", "access_token", "access-token", "refreshToken", "refresh_token", "refresh-token",
            "password", "passwd", "secret", "client_secret", "authorization", "apiKey", "api-key", "api_key", "session",
            "steamLoginSecure", "steam_login_secure", "steam-login_secure", "steam_login-secure",
            "recoveryCode", "recovery code", "recovery-code", "recovery_code",
        ];
        string[] ids = ["userId", "account-id", "steam_id", "friend-id", "friendIds", "claimedId", "external_id", "storeId", "store_native-id"];
        foreach (var prefix in new[] { "", "Riot: ", "next(", "url?x=1&", "🎮 ", "1…" })
        foreach (var space in new[] { "", " ", "\t", "\r\n", "\u00a0" })
        foreach (var label in secrets.Concat(ids).Concat(["refresh", "key"]))
        {
            var key = space.Length == 0 ? label : label.ToUpperInvariant();
            foreach (var delimiter in new[] { ":", "=" })
                Assert.DoesNotContain("sentinel", AppLog.Redact(prefix + key + space + delimiter + space + "sentinel retained"));
            if (secrets.Contains(label))
                foreach (var quote in new[] { "\"", "'" })
                    Assert.DoesNotContain("sentinel", AppLog.Redact(prefix + quote + key + quote + space + ":" + space + quote + "value sentinel" + quote));
        }
        Assert.DoesNotContain("sentinel", AppLog.Redact("KEY=sentinel"));
        Assert.Equal("RuneHostSession: listening", AppLog.Redact("RuneHostSession: listening"));
        Assert.Equal("monkey=value", AppLog.Redact("monkey=value"));
    }

    [Fact]
    public void QuotedCredentialsCannotEscapeByAddingSpacesEscapesOrCuttingTheClosingQuote()
    {
        foreach (var key in new[] { "token", "refresh", "KEY", "access-token", "password", "apiKey", "client_secret",
                                  "user_id", "externalId", "store-native-id", "friendIDs", "steam-login-secure" })
        foreach (var quote in new[] { "\"", "'" })
        foreach (var labelQuote in new[] { "", quote })
        foreach (var delimiter in new[] { " : ", "=" })
        foreach (var ending in new[] { quote + " tail", "", "\\", "\\" + quote })
        {
            var field = labelQuote + key + labelQuote + delimiter;
            var value = quote + "before\\\\" + "\\" + quote + " value sentinelsecret" + ending;
            var message = "reply " + field + value;
            var result = AppLog.Redact(message);
            Assert.DoesNotContain("sentinelsecret", result);
            Assert.DoesNotContain("before", result);
            Assert.Contains("[redacted]", result);
            if (ending.EndsWith(" tail", StringComparison.Ordinal)) Assert.EndsWith(" tail", result);
        }
    }

    [Fact]
    public void TruncationAtEitherLogLimitCannotPublishPartOfAQuotedSecret()
    {
        foreach (var bound in new[] { 32768, AppLog.MaxRedactInput })
        foreach (var tail in new[] { " ", "\\", "\\\"", "\\\n", "\r\n", "\\\\" })
        {
            var field = "\"access_token\": \"sentinelsecret" + tail;
            var message = new string('.', bound - field.Length) + field + "still secret\" end";
            var result = bound == 32768 ? AppLog.FormatLine("WARN", message) : AppLog.Redact(message);
            Assert.DoesNotContain("sentinelsecret", result);
            Assert.DoesNotContain("still secret", result);
            Assert.Contains("[redacted]", result);
        }
    }

    [Fact]
    public void QuotedIdentityAndCredentialFieldsRedactSimpleValuesAndPreserveUnrelatedText()
    {
        foreach (var label in new[] { "key", "refresh", "api-key", "accountID", "friend_ids", "external_id", "steam-id" })
        foreach (var quote in new[] { "\"", "'" })
        foreach (var separator in new[] { ": ", " = " })
        {
            var message = "reply " + quote + label + quote + separator + "sentinelsecret more";
            Assert.Equal("reply " + label + "=[redacted] more", AppLog.Redact(message));
        }
        Assert.Equal("flags \"monkey\": \"value\" \"steam\": 1", AppLog.Redact("flags \"monkey\": \"value\" \"steam\": 1"));
        Assert.Equal("Authorization=[redacted] [redacted]", AppLog.Redact("Authorization: Bearer sentinelsecret"));
    }

    [Fact]
    public void AdjacentFieldsAndQuotedPrefixesNeverExposeTheRemainingSecret()
    {
        foreach (var first in new[] { "\"token\"", "\"user_id\"", "\"key\"", "\"secret\"" })
        foreach (var second in new[] { "\"refresh\"", "\"token\"", "\"accountId\"", "\"authorization\"" })
        foreach (var gap in new[] { ",", ", ", ",\n", ",\t" })
        {
            var message = "{" + first + ":\"first secret\"" + gap + second + ":\"second sentinelsecret\"}";
            var result = AppLog.Redact(message);
            Assert.DoesNotContain("first secret", result);
            Assert.DoesNotContain("second", result);
            Assert.DoesNotContain("sentinelsecret", result);
        }
        foreach (var label in new[] { "user_id", "access_token", "api-key" })
        foreach (var value in new[] { "\"\"sentinelsecret", "''sentinelsecret", "\"start\"sentinelsecret" })
            Assert.DoesNotContain("sentinelsecret", AppLog.Redact(label + "=" + value));
    }

    [Fact]
    public void AQuotedBearerDoesNotConsumeTheNextFieldsOpeningQuote()
    {
        foreach (var label in new[] { "authorization", "token", "userId", "refresh_token" })
        foreach (var delimiter in new[] { "=", ": " })
        foreach (var gap in new[] { " ", ", ", "\r\n", "\t" })
        {
            var line = $"{label}{delimiter}\"Bearer example\"{gap}password=\"second sentinelsecret\" end";
            Assert.DoesNotContain("sentinelsecret", AppLog.Redact(line));
            Assert.EndsWith(" end", AppLog.Redact(line));
        }
    }

    [Fact]
    public void AuthorizationSchemesCannotHideTheCredentialAfterTheFirstSpace()
    {
        foreach (var header in new[] { "Authorization", "Proxy-Authorization", "\"authorization\"", "'authorization'" })
        foreach (var scheme in new[] { "Basic", "token", "BEARER" })
        foreach (var gap in new[] { " ", "\t", "   " })
        {
            var text = header + ": " + scheme + gap + "sentinelsecret== done";
            var cleaned = AppLog.Redact(text);
            Assert.DoesNotContain("sentinelsecret", cleaned);
            Assert.EndsWith(" done", cleaned);
            Assert.Contains("[redacted]", cleaned);
        }
        Assert.Equal("Basic settings token search", AppLog.Redact("Basic settings token search"));
    }

    [Fact]
    public void AllAssignmentSeparatorCombinationsArePrivateInLogsAndReports()
    {
        string[] variants = ["", "_", "-"];
        var labels = new HashSet<string>(StringComparer.Ordinal)
        {
            "token", "refresh", "password", "passwd", "secret", "authorization", "session", "key", "recovery code",
        };
        foreach (var a in variants)
        {
            foreach (var (first, last) in new[] { ("access", "token"), ("refresh", "token"), ("api", "key"), ("client", "secret"), ("recovery", "code") })
                labels.Add(first + a + last);
            foreach (var user in new[] { "user", "account", "steam", "friend", "claimed", "external", "store" })
                labels.Add(user + a + "id");
            labels.Add("friend" + a + "ids");
            foreach (var b in variants)
            {
                labels.Add("store" + a + "native" + b + "id");
                labels.Add("steam" + a + "login" + b + "secure");
            }
        }
        Assert.Equal(66, labels.Count);
        foreach (var label in labels)
        foreach (var quote in new[] { "", "'", "\"" })
        foreach (var delimiter in new[] { "\u0085:\u2028", "\t=", " \u2007=\n" })
        {
            var line = $"example {quote}{label.ToUpperInvariant()}{quote}{delimiter}\"value sentinelsecret\"";
            Assert.DoesNotContain("sentinelsecret", AppLog.Redact(line));
            Assert.DoesNotContain("sentinelsecret", AppLog.RedactComplete(line));
            Assert.DoesNotContain("sentinelsecret", AppLog.FormatLine("WARN", line));
        }
    }

    [Fact]
    public void EveryInvariantRegexAliasForAnAsciiLabelLetterPassesTheLogScreen()
    {
        var letters = new string(Enumerable.Range(0, char.MaxValue + 1).Select(i => (char)i).ToArray());
        var names = Enumerable.Range('a', 26).Select(c => $"({(char)c})");
        var aliases = new Regex(string.Join('|', names),
            RegexOptions.IgnoreCase | RegexOptions.CultureInvariant |
            RegexOptions.NonBacktracking, TimeSpan.FromSeconds(2));
        foreach (Match match in aliases.Matches(letters))
        {
            var group = Enumerable.Range(1, 26).Single(i => match.Groups[i].Success);
            Assert.Equal((char)('a' + group - 1), char.ToLowerInvariant(letters[match.Index]));
        }
    }

    [Fact]
    public void UnlabelledCredentialsAreCheckedAtTheirMinimumLengths()
    {
        var dotted = new string('a', 16) + "." + new string('_', 6) + "." + new string('0', 16);
        var opaque = new string('x', 38) + "9A";
        foreach (var prefix in new[] { "", " ", "a: ", "🪐", new string('a', 97) + "/" })
        foreach (var suffix in new[] { "", " ", "; next", "\n" })
        foreach (var token in new[] { dotted, opaque, opaque + "=", opaque + "==", opaque.Replace('x', '+')[..37] + "a9Z" })
        {
            Assert.Equal(prefix + "[redacted]" + suffix, AppLog.Redact(prefix + token + suffix));
            Assert.Equal(prefix + "[redacted]" + suffix, AppLog.RedactComplete(prefix + token + suffix));
        }
        Assert.Equal(dotted[1..], AppLog.Redact(dotted[1..]));
        Assert.Equal(opaque[1..], AppLog.Redact(opaque[1..]));
        Assert.Equal("[redacted-email]", AppLog.Redact("a@b.co"));
    }

    [Fact]
    public void RoutineLogMessagesDoNotAllocateReplacementCallbacks()
    {
        string[] messages =
        [
            "Exo Launcher 0.1.0 services initialized; adapters will load on first use.",
            "RuneHostSession: listening on local transport (spawnUi=True)",
            "Cover warm queued for 214 titles. intent=library deferred=true",
            "Deferred store observers ready.",
        ];
        foreach (var message in messages) Assert.Equal(message, AppLog.Redact(message));
        var before = GC.GetAllocatedBytesForCurrentThread();
        for (var i = 0; i < 128; i++)
            foreach (var message in messages) _ = AppLog.Redact(message);
        var bytes = GC.GetAllocatedBytesForCurrentThread() - before;
        Assert.True(bytes < 4 * 1024, $"Redacting ordinary messages allocated {bytes} bytes");
    }

    [Theory]
    [InlineData("sha256 9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08 matched")]
    [InlineData("Downloaded https://github.com/UhhErix/ExoLauncher/releases/download/v3.5.0/ExoLauncher-Setup.exe")]
    [InlineData(@"Scanned C:\Program Files (x86)\Steam\steamapps\common\Counter-Strike Global Offensive\game\bin\win64")]
    [InlineData("Spotify 1.3.5.3058, Chrome/151.0.7922.138, nvngx_dlss.dll 310.9.16.0")]
    [InlineData("dlss-swapper-downloads.beeradmoore.com answered 200")]
    public void SupportDetailStaysReadable(string line) => Assert.Equal(line, AppLog.Redact(line));
}
