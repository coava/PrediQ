using PrediQ;
using static PrediQ.Builders;
using System.Text.Json;

internal static class Gates
{
    static void Check(bool pass, string detail)
    {
        if (!pass) throw new InvalidOperationException(detail);
    }

    static void Reject(string code, Action attempt, int? step = null)
    {
        try { attempt(); }
        catch (QueryException e) when (e.Code == code && (step == null || e.Step == step))
        {
            Check(!e.ToJson().Contains("private-marker"), "Error leaked data");
            return;
        }
        throw new Exception($"Expected {code}");
    }

    static void Boundaries(Chrome browser, CdpPage page)
    {
        void Logged(string value) => page.Find(El("p").Id("log").Text(value), TimeSpan.FromSeconds(5));
        var edit = Button("Edit");
        var orders = page.Within(El("my-orders")).Shadow();
        Check(page.FindAll(edit).Count == 1 && orders.FindAll(edit).Count == 2, "Shadow root isolation");
        Reject("AmbiguousMatch", () => orders.Find(edit), 2);
        orders.Within(Row().HasCell(Cell().Text("pat@example.test"))).Find(edit).Click();
        Logged("pat");
        orders.Within(Row().Filter(e => e.Attr("data-cents") == "4000")).Find(edit).Click();
        Logged("alex");
        Reject("AmbiguousMatch", () => orders.Within(Row().Filter(_ => true)).Find(edit), 2);
        orders.WithinCallback(e => e.Attr("data-cents") == "25000").Find(edit.Filter(e => e.IsEnabled)).Click();
        Logged("pat");
        Check(orders.Find(El("h2").Filter(e => e.Parent!.Tag == "#shadow-root")).Text == "Orders", "Shadow parent");
        Check(orders.FindAll(Row().Select(e => e.Attr("data-cents"))).SequenceEqual(["4000", "25000"]), "Shadow values");
        orders.Find(Input()).Fill("new");
        Check(orders.Find(Input().Select(e => e.Value)) == "new", "Shadow fill");

        var pay = page.Within(El("iframe").Attr("name", "payment")).Frame();
        pay.Find(Button("Pay")).Click();
        Logged("pay");
        pay.Within(El("pay-extra")).Shadow().Find(edit.Filter(e => e.Text == "Edit")).Click();
        Logged("extra");
        pay.Within(El("iframe")).Frame().Find(Button("Deep")).Click();
        Logged("1");
        Check(JsonDocument.Parse(pay.ExplainJson(Button("Pay"))).RootElement.GetProperty("steps").GetArrayLength() == 3,
            "Frame explanation");
        Reject("BoundaryNotFound", () => page.Within(El("my-closed")).Shadow().Find(edit), 1);
        Reject("BoundaryNotFound", () => page.Within(El("p")).Frame().FindAll(edit), 1);
        Reject("Timeout", () => page.Within(El("p")).Frame().Find(edit, TimeSpan.FromMilliseconds(150)));
        Reject("InvalidQuery", () => page.Shadow());
        Reject("InvalidQuery", () => orders.Frame());
        Reject("UnsupportedCapability",
            () => page.WithinCallback(e => e.Tag == "my-orders").Shadow().Find(edit.Filter(_ => true)), 0);

        // Local callbacks keep the steps that the browser resolved for them.
        JsonElement Explained(CdpPage root) =>
            JsonDocument.Parse(root.ExplainJson(Button("Edit").Filter(e => e.IsEnabled))).RootElement;
        var full = JsonDocument.Parse(page.Within(El("my-orders")).Shadow().WithinCallback(e => e.Tag == "table")
            .ExplainJson(edit)).RootElement;
        Check(full.GetProperty("steps").GetArrayLength() == 4 && full.GetProperty("browser_requests").GetInt32() == 2
            && full.GetProperty("steps")[1].GetProperty("strategy").GetString() == "boundary", "Callback explanation");
        Check(Explained(orders).GetProperty("steps").GetArrayLength() == 3, "Candidate explanation");
        var ambiguous = JsonDocument.Parse(page.Within(AnyEl()).Shadow().WithinCallback(_ => true)
            .ExplainJson(edit)).RootElement;
        Check(ambiguous.GetProperty("code").GetString() == "AmbiguousMatch"
            && ambiguous.GetProperty("steps").GetArrayLength() == 1, "Ambiguous host explanation");
        Check(page.Within(El("absent")).Shadow().FindAll(Query.For(e => e.Tag == "b").Filter(_ => true)).Count == 0,
            "Absent host collection");

        foreach (var select in new[] { El("h2").Select(e => e.Text), El("h2").Select(e => e.Text!.Trim()) })
        {
            var report = JsonDocument.Parse(orders.ExplainJson(select)).RootElement;
            Check(report.GetProperty("code").GetString() == "Matched"
                && report.GetProperty("steps").GetArrayLength() == 3, "Selection explanation");
            report = JsonDocument.Parse(page.Within(El("my-closed")).Shadow().ExplainJson(select)).RootElement;
            Check(report.GetProperty("code").GetString() == "BoundaryNotFound"
                && report.GetProperty("step").GetInt32() == 1
                && report.GetProperty("strategy").ValueKind == JsonValueKind.Null, "Selection boundary failure");
        }

        CdpPage Go(string html) { browser.Open("data:text/html," + html); return page; }
        Go("<iframe srcdoc='<h2>Pay</h2>'></iframe>");
        var paid = page.Within(El("iframe")).Frame();
        paid.Find(El("h2"), TimeSpan.FromSeconds(5));
        foreach (var json in new[] { paid.ExplainJson(El("h2").Select(e => e.Text)),
            paid.ExplainJson(El("h2").Select(e => e.Text!.Trim())),
            page.Within(El("iframe")).Frame().WithinCallback(e => e.Tag == "body").ExplainJson(El("h2")) })
            Check(JsonDocument.Parse(json).RootElement.GetProperty("browser_requests").GetInt32() == 5, json);
        foreach (var lost in new[] { "root.host", "root.firstChild" })
        {
            Go($"<x-a></x-a><button onclick={lost}.remove()>Drop</button><script>"
                + "root=document.querySelector('x-a').attachShadow({mode:'open'});"
                + "root.innerHTML='<section><hr></section>'</script>");
            var dropped = false;
            Reject("StaleSnapshot", () => page.Within(El("x-a")).Shadow().Within(El("section"))
                .ExplainJson(El("hr").Filter(_ =>
                {
                    if (!dropped) { dropped = true; page.Find(Button("Drop")).Click(); }
                    return false;
                }).Select(e => e.Tag)));
        }
        Go("<x-a></x-a><button onclick=swap()>Swap</button><script>const root=()=>document.querySelector('x-a');"
            + "root().attachShadow({mode:'open'}).innerHTML='<b>Same</b>';function swap(){const old=root(),"
            + "next=document.createElement('x-a');next.attachShadow({mode:'open'})"
            + ".append(...old.shadowRoot.childNodes);old.replaceWith(next)}</script>");
        var swapped = false;
        Reject("StaleSnapshot", () => page.Within(El("x-a")).Shadow().FindCallback(e =>
        {
            if (!swapped) { swapped = true; page.Find(Button("Swap")).Click(); }
            return e.Tag == "b";
        }));
        Go("<iframe srcdoc='<button>Go</button>'></iframe><button onclick=\"document.querySelector('iframe')"
            + ".srcdoc='<button>Go</button><button>Go</button><i>new</i>'\">Reload</button>");
        var frame = page.Within(El("iframe")).Frame();
        var go = frame.Find(Button("Go"), TimeSpan.FromSeconds(5));
        page.Find(Button("Reload")).Click();
        frame.Find(El("i"), TimeSpan.FromSeconds(5));
        Reject("AmbiguousMatch", () => frame.Find(Button("Go")), 2);
        Reject("StaleSnapshot", go.Click);
        Console.WriteLine("PASS shadow roots and frames");
    }

    internal static void Run(Chrome browser, string directory)
    {
        string Read(string file) => File.ReadAllText(Path.Combine(directory, file));
        using var manifest = JsonDocument.Parse(Read("gates.json"));
        var cases = manifest.RootElement;
        // One tab is shared, so this runs before the page used below opens.
        Boundaries(browser, browser.Open(new Uri(Path.Combine(directory, "boundaries.html")).AbsoluteUri));
        var page = browser.Open(new Uri(Path.Combine(directory, "gates.html")).AbsoluteUri);
        BuilderVectors.Check(page);
        var ordered = page.Find(Query.For(e => e.Attr("data-key") == "q7")
            .Select(e => new { Name = e.Text, Href = e.Attr("href") }));
        Check(page.LastCapture == CaptureStrategy.Projection && ordered.Name == "保存 Ω" && ordered.Href == null,
            "Live record fields");
        Check(JsonSerializer.SerializeToElement(ordered).EnumerateObject().Select(p => p.Name)
            .SequenceEqual(new[] { "Name", "Href" }), "Live record order");

        var customers = Snapshot.FromJson(Read("customers.json"));
        var offline = new SnapshotPage(customers);
        foreach (var target in new[] { Button("Edit"), Button("Edit").Filter(_ => true) })
        {
            Reject("UnsupportedCapability",
                () => offline.Within(El("table")).Shadow().Within(El("table")).Shadow().Find(target), 1);
            Reject("UnsupportedCapability",
                () => offline.WithinCallback(_ => true).Within(El("table")).Shadow().Find(target), 2);
        }
        var alexButton = Button("Edit").InRow(Row().HasCell(Cell().Text("alex@example.test")));
        Check(offline.Find(alexButton.Filter(e => e.IsEnabled)) == "alex-edit", "Offline typed Filter");
        Check(offline.Find(alexButton.Reads(Field.Text).Filter(p => p["text"] is "Edit")) == "alex-edit",
            "Offline declared reads");
        var projected = PortableQuery.FromJson("""
            {"version":2,"operation":"find_all","scopes":[],
             "predicate":{"op":"eq","left":{"field":"tag"},"right":{"type":"string","value":"button"}},
             "select":{"kind":"record","fields":[
                {"key":"name","source":{"field":"text"}},
                {"key":"href","source":{"field":"attr","name":"href"}}]}}
            """);
        var answer = customers.Replay(PortableQuery.FromJson(projected.ToJson()));
        const string expectedRow = """{"name":"Edit","href":null}""";
        const string swappedRow = """{"href":null,"name":"Edit"}""";
        Check(answer.Contains(expectedRow) && customers.CheckAnswer(projected, answer), "Record replay order");
        Check(!customers.CheckAnswer(projected, answer.Replace(expectedRow, swappedRow)),
            "Native answer check accepted reordered keys");
        Console.WriteLine("PASS projected field order | C# live, replay and answer verification");
        foreach (var vector in cases.GetProperty("vectors").EnumerateArray())
        {
            var snapshot = Snapshot.FromJson(Read(vector.GetProperty("snapshot").GetString()!));
            string text = vector.GetProperty("text").GetString()!;
            var query = page.Request(e => e.Tag == "button" && e.Text == text, "find_all");
            using var replay = JsonDocument.Parse(snapshot.Replay(query));
            Check(JsonElement.DeepEquals(replay.RootElement.GetProperty("outcome").GetProperty("ids"),
                vector.GetProperty("ids")), "Snapshot identity/order");
        }
        string alex = Read("alex.query.json");
        Check(Snapshot.FromJson(Read("customers.json")).CheckAnswer(PortableQuery.FromJson(alex),
            Read("alex.answer.json")), "Recorded Alex identity");

        string label = cases.GetProperty("label").GetString()!;
        var typed = Query.For(e => e.Tag == "button" && e.Text == label);
        Func<ElementView,bool> local = e => e.Tag == "button" && e.Text == label;
        void Compare(Query query, CaptureStrategy expected, string key = "ordered")
        {
            var hits = page.FindAll(query);
            Check(page.LastCapture == expected, $"Expected {expected}, observed {page.LastCapture}");
            using var explanation = JsonDocument.Parse(page.ExplainJson(query));
            var strategy = explanation.RootElement.GetProperty("steps")[0].GetProperty("strategy").GetString();
            Check(strategy == (expected switch {
                CaptureStrategy.None => "browser_predicate",
                CaptureStrategy.CandidateView => "candidate_view",
                CaptureStrategy.Projection => "projection",
                _ => "full_snapshot"
            }), $"Unexpected execution plan {strategy}");
            var ids = cases.GetProperty(key).EnumerateArray().Select(v => v.GetString()).ToArray();
            Check(hits.Count == ids.Length, "Wrong result count");
            for (int i = 0; i < ids.Length; ++i)
            {
                var id = ids[i];
                Check(hits[i].Equals(page.Find(e => e.Attr("data-key") == id)), "Wrong handle/order");
            }
        }
        Compare(typed, CaptureStrategy.None);
        Compare(Button(label), CaptureStrategy.None);
        var seen = new List<string>();
        Func<ElementView,bool> rule = e => { seen.Add(e.Attr("data-key")!); return true; };
        var filtered = page.FindAll(El("button").Filter(rule).Text(label));
        Check(page.LastCapture == CaptureStrategy.CandidateView && filtered.Count == 3
            && seen.SequenceEqual(new[] { "q7", "b1", "x2" }), "Filter must run once per typed survivor in order");
        seen.Clear();
        var projectedHits = page.FindAll(El("button").Reads(Field.Attr("data-key")).Filter(fields => {
            seen.Add((string)fields["data-key"]!);
            return true;
        }).Text(label));
        Check(page.LastCapture == CaptureStrategy.Projection && projectedHits.SequenceEqual(filtered)
            && seen.SequenceEqual(new[] { "q7", "b1", "x2" }), "Reads must run once per typed survivor in order");
        Compare(Button(label).Filter(e => e.Attr("data-note") == null), CaptureStrategy.CandidateView, "missingNote");
        Compare(Button(label).Reads(Field.Attr("data-note")).Filter(f => f["data-note"] == null),
            CaptureStrategy.Projection, "missingNote");
        Compare(Query.For(e => local(e)), CaptureStrategy.FullSnapshot);
        Compare(Query.For(e => e.Tag == "button").Filter(local), CaptureStrategy.CandidateView);
        Compare(typed.Reads(Field.Attr("data-note")).Filter(f => f["data-note"] == null),
            CaptureStrategy.Projection, "missingNote");
        Compare(Query.For(e => local(e) && e.Attr("data-note") == null), CaptureStrategy.FullSnapshot, "missingNote");
        var old = page.Within(e => e.Tag == "tr" && e.Attr("id") == "owner").Find(typed);
        Check(old.Equals(page.Find(e => e.Attr("data-key") == "q7")), "Nearest row");
        Check(old.Equals(page.WithinCallback(e => e.Attr("id") == "owner").FindCallback(local)), "Local nearest row");
        Reject("AmbiguousMatch", () => page.Within(e => e.Tag == "tr").FindAll(typed), 0);
        Reject("AmbiguousMatch", () => page.Find(typed), 0);
        Reject("NoMatch", () => page.Find(e => e.Tag == "footer"), 0);
        Reject("Timeout", () => page.Find(e => e.Tag == "footer", TimeSpan.FromMilliseconds(120)));
        Check(page.FindAll(e => e.Tag == "footer").Count == 0, "Empty result");

        string wanted = "q7";
        Func<ElementView,bool> captured = e => e.Attr("data-key") == wanted;
        foreach (var key in new[] { "q7", "x2" })
        {
            wanted = key;
            Check(page.FindCallback(captured).Equals(page.Find(typed.Filter(captured))), "Stale closure");
        }
        Func<ElementView,bool> guarded = e => e.Attr("data-note")!.Length == 0;
        Check(page.FindCallback(e => local(e) && e.Attr("data-note") != null && guarded(e))
            .Equals(page.FindCallback(captured)), "Lost short circuit");
        Console.WriteLine("PASS gates 2-3 | shared vectors, DOM identity and four observed plans");

        Reject("ProtocolMismatch", () => PortableQuery.FromJson(alex.Replace("\"version\": 1", "\"version\": 99")));
        Reject("InvalidQuery", () => PortableQuery.FromJson(alex.Replace("\"find\"", "\"click\"")));
        Check(!page.ExplainJson(e => e.Text == "private-marker").Contains("private-marker"), "Literal leak");
        Check(!browser.Capture().ToJson().Contains("private-marker"), "Password leak");
        Check(page.FindAll(Query.For(e => e.Tag == "input").Select(Field.Value)).SequenceEqual(new object?[]{null,null}),
            "Protected values");
        page.Find(e => e.Attr("id") == "replace").Click();
        Reject("StaleSnapshot", old.Click);
        var overflow = browser.Open("data:text/html,<body><script>document.body.innerHTML='<i></i>'.repeat(100001)</script>");
        Reject("SnapshotLimit", () => browser.Capture());
        Reject("StaleSnapshot", () => _ = old.Text);
        browser.Dispose();
        try { _ = browser.Title; throw new Exception("Closed native session accepted a call"); }
        catch (ObjectDisposedException) {}
        Console.WriteLine("PASS gate 4 | protocol, limits, redaction, invalidation and closed session");
    }
}
