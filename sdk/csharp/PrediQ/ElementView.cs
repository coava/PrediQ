using System.Text.Json;
using System.Collections.ObjectModel;

namespace PrediQ;

public sealed class ElementView
{
    private readonly List<ElementView> children = [];
    public string Tag { get; }
    public string Text { get; }
    public string? Value { get; }
    public bool IsVisible { get; }
    public bool IsEnabled { get; }
    public IReadOnlyDictionary<string,string> Attributes { get; }
    public ElementView? Parent { get; private set; }
    private ElementView? permittedChild;
    private bool denied;
    public IEnumerable<ElementView> Children
    {
        get
        {
            foreach (var child in children)
            {
                if (permittedChild != null && child != permittedChild)
                {
                    denied = true;
                    throw new InvalidOperationException("outside candidate view");
                }
                yield return child;
            }
        }
    }
    internal bool Test(Func<ElementView,bool> filter)
    {
        for (var n = this; n.Parent != null; n = n.Parent) n.Parent.permittedChild = n;
        try
        {
            var match = filter(this);
            if (Ancestors.Any(a => a.denied)) throw new InvalidOperationException("outside candidate view");
            return match;
        }
        finally { foreach (var a in Ancestors) a.permittedChild = null; }
    }
    public IEnumerable<ElementView> Cells => Children.Where(c => Tag == "tr" && c.Tag is "td" or "th");
    public IEnumerable<ElementView> Ancestors {
        get { for (var p = Parent; p != null; p = p.Parent) yield return p; }
    }
    public ElementView? Row => Ancestors.FirstOrDefault(e => e.Tag == "tr");
    public string? Attr(string name) => Attributes.GetValueOrDefault(name);
    public string Name => Attr("aria-label") ?? Text;
    public bool HasClass(string token) =>
        Attr("class")?.Split([' ', '\t', '\r', '\n', '\f'], StringSplitOptions.RemoveEmptyEntries).Contains(token) == true;
    public long? ChildIndex => Parent?.Children.TakeWhile(e => e != this).LongCount() + 1;
    public long? TypeIndex => Parent?.Children.TakeWhile(e => e != this).LongCount(e => e.Tag == Tag) + 1;
    public IEnumerable<ElementView> Siblings => Parent?.Children.Where(e => e != this) ?? [];
    public IEnumerable<ElementView> PreviousSiblings => Parent?.Children.TakeWhile(e => e != this).Reverse() ?? [];
    public IEnumerable<ElementView> NextSiblings => Parent?.Children.SkipWhile(e => e != this).Skip(1) ?? [];
    public IEnumerable<ElementView> PreviousThroughSameTag
    {
        get
        {
            foreach (var e in PreviousSiblings)
            {
                yield return e;
                if (e.Tag == Tag) yield break;
            }
        }
    }
    public IEnumerable<ElementView> Descendants
    {
        get
        {
            var stack = new Stack<ElementView>(Children.Reverse());
            while (stack.TryPop(out var node))
            {
                yield return node;
                foreach (var child in node.Children.Reverse()) stack.Push(child);
            }
        }
    }
    internal int Index { get; }

    internal ElementView(JsonElement record, int index, List<ElementView> nodes)
    {
        Index = index;
        Tag = record.GetProperty("tag").GetString()!;
        Text = record.TryGetProperty("text", out var text) ? text.GetString()! : "";
        if (!record.TryGetProperty("attributes", out var attrs))
        {
            Attributes = new ReadOnlyDictionary<string,string>(new Dictionary<string,string>());
        }
        else
        {
        Value = record.GetProperty("value").GetString();
        IsVisible = record.GetProperty("visible").GetBoolean();
        IsEnabled = record.GetProperty("enabled").GetBoolean();
        Attributes = new ReadOnlyDictionary<string,string>(
            attrs.Deserialize<Dictionary<string,string>>()!);
        }
        if (record.TryGetProperty("parent", out var id))
        {
            Parent = nodes[int.Parse(id.GetString()!)];
            Parent.children.Add(this);
        }
    }

    internal void MakeRoot() => Parent = null;
}
