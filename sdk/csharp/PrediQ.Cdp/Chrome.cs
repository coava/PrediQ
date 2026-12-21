using System.Text.Json;
using System.Text.Json.Nodes;
using System.Diagnostics;
using System.Linq.Expressions;

namespace PrediQ;

public sealed class Chrome : IDisposable
{
    private readonly Native session;
    public Chrome(bool headless = false) => session = new Native(headless);
    public string Title => session.Call(new { op = "title" }).GetString()!;
    public Snapshot Capture()
    {
        var result = session.Call(new { op = "query", request = new { version = 1, operation = "capture" } });
        if (result.TryGetProperty("error", out var code)) throw new QueryException(code.GetString()!, -1);
        return Snapshot.FromJson(result.GetProperty("json").GetString()!);
    }
    public CdpPage Open(string url)
    {
        session.Call(new { op = "navigate", url });
        return new CdpPage(session, []);
    }
    public void Dispose() => session.Dispose();
}

public sealed class CdpPage : Search<CdpElement, CdpPage>
{
    private readonly Native session;
    internal CdpPage(Native session, Predicate[] scopes) : base(scopes) => this.session = session;
    private protected override CdpElement BindUnique(CdpElement element, Func<CdpElement> resolve) =>
        element.Bind(resolve);
    private protected override CdpPage Scope(Predicate[] predicates) => new(session, predicates);
    /// <summary>Enter the document of the iframe matched by the last Within.</summary>
    public CdpPage Frame() => Enter("frame");
    public PortableQuery Request<Q>(Selection<Q> selection, string operation = "find") =>
        PortableQuery.FromJson(JsonSerializer.Serialize(Export(selection, operation)));
    public PortableQuery Request(Query query, string operation = "find") =>
        PortableQuery.FromJson(JsonSerializer.Serialize(Export(query.Predicate, operation)));
    public PortableQuery Request(Expression<Func<ElementView,bool>> predicate, string operation = "find") =>
        Request(Query.For(predicate), operation);
    public string ExplainJson(Expression<Func<ElementView,bool>> predicate) =>
        ExplainJson(Query.For(predicate));

    public string ExplainJson<Q>(Selection<Q> query) => ExplainSelection(query);

    public string ExplainJson(Query query) => ExplainPredicate(query.Predicate).ToJsonString();

    private protected override JsonObject Explain(object request)
    {
        var result = session.Call(new { op = "query", request });
        if (result.TryGetProperty("error", out var code))
            throw new QueryException(code.GetString()!, result.TryGetProperty("step", out var step) ? step.GetInt32() : -1);
        return JsonNode.Parse(result.GetRawText())!.AsObject();
    }

    private protected override (CdpElement[] Items, string? Json, CdpElement[] Owners) Run(object request)
    {
        var result = session.Call(new { op = "query", request });
        if (result.TryGetProperty("error", out var code))
            throw new QueryException(code.GetString()!, result.TryGetProperty("step", out var step) ? step.GetInt32() : -1);
        var items = result.GetProperty("items").EnumerateArray()
            .Select(id => new CdpElement(session, id.GetString() ?? "")).ToArray();
        var owners = result.TryGetProperty("owners", out var roots)
            ? roots.EnumerateArray().Select(id => new CdpElement(session, id.GetString()!)).ToArray() : [];
        return (items, result.TryGetProperty("json", out var data) ? data.GetString() : null, owners);
    }
}

public sealed class CdpElement : IEquatable<CdpElement>
{
    private readonly Native session;
    private readonly string id;
    private readonly Func<CdpElement>? resolve;
    internal CdpElement(Native session, string id, Func<CdpElement>? resolve = null) =>
        (this.session, this.id, this.resolve) = (session, id, resolve);
    internal CdpElement Bind(Func<CdpElement> lookup) => new(session, id, lookup);
    public bool Equals(CdpElement? other) => other != null && session == other.session && id == other.id;
    public override bool Equals(object? other) => Equals(other as CdpElement);
    public override int GetHashCode() => HashCode.Combine(session, id);
    public string Text => session.Call(new { op = "text", id }).GetString()!;
    private void CheckTarget()
    {
        if (resolve == null) throw new QueryException("UniqueTargetRequired", -1);
        try
        {
            if (!Equals(resolve())) throw new QueryException("StaleSnapshot", -1);
        }
        catch (QueryException e) when (e.Code is "NoMatch" or "BoundaryNotFound")
        {
            throw new QueryException("StaleSnapshot", e.Step);
        }
        // A replaced document outranks whatever its successor contains.
        catch (QueryException e) when (e.Code is "AmbiguousMatch" or "PredicateError"
            && !session.Call(new { op = "current", id }).GetBoolean())
        {
            throw new QueryException("StaleSnapshot", e.Step);
        }
    }
    public void Perform(UiAction action)
    {
        ArgumentNullException.ThrowIfNull(action);
        CheckTarget();
        session.Call(new { op = "perform", id, command = action.ToJson() });
    }
    public void Click() => Perform(UiAction.Click());
    public void Clear() => Perform(UiAction.Clear());
    public void Fill(string text) => Perform(UiAction.Fill(text));
    public void SendKeys(string text)
    {
        CheckTarget();
        session.Call(new { op = "value", id, text });
    }
}
