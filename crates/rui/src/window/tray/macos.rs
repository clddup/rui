//! All AppKit objects and selectors stay on the application main thread.
use super::{Lifecycle, Tray, hide, post, show};
use gpui::AsyncApp;
use objc2::{
    DefinedClass, MainThreadOnly, define_class, msg_send, rc::Retained, runtime::AnyObject, sel,
};
use objc2_app_kit::{
    NSApplication, NSMenu, NSMenuItem, NSStatusBar, NSStatusItem, NSVariableStatusItemLength,
};
use objc2_foundation::{MainThreadMarker, NSObject, NSString};
use std::io;

pub(super) fn main_thread() -> io::Result<MainThreadMarker> {
    MainThreadMarker::new().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "start the tray application on the main thread",
        )
    })
}

define_class!(
    // SAFETY: NSObject has no additional subclassing requirements. The Rust
    // ivars are set before init and are accessed only on the main thread.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[ivars = AsyncApp]
    struct RuiTrayTarget;

    impl RuiTrayTarget {
        // SAFETY: Each target-action method has signature void(id, SEL, id).
        #[unsafe(method(ruiShow:))]
        fn show(&self, _: Option<&AnyObject>) { post(self.ivars(), show); }

        #[unsafe(method(ruiHide:))]
        fn hide(&self, _: Option<&AnyObject>) { post(self.ivars(), hide); }

        #[unsafe(method(ruiQuit:))]
        fn quit(&self, _: Option<&AnyObject>) { post(self.ivars(), Lifecycle::request_quit); }
    }
);

pub(super) struct Item {
    status: Retained<NSStatusItem>,
    // NSMenuItem.target is weak. Retain its receiver until after menu teardown.
    target: Retained<RuiTrayTarget>,
}

impl Item {
    pub(super) fn new(tray: Tray, app: AsyncApp) -> io::Result<Self> {
        let mtm = main_thread()?;
        let target = RuiTrayTarget::alloc(mtm).set_ivars(app);
        // SAFETY: NSObject's designated initializer takes no arguments.
        let target: Retained<RuiTrayTarget> = unsafe { msg_send![super(target), init] };
        let menu = NSMenu::new(mtm);
        let add = |label: &str, selector| {
            let entry = NSMenuItem::new(mtm);
            entry.setTitle(&NSString::from_str(label));
            // SAFETY: Only the three selectors implemented above are used;
            // the receiver outlives the installed menu.
            unsafe {
                entry.setTarget(Some(&target));
                entry.setAction(Some(selector));
            }
            menu.addItem(&entry);
        };
        add(&tray.show, sel!(ruiShow:));
        add(&tray.hide, sel!(ruiHide:));
        menu.addItem(&NSMenuItem::separatorItem(mtm));
        add(&tray.quit, sel!(ruiQuit:));

        let status =
            NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
        let item = Self { status, target };
        let button = item
            .status
            .button(mtm)
            .ok_or_else(|| io::Error::other("macOS did not provide a status bar button"))?;
        button.setTitle(&NSString::from_str(&tray.title));
        item.status.setMenu(Some(&menu));
        Ok(item)
    }

    pub(super) fn unhide(&self) {
        let app = NSApplication::sharedApplication(self.target.mtm());
        if app.isHidden() {
            app.unhideWithoutActivation();
        }
    }
}

impl Drop for Item {
    fn drop(&mut self) {
        self.status.setMenu(None);
        NSStatusBar::systemStatusBar().removeStatusItem(&self.status);
    }
}
