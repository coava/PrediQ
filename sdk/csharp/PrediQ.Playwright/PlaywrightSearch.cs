using System.Text;
using System.Text.Json;
using System.Diagnostics;
using Microsoft.Playwright;

namespace PrediQ;

public static class PlaywrightExtensions
{
    internal static readonly string Evaluator = LoadEvaluator();

    private static string LoadEvaluator()
    {
        using var reader = new StreamReader(typeof(Query).Assembly
            .GetManifestResourceStream("PrediQ.evaluate.js")!);
        return reader.ReadToEnd();
    }

    /// <summary>Register once before creating any pages.</summary>
    public static Task RegisterPrediQAsync(this IPlaywright playwright)
    {
        using var engine = new StreamReader(typeof(PlaywrightExtensions).Assembly
            .GetManifestResourceStream("PrediQ.playwright.js")!);
        return playwright.Selectors.RegisterAsync("prediq", new()
        {
            Script = engine.ReadToEnd().Replace("/* PREDIQ_EVALUATOR */", Evaluator),
            ContentScript = true
        });
    }

    public static PlaywrightSearch PrediQ(this IPage page) => new(page, []);
}

public sealed class PlaywrightSearch
{
    private readonly IPage page;
    private readonly Predicate[] scopes;

    internal PlaywrightSearch(IPage page, Predicate[] scopes)
    {
        this.page = page;
        this.scopes = scopes;
    }

    private static object Portable(Predicate predicate, int step)
    {
        if (predicate is not { Tree: { } tree, Rule: null })
            throw new QueryException("UnsupportedCapability", step,
                new NotSupportedException("Playwright locators require portable predicates."));
        return tree;
    }

    public PlaywrightSearch Within(Query query)
    {
        ArgumentNullException.ThrowIfNull(query);
        return new(page, [..scopes, query.Predicate]);
    }

    /// <summary>Enter the open shadow root of the element matched by the last Within.</summary>
    public PlaywrightSearch Shadow() => new(page, Boundary.Append(scopes, "shadow"));

    /// <summary>Return a live locator requiring a unique visible match at every step.</summary>
    public ILocator Locator(Query query)
    {
        ArgumentNullException.ThrowIfNull(query);
        var request = new { version = 1, operation = "find", scopes = scopes.Select(Portable).ToArray(),
            predicate = Portable(query.Predicate, scopes.Length) };
        var wire = Native.Offline(new { op = "prepare", query = JsonSerializer.Serialize(request) });
        var body = Convert.ToBase64String(Encoding.UTF8.GetBytes(wire.GetString()!))
            .Replace('+', '-').Replace('/', '_');
        return page.Locator("prediq=" + body);
    }

    private static readonly string Capture = "wire => Object.assign((function() {" + PlaywrightExtensions.Evaluator +
        "})(wire), {wire})";
    private static readonly string VerifyStart = "(before, index) => { const after = (" + Capture + ")(before.wire);" +
        "if (after.error) return {error:after.error, step:after.step ?? null};" +
        "const same = key => (before[key] ?? []).length === (after[key] ?? []).length &&" +
        " (before[key] ?? []).every((e,i) => e === after[key][i]);" +
        "if (before.json !== after.json || !same('items') || !same('owners'))" +
        " return {error:'StaleSnapshot', step:null}; ";
    private static readonly string Verify = VerifyStart + "return before.items[index]; }";

    private const string Read = "s => s.error ? {error:s.error, step:s.step ?? 0} : {json:s.json}";

    private QueryException Failed(JsonElement failure) => new(failure.GetProperty("error").GetString()!,
        failure.TryGetProperty("step", out var step) && step.ValueKind == JsonValueKind.Number
            ? step.GetInt32() : scopes.Length);

    // Validate boundary steps with the shared protocol before running them.
    private (string Wire, int Entered) Request()
    {
        var (request, entered) = Boundary.Capture(scopes);
        var wire = JsonSerializer.Serialize(request);
        return (entered == 0 ? wire : Native.Offline(new { op = "prepare", query = wire }).GetString()!, entered);
    }

    /// <summary>Run host callbacks on a snapshot. The caller owns the returned handle.</summary>
    public async Task<IElementHandle> FindAsync(Query query, TimeSpan timeout = default)
    {
        ArgumentNullException.ThrowIfNull(query);
        ArgumentOutOfRangeException.ThrowIfLessThan(timeout, TimeSpan.Zero);
        var clock = Stopwatch.StartNew();
        do
        {
            try { return await LookupAsync(query.Predicate); }
            catch (QueryException e) when (timeout > TimeSpan.Zero && e.Code is "NoMatch" or "BoundaryNotFound" or "StaleSnapshot")
            {
                var remaining = timeout - clock.Elapsed;
                if (remaining > TimeSpan.Zero)
                    await Task.Delay(TimeSpan.FromMilliseconds(Math.Min(100, remaining.TotalMilliseconds)));
            }
        } while (clock.Elapsed < timeout);
        throw new QueryException("Timeout", scopes.Length);
    }

    /// <summary>Ordered pinned handles. Dispose each returned handle after use.</summary>
    public async Task<IReadOnlyList<IElementHandle>> FindAllAsync(Query query) =>
        (await CollectAsync(query, true)).Items;

    public async Task<int> CountAsync(Query query) => (await CollectAsync(query, false)).Count;

    public async Task<bool> ExistsAsync(Query query) => await CountAsync(query) > 0;

    private async Task<(List<IElementHandle> Items, int Count)> CollectAsync(Query query, bool pin)
    {
        ArgumentNullException.ThrowIfNull(query);
        var items = new List<IElementHandle>();
        var transferred = false;
        try
        {
            int count;
            var (wire, entered) = Request();
            await using (var capture = await page.EvaluateHandleAsync(Capture, wire))
            {
                var data = await capture.EvaluateAsync<JsonElement>(Read);
                if (data.TryGetProperty("error", out var error))
                    throw new QueryException(error.GetString()!, data.GetProperty("step").GetInt32());
                var hits = LocalQuery.Resolve(data.GetProperty("json").GetString()!, scopes, query.Predicate, false, null, entered);
                count = hits.Count;
                if (pin)
                {
                    foreach (var hit in hits)
                    {
                        var handle = await capture.EvaluateHandleAsync("(s,i) => s.items[i]", hit.Index);
                        if (handle.AsElement() is { } element) items.Add(element);
                        else
                        {
                            await handle.DisposeAsync();
                            throw new QueryException("StaleSnapshot", scopes.Length);
                        }
                    }
                }
                // Verify once after collecting all references, including empty results.
                var failure = await capture.EvaluateAsync<JsonElement?>(VerifyStart + "return null; }");
                if (failure is { ValueKind: JsonValueKind.Object } found) throw Failed(found);
            }
            transferred = true;
            return (items, count);
        }
        catch (QueryException e) when (e.Code == "NoMatch") { return ([], 0); }
        catch (Exception e) when (Translate(e) is { } code)
        {
            throw new QueryException(code, code == "SessionClosed" ? -1 : scopes.Length, e);
        }
        finally
        {
            if (!transferred)
                await Task.WhenAll(items.Select(async item => await item.DisposeAsync()));
        }
    }

    private async Task<IElementHandle> LookupAsync(Predicate terminal)
    {
        try { return await AttemptAsync(terminal); }
        catch (Exception e) when (Translate(e) is { } code)
        {
            throw new QueryException(code, code == "SessionClosed" ? -1 : scopes.Length, e);
        }
    }

    private async Task<IElementHandle> AttemptAsync(Predicate terminal)
    {
        IJSHandle? result = null;
        try
        {
            IElementHandle element;
            var (wire, entered) = Request();
            await using (var capture = await page.EvaluateHandleAsync(Capture, wire))
            {
                var data = await capture.EvaluateAsync<JsonElement>(Read);
                if (data.TryGetProperty("error", out var error))
                    throw new QueryException(error.GetString()!, data.GetProperty("step").GetInt32());
                var hits = LocalQuery.Resolve(data.GetProperty("json").GetString()!, scopes, terminal, true, null, entered);
                // Verify the snapshot and take the reference in one browser evaluation.
                result = await capture.EvaluateHandleAsync(Verify, hits.Single().Index);
                element = result.AsElement()
                    ?? throw Failed(await result.JsonValueAsync<JsonElement>());
            }
            // The caller owns the handle only after the capture has been released.
            result = null;
            return element;
        }
        finally
        {
            if (result is not null) await result.DisposeAsync();
        }
    }

    // Callback failures are already PredicateError. Return null to keep other errors native.
    private string? Translate(Exception error)
    {
        if (error is not (PlaywrightException or ObjectDisposedException)) return null;
        if (error is ObjectDisposedException || page.IsClosed || error.GetType().Name == "TargetClosedException"
            || error.Message.Contains("has been closed")) return "SessionClosed";
        return error.Message.Contains("Execution context was destroyed")
            || error.Message.Contains("can be evaluated only in the context they were created")
            ? "StaleSnapshot" : null;
    }
}
