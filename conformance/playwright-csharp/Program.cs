using Microsoft.Playwright;
using PrediQ;
using static Microsoft.Playwright.Assertions;
using static PrediQ.Builders;
using System.Reflection;
using System.Runtime.ExceptionServices;

using var api = await Playwright.CreateAsync();
await api.RegisterPrediQAsync();
await using var browser = await api.Chromium.LaunchAsync(new() { Channel = "chrome" });
var page = await browser.NewPageAsync();
await page.SetContentAsync("""
    <table><tbody></tbody></table>
    <script>window.hits = []; document.onclick = e => hits.push(e.target.id)</script>
    """);
var customer = Row().HasCell(Cell().Text("alex@example.test"));
var edit = Button("Edit");
ILocator target = page.PrediQ().Within(customer).Locator(edit);
await Expect(target).ToHaveCountAsync(0);
const string row = "<tr><td>alex@example.test</td><td>";
const string end = "</td></tr>";
const string button = "<button>Edit</button>";
foreach (var id in new[] { "old", "new" })
{
    await page.EvaluateAsync("""
        html => {
            const body = document.querySelector('tbody');
            body.innerHTML = html;
            body.hidden = true;
        }
        """,
        row + $"<button id='{id}'>Edit</button>" + end);
    await Expect(target).ToHaveCountAsync(0);
    await page.EvaluateAsync("() => { setTimeout(() => document.querySelector('tbody').hidden = false, 150) }");
    await Expect(target).ToHaveAttributeAsync("id", id);
    await target.ClickAsync();
}
foreach (var (step, html) in new[] {
    (0, row + button + end + row + end),
    (1, row + button + button + end)
})
{
    await page.EvaluateAsync("html => { document.querySelector('tbody').innerHTML = html }", html);
    try
    {
        await target.ClickAsync(new() { Timeout = 3000 });
        throw new Exception("An ambiguous locator clicked a button");
    }
    catch (PlaywrightException e) when (e.Message.Contains($"AmbiguousMatch at step {step}")) { }
}
var batch = await page.PrediQ().FindAllAsync(edit.Filter(e => e.Text == "Edit"));
try
{
    if (batch.Count != 2 || await page.PrediQ().CountAsync(edit) != 2 ||
        await page.PrediQ().ExistsAsync(Button("Missing")) ||
        !await batch[0].EvaluateAsync<bool>("e => e.nextElementSibling?.textContent === 'Edit'"))
        throw new Exception("Incorrect Playwright batch, order or count");
}
finally { foreach (var item in batch) await item.DisposeAsync(); }
if (await page.EvaluateAsync<string>("hits.join(',')") != "old,new")
    throw new Exception("Unexpected click targets");
try
{
    page.PrediQ().Locator(edit.Filter(_ => true));
    throw new Exception("Callback silently dropped");
}
catch (QueryException e) when (e.Code == "UnsupportedCapability") { }
Console.WriteLine("PASS native Playwright ILocator");

await page.GotoAsync(new Uri(Path.Combine(AppContext.BaseDirectory, "boundaries.html")).AbsoluteUri);
var orders = page.PrediQ().Within(El("my-orders")).Shadow();
var pat = Row().HasCell(Cell().Text("pat@example.test"));
await Expect(orders.Locator(edit.InRow(pat))).ToBeVisibleAsync();
await orders.Within(pat).Locator(edit).ClickAsync();
await Expect(page.Locator("#log")).ToHaveTextAsync("pat");
await using (var alex = await orders.Within(Row().Filter(e => e.Attr("data-cents") == "4000")).FindAsync(edit))
    await alex.ClickAsync();
await Expect(page.Locator("#log")).ToHaveTextAsync("alex");
if (await orders.CountAsync(edit) != 2) throw new Exception("Incorrect shadow root count");
await Expect(page.PrediQ().Within(El("my-closed")).Shadow().Locator(edit)).ToHaveCountAsync(0);
foreach (var (code, step, attempt) in new (string, int, Func<Task>)[] {
    ("AmbiguousMatch", 2, () => orders.Within(Row().Filter(_ => true)).FindAsync(edit)),
    ("BoundaryNotFound", 1, () => page.PrediQ().Within(El("my-closed")).Shadow().FindAsync(edit)),
})
{
    try { await attempt(); throw new Exception($"Expected {code}"); }
    catch (QueryException e) when (e.Code == code && e.Step == step) { }
}
Console.WriteLine("PASS Playwright shadow roots");

await page.GotoAsync(new Uri(Path.Combine(AppContext.BaseDirectory, "approval.html")).AbsoluteUri);
var pending = Row().HasCell(Cell().Text("Alex Smith")).Attr("data-status", "pending");
var rates = new Dictionary<string, decimal> { ["USD"] = 1m, ["EUR"] = 1.10m, ["JPY"] = .007m };
var limits = new Dictionary<string, decimal> { ["Gold"] = 300, ["Silver"] = 400, ["Platinum"] = 500 };
var eligible = pending.Reads(Field.Attr("data-amount"), Field.Attr("data-currency"), Field.Attr("data-tier"))
    .Filter(f => decimal.Parse((string)f["data-amount"]!, System.Globalization.CultureInfo.InvariantCulture)
        * rates[(string)f["data-currency"]!] > limits[(string)f["data-tier"]!]);
var search = page.PrediQ().Within(eligible);
var refund = Button("Refund");
try
{
    search.Locator(refund);
    throw new Exception("Callback in scope silently dropped");
}
catch (QueryException e) when (e.Code == "UnsupportedCapability" && e.Step == 0) { }
await using (IElementHandle handle = await search.FindAsync(refund.Filter(e => e.IsEnabled)))
    await handle.ClickAsync();
await Expect(page.Locator("output")).ToHaveTextAsync("Silver");

async Task Reject(string code, int step, Func<Task<IElementHandle>> lookup)
{
    try { await using var unexpected = await lookup(); }
    catch (QueryException e) when (e.Code == code && e.Step == step) { return; }
    throw new Exception($"Expected {code} at step {step}");
}
await Reject("PredicateError", 1, () => search.FindAsync(refund.Filter(_ => throw new Exception("policy"))));
await Reject("StaleSnapshot", 1, () => search.FindAsync(refund.Filter(_ =>
{
    page.EvaluateAsync("""
        () => {
            const old = document.querySelector('[data-tier="Silver"] button');
            old.replaceWith(old.cloneNode(true));
        }
        """).GetAwaiter().GetResult();
    return true;
})));
await page.EvaluateAsync("document.querySelector('[data-tier=Gold]').dataset.amount = '301'");
await Reject("AmbiguousMatch", 0, () => search.FindAsync(refund));
await page.EvaluateAsync("document.querySelectorAll('tbody tr').forEach(r => r.dataset.amount = '0')");
await Reject("NoMatch", 0, () => search.FindAsync(refund));
await page.EvaluateAsync("() => { setTimeout(() => document.querySelector('[data-tier=Silver]').dataset.amount = '400', 200) }");
await using (var late = await search.FindAsync(refund, TimeSpan.FromSeconds(3)))
    if (await late.InnerTextAsync() != "Refund") throw new Exception("Wrong target");
await Expect(page.Locator("output")).ToHaveTextAsync("Silver");
Console.WriteLine("PASS native Playwright IElementHandle, approval policy and stale identity");

await page.GotoAsync(new Uri(Path.Combine(AppContext.BaseDirectory, "customers.html")).AbsoluteUri);
await target.ClickAsync();
await Expect(page.Locator("form p")).ToHaveTextAsync("alex@example.test");
await page.Locator("#city").FillAsync("Salem");
await page.PrediQ().Locator(Button("Save")).ClickAsync();
await Expect(page.Locator("#result")).ToHaveTextAsync("alex@example.test | Salem | Portland | 1 | 1");
Console.WriteLine("PASS Playwright navigation, customer identity and single save");

await page.GotoAsync(new Uri(Path.Combine(AppContext.BaseDirectory, "gates.html")).AbsoluteUri);
var save = Button("保存 Ω");
var scoped = page.PrediQ().Within(Row().HasCell(Cell().Text("東京")));
await Expect(scoped.Locator(save)).ToHaveAttributeAsync("data-key", "q7");
await using (var pinned = await scoped.FindAsync(save.Filter(e => e.Attr("data-note") == null)))
    if (await pinned.GetAttributeAsync("data-key") != "q7") throw new Exception("Wrong nested target");
await using (var safe = await page.PrediQ().FindAsync(Input().Attr("type", "password")
    .Filter(e => e.Value == null && e.Attr("value") == null)))
    if (await safe.GetAttributeAsync("type") != "password") throw new Exception("Wrong input");
await Reject("Timeout", 0, () => page.PrediQ().FindAsync(Button("Missing"), TimeSpan.FromMilliseconds(120)));
await Expect(scoped.Locator(save)).ToBeVisibleAsync();
Console.WriteLine("PASS Playwright Unicode, hidden siblings, nested table, redaction and timeout");

// The reloaded document is identical, so only node identity can tell.
await page.GotoAsync(new Uri(Path.Combine(AppContext.BaseDirectory, "customers.html")).AbsoluteUri);
var owner = page.PrediQ().Within(customer);
Query Once(Func<Task> action)
{
    var fired = false;
    return edit.Filter(_ =>
    {
        if (!fired) { fired = true; action().GetAwaiter().GetResult(); }
        return true;
    });
}
await Reject("StaleSnapshot", 1, () => owner.FindAsync(Once(() => page.ReloadAsync())));
await using (var reloaded = await owner.FindAsync(Once(() => page.ReloadAsync()), TimeSpan.FromSeconds(10)))
{
    if (!await reloaded.EvaluateAsync<bool>("e => e.isConnected && e.ownerDocument === document"))
        throw new Exception("The handle belongs to the previous document");
    await reloaded.ClickAsync();
}
await Expect(page.Locator("form p")).ToHaveTextAsync("alex@example.test");
Console.WriteLine("PASS Playwright navigation during a pinned lookup");

// A change during the callback is reported at the step that failed.
foreach (var (code, step, change) in new[] {
    ("AmbiguousMatch", 0, "next.textContent = 'x'; old.after(next);"),
    ("BoundaryNotFound", 1, "next.attachShadow({mode:'closed'}).innerHTML = 'x'; old.replaceWith(next);"),
    ("StaleSnapshot", 2, "next.attachShadow({mode:'open'}).append(...old.shadowRoot.childNodes); old.replaceWith(next);")
})
{
    await page.SetContentAsync("<x-a></x-a><script>document.querySelector('x-a').attachShadow({mode:'open'})"
        + ".innerHTML = '<button>Edit</button>'</script>");
    var root = page.PrediQ().Within(El("x-a")).Shadow();
    Func<Task> apply = () => page.EvaluateAsync("() => { const old = document.querySelector('x-a'),"
        + " next = document.createElement('x-a'); " + change + " }");
    await Reject(code, step, () => root.FindAsync(Once(apply)));
}
Console.WriteLine("PASS Playwright shadow host changes during a pinned lookup");
await page.GotoAsync(new Uri(Path.Combine(AppContext.BaseDirectory, "customers.html")).AbsoluteUri);

// Count the handles that PrediQ creates and releases. A returned element is the caller's.
async Task CheckHandles(int created, int disposed, Func<PlaywrightSearch, Task> use, bool failDispose = false)
{
    var log = new HandleLog { FailDispose = failDispose };
    await use(HandleSpy.Wrap(page, log).PrediQ().Within(customer));
    if (log.Created != created || log.Disposed != disposed)
        throw new Exception($"Created {log.Created} and disposed {log.Disposed} handles");
}
await CheckHandles(2, 1, async search => { await using var found = await search.FindAsync(edit); });
await CheckHandles(1, 1, search => Reject("NoMatch", 1, () => search.FindAsync(Button("Missing"))));
await CheckHandles(1, 1, search => Reject("PredicateError", 1,
    () => search.FindAsync(edit.Filter(_ => throw new Exception("policy")))));
await CheckHandles(2, 2, search => Reject("StaleSnapshot", 1, () => search.FindAsync(Once(() =>
    page.EvaluateAsync("() => { document.querySelector('#result').textContent += '.'; }")))));
await CheckHandles(2, 2, async search =>
{
    try { await search.FindAsync(edit); }
    catch (InvalidOperationException e) when (e.Message == "dispose failed") { return; }
    throw new Exception("Expected the capture's dispose failure");
}, failDispose: true);
Console.WriteLine("PASS Playwright handle cleanup");

var closing = await browser.NewPageAsync();
await closing.SetContentAsync(button);
await Reject("SessionClosed", -1, () => closing.PrediQ().FindAsync(Once(() => closing.CloseAsync()),
    TimeSpan.FromSeconds(5)));
await Reject("SessionClosed", -1, () => closing.PrediQ().FindAsync(edit, TimeSpan.FromSeconds(5)));
await using (var usable = await owner.FindAsync(edit))
    if (await usable.InnerTextAsync() != "Edit") throw new Exception("Wrong target");
Console.WriteLine("PASS Playwright closed page, with the caller's other page still usable");

public sealed class HandleLog
{
    public int Created, Disposed;
    public bool FailDispose;
}

public class HandleSpy : DispatchProxy
{
    private object target = null!;
    private HandleLog log = null!;

    public static T Wrap<T>(T target, HandleLog log) where T : class
    {
        var proxy = Create<T, HandleSpy>();
        var spy = (HandleSpy)(object)proxy;
        spy.target = target;
        spy.log = log;
        return proxy;
    }

    protected override object? Invoke(MethodInfo? method, object?[]? args)
    {
        if (method!.Name == nameof(IAsyncDisposable.DisposeAsync)) return Release();
        object? result;
        try { result = method.Invoke(target, args); }
        catch (TargetInvocationException e)
        {
            ExceptionDispatchInfo.Throw(e.InnerException!);
            throw;
        }
        return result is Task<IJSHandle> pending ? Track(pending) : result;
    }

    private async Task<IJSHandle> Track(Task<IJSHandle> pending)
    {
        var handle = await pending;
        log.Created++;
        return Wrap(handle, log);
    }

    private async ValueTask Release()
    {
        await ((IAsyncDisposable)target).DisposeAsync();
        log.Disposed++;
        if (!log.FailDispose) return;
        log.FailDispose = false;
        throw new InvalidOperationException("dispose failed");
    }
}
