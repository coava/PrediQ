using System.Text.Json;

namespace PrediQ;

public sealed class PortableQuery
{
    private readonly string json;
    private PortableQuery(string json) => this.json = json;
    public static PortableQuery FromJson(string query) =>
        new(Native.Offline(new { op = "query", query }).GetString()!);
    public string ToJson() => json;
}

public sealed class Snapshot
{
    private readonly string snapshot;
    private Snapshot(string json) => snapshot = json;
    public static Snapshot FromJson(string snapshot) =>
        new(Native.Offline(new { op = "normalize", snapshot }).GetString()!);
    public static Snapshot Load(string path)
    {
        if (new FileInfo(path).Length > 32 * 1024 * 1024) throw new QueryException("SnapshotLimit", -1);
        return FromJson(File.ReadAllText(path));
    }
    public string ToJson() => snapshot;
    public void Save(string path) => File.WriteAllText(path, snapshot);
    public string Replay(PortableQuery proposal) =>
        Native.Offline(new { op = "replay", snapshot, query = proposal.ToJson() }).GetRawText();
    public bool CheckAnswer(PortableQuery proposal, string recordedAnswer)
    {
        using var answer = JsonDocument.Parse(recordedAnswer);
        return Native.Offline(new { op = "check", snapshot, query = proposal.ToJson(),
            answer = answer.RootElement }).GetBoolean();
    }
}
