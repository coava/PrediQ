using System.Diagnostics.Metrics;
using System.Windows.Automation;

namespace PrediQ;

// Subscribe and unsubscribe on the same automation worker. Events are hints:
// every wake-up starts a fresh lookup and polling covers missed notifications.
internal sealed class ChangeSignal : IDisposable
{
    private static readonly UpDownCounter<long> Active =
        Capture.Meter.CreateUpDownCounter<long>("prediq.uia.active_subscriptions");
    private readonly AutomationElement root;
    private readonly AutoResetEvent changed = new(false);
    private readonly StructureChangedEventHandler handler;
    private bool listening;

    internal ChangeSignal(AutomationElement root, bool enabled)
    {
        this.root = root;
        handler = Notify;
        if (!enabled) return;
        try
        {
            Automation.AddStructureChangedEventHandler(root, TreeScope.Subtree, handler);
            listening = true;
        }
        catch (Exception)
        {
            // Events are optional. Resolve reports provider errors and polling covers changes.
            return;
        }
        Active.Add(1);
    }

    private void Notify(object sender, StructureChangedEventArgs args)
    {
        try { changed.Set(); }
        catch (ObjectDisposedException) { } // A notification was already queued.
    }

    internal void Wait(TimeSpan remaining, CancellationToken token)
    {
        if (remaining > TimeSpan.Zero)
            WaitHandle.WaitAny([changed, token.WaitHandle], (int)Math.Min(100, Math.Ceiling(remaining.TotalMilliseconds)));
        token.ThrowIfCancellationRequested();
    }

    public void Dispose()
    {
        try
        {
            if (listening)
            {
                Automation.RemoveStructureChangedEventHandler(root, handler);
                Active.Add(-1);
            }
        }
        // A closing provider can fail here in many ways. Throwing would replace the
        // lookup's own result or error, so leave the subscription counted as active.
        catch (Exception) { }
        finally { changed.Dispose(); }
    }
}
