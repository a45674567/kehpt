//! Minimal AppKit bridge. AppKit owns callbacks on the main thread, and only
//! sends mount events to the worker. There is no timer or launch agent.
use super::{Event, Request};
use eframe::egui;
use objc2::{
    class, msg_send,
    rc::{autoreleasepool, Retained},
    runtime::{AnyClass, AnyObject, ClassBuilder, Sel},
    sel,
};
use std::{cell::OnceCell, ffi::CStr, ptr, sync::mpsc::Sender};

// The notification names are exported by AppKit. Their underlying values
// need not match the names of the exported constants.
unsafe extern "C" {
    static NSWorkspaceDidMountNotification: *const AnyObject;
    static NSWorkspaceDidUnmountNotification: *const AnyObject;
}

struct Menu {
    item: Retained<AnyObject>,
    show: Retained<AnyObject>,
    toggle: Retained<AnyObject>,
    // NSMenuItem.target is not retained.
    _target: Retained<AnyObject>,
    ctx: egui::Context,
    requests: Sender<Request>,
    events: Sender<Event>,
}

thread_local! {
    static MENU: OnceCell<Menu> = const { OnceCell::new() };
}

fn string(value: &CStr) -> Retained<AnyObject> {
    // SAFETY: all strings passed here are static UTF-8 C strings.
    unsafe { msg_send![class!(NSString), stringWithUTF8String: value.as_ptr()] }
}

const SHOW: isize = 1;
const CHECK: isize = 2;
const TOGGLE: isize = 3;
const HIDE: isize = 4;

extern "C-unwind" fn action(_: &AnyObject, _: Sel, sender: &AnyObject) {
    MENU.with(|slot| {
        let Some(menu) = slot.get() else { return };
        // SAFETY: this action is only assigned to our NSMenuItems. AppKit
        // dispatches menu actions on its main thread.
        unsafe {
            let tag: isize = msg_send![sender, tag];
            let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
            if tag == HIDE {
                let _: () = msg_send![app, hide: sender];
                return;
            }
            if tag == CHECK {
                let _ = menu.requests.send(Request::Check);
            }
            if tag == TOGGLE {
                let _ = menu.events.send(Event::Toggle);
            }
            let _: () = msg_send![app, unhide: sender];
            let _: () = msg_send![app, activateIgnoringOtherApps: true];
            menu.ctx
                .send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            menu.ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            menu.ctx.request_repaint();
        }
    });
}

extern "C-unwind" fn mounts_changed(_: &AnyObject, _: Sel, _: &AnyObject) {
    MENU.with(|slot| {
        if let Some(menu) = slot.get() {
            let _ = menu.requests.send(Request::Mounted);
        }
    });
}

fn indicator(menu: &Menu, pending: bool) {
    let show = string(if pending {
        c"Review Card in Kehpt…"
    } else {
        c"Show Kehpt"
    });
    // SAFETY: status item and menu item live in the main thread's local Menu.
    unsafe {
        let button: *mut AnyObject = msg_send![&*menu.item, button];
        let image: *mut AnyObject = msg_send![button, image];
        let title = string(match (image.is_null(), pending) {
            (false, false) => c"",
            (false, true) => c"  Card ready",
            (true, false) => c"Kehpt",
            (true, true) => c"Kehpt  •  Card ready",
        });
        let label = string(if pending {
            c"Kehpt Import Assistant, card ready"
        } else {
            c"Kehpt Import Assistant"
        });
        let _: () = msg_send![button, setAccessibilityLabel: &*label];
        let _: () = msg_send![button, setTitle: &*title];
        let _: () = msg_send![&*menu.show, setTitle: &*show];
    }
}

extern "C-unwind" fn notify(_: &AnyClass, _: Sel, state: &AnyObject) {
    // SAFETY: only attention() invokes this selector, with an NSNumber.
    let pending: bool = unsafe { msg_send![state, boolValue] };
    MENU.with(|slot| {
        if let Some(menu) = slot.get() {
            indicator(menu, pending);
        }
    });
}

// A hidden app may not draw frames, so signal the menu independently of egui.
// The user decides when to bring the app forward.
pub(super) fn attention(pending: bool) {
    if let Some(class) = AnyClass::get(c"KehptCardMenu") {
        // SAFETY: only enqueue a callback to the registered class on the
        // AppKit thread. No UI objects leave that thread.
        autoreleasepool(|_| unsafe {
            let state: Retained<AnyObject> = msg_send![class!(NSNumber), numberWithBool: pending];
            let _: () = msg_send![class, performSelectorOnMainThread: sel!(cardReady:),
                withObject: &*state, waitUntilDone: false];
        });
    }
}

pub(super) fn refresh(enabled: bool, pending: bool) {
    MENU.with(|slot| {
        if let Some(menu) = slot.get() {
            indicator(menu, pending);
            let toggle = string(if enabled {
                c"Pause Card Offers"
            } else {
                c"Resume Card Offers"
            });
            // SAFETY: the menu retains this NSMenuItem for its lifetime.
            unsafe {
                let _: () = msg_send![&*menu.toggle, setTitle: &*toggle];
            }
        }
    });
}

pub(super) fn install(
    ctx: &egui::Context,
    requests: Sender<Request>,
    events: Sender<Event>,
    enabled: bool,
) {
    let Some(mut builder) = ClassBuilder::new(c"KehptCardMenu", class!(NSObject)) else {
        return;
    };
    // SAFETY: called on eframe's macOS main thread. Registered methods have
    // the Objective-C signatures of single-object actions / notifications.
    // The non-retaining targets live as long as the app's status item.
    unsafe {
        builder.add_method(sel!(menuAction:), action as extern "C-unwind" fn(_, _, _));
        builder.add_method(
            sel!(mountsChanged:),
            mounts_changed as extern "C-unwind" fn(_, _, _),
        );
        builder.add_class_method(sel!(cardReady:), notify as extern "C-unwind" fn(_, _, _));
        let target: Retained<AnyObject> = msg_send![builder.register(), new];
        let bar: *mut AnyObject = msg_send![class!(NSStatusBar), systemStatusBar];
        let item: Retained<AnyObject> = msg_send![bar, statusItemWithLength: -1.0_f64];
        let button: *mut AnyObject = msg_send![&*item, button];
        let _: () = msg_send![button, setToolTip: &*string(c"Kehpt Import Assistant")];
        let image: Option<Retained<AnyObject>> =
            msg_send![class!(NSImage), imageNamed: &*string(c"KehptMenuTemplate")];
        if let Some(image) = image {
            let _: () = msg_send![&*image, setTemplate: true];
            let _: () = msg_send![button, setImage: &*image];
            let _: () = msg_send![button, setImagePosition: 2_usize]; // NSImageLeft
        }
        let menu: Retained<AnyObject> = msg_send![class!(NSMenu), new];
        let add = |title: &CStr, tag: isize| {
            let entry: Retained<AnyObject> = msg_send![&*menu,
                addItemWithTitle: &*string(title), action: sel!(menuAction:), keyEquivalent: &*string(c"")];
            let _: () = msg_send![&*entry, setTag: tag];
            let _: () = msg_send![&*entry, setTarget: &*target];
            entry
        };
        let show = add(c"Show Kehpt", SHOW);
        add(c"Check for Cards…", CHECK);
        let toggle = add(c"Pause Card Offers", TOGGLE);
        add(c"Hide Kehpt", HIDE);
        let _: () = msg_send![&*item, setMenu: &*menu];
        let workspace: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
        let center: *mut AnyObject = msg_send![workspace, notificationCenter];
        for name in [
            NSWorkspaceDidMountNotification,
            NSWorkspaceDidUnmountNotification,
        ] {
            let _: () = msg_send![center, addObserver: &*target, selector: sel!(mountsChanged:),
                name: name, object: ptr::null_mut::<AnyObject>()];
        }
        MENU.with(|slot| {
            let _ = slot.set(Menu {
                item,
                show,
                toggle,
                _target: target,
                ctx: ctx.clone(),
                requests,
                events,
            });
        });
    }
    refresh(enabled, false);
}
