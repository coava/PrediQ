using PrediQ;

internal static class ReadsChecks
{
    internal static void Run(CdpPage page)
    {
        static void Reject(string code, string detail, Action action)
        {
            try { action(); }
            catch (QueryException e) when (e.Code == code && e.Message.Contains(detail)) { return; }
            throw new Exception($"Expected {code} mentioning {detail}");
        }

        var input = Query.For(e => e.Tag == "input");
        var summary = page.ExplainJson(input.Select(e => e.Value).Then(v => v?.ToUpperInvariant()));
        using var diagnostics = System.Text.Json.JsonDocument.Parse(summary);
        if (summary.Contains("Salem") || diagnostics.RootElement.GetProperty("rows_projected").GetInt32() != 1
            || diagnostics.RootElement.GetProperty("host_transforms").GetInt32() != 1
            || diagnostics.RootElement.GetProperty("snapshot_bytes").GetInt32() <= 0)
            throw new Exception("Unexpected extraction diagnostics");
        var dto = page.Find(input.Select(e => new { Id = e.Attr("id"), City = e.Value }));
        if (dto.Id != "city" || dto.City != "Salem" || page.LastCapture != CaptureStrategy.Projection)
            throw new Exception("Expected one typed record");
        var selected = page.Find(input.Reads(Field.Enabled).Filter(d => d["enabled"] is true)
            .Select(e => e.Value).Then(s => s!.ToUpperInvariant()));
        if (selected != "SALEM" || page.LastCapture != CaptureStrategy.Projection)
            throw new Exception("Expected hybrid output");
        if (page.Find(input.SelectCallback(e => e.Value)) != "Salem" || page.LastCapture != CaptureStrategy.FullSnapshot)
            throw new Exception("Expected local value");
        Reject("ProjectionError", "Candidate", () => page.Find(input.Select(e => e)));
        Reject("PredicateError", "value", () => page.Find(input.Reads(Field.Text)
            .Filter(d => d["value"] != null).Select(Field.Value)));
        Reject("AmbiguousMatch", "step", () => page.Find(Query.For(e => e.Tag == "button")
            .Select(Field.Text).Then<string>(_ => throw new Exception("must not execute"))));
        var plain = page.Find(e => e.Tag == "input" && e.Value == "Salem");
        if (!plain.Equals(page.Find(input.Filter(e => e.Value == "Salem")))
            || page.LastCapture != CaptureStrategy.CandidateView)
            throw new Exception("Expected a bounded candidate view");
        foreach (var (query, strategy) in new[] {
            (input.Filter(e => e.Value == "Salem"), "candidate_view"),
            (input.Reads(Field.Value).Filter(f => f["value"] is "Salem"), "projection"),
            (Query.For(e => e.Tag.StartsWith("inp") && e.Value == "Salem"), "full_snapshot")
        })
        {
            var raw = page.ExplainJson(query);
            using var json = System.Text.Json.JsonDocument.Parse(raw);
            var report = json.RootElement;
            if (raw.Contains("Salem") || report.TryGetProperty("json", out _)
                || report.GetProperty("code").GetString() != "Matched"
                || report.GetProperty("steps")[0].GetProperty("strategy").GetString() != strategy
                || report.GetProperty("snapshot_bytes").GetInt32() == 0)
                throw new Exception("Unexpected callback explanation " + strategy);
        }
        var projected = page.Find(input.Reads(Field.Value).Filter(f => f["value"] is "Salem"));
        if (!plain.Equals(projected) || page.LastCapture != CaptureStrategy.Projection)
            throw new Exception("Expected equivalent typed and projected results");
        Reject("InvalidQuery", "at least one", () => input.Reads());
        Reject("InvalidQuery", "value", () => input.Reads(Field.Value, Field.Attr("value")));
        Reject("InvalidQuery", "bad name", () => input.Reads(Field.Attr("bad name")));
        Reject("PredicateError", "typo", () => page.Find(
            input.Reads(Field.Value).Filter(f => f["typo"] is null), TimeSpan.FromSeconds(2)));
        Reject("PredicateError", "typo", () => page.Find(input.Reads(Field.Value).Filter(f => {
            try { _ = f["typo"]; } catch (InvalidOperationException) { }
            return true;
        })));
        Reject("AmbiguousMatch", "step", () => page.Find(Query.For(e => e.Tag == "button")
            .Reads(Field.Text).Filter(f => f["text"] is "Edit")));
        var fallback = Query.For(e => e.Tag.StartsWith("inp"))
            .Reads(Field.Value, Field.Enabled).Filter(f => f["value"] is "Salem");
        if (page.FindAll(fallback).Count != 1 || page.LastCapture != CaptureStrategy.FullSnapshot)
            throw new Exception("Expected one fallback match");
        Reject("PredicateError", "missing", () => page.Find(Query.For(e => e.Tag.StartsWith("inp"))
            .Reads(Field.Value).Filter(f => f["missing"] is null)));
        Console.WriteLine("Reads checks passed");
    }
}
