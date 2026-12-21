using PrediQ;
using System.Text.Json;

internal static class ReplayChecks
{
    internal static void Run(Chrome browser, CdpPage page)
    {
        var customer = page.Within(e => e.Tag == "tr" && e.Cells.Any(c => c.Text == "alex@example.test"));
        var query = customer.Request(e => e.Tag == "button" && e.Text == "Edit");
        var decoded = PortableQuery.FromJson(query.ToJson());
        if (decoded.ToJson() != query.ToJson()) throw new Exception("IR changed after decoding");
        using var report = JsonDocument.Parse(customer.ExplainJson(e => e.Tag == "button"));
        if (report.RootElement.GetProperty("code").GetString() != "Matched")
            throw new Exception("Unexpected live explanation");
        var original = browser.Capture();
        var answer = original.Replay(query);
        var path = Path.GetTempFileName();
        try
        {
            original.Save(path);
            var copy = Snapshot.Load(path);
            if (copy.ToJson() != original.ToJson() || !copy.CheckAnswer(decoded, answer))
                throw new Exception("Replay failed");
            if (copy.CheckAnswer(page.Request(e => e.Tag == "button"), answer))
                throw new Exception("Wrong query was accepted");
            try
            {
                PortableQuery.FromJson("{}");
                throw new Exception("Invalid query was accepted");
            }
            catch (QueryException e) when (e.Code == "InvalidQuery") {}
        }
        finally { File.Delete(path); }
        Console.WriteLine("C# query, explain and snapshot replay checks passed");
    }
}
