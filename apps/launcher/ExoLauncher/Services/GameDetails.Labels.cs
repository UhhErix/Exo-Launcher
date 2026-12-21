using System.Text.RegularExpressions;

namespace ExoLauncher.Services;

internal static partial class GameDetailsParsers
{
    private static readonly HashSet<string> GenreAcronyms = new(StringComparer.OrdinalIgnoreCase)
    {
        "rpg", "jrpg", "arpg", "crpg", "mmo", "mmorpg", "fps", "tps", "rts", "moba", "vr", "2d", "3d", "4x",
    };

    private static readonly HashSet<string> GenreSmallWords = new(StringComparer.Ordinal)
    {
        "a", "an", "and", "as", "at", "by", "for", "in", "nor", "of", "on", "or", "the", "to", "vs",
    };

    internal static string[] GenreLabels(IEnumerable<string> genres)
    {
        var labels = new List<string>();
        foreach (var genre in genres)
        {
            var label = GenreLabel(genre);
            if (label.Length > 0 && !labels.Contains(label, StringComparer.OrdinalIgnoreCase)) labels.Add(label);
        }
        return [.. labels];
    }

    internal static string GenreLabel(string? genre)
    {
        var words = (genre ?? "").Split(' ', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries);
        for (var i = 0; i < words.Length; i++)
        {
            var word = words[i];
            if (word.Any(char.IsUpper)) continue;
            if (GenreAcronyms.Contains(word)) words[i] = word.ToUpperInvariant();
            else if (i == 0 || !GenreSmallWords.Contains(word)) words[i] = char.ToUpperInvariant(word[0]) + word[1..];
        }
        return string.Join(' ', words);
    }

    internal static string? CompanyLabel(string? names)
    {
        if (string.IsNullOrWhiteSpace(names)) return null;
        var label = CompanySuffix().Replace(names.Trim(), "").Trim().TrimEnd(',').Trim();
        return label.Length > 0 ? label : names.Trim();
    }

    [GeneratedRegex(@"[,\s]+(?:Inc|LLC|L\.L\.C|LLP|Ltd|Ltda|Limited|Co\.?,?\s*Ltd|Pte\.?\s*Ltd|Pty\.?\s*Ltd|Corp|Corporation|GmbH(?:\s*&\s*Co\.?\s*KG)?|KG|AG|AB(?:\s*\(publ\))?|ApS|A/S|ASA|AS|Oyj|Oy|SASU|SAS|SARL|S\.A\.S|S\.A|SA|S\.p\.A|SpA|S\.r\.l|Srl|SRL|S\.L|SL|B\.V|BV|N\.V|NV|s\.r\.o|a\.s|Sp\.\s*z\s*o\.o|Kft|K\.K|plc|Plc|PLC)\.?(?=\s*(?:,|$))")]
    private static partial Regex CompanySuffix();
}