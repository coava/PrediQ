using System.Runtime.InteropServices;
using System.Text.Json;

namespace PrediQ;

internal static class SemanticNative
{
    private const string Library = "prediq_native";
    [DllImport(Library, CallingConvention = CallingConvention.Cdecl, ExactSpelling = true)]
    private static extern IntPtr prediq_offline_v1(byte[] input);
    [DllImport(Library, CallingConvention = CallingConvention.Cdecl, ExactSpelling = true)]
    private static extern void prediq_free_v1(IntPtr response);

    /// Input is UTF-8 JSON without a terminator. Returns matching preorder indices.
    internal static int[] Match(byte[] json, int nodeCount, int terminalStep)
    {
        var ptr = prediq_offline_v1([..json, 0]);
        if (ptr == IntPtr.Zero) throw new QueryException("NativeFailure", terminalStep);
        try
        {
            using var doc = JsonDocument.Parse(Marshal.PtrToStringUTF8(ptr)!);
            var reply = doc.RootElement;
            if (reply.TryGetProperty("error", out var error))
            {
                int step = error.TryGetProperty("step", out var value) && value.TryGetInt32(out var n) ? n : -1;
                var detail = reply.TryGetProperty("message", out var message)
                    ? new InvalidOperationException(message.GetString()) : null;
                throw new QueryException(error.GetProperty("code").GetString()!, step, detail);
            }
            var indices = reply.GetProperty("data").EnumerateArray().Select(i => i.GetInt32()).ToArray();
            // Reject anything that is not a distinct, document-ordered set of captured nodes.
            int previous = -1;
            foreach (int index in indices)
            {
                if (index <= previous || index >= nodeCount)
                    throw new QueryException("ProtocolMismatch", terminalStep);
                previous = index;
            }
            return indices;
        }
        finally { prediq_free_v1(ptr); }
    }
}
