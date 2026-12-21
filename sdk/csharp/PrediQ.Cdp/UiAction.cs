using System.Text.Json;

namespace PrediQ;

/// <summary>A single terminal command. The JSON payload may contain private text.</summary>
public sealed class UiAction
{
    private readonly string json;
    private UiAction(string json) => this.json = json;
    public static UiAction Click() => new("""{"version":1,"op":"click"}""");
    public static UiAction Clear() => new("""{"version":1,"op":"clear"}""");
    public static UiAction Fill(string text)
    {
        ArgumentNullException.ThrowIfNull(text);
        return new(JsonSerializer.Serialize(new { version = 1, op = "fill", text }));
    }
    public string ToJson() => json;
    public static UiAction FromJson(string command) =>
        new(Native.Offline(new { op = "validate_action", command }).GetString()!);
    public override string ToString() => "UiAction(<redacted>)";
}
