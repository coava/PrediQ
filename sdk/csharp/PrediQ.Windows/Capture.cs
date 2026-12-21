using System.Text;
using System.Diagnostics.Metrics;
using System.Windows.Automation;

namespace PrediQ;

internal sealed record UiaNode(int? Parent, string? Role, string? Name, int[] Id, AutomationElement Element,
    string? AutomationId, bool? Enabled, bool? Offscreen, System.Windows.Rect? Bounds, bool? Password)
{
    internal bool SameAs(UiaNode other) => Parent == other.Parent && Role == other.Role
        && Name == other.Name && Id.AsSpan().SequenceEqual(other.Id)
        && AutomationId == other.AutomationId && Enabled == other.Enabled && Offscreen == other.Offscreen
        && Bounds == other.Bounds && Password == other.Password && Automation.Compare(Element, other.Element);
}

/// Bounded control-view capture. Call only on an MTA worker.
internal sealed class Capture(AutomationElement root, int maxNodes, int maxBytes, int step, CancellationToken token)
{
    private static readonly UTF8Encoding StrictUtf8 = new(false, true);
    internal static readonly Meter Meter =new("PrediQ.Windows");
    private static readonly Counter<long> Walks = Meter.CreateCounter<long>("prediq.uia.walker_calls");
    private static readonly Counter<long> PropertiesRead = Meter.CreateCounter<long>("prediq.uia.properties_requested");
    // The raw walker returns true children, so a sibling step can never leave the root.
    // The control-view walker can climb out of a root that is not itself a control.
    private readonly TreeWalker walker = TreeWalker.RawViewWalker;
    private readonly CacheRequest properties = Properties();
    private const int PropertyCount = 13;

    private static CacheRequest Properties()
    {
        var request = new CacheRequest
        {
            TreeScope = TreeScope.Element,
            TreeFilter = Automation.RawViewCondition,
            AutomationElementMode = AutomationElementMode.Full
        };
        request.Add(AutomationElement.ControlTypeProperty);
        request.Add(AutomationElement.NameProperty);
        request.Add(AutomationElement.AutomationIdProperty);
        request.Add(AutomationElement.IsEnabledProperty);
        request.Add(AutomationElement.IsOffscreenProperty);
        request.Add(AutomationElement.IsPasswordProperty);
        request.Add(AutomationElement.BoundingRectangleProperty);
        request.Add(AutomationElement.ProcessIdProperty);
        request.Add(AutomationElement.IsControlElementProperty);
        request.Add(AutomationElement.IsDialogProperty);
        request.Add(AutomationElement.IsGridItemPatternAvailableProperty);
        request.Add(AutomationElement.IsTableItemPatternAvailableProperty);
        request.Add(WindowPattern.IsModalProperty);
        return request;
    }

    internal static int? Utf8Length(string value)
    {
        try { return StrictUtf8.GetByteCount(value); }
        catch (EncoderFallbackException) { return null; }
    }

    internal List<UiaNode> Read()
    {
        RequireAttached();
        var first = root.GetUpdatedCache(properties);
        PropertiesRead.Add(PropertyCount);
        var process = Get(first, AutomationElement.ProcessIdProperty);
        if (process is not int pid || pid <= 0) throw new QueryException("UnsupportedCapability", step);
        var nodes = new List<UiaNode>();
        var pending = new Stack<(AutomationElement Element, int? Parent)>();
        pending.Push((first, null));
        int visited = 0;
        long bytes = 0;
        while (pending.TryPop(out var next))
        {
            token.ThrowIfCancellationRequested();
            if (++visited > maxNodes) throw new QueryException("SnapshotLimit", step);
            var (element, parent) = next;
            bool isRoot = nodes.Count == 0;
            if (!isRoot) Walks.Add(1);
            if (!isRoot && walker.GetNextSibling(element, properties) is { } sibling)
            {
                PropertiesRead.Add(PropertyCount);
                pending.Push((sibling, parent));
            }
            // Like a frame, content hosted from another process needs its own explicit root.
            if (!Equals(Get(element, AutomationElement.ProcessIdProperty), process)) continue;
            if (!isRoot && Equals(Get(element, AutomationElement.ControlTypeProperty), ControlType.Window)) continue;

            // WinForms providers can omit IsControlElement when it has UIA's
            // default value. Use the control-view default only for membership.
            if (isRoot || element.Cached.IsControlElement)
            {
                var name = Get(element, AutomationElement.NameProperty) as string;
                // Ill-formed text cannot cross the JSON boundary exactly, so it stays unknown.
                if (name != null && Utf8Length(name) is var length)
                {
                    if (length == null) name = null;
                    bytes += length ?? 0;
                    if (bytes > maxBytes) throw new QueryException("SnapshotLimit", step);
                }
                var id = element.GetRuntimeId();
                if (id is not { Length: > 0 }) throw new QueryException("UnsupportedCapability", step,
                    new InvalidOperationException("The provider supplies no runtime identity."));
                var automationId = Get(element, AutomationElement.AutomationIdProperty) as string;
                bytes += (automationId == null ? 0 : Utf8Length(automationId) ?? 0) + id.Length * 4L + 64;
                if (bytes > maxBytes) throw new QueryException("SnapshotLimit", step);
                nodes.Add(new(parent, Role(element), name, id, isRoot ? root : element,
                    automationId, Get(element, AutomationElement.IsEnabledProperty) as bool?,
                    Get(element, AutomationElement.IsOffscreenProperty) as bool?,
                    Get(element, AutomationElement.BoundingRectangleProperty) as System.Windows.Rect?,
                    Get(element, AutomationElement.IsPasswordProperty) as bool?));
                parent = nodes.Count - 1;
            }
            Walks.Add(1);
            if (walker.GetFirstChild(element, properties) is { } child)
            {
                PropertiesRead.Add(PropertyCount);
                pending.Push((child, parent));
            }
        }
        return nodes;
    }

    // Some providers keep answering for a control already removed from its window.
    // Check each link up to the desktop in both directions.
    private void RequireAttached()
    {
        var desktop = AutomationElement.RootElement;
        if (Automation.Compare(root, desktop)) throw new QueryException("UnsupportedCapability", step,
            new InvalidOperationException("Start from an application window or element, not the desktop."));
        var node = root;
        int visited = 0;
        while (true)
        {
            token.ThrowIfCancellationRequested();
            Walks.Add(1);
            var parent = walker.GetParent(node) ?? throw new QueryException("StaleScope", step);
            if (Automation.Compare(parent, desktop)) return;
            Walks.Add(1);
            var child = walker.GetFirstChild(parent);
            while (true)
            {
                if (++visited > maxNodes) throw new QueryException("SnapshotLimit", step);
                if (child == null) throw new QueryException("StaleScope", step);
                if (Automation.Compare(child, node)) break;
                Walks.Add(1);
                child = walker.GetNextSibling(child);
            }
            node = parent;
        }
    }

    // Returns NotSupported, rather than a default, when the provider omits a property.
    private static object Get(AutomationElement element, AutomationProperty property) =>
        element.GetCachedPropertyValue(property, true);

    private static string? Role(AutomationElement element)
    {
        if (Get(element, AutomationElement.IsDialogProperty) is true) return "dialog";
        var type = Get(element, AutomationElement.ControlTypeProperty) as ControlType;
        if (type == ControlType.Button) return "button";
        if (type == ControlType.Hyperlink) return "link";
        if (type == ControlType.CheckBox) return "checkbox";
        if (type == ControlType.Group) return "group";
        if (type == ControlType.Window)
            return Get(element, WindowPattern.IsModalProperty) is true ? "dialog" : "window";

        // Browsers expose both rows and cells as DataItem. Only cells are table items.
        bool tableItem = Get(element, AutomationElement.IsTableItemPatternAvailableProperty) is true;
        if (tableItem && (type == ControlType.Custom || type == ControlType.DataItem
            || type == ControlType.Text || type == ControlType.Edit)) return "cell";
        if (type == ControlType.DataItem && !tableItem
            && Get(element, AutomationElement.IsGridItemPatternAvailableProperty) is not true) return "row";
        if (type == ControlType.Edit) return "edit";
        return null;
    }
}
