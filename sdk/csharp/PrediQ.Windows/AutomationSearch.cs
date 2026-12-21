using System.Diagnostics;
using System.Runtime.ExceptionServices;
using System.Runtime.InteropServices;
using System.Text.Json;
using System.Windows.Automation;

namespace PrediQ;

/// <summary>
/// Semantic queries below one UI Automation element. Each operation runs on an MTA worker
/// and blocks the caller, so do not call it from the UI thread that owns the target.
/// </summary>
public sealed class AutomationSearch
{
    private readonly AutomationElement root;
    private readonly ControlQuery[] scopes;
    private readonly int maxNodes;
    private readonly int maxBytes;

    internal AutomationSearch(AutomationElement root, int maxNodes, int maxBytes) : this(root, [], maxNodes, maxBytes) {}
    private AutomationSearch(AutomationElement root, ControlQuery[] scopes, int maxNodes, int maxBytes) =>
        (this.root, this.scopes, this.maxNodes, this.maxBytes) = (root, scopes, maxNodes, maxBytes);

    public AutomationSearch Within(Query query) => Within((ControlQuery)query);
    public AutomationSearch Within(Func<ControlView,bool> test) => Within(ControlQuery.Where(test));
    public AutomationSearch Within(ControlQuery query)
    {
        ArgumentNullException.ThrowIfNull(query);
        if (scopes.Length >= 64) throw new QueryException("SnapshotLimit", scopes.Length);
        return new(root, [..scopes, query], maxNodes, maxBytes);
    }

    public AutomationElement Find(Query query, TimeSpan timeout = default) => Find((ControlQuery)query, timeout);
    public AutomationElement Find(Func<ControlView,bool> test, TimeSpan timeout = default,
        CancellationToken cancellationToken = default) => Find(ControlQuery.Where(test), timeout, cancellationToken);
    public AutomationElement Find(ControlQuery query, TimeSpan timeout = default,
        CancellationToken cancellationToken = default)
    {
        ArgumentOutOfRangeException.ThrowIfLessThan(timeout, TimeSpan.Zero);
        return OnWorker(() =>
        {
            cancellationToken.ThrowIfCancellationRequested();
            var watch = Stopwatch.StartNew();
            using var changes = new ChangeSignal(root, timeout > TimeSpan.Zero);
            do
            {
                cancellationToken.ThrowIfCancellationRequested();
                try { return Resolve(query, true, cancellationToken).Single().Element; }
                catch (Exception ex) when (timeout > TimeSpan.Zero &&
                    Translate(ex) is QueryException { Code: "NoMatch" or "StaleSnapshot" })
                {
                    changes.Wait(timeout - watch.Elapsed, cancellationToken);
                }
            } while (watch.Elapsed < timeout);
            throw new QueryException("Timeout", scopes.Length);
        });
    }

    public IReadOnlyList<AutomationElement> FindAll(Query query) => FindAll((ControlQuery)query);
    public IReadOnlyList<AutomationElement> FindAll(Func<ControlView,bool> test) => FindAll(ControlQuery.Where(test));
    public IReadOnlyList<AutomationElement> FindAll(ControlQuery query, CancellationToken cancellationToken = default) =>
        OnWorker(() => Resolve(query, false, cancellationToken).Select(n => n.Element).ToArray());
    public int Count(Query query) => FindAll(query).Count;
    public int Count(ControlQuery query) => FindAll(query).Count;
    public bool Exists(Query query) => Count(query) > 0;
    public bool Exists(ControlQuery query) => Count(query) > 0;

    private UiaNode[] Resolve(ControlQuery predicate, bool unique, CancellationToken token)
    {
        ArgumentNullException.ThrowIfNull(predicate);
        token.ThrowIfCancellationRequested();
        int step = scopes.Length;
        foreach (var q in scopes.Append(predicate))
            if (q.Name != null && Capture.Utf8Length(q.Name) == null)
                throw new QueryException("InvalidQuery", step);

        var capture = new Capture(root, maxNodes, maxBytes, step, token);
        var before = capture.Read();
        int[] hits = [];
        QueryException? failure = null;
        try
        {
            if (predicate.Test != null || scopes.Any(q => q.Test != null))
                hits = ControlQuery.Match(before, scopes, predicate, unique, token);
            else
            {
                var json = JsonSerializer.SerializeToUtf8Bytes(new
                {
                    op = "semantic", version = 1,
                    nodes = before.Select(n => new { parent = n.Parent, role = n.Role, name = n.Name }),
                    scopes = scopes.Select(q => new { role = q.Role, name = q.Name }),
                    predicate = new { role = predicate.Role, name = predicate.Name }, unique
                });
                if (json.Length > maxBytes) throw new QueryException("SnapshotLimit", step);
                hits = SemanticNative.Match(json, before.Count, step);
            }
        }
        catch (QueryException ex) when (ex.Code is "NoMatch" or "AmbiguousMatch") { failure = ex; }
        var after = capture.Read();
        if (before.Count != after.Count || !before.Zip(after).All(pair => pair.First.SameAs(pair.Second)))
            throw new QueryException("StaleSnapshot", step);
        token.ThrowIfCancellationRequested();
        if (failure != null) throw failure;
        return hits.Select(i => after[i]).ToArray();
    }

    public string ReadValue(ControlQuery query, CancellationToken cancellationToken = default) => OnWorker(() =>
    {
        var node = Resolve(query, true, cancellationToken).Single();
        string value = Value(node).Current.Value;
        // Discard the text if the control became protected during the read.
        if (IsProtected(node.Element)) throw new QueryException("UnsupportedCapability", scopes.Length);
        return value;
    });

    // Missing password state counts as protected.
    private static bool IsProtected(AutomationElement element) =>
        element.GetCurrentPropertyValue(AutomationElement.IsPasswordProperty, true) is not false;

    public void Click(ControlQuery query, CancellationToken cancellationToken = default) =>
        Dispatch(query, null, cancellationToken);

    public void Fill(ControlQuery query, string value, CancellationToken cancellationToken = default)
    {
        ArgumentNullException.ThrowIfNull(value);
        if (value.Contains('\0') || Capture.Utf8Length(value) == null)
            throw new QueryException("InvalidQuery", scopes.Length);
        Dispatch(query, value, cancellationToken);
    }

    private ValuePattern Value(UiaNode node)
    {
        if (node.Password != false || IsProtected(node.Element) ||
            !node.Element.TryGetCurrentPattern(ValuePattern.Pattern, out var pattern))
            throw new QueryException("UnsupportedCapability", scopes.Length);
        return (ValuePattern)pattern;
    }

    private void Dispatch(ControlQuery query, string? value, CancellationToken token) => OnWorker(() =>
    {
        var node = Resolve(query, true, token).Single();
        var target = node.Element;
        int step = scopes.Length;
        if (target.GetCurrentPropertyValue(AutomationElement.IsEnabledProperty, true) is not bool enabled)
            throw new QueryException("UnsupportedCapability", step);
        if (!enabled) throw new QueryException("Disabled", step);
        if (target.Current.IsOffscreen ||
            target.Current.BoundingRectangle is not { Width: > 0, Height: > 0 } ||
            !target.TryGetClickablePoint(out _))
            throw new QueryException("NotVisible", step);

        Action dispatch;
        if (value == null)
        {
            if (!target.TryGetCurrentPattern(InvokePattern.Pattern, out var pattern))
                throw new QueryException("UnsupportedCapability", step);
            dispatch = ((InvokePattern)pattern).Invoke;
        }
        else
        {
            var pattern = Value(node);
            if (pattern.Current.IsReadOnly) throw new QueryException("NotEditable", step);
            dispatch = () => pattern.SetValue(value);
        }
        if (!node.Id.AsSpan().SequenceEqual(target.GetRuntimeId()))
            throw new QueryException("StaleSnapshot", step);
        token.ThrowIfCancellationRequested();
        try { dispatch(); }
        catch (Exception ex)
        {
            // A provider's message can repeat the submitted text. Keep only its error code.
            var cause = value == null ? ex
                : new InvalidOperationException($"The value provider failed with 0x{ex.HResult:X8}.");
            throw new QueryException("ActionOutcomeUnknown", step, cause);
        }
        return true;
    });

    private T OnWorker<T>(Func<T> work)
    {
        T result = default!;
        Exception? failure = null;
        var worker = new Thread(() =>
        {
            try { result = work(); }
            catch (Exception e) { failure = Translate(e); }
        }) { IsBackground = true, Name = "PrediQ UI Automation" };
        worker.SetApartmentState(ApartmentState.MTA);
        worker.Start();
        worker.Join();
        if (failure != null) ExceptionDispatchInfo.Throw(failure);
        return result;
    }

    private Exception Translate(Exception e)
    {
        if (e is QueryException) return e;
        // Managed UIA may raise either the typed exception or a COMException with the same HRESULT.
        var code = unchecked((uint)e.HResult) switch
        {
            0x80040201 => RootIsGone() ? "StaleScope" : "StaleSnapshot",
            0x80131505 or 0x800705B4 => "ProviderTimeout",
            0x80070005 => "AccessDenied",
            0x80040200 => "Disabled",
            0x80040202 => "NotVisible",
            0x80040204 => "UnsupportedCapability",
            _ => e switch
            {
                ElementNotAvailableException => RootIsGone() ? "StaleScope" : "StaleSnapshot",
                ObjectDisposedException => null, // For example, the caller's cancellation source.
                ExternalException or InvalidOperationException or ProxyAssemblyNotLoadedException => "ProviderFailure",
                _ => null
            }
        };
        return code == null ? e : new QueryException(code, scopes.Length, e);
    }

    private bool RootIsGone()
    {
        try
        {
            root.GetCurrentPropertyValue(AutomationElement.ProcessIdProperty);
            return false;
        }
        // Nothing may escape here. An unhandled worker exception ends the process.
        catch (Exception e)
        {
            return e is ElementNotAvailableException || unchecked((uint)e.HResult) == 0x80040201;
        }
    }
}

public static class AutomationElementExtensions
{
    /// <summary>
    /// Search an element and its descendants within its own process. Exceeding a limit raises SnapshotLimit.
    /// </summary>
    public static AutomationSearch PrediQ(this AutomationElement element,
        int maxNodes = 100_000, int maxBytes = 32 * 1024 * 1024)
    {
        ArgumentNullException.ThrowIfNull(element);
        ArgumentOutOfRangeException.ThrowIfNegativeOrZero(maxNodes);
        ArgumentOutOfRangeException.ThrowIfNegativeOrZero(maxBytes);
        return new(element, maxNodes, maxBytes);
    }
}
