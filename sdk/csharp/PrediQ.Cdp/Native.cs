using System.Runtime.InteropServices;
using System.Text.Json;
using Microsoft.Win32.SafeHandles;

namespace PrediQ;

internal sealed class Native : SafeHandleZeroOrMinusOneIsInvalid
{
    private const string Library = "prediq_native";
    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr prediq_offline_v1([MarshalAs(UnmanagedType.LPUTF8Str)] string msg);
    internal static JsonElement Offline(object command) =>
        Read(prediq_offline_v1(JsonSerializer.Serialize(command)));

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr prediq_open_v1(int headless, out IntPtr session);
    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr prediq_call_v1(Native session, [MarshalAs(UnmanagedType.LPUTF8Str)] string msg);
    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern void prediq_close_v1(IntPtr session);
    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern void prediq_free_v1(IntPtr response);

    internal Native(bool headless) : base(true)
    {
        var reply = prediq_open_v1(headless ? 1 : 0, out var ptr);
        SetHandle(ptr);
        Read(reply);
    }

    protected override bool ReleaseHandle()
    {
        prediq_close_v1(handle);
        return true;
    }

    internal JsonElement Call(object command) =>
        Read(prediq_call_v1(this, JsonSerializer.Serialize(command)));

    private static JsonElement Read(IntPtr ptr)
    {
        try
        {
            using var doc = JsonDocument.Parse(Marshal.PtrToStringUTF8(ptr)!);
            if (doc.RootElement.TryGetProperty("error", out var error))
            {
                var detail = doc.RootElement.TryGetProperty("message", out var message)
                    ? new InvalidOperationException(message.GetString()) : null;
                int step = error.TryGetProperty("step", out var at) && at.TryGetProperty("index", out var index)
                    ? index.GetInt32() : -1;
                throw new QueryException(error.GetProperty("code").GetString()!, step, detail);
            }
            return doc.RootElement.GetProperty("data").Clone();
        }
        finally { prediq_free_v1(ptr); }
    }
}
