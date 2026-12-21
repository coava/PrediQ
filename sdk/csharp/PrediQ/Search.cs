using System.Diagnostics;
using System.Linq.Expressions;
using System.Text.Json;
using System.Text.Json.Nodes;

namespace PrediQ;

public enum CaptureStrategy { None, Projection, CandidateView, FullSnapshot }

public sealed class QueryException(string code, int step, Exception? inner = null)
    : Exception($"{code} at step {step}" + (inner is null ? "" : $" ({inner.Message})"), inner)
{
    internal static QueryException Invalid(string message) => new("InvalidQuery", -1, new ArgumentException(message));
    public string Code { get; } = code;
    public int Step { get; } = step;
    public string ToJson() => JsonSerializer.Serialize(new { version = 1, code = Code, step = Step });
}

public abstract partial class Search<T, TPage> where TPage : Search<T, TPage>
{
    private readonly Predicate[] scopes;
    private protected object Export(Predicate terminal, string operation)
    {
        if (terminal.Tree == null || terminal.Rule != null || scopes.Any(p => p.Tree == null || p.Rule != null))
            throw QueryException.Invalid("Only portable typed expressions can be serialized");
        return new { version = 1, operation, scopes = scopes.Select(p => p.Tree), predicate = terminal.Tree };
    }
    private protected object Export<Q>(Selection<Q> selection, string operation)
    {
        var p = selection.Predicate;
        if (selection.Decode == null || selection.Stages != 0 || p.Tree == null || p.Rule != null
            || scopes.Any(s => s.Tree == null || s.Rule != null))
            throw QueryException.Invalid("Only portable typed selections can be serialized");
        return new { version = 2, operation, scopes = scopes.Select(s => s.Tree), predicate = p.Tree,
            select = selection.Descriptor(selection.Fields, selection.Keys) };
    }
    public CaptureStrategy LastCapture { get; private set; }
    private protected Search(Predicate[] scopes) => this.scopes = scopes;

    /// <summary>Enter the open shadow root of the element matched by the last Within.</summary>
    public TPage Shadow() => Enter("shadow");
    private protected TPage Enter(string boundary) => Scope(Boundary.Append(scopes, boundary));
    private protected virtual bool SupportsHybridCapture => true;
    private protected virtual bool SupportsBoundaries => true;
    private protected virtual JsonObject Explain(object request) => throw new NotSupportedException();

    private protected JsonObject ExplainPredicate(Predicate terminal)
    {
        var watch = Stopwatch.StartNew();
        JsonObject report;
        if (Plan(terminal, "explain") is { } request)
        {
            report = Explain(request);
            if (report.Remove("json", out var batch))
            {
                var host = Stopwatch.StartNew();
                var hits = FilterBatch(terminal, batch!.GetValue<string>(), false);
                var step = report["steps"]!.AsArray().Last()!;
                string strategy = terminal.Rule != null ? "projection" : "candidate_view";
                step["callbacks"] = JsonSerializer.SerializeToNode(new[] {
                    new { strategy, calls = step["matches"]!.GetValue<int>() }
                });
                step["strategy"] = strategy;
                step["matches"] = hits.Count;
                report["code"] = hits.Count switch { 0 => "NoMatch", 1 => "Matched", _ => "MultipleMatches" };
                report["host_ms"] = host.Elapsed.TotalMilliseconds;
            }
        }
        else
        {
            var steps = new JsonArray();
            // The browser resolves the entered prefix, so it also explains it.
            var prefix = Boundary.Explain(scopes);
            int requests = Boundary.Requests(scopes);
            if (prefix != null)
            {
                report = Explain(prefix);
                steps = report["steps"]!.AsArray();
                if (!Finished(steps))
                {
                    report["elapsed_ms"] = watch.Elapsed.TotalMilliseconds;
                    return report;
                }
                requests += report["browser_requests"]!.GetValue<int>();
                steps.RemoveAt(steps.Count - 1);
                report.Remove("steps");
            }
            report = new JsonObject { ["version"] = 1, ["backend"] = "dom",
                ["steps"] = steps, ["browser_requests"] = requests };
            Local(terminal, false, report);
        }
        report["elapsed_ms"] = watch.Elapsed.TotalMilliseconds;
        return report;
    }
    private static bool Finished(JsonArray steps) =>
        steps.LastOrDefault()?["step"]!["kind"]!.GetValue<string>() == "terminal";
    private protected abstract TPage Scope(Predicate[] predicates);
    private protected abstract (T[] Items, string? Json, T[] Owners) Run(object request);

    public TPage Within(Query query) => Scope([..scopes, query.Predicate]);
    public T Find(Query query, TimeSpan timeout = default) => Wait(query.Predicate, timeout);
    public IReadOnlyList<T> FindAll(Query query) => All(query.Predicate);

    public TPage Within(Expression<Func<ElementView,bool>> predicate) =>
        Scope([..scopes, Predicate.From(predicate)]);

    public TPage WithinCallback(Func<ElementView,bool> predicate) =>
        Scope([..scopes, new Predicate(null, predicate)]);

    public T Find(Expression<Func<ElementView,bool>> predicate, TimeSpan timeout = default) =>
        Wait(Predicate.From(predicate), timeout);

    public T FindCallback(Func<ElementView,bool> predicate, TimeSpan timeout = default) =>
        Wait(new Predicate(null, predicate), timeout);

    public IReadOnlyList<T> FindAll(Expression<Func<ElementView,bool>> predicate) => All(Predicate.From(predicate));

    private IReadOnlyList<T> All(Predicate predicate)
    {
        try { return Resolve(predicate, false); }
        catch (QueryException e) when (e.Code == "NoMatch") { return []; }
    }

    private protected virtual T BindUnique(T element, Func<T> resolve) => element;

    private T Wait(Predicate predicate, TimeSpan timeout)
    {
        if (timeout < TimeSpan.Zero) throw new ArgumentOutOfRangeException(nameof(timeout));
        var watch = Stopwatch.StartNew();
        do
        {
            try
            {
                int waitMs = (int)Math.Clamp((timeout-watch.Elapsed).TotalMilliseconds, 0, 5000);
                return BindUnique(Resolve(predicate, true, waitMs).Single(), () => Resolve(predicate, true).Single());
            }
            catch (QueryException e) when (timeout > TimeSpan.Zero && e.Code is "NoMatch" or "BoundaryNotFound" or "StaleSnapshot") {}
            var remaining = timeout - watch.Elapsed;
            if (remaining > TimeSpan.Zero) Thread.Sleep(TimeSpan.FromMilliseconds(Math.Min(100, remaining.TotalMilliseconds)));
        } while (watch.Elapsed < timeout);
        throw new QueryException("Timeout", scopes.Length);
    }

    private protected object? Plan(Predicate terminal, string operation, int waitMs = 0)
    {
        if (scopes.Any(p => p.Tree == null || p.Rule != null)) return null;
        var roots = scopes.Select(p => p.Tree);
        if (terminal.Prefix != null)
            return new { version = 1, operation, scopes = roots, predicate = terminal.Prefix, views = true };
        if (terminal.Tree == null) return null;
        if (terminal.Rule != null)
            return new { version = 1, operation, scopes = roots, predicate = terminal.Tree,
                reads = terminal.Rule.Fields.Select(f => f.Wire) };
        return new { version = 1, operation, scopes = roots, predicate = terminal.Tree, wait_ms = waitMs };
    }

    private protected List<int> FilterBatch(Predicate terminal, string raw, bool single, int? expected = null)
    {
        using var doc = JsonDocument.Parse(raw);
        var batch = doc.RootElement;
        var hits = new List<int>();
        void Check(int i, Func<bool> test)
        {
            bool match;
            try { match = test(); }
            catch (Exception ex) { throw new QueryException("PredicateError", scopes.Length,
                new InvalidOperationException($"Candidate {i}. {ex.Message}", ex)); }
            if (!match) return;
            hits.Add(i);
            if (single && hits.Count > 1) throw new QueryException("AmbiguousMatch", scopes.Length);
        }
        if (terminal.Rule is { } rule)
        {
            if (expected != null && batch.GetArrayLength() != expected)
                throw QueryException.Invalid("Incomplete projection");
            int i = 0;
            foreach (var row in batch.EnumerateArray()) Check(i++, () => rule.TestRow(row));
        }
        else
        {
            var nodes = new List<ElementView>();
            foreach (var record in batch.GetProperty("nodes").EnumerateArray())
                nodes.Add(new ElementView(record, nodes.Count, nodes));
            if (expected != null && nodes.Count != expected)
                throw QueryException.Invalid("Incomplete candidate capture");
            foreach (var target in batch.GetProperty("targets").EnumerateArray())
            {
                int i = target.GetInt32();
                Check(i, () => nodes[i].Test(terminal.Filter!));
            }
        }
        if (single && hits.Count == 0) throw new QueryException("NoMatch", scopes.Length);
        return hits;
    }

    private T[] Resolve(Predicate terminal, bool single, int waitMs = 0)
    {
        bool hybrid = terminal.Prefix != null || terminal.Rule != null;
        if (hybrid && !SupportsHybridCapture) return Local(terminal, single, null);
        var request = Plan(terminal, single && !hybrid ? "find" : "find_all", waitMs);
        if (request != null)
        {
            LastCapture = !hybrid ? CaptureStrategy.None : terminal.Rule != null
                ? CaptureStrategy.Projection : CaptureStrategy.CandidateView;
            var first = Run(request);
            if (!hybrid) return first.Items;
            var matched = FilterBatch(terminal, first.Json!, single, first.Items.Length);
            if (matched.Count == 0) return [];
            var second = Run(request);
            if (first.Json != second.Json || !first.Items.SequenceEqual(second.Items)
                || !first.Owners.SequenceEqual(second.Owners))
                throw new QueryException("StaleSnapshot", scopes.Length);
            return matched.Select(i => first.Items[i]).ToArray();
        }
        return Local(terminal, single, null);
    }

    private protected T[] Local(Predicate terminal, bool single, System.Text.Json.Nodes.JsonObject? report, List<ElementView>? values = null, Action<int>? measure = null)
    {

        if (report == null) LastCapture = CaptureStrategy.FullSnapshot;
        if (!SupportsBoundaries) Boundary.Reject(scopes);
        var (capture, entered) = Boundary.Capture(scopes);
        var before = Run(capture);
        measure?.Invoke(System.Text.Encoding.UTF8.GetByteCount(before.Json!));
        var hits = LocalQuery.Resolve(before.Json!, scopes, terminal, single, report, entered);
        if (report != null) return [];
        if (values != null) { values.AddRange(hits); return []; }
        var after = Run(capture);
        if (before.Json != after.Json || !before.Items.SequenceEqual(after.Items)
            || !before.Owners.SequenceEqual(after.Owners))
            throw new QueryException("StaleSnapshot", scopes.Length);
        return hits.Select(e => before.Items[e.Index]).ToArray();
    }
}

// Explicit steps into shadow roots and frames.
internal static class Boundary
{
    private sealed record Enter(string op, string boundary);

    internal static Predicate[] Append(Predicate[] scopes, string boundary)
    {
        if (scopes.Length == 0 || scopes[^1].Tree is Enter)
            throw QueryException.Invalid("Shadow() and Frame() must directly follow Within()");
        return [..scopes, new(new Enter("enter", boundary),
            _ => throw new InvalidOperationException("A boundary step is not a predicate"))];
    }

    internal static void Reject(Predicate[] scopes)
    {
        int step = Array.FindIndex(scopes, p => p.Tree is Enter);
        if (step >= 0) throw new QueryException("UnsupportedCapability", step,
            new NotSupportedException("Snapshots do not record shadow roots or frames."));
    }

    internal static bool Any(Predicate[] scopes) => scopes.Any(p => p.Tree is Enter);

    // One lookup for each document on the way to the last scope.
    internal static int Requests(Predicate[] scopes) =>
        1 + scopes.Count(p => p.Tree is Enter { boundary: "frame" });

    internal static object? Explain(Predicate[] scopes)
    {
        int entered = Capture(scopes).Entered;
        return entered == 0 ? null : new { version = 1, operation = "explain",
            scopes = scopes[..entered].Select(p => p.Tree), predicate = new { op = "and", args = Array.Empty<object>() } };
    }

    // Local callbacks see one root, so the browser resolves every scope before it.
    internal static (object Request, int Entered) Capture(Predicate[] scopes)
    {
        int entered = Array.FindLastIndex(scopes, p => p.Tree is Enter) + 1;
        if (entered == 0) return (new { version = 1, operation = "capture" }, 0);
        int local = Array.FindIndex(scopes, 0, entered, p => p.Tree == null || p.Rule != null);
        if (local >= 0) throw new QueryException("UnsupportedCapability", local,
            new NotSupportedException("Scopes before Shadow() or Frame() cannot use callbacks."));
        return (new { version = 1, operation = "capture", scopes = scopes[..entered].Select(p => p.Tree) }, entered);
    }
}

internal static class LocalQuery
{
    internal static List<ElementView> Resolve(string snapshot, Predicate[] scopes, Predicate terminal,
        bool single, System.Text.Json.Nodes.JsonObject? report = null, int first = 0)
    {
        var host = Stopwatch.StartNew();
        if (report != null)
        {
            report["snapshot_bytes"] = System.Text.Encoding.UTF8.GetByteCount(snapshot);
            report["capture"] = "full_snapshot";
            report["fallback_reason"] = "RequiresLocalEvaluation";
        }
        using var json = JsonDocument.Parse(snapshot);
        var nodes = new List<ElementView>();
        foreach (var record in json.RootElement.EnumerateArray())
            nodes.Add(new ElementView(record, nodes.Count, nodes));

        ElementView? root = null;
        for (int step = first; step <= scopes.Length; step++)
        {
            var last = step == scopes.Length;
            var p = last ? terminal : scopes[step];
            int candidates = 0;
            var hits = new List<ElementView>();
            foreach (var e in nodes)
            {
                if (!e.IsVisible || (root != null && !e.Ancestors.Contains(root))) continue;
                if (root?.Tag == "tr" && (e.Tag is "table" or "tr" ||
                    e.Ancestors.TakeWhile(a => a != root).Any(a => a.Tag is "table" or "tr"))) continue;
                bool match;
                candidates++;
                try { match = p.Local(e); }
                catch (Exception ex) { throw new QueryException("PredicateError", step,
                    new InvalidOperationException($"Candidate {e.Index}. {ex.Message}", ex)); }
                if (!match) continue;
                hits.Add(e);
                if (report == null && (!last || single) && hits.Count > 1) throw new QueryException("AmbiguousMatch", step);
            }
            if (report != null)
            {
                object label = last ? new { kind = "terminal" } : new { kind = "scope", index = step };
                report["steps"]!.AsArray().Add(JsonSerializer.SerializeToNode(new {
                    step = label, strategy = "full_snapshot", candidates, matches = hits.Count,
                    callbacks = new[] { new { strategy = "full_snapshot", calls = candidates } }
                }));
                if (last || hits.Count != 1)
                {
                    report["code"] = hits.Count switch { 0 => "NoMatch", 1 => "Matched",
                        _ => last ? "MultipleMatches" : "AmbiguousMatch" };
                    report["host_ms"] = host.Elapsed.TotalMilliseconds;
                    return [];
                }
            }
            if ((!last || single) && hits.Count == 0) throw new QueryException("NoMatch", step);
            if (last) return hits;
            root = hits.Single();
            root.MakeRoot();
        }
        throw new InvalidOperationException();
    }
}
