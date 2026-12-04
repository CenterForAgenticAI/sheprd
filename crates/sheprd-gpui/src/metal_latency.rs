//! Reduces GPUI's macOS `CAMetalDisplayLink` frame latency from Apple's
//! windowed default (~2–3 frames / 33–50 ms at 60 Hz) down to ~1 frame.
//!
//! `gpui-pre-apple` creates each window's `CAMetalDisplayLink` via
//! `initWithMetalLayer:` without configuring `preferredFrameLatency` or the
//! layer's `displaySyncEnabled` flag, so QuartzCore schedules frames 2+ full
//! refreshes ahead (upstream Zed #66954). Wrapping `initWithMetalLayer:` once
//! at startup sets the public QuartzCore properties `displaySyncEnabled = NO`
//! on the `CAMetalLayer` (WindowServer still composites tear-free on macOS)
//! and `preferredFrameLatency = 1.0` on the `CAMetalDisplayLink`.
#![allow(unsafe_code)]

use objc2::{
    ffi, msg_send,
    runtime::{AnyClass, AnyObject, Bool, Imp, Sel},
    sel,
};
use std::{
    ffi::c_void,
    sync::{
        Once,
        atomic::{AtomicPtr, Ordering},
    },
};

type InitWithMetalLayerFn =
    unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject) -> *mut AnyObject;

static INSTALL: Once = Once::new();
static ORIG_INIT: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

unsafe extern "C-unwind" fn low_latency_init(
    this: *mut AnyObject,
    cmd: Sel,
    layer: *mut AnyObject,
) -> *mut AnyObject {
    let orig = ORIG_INIT.load(Ordering::Acquire);
    if orig.is_null() {
        return std::ptr::null_mut();
    }
    if !layer.is_null() {
        // SAFETY: `layer` is the `CAMetalLayer` passed to `initWithMetalLayer:`,
        // and we verify `respondsToSelector:` before invoking the public setter.
        let responds: Bool =
            unsafe { msg_send![layer, respondsToSelector: sel!(setDisplaySyncEnabled:)] };
        if responds.as_bool() {
            let _: () = unsafe { msg_send![layer, setDisplaySyncEnabled: Bool::NO] };
        }
    }
    // SAFETY: `ORIG_INIT` stores the original IMP for `-[CAMetalDisplayLink initWithMetalLayer:]`.
    let init: InitWithMetalLayerFn = unsafe { std::mem::transmute(orig) };
    let link = unsafe { init(this, cmd, layer) };
    if !link.is_null() {
        // SAFETY: `link` is a freshly initialized `CAMetalDisplayLink`, and we
        // verify `respondsToSelector:` before invoking the public macOS 14+ setter.
        let responds: Bool =
            unsafe { msg_send![link, respondsToSelector: sel!(setPreferredFrameLatency:)] };
        if responds.as_bool() {
            let _: () = unsafe { msg_send![link, setPreferredFrameLatency: 1.0_f32] };
        }
    }
    link
}

/// Installs the `CAMetalDisplayLink` low-latency hook once before GPUI opens
/// any window. Safe no-op on macOS < 14 where `CAMetalDisplayLink` does not
/// exist.
pub(crate) fn install() {
    INSTALL.call_once(|| {
        let Some(cls) = AnyClass::get(c"CAMetalDisplayLink") else {
            return;
        };
        let selector = sel!(initWithMetalLayer:);
        // SAFETY: `cls` is a live ObjC class (`CAMetalDisplayLink`) and we
        // replace the IMP atomically once at startup before any window opens.
        unsafe {
            let cls_ptr = (cls as *const AnyClass).cast_mut();
            let method = ffi::class_getInstanceMethod(cls_ptr, selector);
            if method.is_null() {
                return;
            }
            let Some(orig) = ffi::method_getImplementation(method) else {
                return;
            };
            ORIG_INIT.store(orig as *const () as *mut c_void, Ordering::Release);
            let replacement: Imp =
                std::mem::transmute::<InitWithMetalLayerFn, Imp>(low_latency_init);
            ffi::method_setImplementation(method, replacement);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installed_hook_configures_low_latency_metal_link() {
        let Some(link_cls) = AnyClass::get(c"CAMetalDisplayLink") else {
            return;
        };
        let Some(layer_cls) = AnyClass::get(c"CAMetalLayer") else {
            return;
        };
        install();
        unsafe {
            let layer: *mut AnyObject = msg_send![layer_cls, layer];
            assert!(!layer.is_null());
            let alloc: *mut AnyObject = msg_send![link_cls, alloc];
            let link: *mut AnyObject = msg_send![alloc, initWithMetalLayer: layer];
            assert!(!link.is_null());
            let latency: f32 = msg_send![link, preferredFrameLatency];
            let sync: Bool = msg_send![layer, displaySyncEnabled];
            let _: () = msg_send![link, invalidate];
            let _: () = msg_send![link, release];
            assert_eq!(latency, 1.0_f32);
            assert!(!sync.as_bool());
        }
    }
}
