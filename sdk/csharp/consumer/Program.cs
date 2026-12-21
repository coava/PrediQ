using PrediQ;
using static PrediQ.Builders;
using static PrediQ.UiAction;

static void Check(bool condition, string detail)
{
    if (!condition) throw new InvalidOperationException(detail);
}

var directory = AppContext.BaseDirectory;
var original = File.ReadAllText(Path.Combine(directory, "customers.html"));
Check(typeof(Query).Assembly.GetManifestResourceNames().Contains("PrediQ.evaluate.js"),
    "Missing embedded evaluator in PrediQ");
Check(File.Exists(Path.Combine(directory, "prediq_native.dll")), "Missing published win-x64 runtime");
using var browser = new Chrome(headless: true);

foreach (var form in new[] { "builders", "expression", "callback" })
foreach (var variant in new[] { "original", "reordered", "ambiguous" })
{
    // Keep the fixture's editor and save counter. Adjust its positional reads
    // when moving email to the first column and Pat to the second row.
    string html = original;
    var setup = variant switch {
        "reordered" => """
            const body = document.querySelector("tbody");
            body.prepend(body.rows[1]);
            for (const row of document.querySelectorAll("tr")) row.prepend(row.cells[1]);
            """,
        "ambiguous" => """
            const body = document.querySelector("tbody");
            const copy = body.rows[1].cloneNode(true);
            copy.querySelector("button").remove();
            body.append(copy);
            """,
        _ => ""
    };
    if (variant == "reordered")
        html = html.Replace("active.cells[1]", "active.cells[0]").Replace(".rows[0]", ".rows[1]");
    html = html.Replace("<script>", """
        <output id="clicks">0</output>
        <script>
        document.addEventListener("click", event => {
            if (event.target.closest("button")) {
                const counter = document.querySelector("#clicks");
                counter.value = String(Number(counter.value) + 1);
            }
        }, true);
        """ + setup);
    var file = Path.Combine(directory, $"{variant}-{form}.html");
    File.WriteAllText(file, html);
    var page = browser.Open(new Uri(file).AbsoluteUri);
    var email = "alex@example.test";
    var label = $"{form} {variant}";
    string Clicks() => page.Find(e => e.Tag == "output").Text;
    Check(Clicks() == "0" && page.FindAll(e => e.Tag == "form").Count == 0, label);
    try
    {
        var timeout = TimeSpan.FromSeconds(3);
        var button = form switch {
            "builders" => page.Within(Row().HasCell(Cell().Text(email))).Find(Button("Edit"), timeout),
            "expression" => page.Within(row => row.Tag == "tr" && row.Cells.Any(cell => cell.Text == email))
                .Find(e => e.Tag == "button" && e.Text == "Edit", timeout),
            _ => page.WithinCallback(row => row.Tag == "tr" && row.Cells.Any(cell => cell.Text == email))
                .FindCallback(e => e.Tag == "button" && e.Text == "Edit", timeout)
        };
        Check(variant != "ambiguous", "Accepted duplicate customer");
        button.Click();
    }
    catch (QueryException ex) when (variant == "ambiguous" && ex.Code == "AmbiguousMatch" && ex.Step == 0)
    {
        Check(Clicks() == "0" && page.FindAll(e => e.Tag == "form").Count == 0, label);
        Console.WriteLine($"PASS {label} | ambiguous scope | 0 clicks");
        continue;
    }
    var editor = form == "builders" ? page.Within(El("form")) : page.Within(e => e.Tag == "form");
    Check(editor.Find(e => e.Tag == "p").Text == email && Clicks() == "1", label);
    Check(editor.Find(Query.For(e => e.Tag == "input").Select(e => e.Value)) == "Seattle", label);
    if (form == "builders")
    {
        editor.Find(Input()).Fill("Salem");
        editor.Find(Button("Save")).Perform(Click());
    }
    else
    {
        editor.Find(e => e.Tag == "input").Fill("Salem");
        editor.Find(e => e.Tag == "button" && e.Text == "Save").Click();
    }
    var result = page.Find(e => e.Attr("id") == "result").Text;
    Check(result == "alex@example.test | Salem | Portland | 1 | 1" && Clicks() == "2"
        && page.FindAll(e => e.Tag == "form").Count == 0, $"{label} failed with {result}");
    Console.WriteLine($"PASS {label} | {result} | 2 clicks");
}
Generated.Check(directory);
Gates.Run(browser, directory);
