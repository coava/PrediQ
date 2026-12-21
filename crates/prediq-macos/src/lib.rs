//! macOS Accessibility (AX) adapter: scoped, bounded queries over native elements.
//!
//! The crate is empty on other platforms, so dependents must gate their use of it.
//!
//! # Mapping
//!
//! | Portable role | AX role and subrole |
//! | --- | --- |
//! | `button` | `AXButton` |
//! | `checkbox` | `AXCheckBox`, except the `AXSwitch` and `AXToggle` subroles |
//! | `link` | `AXLink` |
//! | `row` | `AXRow` |
//! | `cell` | `AXCell` |
//! | `dialog` | `AXSheet`, `AXWindow` with `AXDialog` or `AXSystemDialog`, `AXGroup` with `AXApplicationDialog` |
//!
//! Every other role stays unknown (`None`). The name is the first non-empty value
//! of `AXTitle` and `AXDescription`, compared without normalization. `AXValue` is
//! never read, so protected values cannot enter a capture.
#![cfg(target_os = "macos")]
#![deny(unsafe_op_in_unsafe_fn)]

use std::collections::HashMap;
use std::ffi::c_void;
use std::fmt;
use std::ptr::{self, NonNull};
use std::time::{Duration, Instant};

use prediq_core::semantic::{Condition, Failure, Node, resolve};

/// Pointer-compatible with Apple's `AXUIElementRef`.
pub type AXUIElementRef = *const c_void;

#[allow(non_upper_case_globals)]
mod ffi {
    use std::ffi::c_void;

    pub type CFTypeRef = *const c_void;
    pub type CFIndex = isize;
    pub type Boolean = u8;
    pub type AXError = i32;

    #[repr(C)]
    pub struct CFRange {
        pub location: CFIndex,
        pub length: CFIndex,
    }

    // Only the addresses of these framework-owned tables are used.
    #[repr(C)]
    pub struct CFArrayCallBacks {
        _words: [usize; 5],
    }
    #[repr(C)]
    pub struct CFDictionaryKeyCallBacks {
        _words: [usize; 6],
    }
    #[repr(C)]
    pub struct CFDictionaryValueCallBacks {
        _words: [usize; 5],
    }

    pub const UTF8: u32 = 0x0800_0100;
    pub const AX_VALUE_ERROR_TYPE: u32 = 5;

    pub const SUCCESS: AXError = 0;
    pub const INVALID_ELEMENT: AXError = -25202;
    pub const CANNOT_COMPLETE: AXError = -25204;
    pub const ATTRIBUTE_UNSUPPORTED: AXError = -25205;
    pub const NOT_IMPLEMENTED: AXError = -25208;
    pub const API_DISABLED: AXError = -25211;
    pub const NO_VALUE: AXError = -25212;

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        pub static kCFTypeArrayCallBacks: CFArrayCallBacks;
        pub static kCFTypeDictionaryKeyCallBacks: CFDictionaryKeyCallBacks;
        pub static kCFTypeDictionaryValueCallBacks: CFDictionaryValueCallBacks;
        pub static kCFBooleanTrue: CFTypeRef;

        pub fn CFRetain(cf: CFTypeRef) -> CFTypeRef;
        pub fn CFRelease(cf: CFTypeRef);
        pub fn CFEqual(a: CFTypeRef, b: CFTypeRef) -> Boolean;
        pub fn CFHash(cf: CFTypeRef) -> usize;
        pub fn CFGetTypeID(cf: CFTypeRef) -> usize;
        pub fn CFStringGetTypeID() -> usize;
        pub fn CFArrayGetTypeID() -> usize;
        pub fn CFNullGetTypeID() -> usize;
        pub fn CFArrayCreate(
            allocator: CFTypeRef,
            values: *const CFTypeRef,
            count: CFIndex,
            callbacks: *const CFArrayCallBacks,
        ) -> CFTypeRef;
        pub fn CFArrayGetCount(array: CFTypeRef) -> CFIndex;
        pub fn CFArrayGetValueAtIndex(array: CFTypeRef, index: CFIndex) -> CFTypeRef;
        pub fn CFDictionaryCreate(
            allocator: CFTypeRef,
            keys: *const CFTypeRef,
            values: *const CFTypeRef,
            count: CFIndex,
            key_callbacks: *const CFDictionaryKeyCallBacks,
            value_callbacks: *const CFDictionaryValueCallBacks,
        ) -> CFTypeRef;
        pub fn CFStringCreateWithBytes(
            allocator: CFTypeRef,
            bytes: *const u8,
            count: CFIndex,
            encoding: u32,
            external: Boolean,
        ) -> CFTypeRef;
        pub fn CFStringGetLength(string: CFTypeRef) -> CFIndex;
        pub fn CFStringGetBytes(
            string: CFTypeRef,
            range: CFRange,
            encoding: u32,
            loss_byte: u8,
            external: Boolean,
            buffer: *mut u8,
            capacity: CFIndex,
            used: *mut CFIndex,
        ) -> CFIndex;
    }

    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        pub static kAXTrustedCheckOptionPrompt: CFTypeRef;

        pub fn AXIsProcessTrusted() -> Boolean;
        pub fn AXIsProcessTrustedWithOptions(options: CFTypeRef) -> Boolean;
        pub fn AXUIElementGetTypeID() -> usize;
        pub fn AXUIElementCreateApplication(pid: i32) -> CFTypeRef;
        pub fn AXUIElementCreateSystemWide() -> CFTypeRef;
        pub fn AXUIElementGetPid(element: CFTypeRef, pid: *mut i32) -> AXError;
        pub fn AXUIElementSetMessagingTimeout(element: CFTypeRef, seconds: f32) -> AXError;
        pub fn AXUIElementGetAttributeValueCount(
            element: CFTypeRef,
            attribute: CFTypeRef,
            count: *mut CFIndex,
        ) -> AXError;
        pub fn AXUIElementCopyAttributeValues(
            element: CFTypeRef,
            attribute: CFTypeRef,
            index: CFIndex,
            max_values: CFIndex,
            values: *mut CFTypeRef,
        ) -> AXError;
        pub fn AXUIElementCopyMultipleAttributeValues(
            element: CFTypeRef,
            attributes: CFTypeRef,
            options: u32,
            values: *mut CFTypeRef,
        ) -> AXError;
        pub fn AXValueGetTypeID() -> usize;
        pub fn AXValueGetType(value: CFTypeRef) -> u32;
        pub fn AXValueGetValue(value: CFTypeRef, kind: u32, out: *mut c_void) -> Boolean;
    }
}

/// Adapter failures. Provider problems are never reported as an absent match.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// The calling process is not trusted for Accessibility, or trust was revoked.
    PermissionDenied,
    /// The process ID is not positive, or the element is the system-wide object.
    InvalidRoot,
    /// A supplied pointer was null or not an `AXUIElement`.
    InvalidElement,
    /// A limit was zero, or the timeout cannot be represented.
    InvalidLimits,
    /// The caller-supplied root no longer exists.
    StaleScope,
    /// The tree changed while the query ran. Retry against current state.
    StaleSnapshot,
    /// The tree exceeds the configured node, depth or byte limit.
    SnapshotLimit,
    /// The attempt reached its deadline.
    Timeout,
    /// The application did not answer an Accessibility request.
    ProviderUnavailable,
    /// The provider does not supply something the query requires.
    UnsupportedCapability(&'static str),
    /// The provider returned a malformed value or an inconsistent tree.
    InvalidProviderData(&'static str),
    /// Any other `AXError` code.
    Provider(i32),
    /// Core Foundation could not create an object.
    AllocationFailed,
    /// Core resolution failed, for example with no match or an ambiguous match.
    Resolution(Failure),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PermissionDenied => f.write_str(
                "Accessibility access denied: authorize the app hosting this process in \
                 System Settings > Privacy & Security > Accessibility",
            ),
            Self::InvalidRoot => f.write_str("root must belong to one application process"),
            Self::InvalidElement => f.write_str("pointer is not an AXUIElement"),
            Self::InvalidLimits => f.write_str("limits must be positive and representable"),
            Self::StaleScope => f.write_str("root element no longer exists"),
            Self::StaleSnapshot => f.write_str("accessibility tree changed during the query"),
            Self::SnapshotLimit => f.write_str("accessibility tree exceeds configured limits"),
            Self::Timeout => f.write_str("accessibility query timed out"),
            Self::ProviderUnavailable => f.write_str("application did not answer"),
            Self::UnsupportedCapability(what) => write!(f, "unsupported capability: {what}"),
            Self::InvalidProviderData(what) => write!(f, "invalid provider data: {what}"),
            Self::Provider(code) => write!(f, "accessibility error {code}"),
            Self::AllocationFailed => f.write_str("Core Foundation allocation failed"),
            Self::Resolution(failure) => write!(f, "resolution failed: {failure:?}"),
        }
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

/// Reports whether this process is trusted. Never prompts.
pub fn is_trusted() -> bool {
    // SAFETY: the function takes no arguments and has no preconditions.
    unsafe { ffi::AXIsProcessTrusted() != 0 }
}

/// Explicit setup request: asks macOS to show its authorization prompt if needed.
///
/// Returns the current state without waiting for the user. Check [`is_trusted`]
/// again after they return. Queries never call this.
pub fn request_trust() -> Result<bool> {
    // SAFETY: both constants are valid CF objects for the life of the process. The
    // dictionary retains them, and the arrays outlive the call that reads them.
    unsafe {
        let keys = [ffi::kAXTrustedCheckOptionPrompt];
        let values = [ffi::kCFBooleanTrue];
        let options = Owned::from_create(ffi::CFDictionaryCreate(
            ptr::null(),
            keys.as_ptr(),
            values.as_ptr(),
            1,
            &raw const ffi::kCFTypeDictionaryKeyCallBacks,
            &raw const ffi::kCFTypeDictionaryValueCallBacks,
        ))
        .ok_or(Error::AllocationFailed)?;
        Ok(ffi::AXIsProcessTrustedWithOptions(options.raw()) != 0)
    }
}

/// Owns exactly one retain on a live CF object. `NonNull` keeps it `!Send + !Sync`.
#[derive(Debug)]
struct Owned(NonNull<c_void>);

impl Owned {
    /// # Safety
    /// `raw` must be null or a CF object whose +1 retain passes to the result.
    unsafe fn from_create(raw: ffi::CFTypeRef) -> Option<Self> {
        NonNull::new(raw.cast_mut()).map(Self)
    }

    /// # Safety
    /// `raw` must be null or a CF object that is live for this call.
    unsafe fn from_get(raw: ffi::CFTypeRef) -> Option<Self> {
        let raw = NonNull::new(raw.cast_mut())?;
        // SAFETY: non-null and live by the caller's contract.
        unsafe { ffi::CFRetain(raw.as_ptr()) };
        Some(Self(raw))
    }

    fn raw(&self) -> ffi::CFTypeRef {
        self.0.as_ptr()
    }

    fn type_id(&self) -> usize {
        // SAFETY: self owns a live CF object.
        unsafe { ffi::CFGetTypeID(self.raw()) }
    }
}

impl Clone for Owned {
    fn clone(&self) -> Self {
        // SAFETY: self owns a live CF object. The new value owns the added retain.
        unsafe { ffi::CFRetain(self.raw()) };
        Self(self.0)
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: balances the single retain owned by self.
        unsafe { ffi::CFRelease(self.raw()) };
    }
}

/// A CFArray, checked by type at construction.
struct Array(Owned);

impl Array {
    fn new(value: Owned, what: &'static str) -> Result<Self> {
        // SAFETY: the function has no preconditions.
        if value.type_id() == unsafe { ffi::CFArrayGetTypeID() } {
            Ok(Self(value))
        } else {
            Err(Error::InvalidProviderData(what))
        }
    }

    fn len(&self) -> usize {
        // SAFETY: self holds a live CFArray.
        usize::try_from(unsafe { ffi::CFArrayGetCount(self.0.raw()) }).unwrap_or(0)
    }

    fn get(&self, index: usize) -> Option<Owned> {
        if index >= self.len() {
            return None;
        }
        // SAFETY: the index is in bounds, so it fits CFIndex. AX arrays hold CF
        // objects, and the live array keeps the item alive until it is retained.
        unsafe { Owned::from_get(ffi::CFArrayGetValueAtIndex(self.0.raw(), index as isize)) }
    }
}

fn cf_string(text: &str) -> Result<Owned> {
    // SAFETY: the pointer and length describe valid UTF-8, copied by the call. A
    // Rust allocation never exceeds isize::MAX.
    unsafe {
        Owned::from_create(ffi::CFStringCreateWithBytes(
            ptr::null(),
            text.as_ptr(),
            text.len() as isize,
            ffi::UTF8,
            0,
        ))
    }
    .ok_or(Error::AllocationFailed)
}

/// A retained native `AXUIElement`. Equality is native identity (`CFEqual`).
#[derive(Clone, Debug)]
pub struct Element(Owned);

impl Element {
    /// Wraps an element the caller already holds, adding one retain.
    /// The caller keeps its own reference and remains responsible for it.
    ///
    /// # Safety
    /// `raw` must be null or point to a Core Foundation object that stays live for
    /// the duration of this call.
    pub unsafe fn from_raw(raw: AXUIElementRef) -> Result<Self> {
        // SAFETY: forwarded from the caller's contract.
        let value = unsafe { Owned::from_get(raw) }.ok_or(Error::InvalidElement)?;
        Self::from_owned(value).ok_or(Error::InvalidElement)
    }

    /// Borrows the native reference without changing its retain count.
    ///
    /// It is valid while this wrapper or another retain is alive. Call `CFRetain`
    /// to keep it longer, and do not release the borrowed reference.
    pub fn as_raw(&self) -> AXUIElementRef {
        self.0.raw()
    }

    fn from_owned(value: Owned) -> Option<Self> {
        // SAFETY: the function has no preconditions.
        (value.type_id() == unsafe { ffi::AXUIElementGetTypeID() }).then_some(Self(value))
    }

    fn pid(&self) -> Result<i32> {
        let mut pid = 0;
        // SAFETY: self is a live AXUIElement and `pid` is writable.
        match unsafe { ffi::AXUIElementGetPid(self.as_raw(), &mut pid) } {
            ffi::SUCCESS => Ok(pid),
            ffi::INVALID_ELEMENT => Err(Error::StaleSnapshot),
            code => Err(Error::Provider(code)),
        }
    }

    fn hash_code(&self) -> usize {
        // SAFETY: self is a live CF object.
        unsafe { ffi::CFHash(self.as_raw()) }
    }
}

impl PartialEq for Element {
    fn eq(&self, other: &Self) -> bool {
        // SAFETY: both are live CF objects.
        unsafe { ffi::CFEqual(self.as_raw(), other.as_raw()) != 0 }
    }
}

impl Eq for Element {}

/// Bounds for one query. Exceeding any of them is an error, never a truncation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Elements per capture.
    pub max_nodes: usize,
    /// Levels below the root.
    pub max_depth: usize,
    /// UTF-8 bytes of roles and names per capture.
    pub max_bytes: usize,
    /// Deadline for the whole query, including revalidation. A request to the root
    /// itself uses the process's default AX timeout and can overrun this, because
    /// the adapter does not alter the caller's element.
    pub timeout: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_nodes: 10_000,
            max_depth: 256,
            max_bytes: 4 * 1024 * 1024,
            timeout: Duration::from_secs(10),
        }
    }
}

/// An explicit search root in one process. Creating it runs no query.
///
/// The root can match itself, and traversal never leaves its subtree. A descendant
/// owned by another process fails with [`Error::UnsupportedCapability`], because
/// skipping it could hide a match.
#[derive(Debug, Clone)]
pub struct Root {
    element: Element,
    pid: i32,
    limits: Limits,
}

impl Root {
    /// Targets an application by process ID. Use [`Root::windows`] to narrow it.
    pub fn application(pid: i32, limits: Limits) -> Result<Self> {
        require_trust()?;
        if pid <= 0 {
            return Err(Error::InvalidRoot);
        }
        // SAFETY: creation accepts any pid and returns a +1 reference or null.
        let value = unsafe { Owned::from_create(ffi::AXUIElementCreateApplication(pid)) }
            .ok_or(Error::AllocationFailed)?;
        Self::new(
            Element::from_owned(value).ok_or(Error::InvalidElement)?,
            limits,
        )
    }

    /// Targets an element the caller holds, such as a window or dialog.
    pub fn new(element: Element, limits: Limits) -> Result<Self> {
        require_trust()?;
        if limits.max_nodes == 0 || limits.max_bytes == 0 || limits.timeout.is_zero() {
            return Err(Error::InvalidLimits);
        }
        // SAFETY: creation has no preconditions and returns a +1 reference or null.
        let system = unsafe { Owned::from_create(ffi::AXUIElementCreateSystemWide()) }
            .and_then(Element::from_owned)
            .ok_or(Error::AllocationFailed)?;
        if element == system {
            return Err(Error::InvalidRoot);
        }
        let pid = element.pid().map_err(as_root_error)?;
        if pid <= 0 {
            return Err(Error::InvalidRoot);
        }
        Ok(Self {
            element,
            pid,
            limits,
        })
    }

    pub fn element(&self) -> &Element {
        &self.element
    }

    /// Lists the windows of an application root, in provider order.
    pub fn windows(&self) -> Result<Vec<Element>> {
        let attempt = Attempt::start(self)?;
        let windows = attempt
            .elements(
                &self.element,
                &cf_string("AXWindows")?,
                self.limits.max_nodes,
            )?
            .ok_or(Error::UnsupportedCapability("AXWindows"))?;
        for window in &windows {
            attempt.require_same_process(window)?;
        }
        Ok(windows)
    }

    /// Returns the only element matching `terminal` inside the ordered `scopes`.
    pub fn find(&self, scopes: &[Condition], terminal: &Condition) -> Result<Element> {
        let mut found = self.query(scopes, terminal, true)?;
        match (found.pop(), found.is_empty()) {
            (Some(element), true) => Ok(element),
            _ => Err(Error::InvalidProviderData(
                "unique resolution was not unique",
            )),
        }
    }

    /// Returns every match in provider order. Each scope must still be unique.
    pub fn find_all(&self, scopes: &[Condition], terminal: &Condition) -> Result<Vec<Element>> {
        self.query(scopes, terminal, false)
    }

    /// Resolves on one capture, then requires a second, current capture to resolve
    /// to the same native elements. This rechecks identity, scope and uniqueness
    /// without rejecting changes that do not affect the answer.
    fn query(
        &self,
        scopes: &[Condition],
        terminal: &Condition,
        unique: bool,
    ) -> Result<Vec<Element>> {
        if scopes
            .iter()
            .chain([terminal])
            .any(|condition| matches!(condition.role.as_str(), "edit" | "window" | "group"))
        {
            return Err(Error::UnsupportedCapability("unmapped desktop role"));
        }
        let attempt = Attempt::start(self)?;
        let attributes = Attributes::new()?;
        let first = attempt
            .capture(&attributes)?
            .resolve(scopes, terminal, unique)?;
        let current = match attempt
            .capture(&attributes)?
            .resolve(scopes, terminal, unique)
        {
            Err(Error::Resolution(_)) => return Err(Error::StaleSnapshot),
            result => result?,
        };
        if first != current {
            return Err(Error::StaleSnapshot);
        }
        require_trust()?;
        Ok(current)
    }
}

fn require_trust() -> Result<()> {
    if is_trusted() {
        Ok(())
    } else {
        Err(Error::PermissionDenied)
    }
}

fn as_root_error(error: Error) -> Error {
    match error {
        Error::StaleSnapshot => Error::StaleScope,
        other => other,
    }
}

const BATCH: [&str; 4] = ["AXRole", "AXSubrole", "AXTitle", "AXDescription"];

struct Attributes {
    batch: Array,
    children: Owned,
}

impl Attributes {
    fn new() -> Result<Self> {
        let names = BATCH
            .iter()
            .map(|name| cf_string(name))
            .collect::<Result<Vec<_>>>()?;
        let raw: Vec<_> = names.iter().map(Owned::raw).collect();
        // SAFETY: `raw` holds live CF objects, which the array retains itself.
        let batch = unsafe {
            Owned::from_create(ffi::CFArrayCreate(
                ptr::null(),
                raw.as_ptr(),
                raw.len() as isize,
                &raw const ffi::kCFTypeArrayCallBacks,
            ))
        }
        .ok_or(Error::AllocationFailed)?;
        Ok(Self {
            batch: Array::new(batch, "attribute list")?,
            children: cf_string("AXChildren")?,
        })
    }
}

struct Capture {
    nodes: Vec<Node>,
    elements: Vec<Element>,
}

impl Capture {
    fn resolve(
        &self,
        scopes: &[Condition],
        terminal: &Condition,
        unique: bool,
    ) -> Result<Vec<Element>> {
        resolve(&self.nodes, scopes, terminal, unique)
            .map_err(Error::Resolution)?
            .into_iter()
            .map(|index| {
                self.elements
                    .get(index)
                    .cloned()
                    .ok_or(Error::InvalidProviderData("resolved index out of range"))
            })
            .collect()
    }
}

/// One deadline-bound run against a root.
struct Attempt<'a> {
    root: &'a Root,
    deadline: Instant,
}

impl<'a> Attempt<'a> {
    fn start(root: &'a Root) -> Result<Self> {
        require_trust()?;
        let deadline = Instant::now()
            .checked_add(root.limits.timeout)
            .ok_or(Error::InvalidLimits)?;
        Ok(Self { root, deadline })
    }

    fn remaining(&self) -> Result<Duration> {
        let remaining = self.deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            Err(Error::Timeout)
        } else {
            Ok(remaining)
        }
    }

    fn is_root(&self, element: &Element) -> bool {
        element.as_raw() == self.root.element.as_raw()
    }

    /// Sends one request, limiting adapter-owned references to the time left and
    /// restoring their default timeout afterwards.
    fn call(
        &self,
        element: &Element,
        request: impl FnOnce(AXUIElementRef) -> ffi::AXError,
    ) -> Result<ffi::AXError> {
        let seconds = self.remaining()?.as_secs_f32().max(0.001);
        let raw = element.as_raw();
        if self.is_root(element) {
            return Ok(request(raw));
        }
        // SAFETY: `element` keeps `raw` live for both calls. Zero restores the default.
        self.check(
            unsafe { ffi::AXUIElementSetMessagingTimeout(raw, seconds) },
            element,
        )?;
        let code = request(raw);
        // SAFETY: as above.
        let restored = unsafe { ffi::AXUIElementSetMessagingTimeout(raw, 0.0) };
        if code == ffi::SUCCESS && restored != ffi::SUCCESS {
            // The request may have produced an owned result, which its caller drops.
            return Ok(restored);
        }
        Ok(code)
    }

    fn check(&self, code: ffi::AXError, element: &Element) -> Result<()> {
        Err(match code {
            ffi::SUCCESS => return Ok(()),
            ffi::API_DISABLED => Error::PermissionDenied,
            ffi::INVALID_ELEMENT if self.is_root(element) => Error::StaleScope,
            ffi::INVALID_ELEMENT => Error::StaleSnapshot,
            ffi::NOT_IMPLEMENTED => Error::UnsupportedCapability("Accessibility API"),
            ffi::CANNOT_COMPLETE => {
                // Revoked trust can surface as a failed message.
                require_trust()?;
                self.remaining()?;
                Error::ProviderUnavailable
            }
            code => Error::Provider(code),
        })
    }

    fn require_same_process(&self, element: &Element) -> Result<()> {
        if element.pid()? == self.root.pid {
            Ok(())
        } else {
            Err(Error::UnsupportedCapability("element in another process"))
        }
    }

    /// Reads an element array after checking its size. `None` means unsupported.
    fn elements(
        &self,
        element: &Element,
        attribute: &Owned,
        limit: usize,
    ) -> Result<Option<Vec<Element>>> {
        const WHAT: &str = "element array";
        let mut count: ffi::CFIndex = 0;
        // SAFETY: `raw` and the attribute string are live, and `count` is writable.
        let code = self.call(element, |raw| unsafe {
            ffi::AXUIElementGetAttributeValueCount(raw, attribute.raw(), &mut count)
        })?;
        match code {
            ffi::ATTRIBUTE_UNSUPPORTED => return Ok(None),
            ffi::NO_VALUE => return Ok(Some(Vec::new())),
            code => self.check(code, element)?,
        }
        let expected = usize::try_from(count).map_err(|_| Error::InvalidProviderData(WHAT))?;
        if expected == 0 {
            return Ok(Some(Vec::new()));
        }
        if expected > limit {
            return Err(Error::SnapshotLimit);
        }

        let mut values: ffi::CFTypeRef = ptr::null();
        // SAFETY: as above. `values` receives a +1 array or stays null.
        let code = self.call(element, |raw| unsafe {
            ffi::AXUIElementCopyAttributeValues(raw, attribute.raw(), 0, count, &mut values)
        })?;
        // SAFETY: takes the +1 reference once, and releases it on every path below.
        let values = unsafe { Owned::from_create(values) };
        if matches!(code, ffi::NO_VALUE | ffi::ATTRIBUTE_UNSUPPORTED) {
            // The attribute had values a moment ago.
            return Err(Error::StaleSnapshot);
        }
        self.check(code, element)?;
        let values = Array::new(values.ok_or(Error::InvalidProviderData(WHAT))?, WHAT)?;
        if values.len() != expected {
            return Err(Error::StaleSnapshot);
        }
        (0..expected)
            .map(|index| {
                values
                    .get(index)
                    .and_then(Element::from_owned)
                    .ok_or(Error::InvalidProviderData(WHAT))
            })
            .collect::<Result<Vec<_>>>()
            .map(Some)
    }

    /// Reads role and name in one batched request.
    fn describe(
        &self,
        element: &Element,
        attributes: &Attributes,
        bytes_left: &mut usize,
    ) -> Result<(Option<String>, Option<String>)> {
        const WHAT: &str = "attribute batch";
        let mut values: ffi::CFTypeRef = ptr::null();
        // SAFETY: `raw` and the attribute array are live. `values` receives a +1
        // array or stays null.
        let code = self.call(element, |raw| unsafe {
            ffi::AXUIElementCopyMultipleAttributeValues(
                raw,
                attributes.batch.0.raw(),
                0,
                &mut values,
            )
        })?;
        // SAFETY: takes the +1 reference once, and releases it on every path below.
        let values = unsafe { Owned::from_create(values) };
        self.check(code, element)?;
        let values = Array::new(values.ok_or(Error::InvalidProviderData(WHAT))?, WHAT)?;
        if values.len() != BATCH.len() {
            return Err(Error::InvalidProviderData(WHAT));
        }
        let mut read = |index: usize| -> Result<Option<String>> {
            let value = values
                .get(index)
                .ok_or(Error::InvalidProviderData(BATCH[index]))?;
            self.text(&value, element, BATCH[index], bytes_left)
        };
        let role = read(0)?;
        let subrole = read(1)?;
        let title = read(2)?;
        let description = read(3)?;
        Ok((
            semantic_role(role.as_deref(), subrole.as_deref()).map(str::to_owned),
            semantic_name(title, description),
        ))
    }

    /// Decodes one batch slot: a string, or a marker for a missing attribute.
    fn text(
        &self,
        value: &Owned,
        element: &Element,
        what: &'static str,
        bytes_left: &mut usize,
    ) -> Result<Option<String>> {
        let kind = value.type_id();
        // SAFETY: type ID functions have no preconditions.
        let (string, null, ax_value) = unsafe {
            (
                ffi::CFStringGetTypeID(),
                ffi::CFNullGetTypeID(),
                ffi::AXValueGetTypeID(),
            )
        };
        if kind == null {
            return Ok(None);
        }
        if kind == ax_value {
            let mut code: ffi::AXError = ffi::SUCCESS;
            // SAFETY: `value` is a live AXValue. The short-circuit ensures it holds an
            // AXError before one is written to `code`, which has that exact type.
            let decoded = unsafe {
                ffi::AXValueGetType(value.raw()) == ffi::AX_VALUE_ERROR_TYPE
                    && ffi::AXValueGetValue(
                        value.raw(),
                        ffi::AX_VALUE_ERROR_TYPE,
                        (&raw mut code).cast(),
                    ) != 0
            };
            if !decoded {
                return Err(Error::InvalidProviderData(what));
            }
            if matches!(code, ffi::NO_VALUE | ffi::ATTRIBUTE_UNSUPPORTED) {
                return Ok(None);
            }
            self.check(code, element)?;
            return Err(Error::InvalidProviderData(what));
        }
        if kind != string {
            return Err(Error::InvalidProviderData(what));
        }
        let text = decode_string(value, what, *bytes_left)?;
        *bytes_left -= text.len();
        Ok(Some(text))
    }

    /// Captures the root's subtree in preorder, so each parent precedes its children.
    fn capture(&self, attributes: &Attributes) -> Result<Capture> {
        let limits = &self.root.limits;
        let mut capture = Capture {
            nodes: Vec::new(),
            elements: Vec::new(),
        };
        let mut seen: HashMap<usize, Vec<usize>> = HashMap::new();
        let mut bytes_left = limits.max_bytes;
        let mut pending = vec![(self.root.element.clone(), None, 0_usize)];

        while let Some((element, parent, depth)) = pending.pop() {
            if depth > limits.max_depth {
                return Err(Error::SnapshotLimit);
            }
            let index = capture.nodes.len();
            let bucket = seen.entry(element.hash_code()).or_default();
            if bucket.iter().any(|&i| capture.elements[i] == element) {
                // A cycle or a second parent makes scope containment undecidable.
                return Err(Error::InvalidProviderData("element appears twice in tree"));
            }
            bucket.push(index);
            self.require_same_process(&element).map_err(|error| {
                if self.is_root(&element) {
                    as_root_error(error)
                } else {
                    error
                }
            })?;

            let (role, name) = self.describe(&element, attributes, &mut bytes_left)?;
            // `pending` and `nodes` together never exceed max_nodes.
            let room = limits.max_nodes.saturating_sub(index + 1 + pending.len());
            let children = self
                .elements(&element, &attributes.children, room)?
                .unwrap_or_default();
            capture.nodes.push(Node { parent, role, name });
            capture.elements.push(element);
            pending.extend(
                children
                    .into_iter()
                    .rev()
                    .map(|child| (child, Some(index), depth + 1)),
            );
        }
        Ok(capture)
    }
}

/// Converts a value already checked to be a CFString, rejecting invalid Unicode.
fn decode_string(value: &Owned, what: &'static str, bytes_left: usize) -> Result<String> {
    // SAFETY: `value` is a live CFString.
    let length = unsafe { ffi::CFStringGetLength(value.raw()) };
    let units = usize::try_from(length).map_err(|_| Error::InvalidProviderData(what))?;
    // UTF-8 needs between one and three bytes per UTF-16 unit.
    if units > bytes_left {
        return Err(Error::SnapshotLimit);
    }
    if units == 0 {
        return Ok(String::new());
    }
    let capacity = units.checked_mul(3).ok_or(Error::SnapshotLimit)?;
    let mut buffer = vec![0_u8; capacity];
    let mut used: ffi::CFIndex = 0;
    // SAFETY: the range covers the string, and the buffer has `capacity` writable
    // bytes, which fits CFIndex because the allocation succeeded.
    let converted = unsafe {
        ffi::CFStringGetBytes(
            value.raw(),
            ffi::CFRange {
                location: 0,
                length,
            },
            ffi::UTF8,
            0,
            0,
            buffer.as_mut_ptr(),
            capacity as isize,
            &mut used,
        )
    };
    let used = usize::try_from(used).map_err(|_| Error::InvalidProviderData(what))?;
    if converted != length || used > capacity {
        return Err(Error::InvalidProviderData(what));
    }
    if used > bytes_left {
        return Err(Error::SnapshotLimit);
    }
    buffer.truncate(used);
    String::from_utf8(buffer).map_err(|_| Error::InvalidProviderData(what))
}

fn semantic_role(role: Option<&str>, subrole: Option<&str>) -> Option<&'static str> {
    match (role?, subrole) {
        ("AXButton", _) => Some("button"),
        ("AXCheckBox", Some("AXSwitch" | "AXToggle")) => None,
        ("AXCheckBox", _) => Some("checkbox"),
        ("AXLink", _) => Some("link"),
        ("AXRow", _) => Some("row"),
        ("AXCell", _) => Some("cell"),
        ("AXSheet", _)
        | ("AXWindow", Some("AXDialog" | "AXSystemDialog"))
        | ("AXGroup", Some("AXApplicationDialog")) => Some("dialog"),
        _ => None,
    }
}

/// Keeps an empty name distinct from a missing one.
fn semantic_name(title: Option<String>, description: Option<String>) -> Option<String> {
    match (title, description) {
        (Some(title), _) if !title.is_empty() => Some(title),
        (_, Some(description)) if !description.is_empty() => Some(description),
        (title, description) => title.or(description),
    }
}
