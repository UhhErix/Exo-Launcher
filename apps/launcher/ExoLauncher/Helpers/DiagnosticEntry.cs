using System.Text;
using System.Text.RegularExpressions;

namespace ExoLauncher.Helpers;

internal static class DiagnosticEntry
{
    private const string Extensions = @"\.(?:json|txt|log|ini|cfg|xml|sav|dat|db|exe|dll|lnk|url|vdf|acf|manifest|png|jpg|mp4|zip)\b";
    private const string Tlds = "com|net|org|io|gg|dev|app|tv|co|uk|de|fr|us|ca|eu|cloud|info|me|ai|xyz|local|lan|internal|home";
    private static Regex Pattern(string pattern) => new(pattern, RegexOptions.CultureInvariant, TimeSpan.FromMilliseconds(250));
    private static readonly Regex Dump = Pattern(
        @"\A(?>[ \t]*)(?:.*?: )??(?:---> )?(?:\(Inner Exception #[0-9]+\) )?" +
        @"(?<type>(?:[A-Za-z_][A-Za-z0-9_`+]*\.)+(?:[A-Za-z_][A-Za-z0-9_`+]*)?(?:Exception|Error))" +
        @"(?<hr> \(0x[0-9A-Fa-f]{8}\))?: ");
    private static readonly Regex Head = Pattern(@"\A\[[0-9T:.\-]+Z\] [A-Z]+ ");
    private static readonly Regex Stack = Pattern(@"\A\s+at ([^( \t]+)");
    private static readonly Regex Path = Pattern(@"(?:%[A-Za-z_0-9]+%\\|<user>\\|[A-Za-z]:[\\/]|\\\\|(?<!\w)/(?:home|Users|root)/|Saved Games\\|(?<![\w.])[\w.-]+\\)(?:[^""'\r\n|\t ]|'(?<=\w')(?=\w)| (?![A-Za-z_][A-Za-z0-9_]*=))*");
    private static readonly Regex File = Pattern(@"(?i)(?<![\w.-])[\w.-]+" + Extensions);
    private static readonly Regex Identifier = Pattern(@"\A[A-Za-z_][A-Za-z0-9_.`+]{0,120}\z");
    private static readonly Regex Digits = Pattern(@"[0-9]{5}");
    private static readonly Regex Host = Pattern(@"(?i)(?<![\w.-])(?:[a-z0-9_-]+(?:\.[a-z0-9_-]+)*:[0-9]{1,5}\b|(?:[a-z0-9_-]+\.)+(?:" + Tlds + @")\b|(?:DESKTOP|LAPTOP)-[A-Z0-9]{4,}\b)");
    private static readonly Regex V6 = Pattern(@"(?i)\[[0-9a-f:.]+(?:%\w+)?\](?::[0-9]{1,5})?|(?<![\w:])(?:[0-9a-f]{0,4}:){2,}[0-9a-f:.]*(?:%\w+)?");
    private static readonly Regex Hash = Pattern(@"(?i)\b[a-f0-9]{32}\b");
    private static readonly Regex OldMessage = Pattern(@"(?:^|\s)msg=.*$");

    internal static string StripDump(string entry)
    {
        var result = new List<string>();
        var inDump = false;
        foreach (var line in entry.Split('\n'))
        {
            var header = Head.Match(line);
            if (header.Success) inDump = false;
            if (inDump || Stack.IsMatch(line)) continue;
            var dump = line.Contains("Exception", StringComparison.Ordinal) || line.Contains("Error", StringComparison.Ordinal)
                ? Dump.Match(line[header.Length..]) : Match.Empty;
            if (dump.Success)
            {
                var type = dump.Groups["type"];
                result.Add(line[..(header.Length + type.Index)] + CrashFields.TypeName(type.Value) + dump.Groups["hr"].Value);
                inDump = true;
            }
            else result.Add(OldMessage.Replace(line, ""));
        }
        return string.Join('\n', result);
    }

    internal static string WithoutSecrets(string text)
    {
        var head = Head.Match(text).Value;
        var body = text[head.Length..];
        body = Quotes(body);
        body = Path.Replace(body, "<path>");
        body = File.Replace(body, "<path>");
        body = Hash.Replace(body, "<id>");
        body = V6.Replace(body, m => m.Value.Contains(':') ? "<address>" : m.Value);
        body = Host.Replace(body, m => !m.Value.Contains(':') && m.Value.Contains('.') &&
            m.Value.Split('.').All(label => char.IsAsciiLetterUpper(label[0])) ? m.Value : "<host>");
        return head + body;
    }

    private static string Quotes(string text)
    {
        var output = new StringBuilder();
        for (var i = 0; i < text.Length; i++)
        {
            var quote = text[i];
            if (quote is not ('\'' or '"') || Apostrophe(text, i))
            {
                output.Append(quote);
                continue;
            }
            var end = i + 1;
            while (end < text.Length && (text[end] != quote || Apostrophe(text, end))) end++;
            if (end == text.Length) return output.Append("<value>").ToString();
            var value = text[(i + 1)..end];
            if (Identifier.IsMatch(value) && !File.IsMatch(value) && !Digits.IsMatch(value))
                output.Append(quote).Append(value).Append(quote);
            else output.Append("<value>");
            i = end;
        }
        return output.ToString();
    }

    private static bool Apostrophe(string text, int i) => text[i] == '\'' && i > 0 && i + 1 < text.Length &&
        char.IsLetterOrDigit(text[i - 1]) && char.IsLetterOrDigit(text[i + 1]);
}
