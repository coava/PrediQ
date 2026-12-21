namespace PrediQ;

/// Import with using static PrediQ.Builders.
public static class Builders
{
    public static Query AnyEl() => new([]);
    public static Query El(string tag) => AnyEl().Equal(Field.Tag,
        string.Concat(tag.Select(c => char.IsAsciiLetterUpper(c) ? char.ToLowerInvariant(c) : c)));
    public static Query Text(string value) => AnyEl().Text(value);
    public static Query Input() => El("input");
    private static Query Role(string role) => AnyEl().Attr("role", role);
    public static Query Row() => AnyOf(El("tr"), Role("row")).Semantic("row");
    public static Query Cell() => AnyOf(El("td"), El("th"), Role("cell")).Semantic("cell");
    public static Query AnyButton() => AnyOf(El("button"),
        Input().Attribute("type").In("button", "submit", "reset"), Role("button")).Semantic("button");
    public static Query Button(string name) => AnyButton().Equal(Field.Name, name).Semantic("button", name);
    public static Query AnyLink() => AnyOf(El("a").Attribute("href").Exists(), Role("link"));
    public static Query Link(string name) => AnyLink().Equal(Field.Name, name).Semantic("link", name);
    public static Query Checkbox(string name) =>
        AnyOf(Input().Attr("type", "checkbox"), Role("checkbox")).Equal(Field.Name, name).Semantic("checkbox", name);
    public static Query Dialog(string name) => AnyOf(El("dialog"), Role("dialog")).Equal(Field.Name, name).Semantic("dialog", name);
    // A grouped conjunction must survive even if it contains one term.
    public static Query AllOf(params Query[] queries) =>
        new([Query.Group(queries.Select(q => q.Predicate).ToArray(), true, preserveGroup: true)]);
    public static Query AnyOf(params Query[] queries) =>
        new([Query.Group(queries.Select(q => q.Predicate).ToArray(), false)]);
    public static Query Not(Query query)
    {
        var p = query.Predicate;
        object? tree = p.Tree == null || p.Rule != null ? null : new { op = "not", arg = p.Tree };
        return new([new Predicate(tree, e => !p.Local(e))]);
    }
}

public enum Relation
{
    Parent, Children, Ancestors, Descendants, Siblings, PreviousSiblings, NextSiblings, Row, Cells, FirstAfter
}

public sealed partial class Query
{
    internal static Predicate Group(Predicate[] parts, bool and, bool preserveGroup = false)
    {
        if (and && !preserveGroup && parts.Length == 1) return parts[0];
        object? tree = parts.All(p => p.Tree != null && p.Rule == null)
            ? new { op = and ? "and" : "or", args = parts.Select(p => p.Tree).ToArray() } : null;
        return new(tree, e => and ? parts.All(p => p.Local(e)) : parts.Any(p => p.Local(e)));
    }

    private Query Append(object? tree, Func<ElementView,bool> local) =>
        new([..conditions, new Predicate(tree, local)], callbacks);

    private Query Related(string relation, Query query, Func<ElementView,IEnumerable<ElementView>> read)
    {
        var p = query.Predicate;
        object? tree = p.Tree == null || p.Rule != null ? null :
            new { op = "any", relation, predicate = p.Tree };
        return Append(tree, e => read(e).Any(p.Local));
    }

    public Query HasSibling(Query query) => Related("siblings", query, e => e.Siblings);

    public Query All(Relation relation, Query query)
    {
        var p = query.Predicate;
        var name = System.Text.Json.JsonNamingPolicy.SnakeCaseLower.ConvertName(relation.ToString());
        object? tree = p.Tree == null || p.Rule != null ? null :
            new { op = "all", relation = name, predicate = p.Tree };
        IEnumerable<ElementView> Items(ElementView e) => relation switch {
            Relation.Parent => e.Parent is { } parent ? [parent] : [],
            Relation.Row => e.Row is { } row ? [row] : [],
            Relation.Children => e.Children, Relation.Cells => e.Cells,
            Relation.Ancestors => e.Ancestors, Relation.Descendants => e.Descendants,
            Relation.Siblings => e.Siblings, Relation.PreviousSiblings => e.PreviousSiblings,
            Relation.NextSiblings => e.NextSiblings, Relation.FirstAfter => e.PreviousThroughSameTag,
            _ => throw QueryException.Invalid("Unknown relation")
        };
        return Append(tree, e => Items(e).All(p.Local));
    }

    public Query Equal(Field field, object? value)
    {
        object literal = value switch {
            string s => new { type = "string", value = s },
            bool b => new { type = "boolean", value = b },
            long n => new { type = "integer", value = n },
            null => new { type = "null" },
            _ => throw QueryException.Invalid("Unknown literal type")
        };
        return Append(new { op = "eq", left = field.Wire, right = literal }, e => Equals(field.Read(e), value));
    }
    public Query Contains(Field field, string value) =>
        Append(new { op = "contains", left = field.Wire, value },
            e => field.Read(e) is string s && s.Contains(value, StringComparison.Ordinal));
    public Query StartsWith(Field field, string value) =>
        Append(new { op = "starts_with", left = field.Wire, value },
            e => field.Read(e) is string s && s.StartsWith(value, StringComparison.Ordinal));
    public Query HasClass(string value) => Append(new { op = "has_class", value }, e => e.HasClass(value));
    public Query Attr(string name, string value) => Equal(Field.QueryAttribute(name), value);
    public AttributeQuery Attribute(string name) => new(this, Field.QueryAttribute(name));
}

public sealed class AttributeQuery
{
    private readonly Query query;
    private readonly Field field;
    internal AttributeQuery(Query query, Field field) => (this.query, this.field) = (query, field);
    public Query Equal(object? value) => query.Equal(field, value);
    public Query Exists() => query.And(Builders.Not(Builders.AnyEl().Equal(field, null)));
    public Query Contains(string value) => query.Contains(field, value);
    public Query StartsWith(string value) => query.StartsWith(field, value);
    public Query In(params string[] values) =>
        query.And(Builders.AnyOf(values.Select(v => Builders.AnyEl().Equal(field, v)).ToArray()));
}
