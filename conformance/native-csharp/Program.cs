#if !SELENIUM_CONSUMER
using System.Windows;
using System.Windows.Automation;
using System.Windows.Interop;
using Controls = System.Windows.Controls;
#endif
#if !WINDOWS_CONSUMER
using OpenQA.Selenium;
using OpenQA.Selenium.Chrome;
#endif
using PrediQ;
using static PrediQ.Builders;
using System.Diagnostics.Metrics;
using System.Diagnostics;

static void Require(bool value) {
    if (!value) throw new Exception("Unexpected identity or count");
}
static void Reject(string code, Action action) {
    try { action(); }
    catch (QueryException e) when (e.Code == code) { return; }
    throw new Exception($"Expected {code}");
}

#if !WINDOWS_CONSUMER
if (args.Contains("selenium")) {
    var options = new ChromeOptions();
    options.AddArgument("--headless");
    using var driver = new ChromeDriver(options);
    driver.Navigate().GoToUrl(new Uri(System.IO.Path.Combine(AppContext.BaseDirectory,"customers.html")));
    var edit = Button("Edit");
    Reject("AmbiguousMatch", () => driver.PrediQ().Find(edit));
    var row = driver.FindElements(By.CssSelector("tbody tr"))[1];
    var scope = row.PrediQ();
    Require(scope.Find(Row()).Equals(row));
    Require(!scope.FindAll(El("table")).Any());
    IWebElement target = scope.Within(Row()).Find(edit);
    Require(target.Equals(scope.FindCallback(e => e.Tag == "button")));
    target.Click();
    Require(driver.FindElement(By.CssSelector("form p")).Text == "alex@example.test");
    var city = driver.FindElement(By.Id("city"));
    city.Clear();
    city.SendKeys("Salem");
    driver.PrediQ().Find(Button("Save")).Click();
    Require(driver.FindElement(By.Id("result")).Text == "alex@example.test | Salem | Portland | 1 | 1");
    Reject("NoMatch", () => driver.PrediQ().Find(Button("Absent")));
    Require(driver.PrediQ().FindAll(edit).SequenceEqual(driver.PrediQ().FindAll(
        AnyButton().Filter(e => e.Text == "Edit"))));
    driver.ExecuteScript("arguments[0].remove()",row);
    Reject("StaleScope", () => scope.Find(edit, TimeSpan.FromSeconds(1)));
    driver.Navigate().GoToUrl(new Uri(System.IO.Path.Combine(AppContext.BaseDirectory, "boundaries.html")));
    var orders = driver.PrediQ().Within(El("my-orders")).Shadow();
    Require(driver.PrediQ().FindAll(edit).Count == 1 && orders.FindAll(edit).Count == 2);
    orders.Within(Row().HasCell(Cell().Text("pat@example.test"))).Find(edit).Click();
    Require(driver.FindElement(By.Id("log")).Text == "pat");
    // A candidate view, a full capture and a caller-owned host all enter the same root.
    orders.Find(Button("Edit").InRow(Row().HasCell(Cell().Text("alex@example.test"))).Filter(e => e.IsEnabled)).Click();
    Require(driver.FindElement(By.Id("log")).Text == "alex");
    orders.WithinCallback(e => e.Attr("data-cents") == "25000").Find(edit).Click();
    Require(driver.FindElement(By.Id("log")).Text == "pat");
    Require(driver.FindElement(By.Id("orders")).PrediQ().Within(El("my-orders")).Shadow().FindAll(edit).Count == 2);
    Require(orders.ExplainSelection(El("h2").Select(e => e.Text)).Contains("\"strategy\":\"boundary\""));
    Require(driver.PrediQ().Within(El("my-closed")).Shadow().ExplainSelection(El("h2").Select(e => e.Text!.Trim()))
        .Contains("BoundaryNotFound"));
    Reject("BoundaryNotFound", () => driver.PrediQ().Within(El("my-closed")).Shadow().Find(edit));
    Reject("Timeout", () => driver.PrediQ().Within(El("p")).Shadow().Find(edit, TimeSpan.FromMilliseconds(100)));
    driver.Navigate().GoToUrl(new Uri(System.IO.Path.Combine(AppContext.BaseDirectory, "gates.html")));
    var gates = driver.PrediQ();
    var saveQuery = Button("保存 Ω");
    var all = gates.FindAll(saveQuery);
    Require(all.Select(e => e.GetDomAttribute("data-key")).SequenceEqual(new[] { "q7", "b1", "x2" }));
    Require(gates.Within(Row().HasCell(Cell().Text("東京"))).Find(saveQuery).Equals(all[0]));
    Require(gates.FindAll(saveQuery.Reads(Field.Attr("data-note")).Filter(f => f["data-note"] == null))
        .SequenceEqual(all.Take(2)));
    Require(gates.FindAll(Input().Filter(e => e.Value == null && e.Attr("value") == null)).Count == 2);
    Reject("Timeout", () => gates.Find(Button("Missing"), TimeSpan.FromMilliseconds(100)));
    Reject("StaleSnapshot", () => gates.Find(saveQuery.Filter(e => {
        if (e.Attr("data-key") != "q7") return false;
        driver.FindElement(By.Id("replace")).Click();
        return true;
    })));
    Require(gates.FindAll(saveQuery).Count == 3);

    // The reloaded document is identical, so only node identity can tell.
    var customers = new Uri(System.IO.Path.Combine(AppContext.BaseDirectory, "customers.html"));
    driver.Navigate().GoToUrl(customers);
    Query Once(Action action) {
        bool fired = false;
        return Button("Edit").Filter(_ => {
            if (!fired) { fired = true; action(); }
            return true;
        });
    }
    void Refresh() => driver.Navigate().Refresh();
    var owner = driver.PrediQ().Within(Row().HasCell(Cell().Text("alex@example.test")));
    Reject("StaleSnapshot", () => owner.Find(Once(Refresh)));
    Reject("StaleSnapshot", () => owner.FindAll(Once(Refresh)));
    owner.Find(Once(Refresh), TimeSpan.FromSeconds(10)).Click();
    Require(driver.FindElement(By.CssSelector("form p")).Text == "alex@example.test");
    var retained = driver.FindElements(By.CssSelector("tbody tr"))[1].PrediQ();
    Reject("StaleScope", () => retained.Find(Once(Refresh), TimeSpan.FromSeconds(5)));
    Reject("StaleScope", () => retained.FindAll(edit));

    // Search only the selected frame, and never switch to the root's frame.
    var table = driver.FindElement(By.TagName("table")).PrediQ();
    driver.ExecuteScript("""
        const frame = document.createElement('iframe');
        frame.id = 'child';
        frame.srcdoc = '<main><button>Inner</button></main>';
        document.body.append(frame);
        """);
    driver.SwitchTo().Frame("child");
    var inside = driver.PrediQ().Find(Button("Inner"), TimeSpan.FromSeconds(10));
    Require(driver.PrediQ().FindAll(edit).Count == 0);
    Reject("StaleScope", () => table.FindAll(edit));
    Require(inside.Text == "Inner");
    driver.SwitchTo().DefaultContent();
    Reject("StaleScope", () => inside.PrediQ().Find(Button("Inner"), TimeSpan.FromSeconds(1)));
    Require(table.FindAll(edit).Count == 2);

    // A removed frame must not fall back to the page, which has Edit buttons.
    driver.SwitchTo().Frame("child");
    var frameSearch = driver.PrediQ();
    Require(frameSearch.Find(Button("Inner")).Text == "Inner");
    driver.ExecuteScript("parent.setTimeout(\"document.getElementById('child').remove()\", 0)");
    Thread.Sleep(500);
    Reject("StaleScope", () => frameSearch.FindAll(edit));
    driver.SwitchTo().DefaultContent();
    Require(driver.PrediQ().FindAll(edit).Count == 2);

    var main = driver.CurrentWindowHandle;
    driver.SwitchTo().NewWindow(WindowType.Tab);
    driver.Navigate().GoToUrl(customers);
    var closedRoot = driver.FindElement(By.TagName("table")).PrediQ();
    driver.Close();
    Reject("SessionClosed", () => driver.PrediQ().Find(edit, TimeSpan.FromSeconds(5)));
    Reject("SessionClosed", () => closedRoot.FindAll(edit));
    driver.SwitchTo().Window(main);
    Require(driver.PrediQ().FindAll(edit).Count == 2);
    driver.Quit();
    Reject("SessionClosed", () => driver.PrediQ().Find(edit, TimeSpan.FromSeconds(5)));
    Console.WriteLine("PASS native Selenium");
}
#endif

#if !SELENIUM_CONSUMER
if (args.Contains("windows")) {
    var ready = new TaskCompletionSource<IntPtr>();
    int calls = 0;
    var ui = new Thread(() => {
        var panel = new System.Windows.Controls.StackPanel();
        foreach (var label in new[]{"Edit","Edit","Save"}) {
            var b = new System.Windows.Controls.Button { Content = label };
            b.Click += (_,_) => Interlocked.Increment(ref calls);
            panel.Children.Add(b);
        }
        var w = new Window { Title = "PrediQ native fixture", Content = panel,
            Width = 280, Height = 160, ShowActivated = false, ShowInTaskbar = false };
        w.ContentRendered += (_,_) => ready.TrySetResult(new WindowInteropHelper(w).Handle);
        new Application().Run(w);
    }) { IsBackground = true };
    ui.SetApartmentState(ApartmentState.STA);
    ui.Start();
    try {
        var hwnd = ready.Task.WaitAsync(TimeSpan.FromSeconds(10)).Result;
        if (args.Contains("rust")) {
            using var probe = System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo("cargo") {
                ArgumentList = { "run", "--locked", "-p", "prediq-windows", "--example", "native_window", "--", hwnd.ToString() },
                UseShellExecute = false
            })!;
            Require(probe.WaitForExit(120000) && probe.ExitCode == 0);
        }
        var root = AutomationElement.FromHandle(hwnd);
        var page = root.PrediQ();
        Require(page.Count(Button("Edit"))==2);
        Reject("AmbiguousMatch", () => page.Find(Button("Edit")));
        Reject("AmbiguousMatch", () => page.Within(Button("Edit")).FindAll(Button("Save")));
        Reject("NoMatch", () => page.Find(Button("Missing")));
        Reject("UnsupportedCapability", () => page.Find(El("div")));
        AutomationElement save = page.Find(Button("Save"));
        Require(Automation.Compare(save,save.PrediQ().Find(Button("Save"))));
        Require(!save.PrediQ().Exists(Button("Edit")));
        Require(calls==0);
        var dispatcher = Application.Current.Dispatcher;
        var primary = dispatcher.Invoke(() => Application.Current.MainWindow);
        int wrong = 0;
        Controls.StackPanel panel = null!;
        Controls.GroupBox selected = null!;
        Window other = null!;
        dispatcher.Invoke(() => {
            primary.Width = 380;
            primary.Height = 420;
            primary.Left = 24;
            primary.Top = 24;
            primary.Topmost = true;
            panel = new Controls.StackPanel();
            primary.Content = panel;
            var wanted = new Controls.Button { Content = "Save" };
            wanted.Click += (_,_) => Interlocked.Increment(ref calls);
            selected = new Controls.GroupBox { Header = "Order", Content = wanted };
            AutomationProperties.SetName(selected, "Order");
            panel.Children.Add(selected);
            var duplicate = new Controls.Button { Content = "Save" };
            duplicate.Click += (_,_) => Interlocked.Increment(ref wrong);
            panel.Children.Add(duplicate);
            var input = new Controls.TextBox { Text = "before" };
            AutomationProperties.SetName(input, "Customer");
            AutomationProperties.SetAutomationId(input, "customer-name");
            panel.Children.Add(input);
            var locked = new Controls.TextBox { Text = "locked", IsReadOnly = true };
            AutomationProperties.SetName(locked, "Locked");
            panel.Children.Add(locked);
            var password = new Controls.PasswordBox { Password = "fixture-secret" };
            AutomationProperties.SetName(password, "Secret");
            panel.Children.Add(password);
            panel.Children.Add(new Controls.Button { Content = "Disabled", IsEnabled = false });
            var outsider = new Controls.Button { Content = "Other window" };
            outsider.Click += (_,_) => Interlocked.Increment(ref wrong);
            other = new Window { Title = "Separate fixture", Content = outsider, Width = 210,
                Height = 100, ShowActivated = false, ShowInTaskbar = false, Left = 435, Top = 24 };
            other.Show();
            primary.UpdateLayout();
        });
        var order = page.Within(ControlQuery.Group("Order"));
        Reject("NoMatch", () => page.Click(Button("Other window")));
        Reject("AmbiguousMatch", () => page.Click(Button("Save")));
        Reject("Disabled", () => page.Click(Button("Disabled")));
        Reject("UnsupportedCapability", () => page.Click(ControlQuery.Edit("Customer")));
        Reject("UnsupportedCapability", () => page.ReadValue(ControlQuery.Edit("Secret")));
        Reject("UnsupportedCapability", () => page.Fill(ControlQuery.Edit("Secret"), "changed"));
        Require(!page.Exists(ControlQuery.Where(e => e.Name?.Contains("fixture-secret") == true)));
        Reject("NotEditable", () => page.Fill(ControlQuery.Edit("Locked"), "changed"));
        Require(page.ReadValue(ControlQuery.Edit("Locked")) == "locked");
        var field = ControlQuery.Edit().Filter(e => e.AutomationId == "customer-name");
        Require(page.ReadValue(field) == "before");
        page.Fill(field, "Alex Smith 東京");
        Require(page.ReadValue(field) == "Alex Smith 東京");
        // A provider that fails on request. Each action must reach it exactly once.
        FaultControl fault = null!;
        dispatcher.Invoke(() => {
            fault = new FaultControl { Content = "Fault" };
            AutomationProperties.SetName(fault, "Fault");
            panel.Children.Add(fault);
            primary.UpdateLayout();
        });
        var faulty = ControlQuery.Edit("Fault");
        Require(page.ReadValue(faulty) == "fixture value");
        dispatcher.Invoke(() => fault.FailRead = true);
        Reject("ProviderFailure", () => page.ReadValue(faulty));
        dispatcher.Invoke(() => (fault.FailRead, fault.ProtectOnRead) = (false, true));
        Reject("UnsupportedCapability", () => page.ReadValue(faulty));
        dispatcher.Invoke(() => (fault.Protected, fault.ProtectOnRead) = (false, false));
        try { page.Fill(faulty, "private-payload"); throw new Exception("Expected ActionOutcomeUnknown"); }
        catch (QueryException e) when (e.Code == "ActionOutcomeUnknown") {
            Require(!e.ToString().Contains("private-payload"));
        }
        Reject("ActionOutcomeUnknown", () => page.Click(faulty));
        Require(dispatcher.Invoke(() => fault.Writes == 1 && fault.Invokes == 1));
        dispatcher.Invoke(() => {
            panel.Children.Remove(fault);
            primary.UpdateLayout();
        });
        Require(page.FindAll(e => e.Role == "button" && e.Name == "Save").Count == 2);
        Require(page.Find(e => e.AutomationId == "customer-name" &&
            e.Siblings.Any(s => s.Children.Any(c => c.Name == "Save"))).Current.Name == "Customer");
        Require(order.Find(e => e.Role == "button" && e.Name == "Save" && e.Ancestors.Single().Name == "Order"
            && !e.Parent!.Siblings.Any()).Current.Name == "Save");
        Reject("PredicateError", () => page.Find(e => throw new InvalidOperationException()));
        Reject("Timeout", () => page.Find(Button("Absent"), TimeSpan.FromMilliseconds(180)));
        Reject("SnapshotLimit", () => root.PrediQ(maxNodes: 2).Click(Button("Save")));
        using (var cancel = new CancellationTokenSource()) {
            cancel.Cancel();
            try { order.Click(Button("Save"), cancel.Token); throw new Exception(); }
            catch (OperationCanceledException) when (cancel.IsCancellationRequested) { }
        }
        using (var cancel = new CancellationTokenSource(100)) {
            try { page.Find(Button("Absent"), TimeSpan.FromSeconds(5), cancel.Token); throw new Exception(); }
            catch (OperationCanceledException) when (cancel.IsCancellationRequested) { }
        }
        var delayed = Task.Run(async () => {
            await Task.Delay(200);
            dispatcher.Invoke(() => {
                panel.Children.Add(new Controls.Button { Content = "Late" });
                primary.UpdateLayout();
            });
        });
        Require(page.Find(Button("Late"), TimeSpan.FromSeconds(5)).Current.Name == "Late");
        delayed.GetAwaiter().GetResult();
        // Only change a property. Waiting must work without a structure notification.
        var renamed = Task.Run(async () => {
            await Task.Delay(300);
            dispatcher.Invoke(() => AutomationProperties.SetName(panel.Children[panel.Children.Count - 1], "Renamed"));
        });
        Require(page.Find(Button("Renamed"), TimeSpan.FromSeconds(5)).Current.Name == "Renamed");
        renamed.GetAwaiter().GetResult();
        var original = order.Find(Button("Save"));
        Reject("StaleSnapshot", () => order.Click(ControlQuery.Where(e => {
            if (e.Role != "button" || e.Name != "Save") return false;
            dispatcher.Invoke(() => {
                var replacement = new Controls.Button { Content = "Save" };
                replacement.Click += (_,_) => Interlocked.Increment(ref calls);
                selected.Content = replacement;
                primary.UpdateLayout();
            });
            return true;
        })));
        Reject("StaleScope", () => original.PrediQ().Click(Button("Save")));
        Require(calls == 0 && wrong == 0);
        order.Click(Button("Save"));
        Require(SpinWait.SpinUntil(() => Volatile.Read(ref calls)==1, 3000));
        var second = AutomationElement.FromHandle(dispatcher.Invoke(() => new WindowInteropHelper(other).Handle));
        Require(second.PrediQ().Exists(Button("Other window")));
        // Remove the provider while a subscription and a live capture exist.
        Reject("StaleScope", () => second.PrediQ().Find(e => {
            if (e.Role != "button") return false;
            dispatcher.Invoke(other.Close);
            return true;
        }, TimeSpan.FromSeconds(2)));
        Reject("StaleScope", () => second.PrediQ().Find(Button("Other window")));
        Require(wrong == 0 && calls == 1);
        if (args.Contains("rust")) {
            var token = Guid.NewGuid().ToString("N");
            // Rust drives these changes from its own process.
            var closingHwnd = dispatcher.Invoke(() => {
                primary.Title = "PrediQ native fixture " + token;
                var replace = new Controls.Button { Content = "Replace" };
                replace.Click += (_,_) => {
                    var replacement = new Controls.Button { Content = "Save" };
                    replacement.Click += (_,_) => Interlocked.Increment(ref calls);
                    selected.Content = replacement;
                };
                panel.Children.Add(replace);
                primary.UpdateLayout();
                var close = new Controls.Button { Content = "Close fixture" };
                var closing = new Window { Title = "Closing fixture", Content = close, Width = 210,
                    Height = 100, ShowActivated = false, ShowInTaskbar = false, Topmost = true, Left = 435, Top = 24 };
                close.Click += (_,_) => closing.Close();
                closing.Show();
                return new WindowInteropHelper(closing).Handle;
            });
            using var actions = System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo("cargo") {
                ArgumentList = { "run", "--locked", "-p", "prediq-windows", "--example", "native_window", "--", hwnd.ToString(), token, closingHwnd.ToString() },
                UseShellExecute = false
            })!;
            Require(actions.WaitForExit(120000) && actions.ExitCode == 0);
            Require(SpinWait.SpinUntil(() => Volatile.Read(ref calls)==2, 3000));
            Require(page.ReadValue(field) == "Rust ✓" && wrong == 0 && calls == 2);
        }
        if (args.Contains("python")) {
            int before = calls;
            using var python = Process.Start(new ProcessStartInfo("uv") {
                ArgumentList = { "run", "--no-cache", "--no-project", "--isolated", "--python", "3.12",
                    "--with", args[Array.IndexOf(args,"python")+1], "--with", "comtypes",
                    "python", "conformance/windows_python.py", hwnd.ToString() },
                UseShellExecute = false
            })!;
            Require(python.WaitForExit(90000) && python.ExitCode == 0);
            Require(SpinWait.SpinUntil(() => Volatile.Read(ref calls)==before+1, 3000));
            Require(page.ReadValue(field) == "Python ✓" && wrong == 0 && calls == before+1);
        }
        if (args.Contains("stress")) {
            const int iterations = 60;
            long active = 0, subscribed = 0;
            using var listener = new MeterListener();
            listener.InstrumentPublished = (instrument, source) => {
                if (instrument.Meter.Name == "PrediQ.Windows" && instrument.Name == "prediq.uia.active_subscriptions")
                    source.EnableMeasurementEvents(instrument);
            };
            listener.SetMeasurementEventCallback<long>((_, change, _, _) => {
                Interlocked.Add(ref active, change);
                if (change > 0) Interlocked.Increment(ref subscribed);
            });
            listener.Start();
            (int Handles, long Bytes) Usage() {
                GC.Collect();
                GC.WaitForPendingFinalizers();
                GC.Collect();
                using var self = Process.GetCurrentProcess();
                return (self.HandleCount, self.PrivateMemorySize64);
            }
            var start = Usage();
            for (int i = 0; i < iterations + 10; ++i) {
                if (i == 10) start = Usage(); // Exclude one-time setup.
                Require(order.Find(Button("Save")).Current.Name == "Save");
                Reject("Timeout", () => page.Find(Button("Absent"), TimeSpan.FromMilliseconds(1)));
            }
            var end = Usage();
            Console.WriteLine($"C# UIA stress iterations={iterations} handles={start.Handles}->{end.Handles} privateBytes={start.Bytes}->{end.Bytes} subscriptions={subscribed} active={active}");
            Require(subscribed == iterations + 10 && active == 0);
            Require(end.Handles < start.Handles + iterations / 2 + 10);
            if (args.Contains("rust")) {
                using var stress = System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo("cargo") {
                    ArgumentList = { "run", "--locked", "-p", "prediq-windows", "--example", "native_window", "--", hwnd.ToString(), "stress", iterations.ToString() },
                    UseShellExecute = false
                })!;
                Require(stress.WaitForExit(300000) && stress.ExitCode == 0);
            }
        }
        if (args.Contains("measure")) {
            long walks = 0, properties = 0;
            using var listener = new MeterListener();
            listener.InstrumentPublished = (instrument, source) => {
                if (instrument.Meter.Name == "PrediQ.Windows") source.EnableMeasurementEvents(instrument);
            };
            listener.SetMeasurementEventCallback<long>((instrument, count, _, _) => {
                if (instrument.Name == "prediq.uia.walker_calls") Interlocked.Add(ref walks, count);
                if (instrument.Name == "prediq.uia.properties_requested") Interlocked.Add(ref properties, count);
            });
            listener.Start();
            Console.WriteLine($"{Environment.OSVersion} {System.Runtime.InteropServices.RuntimeInformation.ProcessArchitecture} WPF .NET {Environment.Version} PrediQ.Windows {typeof(AutomationSearch).Assembly.GetName().Version}");
            foreach (int extra in new[] { 0, 100 }) {
                dispatcher.Invoke(() => {
                    for (int i = 0; i < extra; ++i)
                        panel.Children.Add(new Controls.TextBlock { Text = $"Item {i}" });
                    primary.UpdateLayout();
                });
                var expected = order.Find(Button("Save"));
                var filter = new AndCondition(
                    new PropertyCondition(AutomationElement.ControlTypeProperty, ControlType.Button),
                    new PropertyCondition(AutomationElement.NameProperty, "Save"));
                var group = page.Find(ControlQuery.Group("Order"));
                AutomationElement Native() => group.FindAll(TreeScope.Descendants, filter).Cast<AutomationElement>().Single();
                void Measure(string label, Func<AutomationElement> lookup) {
                    walks = properties = 0;
                    var allocated = GC.GetTotalAllocatedBytes(true);
                    var durations = new List<double>();
                    for (int i = 0; i <= 20; ++i) {
                        var watch = Stopwatch.StartNew();
                        var result = lookup();
                        watch.Stop();
                        Require(Automation.Compare(expected, result));
                        durations.Add(watch.Elapsed.TotalMilliseconds);
                    }
                    var bytes = GC.GetTotalAllocatedBytes(true) - allocated;
                    var warm = durations.Skip(1).Order().ToArray();
                    Console.WriteLine($"{label} extra={extra} first={durations[0]:F2}ms median={(warm[9]+warm[10])/2:F2}ms p95={warm[18]:F2}ms walks={walks/21} properties={properties/21} managedBytes={bytes/21}");
                }
                Measure("Native pre-scoped", Native);
                Measure("PrediQ scoped", () => order.Find(Button("Save")));
            }
        }
        Console.WriteLine("PASS native Windows UIA");
    } finally {
        Application.Current?.Dispatcher.Invoke(() => Application.Current.Shutdown());
        ui.Join(3000);
    }
}

// Set and read these fields only on the fixture's UI thread.
sealed class FaultControl : Controls.Button {
    internal bool FailRead, ProtectOnRead, Protected;
    internal int Writes, Invokes;
    protected override System.Windows.Automation.Peers.AutomationPeer OnCreateAutomationPeer() => new FaultPeer(this);
}
sealed class FaultPeer(FaultControl control) : System.Windows.Automation.Peers.FrameworkElementAutomationPeer(control),
    System.Windows.Automation.Provider.IValueProvider, System.Windows.Automation.Provider.IInvokeProvider {
    private FaultControl Control => (FaultControl)Owner;
    protected override System.Windows.Automation.Peers.AutomationControlType GetAutomationControlTypeCore() =>
        System.Windows.Automation.Peers.AutomationControlType.Edit;
    protected override bool IsPasswordCore() => Control.Protected;
    public override object GetPattern(System.Windows.Automation.Peers.PatternInterface pattern) =>
        pattern is System.Windows.Automation.Peers.PatternInterface.Value
            or System.Windows.Automation.Peers.PatternInterface.Invoke ? this : base.GetPattern(pattern);
    public bool IsReadOnly => false;
    public string Value {
        get {
            if (Control.FailRead) throw new InvalidOperationException("Read failed");
            if (Control.ProtectOnRead) Control.Protected = true;
            return "fixture value";
        }
    }
    public void SetValue(string value) {
        Control.Writes++;
        throw new InvalidOperationException("Rejected " + value);
    }
    public void Invoke() {
        Control.Invokes++;
        throw new InvalidOperationException("Invoke failed");
    }
}
#endif
