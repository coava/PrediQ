using PrediQ;

internal static class ActionChecks
{
    internal static void Run(CdpPage page)
    {
        static void Reject(string code, Action attempt)
        {
            try { attempt(); }
            catch (QueryException ex) when (ex.Code == code && !ex.ToString().Contains("secret")) { return; }
            throw new Exception($"Expected {code}");
        }

        Reject("InvalidAction", () => UiAction.FromJson("""[{"version":1,"op":"click"}]"""));
        Reject("InvalidAction", () => UiAction.FromJson("""{"version":1,"op":"click","text":"secret"}"""));
        var input = page.Find(e => e.Tag == "input");
        Reject("UniqueTargetRequired", () => page.FindAll(e => e.Tag == "input")[0].Clear());
        var action = UiAction.Fill("secret");
        if (action.ToString().Contains("secret")) throw new Exception("Action text leaked");
        input.Perform(UiAction.FromJson(action.ToJson()));
        if (page.Find(Query.For(e => e.Tag == "input").Select(e => e.Value)) != "secret")
            throw new Exception("Expected replaced value");
        input.Perform(UiAction.Clear());
        if (page.Find(Query.For(e => e.Tag == "input").Select(e => e.Value)) != "")
            throw new Exception("Expected empty value");
        input.Fill("Salem");
        Console.WriteLine("C# terminal action checks passed");
    }
}
