//! Probe for the disposable WPF window in conformance/native-csharp.
//! Arguments: HWND | HWND TOKEN CLOSING_HWND | HWND stress ITERATIONS
#[cfg(windows)]
use prediq_core::semantic::Condition;
#[cfg(windows)]
use prediq_windows::{Automation, Error, IUIAutomationElement, on_worker};
#[cfg(windows)]
use std::time::{Duration, Instant};

#[cfg(windows)]
fn named(role: &str, name: &str) -> Condition {
    Condition {
        role: role.into(),
        name: Some(name.into()),
    }
}

/// WPF runs Invoke handlers after the call returns, so wait for the effect.
#[cfg(windows)]
fn wait_stale(uia: &Automation, root: &IUIAutomationElement, target: &Condition) {
    let start = Instant::now();
    loop {
        let result = uia.find(root, &[], target).map(|_| ());
        if matches!(result, Err(Error::StaleScope)) {
            return;
        }
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "expected StaleScope, last result {result:?}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Open handles and private bytes of this process.
#[cfg(windows)]
fn usage() -> (u32, usize) {
    // PROCESS_MEMORY_COUNTERS_EX. PrivateUsage is the last field.
    #[repr(C)]
    #[derive(Default)]
    struct Memory {
        size: u32,
        faults: u32,
        values: [usize; 9],
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> isize;
        fn GetProcessHandleCount(process: isize, count: *mut u32) -> i32;
        fn K32GetProcessMemoryInfo(process: isize, memory: *mut Memory, size: u32) -> i32;
    }
    let size = size_of::<Memory>() as u32;
    let mut memory = Memory {
        size,
        ..Default::default()
    };
    let mut handles = 0;
    // SAFETY: both out-pointers are valid and the size matches the structure.
    unsafe {
        assert_ne!(GetProcessHandleCount(GetCurrentProcess(), &mut handles), 0);
        assert_ne!(
            K32GetProcessMemoryInfo(GetCurrentProcess(), &mut memory, size),
            0
        );
    }
    (handles, memory.values[8])
}

/// Repeat workers, captures and event subscriptions. No actions are sent.
#[cfg(windows)]
fn stress(hwnd: isize, iterations: u32) -> Result<(), Error> {
    let order = [named("group", "Order")];
    let save = Condition::button("Save");
    let absent = Condition::button("Absent");
    let live = std::sync::atomic::AtomicBool::new(false);
    let mut start = usage();
    for i in 0..iterations + 10 {
        if i == 10 {
            start = usage(); // Exclude one-time COM and provider setup.
        }
        on_worker(|uia| {
            let root = uia.from_window(hwnd)?;
            uia.find(&root, &order, &save)?;
            assert!(matches!(
                uia.find_for(&root, &[], &absent, Duration::from_millis(1), &live),
                Err(Error::Timeout)
            ));
            Ok(())
        })?;
    }
    let end = usage();
    println!(
        "Rust UIA stress iterations={iterations} handles={}->{} privateBytes={}->{}",
        start.0, end.0, start.1, end.1
    );
    assert!(
        end.0 < start.0 + iterations / 2 + 10,
        "process handles grew with each lookup"
    );
    Ok(())
}

#[cfg(windows)]
fn main() -> Result<(), Error> {
    let args: Vec<String> = std::env::args().collect();
    let hwnd = args
        .get(1)
        .expect("expected HWND")
        .parse()
        .expect("invalid HWND");
    if args.get(2).is_some_and(|mode| mode == "stress") {
        let iterations = args
            .get(3)
            .map_or(60, |n| n.parse().expect("invalid count"));
        return stress(hwnd, iterations);
    }
    on_worker(|uia| {
        let root = uia.from_window(hwnd)?;
        let edit = Condition::button("Edit");
        let save = Condition::button("Save");
        if let Some(token) = args.get(2) {
            let window = named("window", &format!("PrediQ native fixture {token}"));
            let customer = named("edit", "Customer");
            let secret = named("edit", "Secret");
            let order = [window.clone(), named("group", "Order")];
            let scope = std::slice::from_ref(&window);
            uia.find_where(&root, scope, &save, |e| {
                e.parent().is_some_and(|p| p.name() == Some("Order"))
            })?;
            uia.find_where(&root, scope, &customer, |e| {
                e.automation_id() == "customer-name" && e.ancestors().count() == 1
            })?;
            assert_eq!(uia.read_value(&root, scope, &customer)?, "Alex Smith 東京");
            uia.fill(&root, scope, &customer, "Rust ✓")?;
            assert_eq!(uia.read_value(&root, scope, &customer)?, "Rust ✓");
            assert!(matches!(
                uia.fill(&root, scope, &named("edit", "Locked"), "no"),
                Err(Error::NotEditable)
            ));
            assert!(matches!(
                uia.read_value(&root, scope, &secret),
                Err(Error::UnsupportedCapability)
            ));
            assert!(matches!(
                uia.fill(&root, scope, &secret, "no"),
                Err(Error::UnsupportedCapability)
            ));
            assert!(matches!(uia.click(&root, scope, &save),
                Err(Error::Query(e)) if e.code == "AmbiguousMatch"));
            assert!(matches!(
                uia.click(&root, scope, &Condition::button("Disabled")),
                Err(Error::Disabled)
            ));

            // Swap Save for an identical control while a capture is being evaluated.
            let old = uia.find(&root, &order, &save)?;
            let replaced = uia.find_where(&root, &order, &save, |_| {
                uia.click(&root, scope, &Condition::button("Replace"))
                    .expect("replace the fixture button");
                wait_stale(uia, &old, &save);
                true
            });
            assert!(matches!(replaced, Err(Error::StaleSnapshot)));
            assert!(matches!(
                uia.click(&old, &[], &save),
                Err(Error::StaleScope)
            ));

            // A closed window must end a timed lookup without using the whole timeout.
            let live = std::sync::atomic::AtomicBool::new(false);
            let timeout = Duration::from_secs(30);
            let close = Condition::button("Close fixture");
            let closing = args.get(3).expect("expected closing HWND");
            let closing = uia.from_window(closing.parse().expect("invalid HWND"))?;
            uia.find_for(&closing, &[], &close, timeout, &live)?;
            uia.click(&closing, &[], &close)?;
            wait_stale(uia, &closing, &close);
            let start = Instant::now();
            assert!(matches!(
                uia.find_for(&closing, &[], &close, timeout, &live),
                Err(Error::StaleScope)
            ));
            assert!(start.elapsed() < timeout);

            uia.click(&root, &order, &save)?;
            println!("PASS Rust UIA actions, replacement and window closure");
            return Ok(());
        }
        assert_eq!(uia.find_all(&root, &[], &edit)?.len(), 2);
        assert!(matches!(uia.find(&root, &[], &edit),
            Err(Error::Query(e)) if e.code == "AmbiguousMatch"));
        let element = uia.find(&root, &[], &save)?;
        assert!(uia.find_all(&element, &[], &edit)?.is_empty());
        uia.find(&element, &[], &save)?;
        let cancelled = std::sync::atomic::AtomicBool::new(false);
        let timeout = Duration::from_millis(200);
        assert!(matches!(
            uia.find_for(
                &root,
                &[],
                &Condition::button("Absent"),
                timeout,
                &cancelled
            ),
            Err(Error::Timeout)
        ));
        cancelled.store(true, std::sync::atomic::Ordering::Release);
        assert!(matches!(
            uia.find_for(&root, &[], &save, timeout, &cancelled),
            Err(Error::Cancelled)
        ));
        println!("PASS Rust UI Automation native re-root");
        Ok(())
    })
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Windows UI Automation requires Windows");
}
