#![cfg(windows)]
//! Scoped UIA searches. Native interfaces stay on the automation worker.
use prediq_core::semantic::{Condition, Failure, Node, resolve_filtered};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::time::{Duration, Instant};
use uiautomation::events::{CustomStructureChangedEventHandlerFn, UIStructureChangeEventHandler};
use uiautomation::variants::{SafeArray, Value, Variant};
use uiautomation::{
    UIAutomation, UIElement,
    patterns::{UIInvokePattern, UIValuePattern},
    types::{ControlType, TreeScope, UIProperty},
};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
pub use windows::Win32::UI::Accessibility::IUIAutomationElement;
use windows::Win32::UI::Accessibility::IUIAutomationValuePattern;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Query(#[from] Failure),
    #[error("UI Automation provider error {0}")]
    Provider(i32),
    #[error("Native root is stale")]
    StaleScope,
    #[error("Disabled")]
    Disabled,
    #[error("NotVisible")]
    NotVisible,
    #[error("NotEditable")]
    NotEditable,
    #[error("ActionOutcomeUnknown")]
    ActionOutcomeUnknown,
    #[error("AccessDenied")]
    AccessDenied,
    #[error("ProviderTimeout")]
    ProviderTimeout,
    #[error("Timeout")]
    Timeout,
    #[error("Cancelled")]
    Cancelled,
    #[error("Element identity or state changed during search")]
    StaleSnapshot,
    #[error("Native tree exceeds the capture budget")]
    SnapshotLimit,
    #[error("Unsupported role or search root")]
    UnsupportedCapability,
    #[error("Automation worker failed")]
    Worker,
}
impl From<uiautomation::Error> for Error {
    fn from(e: uiautomation::Error) -> Self {
        match e.code() as u32 {
            // The call succeeded but supplied no object.
            0 | 0x80040204 => Self::UnsupportedCapability,
            0x80040200 => Self::Disabled,
            0x80040202 => Self::NotVisible,
            0x80040201 => Self::StaleSnapshot,
            0x80070005 => Self::AccessDenied,
            0x80131505 | 0x800705b4 => Self::ProviderTimeout,
            _ => Self::Provider(e.code()),
        }
    }
}
type Result<T> = std::result::Result<T, Error>;

fn com<T>(result: windows::core::Result<T>) -> Result<T> {
    result.map_err(|e| uiautomation::Error::from(e).into())
}
/// Unavailability of the caller's own root is final, so waits must not retry it.
fn scope_error(e: uiautomation::Error) -> Error {
    match Error::from(e) {
        Error::StaleSnapshot => Error::StaleScope,
        other => other,
    }
}
fn root_is_gone(root: &IUIAutomationElement) -> bool {
    matches!(
        UIElement::from(root).get_process_id().map_err(scope_error),
        Err(Error::StaleScope)
    )
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: installed only after successful initialization on this worker.
        unsafe { CoUninitialize() }
    }
}

/// Run native lookups and caller-owned UIA operations in the same MTA.
pub fn on_worker<T: Send>(run: impl FnOnce(&Automation) -> Result<T> + Send) -> Result<T> {
    std::thread::scope(|s| {
        s.spawn(move || {
            // SAFETY: the new thread has no prior COM apartment. Drop balances S_OK/S_FALSE.
            unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok() }
                .map_err(|e| Error::Provider(e.code().0))?;
            let _apartment = Apartment;
            run(&Automation(UIAutomation::new_direct()?))
        })
        .join()
        .map_err(|_| Error::Worker)?
    })
}

pub struct Automation(UIAutomation);
struct Subscription<'a> {
    api: &'a UIAutomation,
    root: UIElement,
    handler: UIStructureChangeEventHandler,
}
impl Drop for Subscription<'_> {
    fn drop(&mut self) {
        let _ = self
            .api
            .remove_structure_changed_event_handler(&self.root, &self.handler);
    }
}
struct Capture {
    nodes: Vec<Node>,
    elements: Vec<UIElement>,
    ids: Vec<Vec<i32>>,
    automation_ids: Vec<String>,
}

/// Read-only view bounded by the last resolved scope.
#[derive(Clone, Copy)]
pub struct ControlView<'a> {
    tree: &'a Capture,
    root: usize,
    index: usize,
}
impl<'a> ControlView<'a> {
    pub fn role(self) -> Option<&'a str> {
        self.tree.nodes[self.index].role.as_deref()
    }
    pub fn name(self) -> Option<&'a str> {
        self.tree.nodes[self.index].name.as_deref()
    }
    pub fn automation_id(self) -> &'a str {
        &self.tree.automation_ids[self.index]
    }
    pub fn parent(self) -> Option<Self> {
        if self.index == self.root {
            return None;
        }
        Some(Self {
            index: self.tree.nodes[self.index].parent?,
            ..self
        })
    }
    pub fn descendants(self) -> impl Iterator<Item = Self> {
        (self.index + 1..self.tree.nodes.len())
            .take_while(move |&i| self.tree.nodes[i].parent >= Some(self.index))
            .map(move |index| Self { index, ..self })
    }
    pub fn children(self) -> impl Iterator<Item = Self> {
        self.descendants()
            .filter(move |c| c.tree.nodes[c.index].parent == Some(self.index))
    }
    pub fn ancestors(self) -> impl Iterator<Item = Self> {
        std::iter::successors(self.parent(), |p| p.parent())
    }
    pub fn siblings(self) -> impl Iterator<Item = Self> {
        self.parent()
            .into_iter()
            .flat_map(Self::children)
            .filter(move |s| s.index != self.index)
    }
}

// The ordinary UIA getters can substitute default values for missing state.
fn flag(element: &UIElement, property: UIProperty) -> Result<bool> {
    let raw: &IUIAutomationElement = element.as_ref();
    // SAFETY: the reference is live on this worker. Ignore provider defaults.
    let value = com(unsafe { raw.GetCurrentPropertyValueEx(property.into(), true) })?;
    match Variant::from(value).get_value() {
        Ok(Value::BOOL(value)) => Ok(value),
        _ => Err(Error::UnsupportedCapability),
    }
}
/// The upstream getter never frees the array that UIA allocates for each call.
fn runtime_id(element: &UIElement) -> Result<Vec<i32>> {
    let raw: &IUIAutomationElement = element.as_ref();
    // SAFETY: the reference is live on this worker.
    let array = com(unsafe { raw.GetRuntimeId() })?;
    if array.is_null() {
        return Err(Error::UnsupportedCapability);
    }
    // The caller owns the returned array. Converting from *mut takes ownership.
    let id: std::result::Result<Vec<i32>, uiautomation::Error> = SafeArray::from(array).try_into();
    Ok(id?)
}
fn actionable(element: &UIElement, id: &[i32]) -> Result<()> {
    if !flag(element, UIProperty::IsEnabled)? {
        return Err(Error::Disabled);
    }
    let bounds = element.get_bounding_rectangle()?;
    if flag(element, UIProperty::IsOffscreen)?
        || bounds.get_width() <= 0
        || bounds.get_height() <= 0
        || element.get_clickable_point()?.is_none()
    {
        return Err(Error::NotVisible);
    }
    if runtime_id(element)? != id {
        return Err(Error::StaleSnapshot);
    }
    Ok(())
}
fn value_pattern(element: &UIElement) -> Result<UIValuePattern> {
    if flag(element, UIProperty::IsPassword)?
        || !flag(element, UIProperty::IsValuePatternAvailable)?
    {
        return Err(Error::UnsupportedCapability);
    }
    Ok(element.get_pattern()?)
}
impl Automation {
    /// Retry lookups only. Structure events wake the worker, with a polling
    /// fallback for unreported state changes. Cancellation is cooperative.
    pub fn find_for(
        &self,
        root: &IUIAutomationElement,
        scopes: &[Condition],
        target: &Condition,
        timeout: Duration,
        cancelled: &AtomicBool,
    ) -> Result<IUIAutomationElement> {
        if cancelled.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        if timeout.is_zero() {
            return self.find(root, scopes, target);
        }
        let start = Instant::now();
        let (tx, rx) = mpsc::sync_channel(1);
        let notify: Box<CustomStructureChangedEventHandlerFn> = Box::new(move |_, _, _| {
            let _ = tx.try_send(());
            Ok(())
        });
        let handler = UIStructureChangeEventHandler::from(notify);
        let element = UIElement::from(root);
        let _subscription = self
            .0
            .add_structure_changed_event_handler(&element, TreeScope::Subtree, None, &handler)
            .ok()
            .map(|_| Subscription {
                api: &self.0,
                root: element,
                handler,
            });
        loop {
            if cancelled.load(Ordering::Acquire) {
                return Err(Error::Cancelled);
            }
            let result = self.find(root, scopes, target);
            if cancelled.load(Ordering::Acquire) {
                return Err(Error::Cancelled);
            }
            match result {
                Err(
                    Error::Query(Failure {
                        code: "NoMatch", ..
                    })
                    | Error::StaleSnapshot,
                ) => {}
                other => return other,
            }
            let delay = timeout
                .saturating_sub(start.elapsed())
                .min(Duration::from_millis(100));
            if _subscription.is_some() {
                let _ = rx.recv_timeout(delay);
            } else {
                std::thread::sleep(delay);
            }
            if cancelled.load(Ordering::Acquire) {
                return Err(Error::Cancelled);
            }
            if start.elapsed() >= timeout {
                return Err(Error::Timeout);
            }
        }
    }
    /// Resolve once and dispatch at most one Invoke. Never retry an uncertain outcome.
    pub fn click(
        &self,
        root: &IUIAutomationElement,
        scopes: &[Condition],
        target: &Condition,
    ) -> Result<()> {
        let element = UIElement::from(self.find(root, scopes, target)?);
        let id = runtime_id(&element)?;
        if !flag(&element, UIProperty::IsInvokePatternAvailable)? {
            return Err(Error::UnsupportedCapability);
        }
        let invoke: UIInvokePattern = element.get_pattern()?;
        actionable(&element, &id)?;
        invoke.invoke().map_err(|_| Error::ActionOutcomeUnknown)
    }
    pub fn read_value(
        &self,
        root: &IUIAutomationElement,
        scopes: &[Condition],
        target: &Condition,
    ) -> Result<String> {
        let element = UIElement::from(self.find(root, scopes, target)?);
        let pattern = value_pattern(&element)?;
        let raw: &IUIAutomationValuePattern = pattern.as_ref();
        // SAFETY: the pattern is live on this worker.
        let value = com(unsafe { raw.CurrentValue() })?;
        // Discard the text if the control became protected during the read.
        if flag(&element, UIProperty::IsPassword)? {
            return Err(Error::UnsupportedCapability);
        }
        String::from_utf16(&value).map_err(|_| Error::UnsupportedCapability)
    }
    pub fn fill(
        &self,
        root: &IUIAutomationElement,
        scopes: &[Condition],
        target: &Condition,
        value: &str,
    ) -> Result<()> {
        if value.contains('\0') {
            return Err(Error::UnsupportedCapability);
        }
        let element = UIElement::from(self.find(root, scopes, target)?);
        let id = runtime_id(&element)?;
        let pattern = value_pattern(&element)?;
        if pattern.is_readonly()? {
            return Err(Error::NotEditable);
        }
        actionable(&element, &id)?;
        pattern
            .set_value(value)
            .map_err(|_| Error::ActionOutcomeUnknown)
    }
    pub fn from_window(&self, hwnd: isize) -> Result<IUIAutomationElement> {
        if hwnd == 0 {
            return Err(Error::StaleScope);
        }
        let element = self.0.element_from_handle(hwnd.into());
        Ok(element.map_err(scope_error)?.into())
    }
    pub fn find(
        &self,
        root: &IUIAutomationElement,
        scopes: &[Condition],
        target: &Condition,
    ) -> Result<IUIAutomationElement> {
        self.find_where(root, scopes, target, |_| true)
    }
    pub fn find_where(
        &self,
        root: &IUIAutomationElement,
        scopes: &[Condition],
        target: &Condition,
        test: impl FnMut(ControlView<'_>) -> bool,
    ) -> Result<IUIAutomationElement> {
        self.search(root, scopes, target, true, test)?
            .pop()
            .ok_or(Error::StaleSnapshot)
    }
    pub fn find_all(
        &self,
        root: &IUIAutomationElement,
        scopes: &[Condition],
        target: &Condition,
    ) -> Result<Vec<IUIAutomationElement>> {
        self.search(root, scopes, target, false, |_| true)
    }
    fn search(
        &self,
        root: &IUIAutomationElement,
        scopes: &[Condition],
        target: &Condition,
        unique: bool,
        test: impl FnMut(ControlView<'_>) -> bool,
    ) -> Result<Vec<IUIAutomationElement>> {
        match self.search_once(root, scopes, target, unique, test) {
            Err(Error::StaleSnapshot) if root_is_gone(root) => Err(Error::StaleScope),
            other => other,
        }
    }
    fn search_once(
        &self,
        root: &IUIAutomationElement,
        scopes: &[Condition],
        target: &Condition,
        unique: bool,
        mut test: impl FnMut(ControlView<'_>) -> bool,
    ) -> Result<Vec<IUIAutomationElement>> {
        if scopes.iter().chain([target]).any(|c| {
            !matches!(
                c.role.as_str(),
                "button" | "link" | "checkbox" | "dialog" | "edit" | "window" | "group"
            )
        }) {
            return Err(Error::UnsupportedCapability);
        }
        let before = self.capture(root)?;
        let hits = resolve_filtered(&before.nodes, scopes, target, unique, |root, index| {
            test(ControlView {
                tree: &before,
                root,
                index,
            })
        });
        let after = self.capture(root)?;
        if before.nodes != after.nodes
            || before.ids != after.ids
            || before.automation_ids != after.automation_ids
        {
            return Err(Error::StaleSnapshot);
        }
        hits?
            .into_iter()
            .map(|i| {
                if !self
                    .0
                    .compare_elements(&before.elements[i], &after.elements[i])?
                {
                    return Err(Error::StaleSnapshot);
                }
                Ok(after.elements[i].clone().into())
            })
            .collect()
    }
    fn capture(&self, root: &IUIAutomationElement) -> Result<Capture> {
        let root = UIElement::from(root);
        let desktop = self.0.get_root_element()?;
        if self
            .0
            .compare_elements(&root, &desktop)
            .map_err(scope_error)?
        {
            return Err(Error::UnsupportedCapability);
        }
        let pid = root.get_process_id().map_err(scope_error)?;
        let condition = self.0.create_true_condition()?;
        let walker = self.0.get_raw_view_walker()?;
        // A detached provider may still report its old parent. Check each
        // reverse edge too, without enumerating unrelated top-level windows.
        let mut current = root.clone();
        let mut checked = 0usize;
        loop {
            let parent = walker
                .get_parent(&current)
                .map_err(|e| match e.code() as u32 {
                    // A null parent arrives as code 0: the chain never reached the desktop.
                    0 | 0x80004003 => Error::StaleScope,
                    _ => scope_error(e),
                })?;
            if self.0.compare_elements(&desktop, &parent)? {
                break;
            }
            let siblings = parent.find_all(TreeScope::Children, &condition)?;
            checked += siblings.len();
            if checked > 100_000 {
                return Err(Error::SnapshotLimit);
            }
            let mut attached = false;
            for child in siblings {
                if self.0.compare_elements(&child, &current)? {
                    attached = true;
                    break;
                }
            }
            if !attached {
                return Err(Error::StaleScope);
            }
            current = parent;
        }
        let cache = self.0.create_cache_request()?;
        cache.set_tree_scope(TreeScope::Element)?;
        for property in [
            UIProperty::ProcessId,
            UIProperty::ControlType,
            UIProperty::IsControlElement,
            UIProperty::Name,
            UIProperty::IsDialog,
            UIProperty::AutomationId,
        ] {
            cache.add_property(property)?;
        }
        let mut pending = vec![(root.build_updated_cache(&cache)?, None)];
        let mut out = Capture {
            nodes: vec![],
            elements: vec![],
            ids: vec![],
            automation_ids: vec![],
        };
        let mut bytes = 0;
        let mut visited = 0;
        while let Some((element, mut parent)) = pending.pop() {
            visited += 1;
            if visited > 100_000 {
                return Err(Error::SnapshotLimit);
            }
            if element.get_cached_process_id()? as u32 != pid {
                continue;
            }
            let kind = element.get_cached_control_type()?;
            if parent.is_some() && kind == ControlType::Window {
                continue;
            }
            let children = element.find_all_build_cache(TreeScope::Children, &condition, &cache)?;
            if visited + pending.len() + children.len() > 100_000 {
                return Err(Error::SnapshotLimit);
            }
            if parent.is_none() || element.is_cached_control_element()? {
                let role = match kind {
                    ControlType::Button => Some("button"),
                    ControlType::CheckBox => Some("checkbox"),
                    ControlType::Hyperlink => Some("link"),
                    ControlType::Window if element.is_cached_dialog()? => Some("dialog"),
                    ControlType::Window => Some("window"),
                    ControlType::Edit => Some("edit"),
                    ControlType::Group => Some("group"),
                    _ => None,
                };
                let raw: &IUIAutomationElement = element.as_ref();
                // Ill-formed text stays unknown. A lossy copy could equal another name.
                // SAFETY: the reference is live and both properties are in its cache.
                let name = String::from_utf16(&com(unsafe { raw.CachedName() })?).ok();
                let automation_id = com(unsafe { raw.CachedAutomationId() })?;
                let automation_id = String::from_utf16(&automation_id).unwrap_or_default();
                let identity = runtime_id(&element)?;
                if identity.is_empty() {
                    return Err(Error::UnsupportedCapability);
                }
                bytes += name.as_ref().map_or(0, String::len)
                    + automation_id.len()
                    + identity.len() * 4
                    + 64;
                if bytes > 32 * 1024 * 1024 {
                    return Err(Error::SnapshotLimit);
                }
                let index = out.nodes.len();
                out.nodes.push(Node {
                    parent,
                    role: role.map(str::to_owned),
                    name,
                });
                out.ids.push(identity);
                out.automation_ids.push(automation_id);
                out.elements.push(element);
                parent = Some(index);
            }
            pending.extend(children.into_iter().rev().map(|e| (e, parent)));
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn provider(code: u32) -> uiautomation::Error {
        uiautomation::Error::new(code as i32, "fixture")
    }

    #[test]
    fn provider_failures_stay_distinct() {
        let error = |code| Error::from(provider(code));
        assert!(matches!(error(0x80040201), Error::StaleSnapshot));
        assert!(matches!(
            scope_error(provider(0x80040201)),
            Error::StaleScope
        ));
        assert!(matches!(error(0x80070005), Error::AccessDenied));
        for code in [0x80131505, 0x800705b4] {
            assert!(matches!(
                scope_error(provider(code)),
                Error::ProviderTimeout
            ));
        }
        // A disconnected provider is neither an absent control nor a stale one.
        for code in [0x80010108, 0x800706ba, 0x80004005] {
            assert!(matches!(
                scope_error(provider(code)),
                Error::Provider(c) if c == code as i32
            ));
        }
    }

    #[test]
    fn null_results_are_not_provider_code_zero() {
        let null: Result<()> = com(Err(windows::core::Error::empty()));
        assert!(matches!(null, Err(Error::UnsupportedCapability)));
    }
}
