using System.Linq.Expressions;
using System.Text.Json;

namespace PrediQ;

public sealed class Field
{
    internal string Key { get; }
    internal object Wire { get; }
    internal Func<ElementView, object?> Read { get; }

    private Field(string key, Func<ElementView, object?> read, bool attribute = false)
    {
        Key = key;
        Read = read;
        Wire = attribute ? new { field = "attr", name = key } : new { field = key };
    }

    public static Field Tag { get; } = new("tag", e => e.Tag);
    public static Field Text { get; } = new("text", e => e.Text);
    public static Field Name { get; } = new("name", e => e.Name);
    public static Field Value { get; } = new("value", e => e.Value);
    public static Field Enabled { get; } = new("enabled", e => e.IsEnabled);
    public static Field Visible { get; } = new("visible", e => e.IsVisible);
    public static Field ChildIndex { get; } = new("child_index", e => e.ChildIndex);
    public static Field TypeIndex { get; } = new("type_index", e => e.TypeIndex);

    internal static Field QueryAttribute(string name) => new(name, e => e.Attr(name), true);

    public static Field Attr(string name)
    {
        if (string.IsNullOrEmpty(name) || name.Any(c => char.IsWhiteSpace(c) || char.IsControl(c)
            || char.IsAsciiLetterUpper(c) || "\"'<>/=".Contains(c)))
            throw QueryException.Invalid($"Invalid Reads attribute '{name}'. Use a lowercase HTML attribute name.");
        return QueryAttribute(name);
    }
}

public sealed class Projection
{
    private readonly Dictionary<string,object?> values;
    internal Exception? Violation { get; private set; }

    internal Projection(Field[] fields, object?[] data)
    {
        if (fields.Length != data.Length) throw QueryException.Invalid("Incomplete Reads projection");
        values = fields.Zip(data).ToDictionary(pair => pair.First.Key, pair => pair.Second);
    }

    public object? this[string name]
    {
        get
        {
            if (name != null && values.TryGetValue(name, out var value)) return value;
            throw Violation ??= new InvalidOperationException(
                $"Undeclared field '{name}'. Include it in Reads() or omit Reads().");
        }
    }
}

internal sealed record ProjectionRule(Field[] Fields, Func<Projection,bool> Filter)
{
    internal bool Test(ElementView element) => Test(Fields.Select(f => f.Read(element)).ToArray());

    internal bool Test(object?[] values)
    {
        var projection = new Projection(Fields, values);
        var result = Filter(projection);
        if (projection.Violation != null) throw projection.Violation;
        return result;
    }

    internal bool TestRow(JsonElement row) => Test(row.EnumerateArray().Select(v => v.ValueKind switch {
        JsonValueKind.Null => null,
        JsonValueKind.String => (object?)v.GetString(),
        JsonValueKind.Number => v.GetInt64(),
        _ => v.GetBoolean()
    }).ToArray());
}

public sealed partial class Query
{
    internal Predicate Predicate { get; }
    internal string? SemanticRole { get; private init; }
    internal string? SemanticName { get; private init; }
    internal Query Semantic(string role, string? name = null) =>
        new(conditions, callbacks) { SemanticRole = role, SemanticName = name };
    private readonly Predicate[] conditions;
    private readonly Predicate[] callbacks;

    // Preserve builder order within each group. An appended typed condition
    // must still run before earlier callbacks, including a declared read.
    internal Query(Predicate[] conditions, Predicate[]? callbacks = null)
    {
        this.conditions = conditions;
        this.callbacks = callbacks ?? [];
        var typed = Group(conditions, true);
        if (this.callbacks.Length == 0) { Predicate = typed; return; }

        bool Filter(ElementView e) => this.callbacks.All(p => p.Local(e));
        bool Local(ElementView e) => typed.Local(e) && Filter(e);
        Predicate = this.callbacks is [{ Rule: { } rule }]
            ? new Predicate(typed.Tree, Local, rule)
            : new Predicate(null, Local, Prefix: this.callbacks.Any(p => p.Rule != null) ? null : typed.Tree,
                Filter: Filter);
    }

    public static Query For(Expression<Func<ElementView,bool>> predicate) => new([Predicate.From(predicate)]);
    public Query Filter(Func<ElementView,bool> filter)
    {
        ArgumentNullException.ThrowIfNull(filter);
        return new(conditions, [..callbacks, new Predicate(null, filter)]);
    }
    public DeclaredReads Reads(params Field[] fields) => new(this, fields);
    internal Query WithRule(ProjectionRule rule) =>
        new(conditions, [..callbacks, new Predicate(null, rule.Test, rule)]);
    public Query And(Query other) =>
        new([..conditions, ..other.conditions], [..callbacks, ..other.callbacks]);
}

public sealed class DeclaredReads
{
    private readonly Query query;
    private readonly Field[] fields;
    internal DeclaredReads(Query query, Field[] fields)
    {
        if (fields == null || fields.Length == 0) throw QueryException.Invalid("Reads requires at least one field");
        var keys = new HashSet<string>();
        foreach (var field in fields)
        {
            if (field == null) throw QueryException.Invalid("Null field in Reads");
            if (!keys.Add(field.Key)) throw QueryException.Invalid($"Duplicate Reads key '{field.Key}'");
        }
        this.query = query;
        this.fields = [..fields];
    }

    public Query Filter(Func<Projection,bool> filter)
    {
        if (filter == null) throw QueryException.Invalid("Reads requires a callback");
        var rule = new ProjectionRule(fields, filter);
        return query.WithRule(rule);
    }
}
