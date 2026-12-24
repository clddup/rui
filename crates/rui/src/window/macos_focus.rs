//! GPUI 0.3.0 puts AccessKit on the content view, but makes its child GPUIView
//! first responder. AppKit can then report the host window instead of the
//! active dialog. Remove this bridge when the backend forwards focus itself.
//! Install only in the application's executable, never in a loadable plugin.
use objc2::{
    MainThreadMarker, class, ffi, msg_send,
    runtime::{AnyClass, AnyObject, Imp, MethodImplementation, Sel},
    sel,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{cell::Cell, mem::MaybeUninit, ptr};

static MARK: u8 = 0;
thread_local! {
    static INSTALLED: Cell<bool> = const { Cell::new(false) };
    static IN_QUERY: Cell<bool> = const { Cell::new(false) };
}

fn in_executable(f: Imp) -> bool {
    let mut info = MaybeUninit::<libc::Dl_info>::uninit();
    // SAFETY: dyld image zero is the main executable. dladdr initializes
    // info on success; neither the image header nor symbol names are read.
    unsafe {
        unsafe extern "C" {
            fn _dyld_get_image_header(index: u32) -> *const std::ffi::c_void;
        }
        let main = _dyld_get_image_header(0);
        !main.is_null()
            && libc::dladdr(f as *const _, info.as_mut_ptr()) != 0
            && ptr::eq(info.assume_init().dli_fbase.cast_const(), main.cast())
    }
}

fn local_method(class: &AnyClass, selector: Sel) -> bool {
    let Some(method) = class.instance_method(selector) else {
        return false;
    };
    !class
        .superclass()
        .and_then(|c| c.instance_method(selector))
        .is_some_and(|base| ptr::eq(base, method))
        && in_executable(method.implementation())
}

fn backend(class: &AnyClass, parent: &AnyClass, selector: Sel) -> bool {
    class.superclass() == Some(parent)
        && local_method(class, selector)
        && class
            .instance_variables()
            .iter()
            .any(|ivar| ivar.name() == c"windowState" && ivar.type_encoding() == c"^v")
}

pub(super) fn install() {
    let Some(_) = MainThreadMarker::new() else {
        return;
    };
    if INSTALLED.get() {
        return;
    }
    let (Some(window), Some(view)) = (AnyClass::get(c"GPUIWindow"), AnyClass::get(c"GPUIView"))
    else {
        return;
    };
    let selector = sel!(accessibilityFocusedUIElement);
    let base = class!(NSWindow);
    let imp = (query as extern "C-unwind" fn(_, Sel) -> _).__imp();
    if !in_executable(imp)
        || !backend(window, base, sel!(windowDidResize:))
        || !backend(view, class!(NSView), sel!(mouseDown:))
        || window
            .instance_methods()
            .iter()
            .any(|m| m.name() == selector)
        || (base.instance_method(selector).is_some()
            && base.verify_sel::<(), *mut AnyObject>(selector).is_err())
    {
        return;
    }
    // SAFETY: the checked, process-lifetime GPUIWindow subclass lacks this
    // getter. The ABI is id(id, SEL); class_addMethod never replaces an
    // existing implementation. No system class or GPUIPanel is modified.
    let installed = unsafe {
        ffi::class_addMethod(
            ptr::from_ref(window).cast_mut(),
            selector,
            imp,
            c"@@:".as_ptr(),
        )
    };
    INSTALLED.set(installed.as_bool());
}

pub(super) fn mark(window: &gpui::Window) {
    if !INSTALLED.get() || MainThreadMarker::new().is_none() {
        return;
    }
    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return;
    };
    let view = handle.ns_view.as_ptr().cast::<AnyObject>();
    // SAFETY: borrowed by window on the main thread. Store a non-owning
    // identity marker on the view itself. Never dereference the marker.
    unsafe {
        if Some((*view).class()) != AnyClass::get(c"GPUIView") {
            return;
        }
        ffi::objc_setAssociatedObject(
            view,
            ptr::addr_of!(MARK).cast(),
            view,
            ffi::OBJC_ASSOCIATION_ASSIGN,
        );
    }
}

extern "C-unwind" fn query(window: &AnyObject, selector: Sel) -> *mut AnyObject {
    if MainThreadMarker::new().is_none() {
        return ptr::null_mut();
    }
    IN_QUERY
        .try_with(|busy| {
            if busy.replace(true) {
                return ptr::null_mut();
            }
            struct Reset<'a>(&'a Cell<bool>);
            impl Drop for Reset<'_> {
                fn drop(&mut self) {
                    self.0.set(false);
                }
            }
            let _reset = Reset(busy);
            // SAFETY: exact NSWindow subclass checked at installation. Both
            // branches return the original +0 object; do not retain it or open
            // an autorelease pool around this call.
            unsafe {
                if let Some(target) = forward(window, selector) {
                    target
                } else if class!(NSWindow).instance_method(selector).is_some() {
                    msg_send![
                        super(window, class!(NSWindow)),
                        accessibilityFocusedUIElement
                    ]
                } else {
                    ptr::null_mut()
                }
            }
        })
        .unwrap_or(ptr::null_mut())
}

// Only consult the live AccessKit content view for a marked Rui responder.
// A native text field, another GPUI host or a detached adapter uses AppKit.
unsafe fn forward(window: &AnyObject, selector: Sel) -> Option<*mut AnyObject> {
    // SAFETY: caller holds a live GPUIWindow on the main thread. The
    // responder and its superview are checked before sending NSView messages.
    unsafe {
        // AppKit can wrap the native window in a KVO subclass. Ask for the
        // object's logical class instead of comparing its runtime isa.
        let logical: *const AnyClass = msg_send![window, class];
        if !ptr::eq(logical, AnyClass::get(c"GPUIWindow")?) || !msg_send![window, isKeyWindow] {
            return None;
        }
        let responder: *mut AnyObject = msg_send![window, firstResponder];
        if responder.as_ref()?.class() != AnyClass::get(c"GPUIView")?
            || !ptr::eq(
                ffi::objc_getAssociatedObject(responder, ptr::addr_of!(MARK).cast()),
                responder,
            )
        {
            return None;
        }
        let view: *mut AnyObject = msg_send![window, contentView];
        let class = view.as_ref()?.class();
        let parent: *mut AnyObject = msg_send![responder, superview];
        if parent != view
            || !local_method(class, selector)
            || class.verify_sel::<(), *mut AnyObject>(selector).is_err()
        {
            return None;
        }
        let target: *mut AnyObject = msg_send![view, accessibilityFocusedUIElement];
        (!target.is_null()).then_some(target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_classes_are_not_eligible() {
        let window = class!(NSWindow);
        assert!(!backend(window, window, sel!(windowDidResize:)));
        assert!(!local_method(window, sel!(isKeyWindow)));
        assert!(!INSTALLED.get());
    }

    #[test]
    fn background_install_is_a_noop() {
        std::thread::spawn(|| {
            assert!(MainThreadMarker::new().is_none());
            install();
            assert!(!INSTALLED.get());
        })
        .join()
        .unwrap();
    }
}
