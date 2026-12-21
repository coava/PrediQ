using System.Windows;

namespace PrediQ;

/// <summary>A read-only UIA control snapshot. Coordinates are physical screen pixels.</summary>
public sealed class ControlView
{
    private readonly List<ControlView> children = [];
    public IReadOnlyList<ControlView> Children { get; }
    public ControlView? Parent { get; }
    public string? Name { get; }
    public string? Role { get; }
    public string? AutomationId { get; }
    public bool? IsEnabled { get; }
    public bool? IsOffscreen { get; }
    public Rect? Bounds { get; }
    public IEnumerable<ControlView> Siblings =>
        Parent == null ? [] : Parent.Children.Where(c => c != this);
    public IEnumerable<ControlView> Ancestors
    {
        get { for (var p = Parent; p != null; p = p.Parent) yield return p; }
    }
    public IEnumerable<ControlView> Descendants
    {
        get
        {
            var stack = new Stack<ControlView>(children.AsEnumerable().Reverse());
            while (stack.TryPop(out var item))
            {
                yield return item;
                for (int i = item.children.Count - 1; i >= 0; i--) stack.Push(item.children[i]);
            }
        }
    }
    internal ControlView(UiaNode node, ControlView? parent)
    {
        (Name, Role, AutomationId, IsEnabled, IsOffscreen, Bounds) =
            (node.Name, node.Role, node.AutomationId, node.Enabled, node.Offscreen, node.Bounds);
        Children = children.AsReadOnly();
        Parent = parent;
        parent?.children.Add(this);
    }
}

/// <summary>Windows role lookup with an optional local predicate.</summary>
public sealed class ControlQuery
{
    internal string? Role { get; }
    internal string? Name { get; }
    internal Func<ControlView,bool>? Test { get; }

    private ControlQuery(string? role, string? name, Func<ControlView,bool>? test = null) =>
        (Role, Name, Test) = (role, name, test);

    public static implicit operator ControlQuery(Query query)
    {
        ArgumentNullException.ThrowIfNull(query);
        if (query.SemanticRole == null) throw new QueryException("UnsupportedCapability", -1,
            new NotSupportedException("Use a mapped role or ControlQuery.Where for Windows properties."));
        return new(query.SemanticRole, query.SemanticName);
    }
    public static ControlQuery Edit(string? name = null) => new("edit", name);
    public static ControlQuery Group(string? name = null) => new("group", name);
    public static ControlQuery Window(string? name = null) => new("window", name);
    public static ControlQuery Where(Func<ControlView,bool> predicate) =>
        new(null, null, predicate ?? throw new ArgumentNullException(nameof(predicate)));
    public ControlQuery Filter(Func<ControlView,bool> predicate)
    {
        ArgumentNullException.ThrowIfNull(predicate);
        return new(Role, Name, Test == null ? predicate : e => Test(e) && predicate(e));
    }

    // Build fresh views at each step. A callback must never see siblings or
    // ancestors of an already selected scope through a previously built view.
    internal static int[] Match(List<UiaNode> nodes, ControlQuery[] scopes, ControlQuery terminal,
        bool unique, CancellationToken token)
    {
        int root = 0, end = nodes.Count;
        for (int step = 0; step <= scopes.Length; step++)
        {
            bool last = step == scopes.Length;
            var query = last ? terminal : scopes[step];
            var views = new ControlView[end - root];
            if (query.Test != null)
                for (int i = root; i < end; i++)
                    views[i - root] = new(nodes[i], i == root ? null : views[nodes[i].Parent!.Value - root]);
            var hits = new List<int>();
            for (int i = step == 0 ? root : root + 1; i < end; i++)
            {
                token.ThrowIfCancellationRequested();
                var node = nodes[i];
                if (query.Role != null && node.Role != query.Role) continue;
                if (query.Name != null && node.Name != query.Name) continue;
                try { if (query.Test != null && !query.Test(views[i - root])) continue; }
                catch (Exception ex) { throw new QueryException("PredicateError", step, ex); }
                hits.Add(i);
                if ((!last || unique) && hits.Count > 1) throw new QueryException("AmbiguousMatch", step);
            }
            if (unique && hits.Count == 0) throw new QueryException("NoMatch", step);
            if (last || hits.Count == 0) return hits.ToArray();
            root = hits[0];
            int next = root + 1;
            while (next < end && nodes[next].Parent >= root) next++;
            end = next;
        }
        throw new InvalidOperationException();
    }
}
