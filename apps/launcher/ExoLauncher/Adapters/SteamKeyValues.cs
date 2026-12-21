using System.Text;

namespace ExoLauncher.Adapters;

/// <summary>
/// One section of Steam's KeyValues: text ones (<c>appmanifest_*.acf</c>) and the
/// binary records of Steam's appinfo read into the same shape. Keys compare
/// case-insensitively, as Steam's own lookups do; the first of a repeated key wins.
/// </summary>
internal sealed class SteamKeyValues
{
    private readonly OrderedDictionary<string, (string? Value, SteamKeyValues? Section)> _children =
        new(StringComparer.OrdinalIgnoreCase);

    internal static readonly SteamKeyValues Empty = new();

    /// <summary>The child keys in file order (values and sections).</summary>
    internal IReadOnlyList<string> Keys => _children.Keys;

    internal string? Value(string key) => _children.TryGetValue(key, out var child) ? child.Value : null;

    internal long? Number(string key) => long.TryParse(Value(key), out var number) ? number : null;

    /// <summary>The section at a <c>/</c>-separated path, or <see cref="Empty"/>.</summary>
    internal SteamKeyValues Section(string path)
    {
        if (!path.Contains('/')) return Child(path);
        var node = this;
        foreach (var part in path.Split('/'))
        {
            node = node.Child(part);
            if (node == Empty) break;
        }
        return node;
    }

    private SteamKeyValues Child(string key) =>
        _children.TryGetValue(key, out var child) && child.Section is { } section ? section : Empty;

    internal IEnumerable<(string Key, SteamKeyValues Section)> Sections
    {
        get
        {
            foreach (var (key, child) in _children)
                if (child.Section is { } section) yield return (key, section);
        }
    }

    internal void Set(string key, string value)
    {
        if (!_children.TryAdd(key, (value, null))) MarkRepeated(key);
    }

    internal SteamKeyValues Add(string key)
    {
        var section = new SteamKeyValues();
        if (_children.TryAdd(key, (null, section), out var index)) return section;
        MarkRepeated(key);
        return _children.GetAt(index).Value.Section ?? section;
    }

    private HashSet<string>? _repeated;

    private void MarkRepeated(string key) => (_repeated ??= new(StringComparer.OrdinalIgnoreCase)).Add(key);

    internal SteamKeyValues UniqueSection(ReadOnlySpan<string> path)
    {
        var section = this;
        foreach (var key in path)
        {
            if (section._repeated?.Contains(key) == true || section.Value(key) is not null)
                throw new InvalidDataException("Ambiguous Steam settings section.");
            section = section.Child(key);
        }
        return section;
    }

    internal string? UniqueValue(string key)
    {
        if (_repeated?.Contains(key) == true || Child(key) != Empty)
            throw new InvalidDataException("Ambiguous Steam settings value.");
        return Value(key);
    }

    /// <summary>
    /// Parses text KeyValues. The outer section (<c>"AppState" { ... }</c>) is
    /// returned as the root's child; a truncated file keeps what was read.
    /// </summary>
    internal static SteamKeyValues ParseText(string text) => ParseText(text, requireUnique: false)!;

    internal static SteamKeyValues? ParseUniqueText(string text) =>
        SteamPutBack.Complete(text) ? ParseText(text, requireUnique: true) : null;

    private static SteamKeyValues? ParseText(string text, bool requireUnique)
    {
        var root = new SteamKeyValues();
        var stack = new Stack<SteamKeyValues>();
        stack.Push(root);
        string? pendingKey = null;
        var position = 0;
        while (position < text.Length)
        {
            var c = text[position];
            if (char.IsWhiteSpace(c)) { position++; continue; }
            if (c == '/' && position + 1 < text.Length && text[position + 1] == '/')
            {
                while (position < text.Length && text[position] != '\n') position++;
                continue;
            }
            if (c == '{')
            {
                position++;
                if (requireUnique && (string.IsNullOrEmpty(pendingKey) || stack.Peek()._children.ContainsKey(pendingKey))) return null;
                stack.Push(stack.Peek().Add(pendingKey ?? ""));
                pendingKey = null;
                continue;
            }
            if (c == '}')
            {
                position++;
                if (requireUnique && (stack.Count == 1 || pendingKey is not null)) return null;
                if (stack.Count > 1) stack.Pop();
                pendingKey = null;
                continue;
            }
            var token = ReadToken(text, ref position);
            if (pendingKey is null) pendingKey = token;
            else
            {
                if (requireUnique && (pendingKey.Length == 0 || stack.Peek()._children.ContainsKey(pendingKey))) return null;
                stack.Peek().Set(pendingKey, token);
                pendingKey = null;
            }
        }
        return requireUnique && (stack.Count != 1 || pendingKey is not null) ? null : root;
    }

    internal static string ReadToken(string text, ref int position)
    {
        if (text[position] != '"')
        {
            var start = position;
            while (position < text.Length && !char.IsWhiteSpace(text[position]) && text[position] is not ('{' or '}' or '"'))
                position++;
            return text[start..position];
        }

        var from = ++position;
        StringBuilder? escaped = null;
        while (position < text.Length && text[position] != '"')
        {
            if (text[position++] != '\\' || position == text.Length) continue;
            escaped ??= new StringBuilder();
            escaped.Append(text, from, position - from - 1);
            var next = text[position++];
            escaped.Append(next switch { 'n' => '\n', 't' => '\t', _ => next });
            from = position;
        }
        var value = escaped is null ? text[from..position] : escaped.Append(text, from, position - from).ToString();
        if (position < text.Length) position++;
        return value;
    }
}
