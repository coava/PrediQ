using OpenQA.Selenium;
using System.Text.Json;

namespace PrediQ;

public sealed class Page : Search<IWebElement, Page>
{
    private static readonly string Script = LoadScript();
    private readonly IJavaScriptExecutor executor;
    private static string LoadScript()
    {
        using var reader = new StreamReader(typeof(Query).Assembly.GetManifestResourceStream("PrediQ.evaluate.js")!);
        return reader.ReadToEnd();
    }

    // A detached subframe may silently return ChromeDriver to the top document.
    private sealed class Frame { public IWebElement? Anchor; }
    private readonly Frame frame;
    private readonly IWebElement? root;

    public Page(IWebDriver driver) : this((IJavaScriptExecutor)driver, null, []) {}
    private Page(IJavaScriptExecutor executor, IWebElement? root, Predicate[] scopes, Frame? frame = null) : base(scopes)
    {
        this.executor = executor;
        this.root = root;
        this.frame = frame ?? new Frame();
    }

    internal static Page FromElement(IWebElement element)
    {
        // Support proxies wrap the native element that owns the driver reference.
        var seen = new HashSet<IWebElement>(ReferenceEqualityComparer.Instance);
        while (element is IWrapsElement proxy)
        {
            if (!seen.Add(element))
                throw new ArgumentException("Cyclic Selenium element wrapper", nameof(element));
            element = proxy.WrappedElement;
        }
        if (element is not IWrapsDriver { WrappedDriver: IJavaScriptExecutor executor })
            throw new ArgumentException("Element must wrap a driver that can execute JavaScript", nameof(element));
        return new(executor, element, []);
    }

    private protected override Page Scope(Predicate[] predicates) => new(executor, root, predicates, frame);

    private protected override System.Text.Json.Nodes.JsonObject Explain(object request) =>
        JsonSerializer.SerializeToNode(Execute(request).Where(p => p.Key != "frame").ToDictionary())!.AsObject();

    private protected override (IWebElement[] Items, string? Json, IWebElement[] Owners) Run(object request)
    {
        var response = Execute(request);
        var items = ((System.Collections.IEnumerable)response["items"]).Cast<IWebElement>().ToArray();
        var owners = response.TryGetValue("owners", out var roots)
            ? ((System.Collections.IEnumerable)roots).Cast<IWebElement>().ToArray() : [];
        return (items, response.TryGetValue("json", out var json) ? (string)json : null, owners);
    }

    private IDictionary<string,object> Execute(object request)
    {
        IDictionary<string,object> response;
        var data = JsonSerializer.Serialize(request);
        var script = root is null
            ? "if(arguments[2] && arguments[2] !== document.documentElement) return {error:'StaleScope'};" +
              "const result=(function(){" + Script + "\n})(arguments[0]);" +
              "if(window !== top) result.frame=document.documentElement; return result;"
            : Script;
        object[] args = [data, root!, frame.Anchor!];
        // Selenium clears the ID when the caller quits or disposes the driver.
        if (executor is IHasSessionId { SessionId: null }) throw new QueryException("SessionClosed", -1);
        try { response = (IDictionary<string,object>)executor.ExecuteScript(script, args)!; }
        catch (Exception e) when (e is WebDriverException or ObjectDisposedException)
        {
            if (Translate(e) is not { } code) throw;
            throw new QueryException(code, -1, e);
        }
        if (response.TryGetValue("frame", out var anchor)) frame.Anchor = (IWebElement)anchor;
        if (response.TryGetValue("error", out var error))
            throw new QueryException((string)error, response.TryGetValue("step", out var step) ? Convert.ToInt32(step) : -1);
        return response;
    }

    private static readonly string[] Navigated = ["aborted by navigation", "document unloaded",
        "execution context was destroyed", "cannot find context with specified id"];

    // Return null for failures that are not about the session's lifecycle.
    private string? Translate(Exception error)
    {
        bool Says(string text) => error.Message.Contains(text, StringComparison.OrdinalIgnoreCase);
        return error switch
        {
            // A stale caller-supplied root cannot recover, so waits must not retry it.
            StaleElementReferenceException => root is null && frame.Anchor is null ? "StaleSnapshot" : "StaleScope",
            // The driver has selected a different frame or window from the root's.
            // Selenium waits can ignore this exception, so it must not escape as is.
            NoSuchElementException when root is not null || frame.Anchor is not null => "StaleScope",
            // A removed frame and a closed window raise the same exception.
            NoSuchWindowException => WindowOpen() ? "StaleScope" : "SessionClosed",
            ObjectDisposedException => "SessionClosed",
            _ when Says("invalid session id") => "SessionClosed",
            _ when Navigated.Any(Says) => "StaleSnapshot",
            _ => null
        };
    }

    // Reading the top-level handle never switches the caller's selection.
    private bool WindowOpen()
    {
        try { return executor is IWebDriver driver && !string.IsNullOrEmpty(driver.CurrentWindowHandle); }
        catch (Exception e) when (e is WebDriverException or ObjectDisposedException) { return false; }
    }
}

public static class WebDriverExtensions
{
    /// <summary>Search the driver's current frame.</summary>
    public static Page PrediQ(this IWebDriver driver)
    {
        ArgumentNullException.ThrowIfNull(driver);
        return new(driver);
    }

    /// <summary>Search an element and its descendants. Traversal cannot leave the element.</summary>
    public static Page PrediQ(this IWebElement element)
    {
        ArgumentNullException.ThrowIfNull(element);
        return Page.FromElement(element);
    }
}
