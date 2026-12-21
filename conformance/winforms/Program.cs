using System;
using System.Diagnostics;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Automation;
using System.Windows.Forms;
using PrediQ;
using static PrediQ.Builders;

static class Program
{
    [STAThread]
    static void Main(string[] args)
    {
        Application.SetHighDpiMode(HighDpiMode.PerMonitorV2);
        if (args.Length == 1 && args[0] == "host") { Host(); return; }
        using var host = Process.Start(new ProcessStartInfo(Environment.ProcessPath!) {
            ArgumentList = { "host" }, UseShellExecute = false,
            RedirectStandardInput = true, RedirectStandardOutput = true
        })!;
        string Read() => host.StandardOutput.ReadLineAsync().WaitAsync(TimeSpan.FromSeconds(15))
            .GetAwaiter().GetResult() ?? throw new Exception("Provider exited");
        try
        {
            var hwnd = new IntPtr(long.Parse(Read()));
            var root = AutomationElement.FromHandle(hwnd);
            if (root.Current.ProcessId != host.Id) throw new Exception("Wrong provider");
            var page = root.PrediQ();
            using var rust = Process.Start(new ProcessStartInfo("cargo") {
                ArgumentList = { "run", "--locked", "-p", "prediq-windows", "--example",
                    "native_window", "--", hwnd.ToString() }, UseShellExecute = false
            })!;
            if (!rust.WaitForExit(120000) || rust.ExitCode != 0) throw new Exception("Rust probe failed");
            try { page.Click(Button("Edit")); throw new Exception("Clicked duplicate"); }
            catch (QueryException e) when (e.Code == "AmbiguousMatch") { }
            var customer = ControlQuery.Edit("Customer");
            page.Fill(customer, "Alex 東京");
            if (page.ReadValue(customer) != "Alex 東京") throw new Exception("Value mismatch");
            page.Click(Button("Save"));
            if (Read() != "Save 1") throw new Exception("Wrong action");
            host.StandardInput.WriteLine("pause");
            if (Read() != "paused") throw new Exception("Missing pause");
            using var cancel = new CancellationTokenSource(50);
            try { page.Click(Button("Save"), cancel.Token); throw new Exception("Missed cancellation"); }
            catch (OperationCanceledException) when (cancel.IsCancellationRequested) { }
            host.StandardInput.WriteLine("done");
            if (Read() != "done 1" || !host.WaitForExit(10000)) throw new Exception("Action replay or teardown failure");
            try { page.Find(Button("Save")); throw new Exception("Returned a closed provider"); }
            catch (QueryException e) when (e.Code == "StaleScope") { }
            Console.WriteLine("PASS WinForms cross-process lookup, action, stalled provider cancellation and exit");
        }
        finally
        {
            host.StandardInput.Close();
            if (!host.WaitForExit(3000)) host.Kill();
        }
    }

    static void Host()
    {
        using var form = new Form { Text = "PrediQ WinForms fixture", ShowInTaskbar = false,
            StartPosition = FormStartPosition.Manual, Left = 28, Top = 28, TopMost = true };
        int calls = 0;
        foreach (var label in new[] { "Edit", "Edit", "Save" })
        {
            var control = new System.Windows.Forms.Button { Text = label, Top = form.Controls.Count * 36 };
            control.Click += (_, _) => Console.WriteLine($"{label} {++calls}");
            form.Controls.Add(control);
        }
        form.Controls.Add(new TextBox { AccessibleName = "Customer", Top = 120, Text = "before" });
        form.Shown += (_, _) => {
            Console.WriteLine(form.Handle.ToInt64());
            Task.Run(() => {
                if (Console.ReadLine() == "pause")
                    form.Invoke(() => { Console.WriteLine("paused"); Thread.Sleep(750); });
                Console.ReadLine();
                form.Invoke(() => { Console.WriteLine($"done {calls}"); form.Close(); });
            });
        };
        Application.Run(form);
    }
}


