using System.Text.Json;
using System.Text.Json.Nodes;

namespace PrediQ;

/// Evaluate SDK expressions on an immutable snapshot. Results are snapshot IDs.
public sealed class SnapshotPage : Search<string, SnapshotPage>
{
    private readonly Snapshot snapshot;
    public SnapshotPage(Snapshot snapshot) : this(snapshot, []) {}
    private SnapshotPage(Snapshot snapshot, Predicate[] scopes) : base(scopes) => this.snapshot = snapshot;
    private protected override bool SupportsHybridCapture => false;
    private protected override bool SupportsBoundaries => false;
    private protected override SnapshotPage Scope(Predicate[] scopes) => new(snapshot, scopes);

    private protected override (string[] Items, string? Json, string[] Owners) Run(object request)
    {
        var wire = JsonSerializer.SerializeToNode(request)!.AsObject();
        if (wire["operation"]!.GetValue<string>() == "capture")
        {
            // ElementView uses parent ordinals. Keep the original IDs separately.
            var records = JsonNode.Parse(snapshot.ToJson())!["nodes"]!.AsArray();
            var ids = records.Select(n => n!["id"]!.GetValue<string>()).ToArray();
            var index = ids.Select((id,i) => (id,i)).ToDictionary(p => p.id, p => p.i);
            foreach (var node in records)
            {
                var record = node!.AsObject();
                if (record["parent"] is JsonNode parent)
                    record["parent"] = index[parent.GetValue<string>()].ToString(System.Globalization.CultureInfo.InvariantCulture);
                else record.Remove("parent");
            }
            return (ids, records.ToJsonString(), []);
        }
        wire.Remove("wait_ms");
        var query = PortableQuery.FromJson(wire.ToJsonString());
        using var replay = JsonDocument.Parse(snapshot.Replay(query));
        var outcome = replay.RootElement.GetProperty("outcome");
        if (!outcome.TryGetProperty("ids", out var matches))
        {
            var step = outcome.GetProperty("step");
            throw new QueryException(outcome.GetProperty("code").GetString()!,
                step.TryGetProperty("index", out var i) ? i.GetInt32() : wire["scopes"]!.AsArray().Count);
        }
        return (matches.Deserialize<string[]>()!,
            outcome.TryGetProperty("values", out var values) ? values.GetRawText() : null, []);
    }
}
