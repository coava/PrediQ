using System.Linq.Expressions;
using System.Reflection;
using System.Text.Json;

namespace PrediQ;

public sealed class Selection<Q>
{
    internal int Stages { get; }
    internal Predicate Predicate { get; }
    internal Field[] Fields { get; }
    internal string[]? Keys { get; init; }

    // Preserve the user's aliases, including one-field records. Hybrid
    // reads add private columns and use positional aliases for that batch.
    internal object Descriptor(Field[] columns, string[]? keys) =>
        keys == null && columns.Length == 1
            ? new { kind = "scalar", source = columns[0].Wire }
            : new { kind = "record", fields = columns.Select((f,i) => new { key = keys?[i] ?? $"v{i}", source = f.Wire }) };
    internal Func<object?[], Q>? Decode { get; }
    internal Func<ElementView, Q> Local { get; }

    internal Selection(Predicate predicate, Field[] fields, Func<object?[], Q>? decode, Func<ElementView, Q> local, int stages = 0)
        => (Predicate, Fields, Decode, Local, Stages) = (predicate, fields, decode, local, stages);

    public Selection<R> Then<R>(Func<Q, R> transform) =>
        new(Predicate, Fields, Decode == null ? null : row => transform(Decode(row)), e => transform(Local(e)), Stages + 1) { Keys = Keys };
}

public sealed partial class Query
{
    public Selection<object?> Select(Field field) => new(Predicate, [field], row => row[0], field.Read);
    public Selection<Q> SelectCallback<Q>(Func<ElementView,Q> fn) => new(Predicate, [], null, fn, 1);

    public Selection<Q> Select<Q>(Expression<Func<ElementView,Q>> expression)
    {
        var local = expression.Compile();
        var fields = new List<Field>();
        string[]? keys = null;
        var row = Expression.Parameter(typeof(object[]), "row");
        Expression? Read(Expression node)
        {
            Field? field = node switch {
                MemberExpression m when m.Expression == expression.Parameters[0] => m.Member.Name switch {
                    nameof(ElementView.Tag) => Field.Tag,
                    nameof(ElementView.Text) => Field.Text,
                    nameof(ElementView.Value) => Field.Value,
                    nameof(ElementView.Name) => Field.Name,
                    nameof(ElementView.ChildIndex) => Field.ChildIndex,
                    nameof(ElementView.TypeIndex) => Field.TypeIndex,
                    nameof(ElementView.IsEnabled) => Field.Enabled,
                    nameof(ElementView.IsVisible) => Field.Visible,
                    _ => null
                },
                MethodCallExpression m when m.Object == expression.Parameters[0] &&
                    m.Method.Name == nameof(ElementView.Attr) &&
                    m.Arguments[0] is ConstantExpression { Value: string key } => Field.Attr(key),
                _ => null
            };
            if (field == null) return null;
            fields.Add(field);
            return Expression.Convert(Expression.ArrayIndex(row, Expression.Constant(fields.Count - 1)), node.Type);
        }

        Expression? body = Read(expression.Body);
        if (expression.Body is MemberInitExpression init && init.NewExpression.Arguments.Count == 0)
        {
            var bindings = new List<MemberBinding>();
            foreach (var binding in init.Bindings)
            {
                if (binding is not MemberAssignment assignment || Read(assignment.Expression) is not { } value)
                    return SelectCallback(local);
                bindings.Add(Expression.Bind(binding.Member, value));
            }
            if (bindings.Count > 0) body = Expression.MemberInit(init.NewExpression, bindings);
        }
        if (expression.Body is NewExpression { Members: not null } create)
        {
            keys = create.Members.Select(m => m.Name).ToArray();
            var args = new List<Expression>();
            foreach (var arg in create.Arguments)
            {
                if (Read(arg) is not { } value) return SelectCallback(local);
                args.Add(value);
            }
            body = create.Update(args);
        }
        if (body == null || fields.Count > 128) return SelectCallback(local);
        var decode = Expression.Lambda<Func<object?[],Q>>(body, row).Compile();
        return new Selection<Q>(Predicate, fields.ToArray(), decode, local) { Keys = keys };
    }
}

public abstract partial class Search<T, TPage> where TPage : Search<T, TPage>
{
    public Q Find<Q>(Selection<Q> selection) => Extract(selection, true).Single();
    public IReadOnlyList<Q> FindAll<Q>(Selection<Q> selection) => Extract(selection, false);

    // Validate the actual stored data without calling property getters.
    private static void CheckValue(object? value, bool allowRecord = true)
    {
        if (value is null or string or bool or int or short or byte or uint or ushort or sbyte
            || value is long n && n is >= -9007199254740991 and <= 9007199254740991) return;
        if (allowRecord && value is not ElementView && value is not T && value is not Delegate
            && value is not System.Collections.IEnumerable)
        {
            var type = value.GetType();
            var fields = type.GetFields(BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic);
            if (type.BaseType is { } parent && (parent == typeof(object) || parent == typeof(ValueType))
                && fields.Length is > 0 and <= 128)
            {
                foreach (var field in fields) CheckValue(field.GetValue(value), false);
                return;
            }
        }
        throw new InvalidOperationException("Select requires a scalar or data-only record");
    }

    public string ExplainSelection<Q>(Selection<Q> selection)
    {
        var watch = System.Diagnostics.Stopwatch.StartNew();
        int rows = 0;
        int bytes = 0;
        int? step = null;
        string? failed = null;
        int? traced = null;
        int requests = 1;
        System.Text.Json.Nodes.JsonArray? steps = null;
        if (SupportsBoundaries && Boundary.Any(scopes))
        {
            // Aggregate counts would hide where a boundary failed, so add its trace.
            var trace = ExplainPredicate(selection.Predicate);
            steps = trace["steps"]!.DeepClone().AsArray();
            requests = trace["browser_requests"]!.GetValue<int>();
            if (!Finished(steps))
            {
                failed = trace["code"]!.GetValue<string>();
                step = steps.Last()!["step"]!["index"]!.GetValue<int>();
            }
            else
            {
                traced = steps.Last()!["matches"]!.GetValue<int>();
                requests += Boundary.Requests(scopes);
            }
        }
        bool extracted = failed == null;
        if (extracted)
        {
            try { rows = Extract(selection, false, size => bytes = size, traced != null).Count; }
            catch (QueryException e) when (traced != null && e.Code is "NoMatch" or "AmbiguousMatch" or "BoundaryNotFound")
            {
                throw new QueryException("StaleSnapshot", e.Step, e);
            }
            catch (QueryException e) when (e.Code == "AmbiguousMatch") { (failed, step) = (e.Code, e.Step); }
            // The page changed between the trace and the extraction.
            if (traced != null && traced != rows) throw new QueryException("StaleSnapshot", scopes.Length);
        }
        string code = failed ?? rows switch {
            0 => "NoMatch", 1 => "Matched", _ => "MultipleMatches"
        };
        var report = JsonSerializer.SerializeToNode(new { version = 2, backend = "dom", code, step,
            browser_requests = requests, elapsed_ms = watch.Elapsed.TotalMilliseconds,
            strategy = !extracted ? null : LastCapture == CaptureStrategy.Projection ? "projection" : "full_snapshot",
            output_shape = selection.Fields.Length switch { 0 => "local", 1 => "scalar", _ => "record" },
            snapshot_bytes = bytes, rows_projected = rows, host_transforms = rows * selection.Stages })!.AsObject();
        if (steps != null) report["steps"] = steps;
        return report.ToJsonString();
    }

    private List<Q> Extract<Q>(Selection<Q> selection, bool single, Action<int>? measure = null,
        bool scoped = false)
    {
        var p = selection.Predicate;
        var result = new List<Q>();
        void Add(int index, Func<Q> project)
        {
            try
            {
                var value = project();
                CheckValue(value);
                result.Add(value);
            }
            catch (Exception ex) { throw new QueryException("ProjectionError", scopes.Length,
                new InvalidOperationException($"Candidate {index}", ex)); }
        }

        try
        {
            var inputs = p.Rule?.Fields ?? [];
            if (selection.Decode == null || p.Tree == null || scopes.Any(s => s.Tree == null || s.Rule != null)
                || selection.Fields.Length + inputs.Length > 128)
            {
                var views = new List<ElementView>();
                Local(p, single, null, views, measure);
                foreach (var view in views) Add(view.Index, () => selection.Local(view));
                return result;
            }

            LastCapture = CaptureStrategy.Projection;
            var columns = inputs.Concat(selection.Fields).ToArray();
            var keys = inputs.Length == 0 ? selection.Keys : null;
            object select = selection.Descriptor(columns, keys);
            var request = new { version = 2, operation = single && p.Rule == null ? "find" : "find_all",
                scopes = scopes.Select(s => s.Tree), predicate = p.Tree, select };
            var raw = Run(request).Json!;
            measure?.Invoke(System.Text.Encoding.UTF8.GetByteCount(raw));
            using var batch = JsonDocument.Parse(raw);
            var matches = new List<(int,object?[])>();
            int index = 0;
            foreach (var row in batch.RootElement.EnumerateArray())
            {
                var data = columns.Select((_,i) => keys == null && columns.Length == 1 ? row : row.GetProperty(keys?[i] ?? $"v{i}"))
                    .Select(v => v.ValueKind switch {
                        JsonValueKind.Null => null, JsonValueKind.String => (object?)v.GetString(),
                        JsonValueKind.Number => v.GetInt64(), _ => v.GetBoolean()
                    }).ToArray();
                bool match;
                try { match = p.Rule?.Test(data[..inputs.Length]) ?? true; }
                catch (Exception ex) { throw new QueryException("PredicateError", scopes.Length,
                    new InvalidOperationException($"Candidate {index}. {ex.Message}", ex)); }
                if (match) matches.Add((index, data[inputs.Length..]));
                if (single && matches.Count > 1) throw new QueryException("AmbiguousMatch", scopes.Length);
                index++;
            }
            if (single && matches.Count == 0) throw new QueryException("NoMatch", scopes.Length);
            foreach (var (i, values) in matches) Add(i, () => selection.Decode(values));
            return result;
        }
        // A missing scope is an empty collection, unless a trace just found it.
        catch (QueryException ex) when (!single && !scoped && ex.Code == "NoMatch") { return []; }
    }
}
