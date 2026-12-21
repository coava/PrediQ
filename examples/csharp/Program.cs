using PrediQ;

var root = Path.GetFullPath(Path.Combine(AppContext.BaseDirectory, "../../../../.."));
bool headless = args.Contains("--headless");
void Pause() { if (!headless) Thread.Sleep(750); }
using var browser = new Chrome(headless);
int urlIndex = Array.IndexOf(args, "--url");
if (urlIndex >= 0)
{
    if (urlIndex + 1 >= args.Length || !Uri.TryCreate(args[urlIndex + 1], UriKind.Absolute, out var url)
        || url.Scheme is not ("http" or "https"))
        throw new ArgumentException("Expected an HTTP or HTTPS URL after --url");
    var site = browser.Open(url.AbsoluteUri);
    Console.WriteLine($"Title: {browser.Title}");
    foreach (var heading in site.FindAll(e => e.Tag == "h1"))
        Console.WriteLine($"Heading: {heading.Text}");
    Console.WriteLine($"Visible links: {site.FindAll(e => e.Tag == "a" && e.Attr("href") != null).Count}");
    if (!headless) Thread.Sleep(3000);
    return;
}
var page = browser.Open(new Uri(Path.Combine(root, "conformance", "customers.html")).AbsoluteUri);
if (args.Contains("--check-replay")) ReplayChecks.Run(browser, page);
if (page.FindAll(e => e.Tag == "button" && e.Text == "Edit").Count != 2)
    throw new Exception("Expected two Edit buttons");
try
{
    page.Within(r => r.Tag == "tr" && r.Cells.Any(c => c.Text == "Alex Smith"))
        .Find(e => e.Tag == "button");
    throw new Exception("Duplicate customer was accepted");
}
catch (QueryException e) when (e.Code == "AmbiguousMatch" && e.Step == 0) {}

var email = "alex@example.test";
var edit = page.Within(row => row.Tag == "tr" && row.Cells.Any(cell => cell.Text == email))
    .Find(e => e.Tag == "button" && e.Text == "Edit", timeout: TimeSpan.FromSeconds(3));
Pause();
edit.Perform(UiAction.Click());
var city = page.Find(e => e.Tag == "input" && e.IsVisible, TimeSpan.FromSeconds(3));
Pause();
city.Perform(UiAction.Fill("Salem"));
var typedCity = Query.For(e => e.Tag == "input")
    .Reads(Field.Value, Field.Attr("data-missing"))
    .Filter(fields => fields["value"] is "Salem" && fields["data-missing"] is null);
if (!page.Within(e => e.Tag == "form").Find(typedCity).Equals(city))
    throw new Exception("Projected query returned a different input");
if (args.Contains("--check-actions")) ActionChecks.Run(page);
if (args.Contains("--check-reads")) ReadsChecks.Run(page);
Pause();
page.Find(e => e.Tag == "button" && e.Text == "Save").Click();

var result = page.FindCallback(e => e.Attr("id") == "result").Text;
if (result != "alex@example.test | Salem | Portland | 1 | 1")
    throw new Exception($"Unexpected customer state: {result}");
Console.WriteLine($"Verified: {result}");
if (!headless) Thread.Sleep(3000);
