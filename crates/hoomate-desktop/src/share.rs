//! The Mac's own Share menu for a file: AirDrop, Mail, Messages and what else the person has there.
//! AppKit only; elsewhere there is no such menu, and the app offers none.

use std::path::Path;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AnyThread, MainThreadMarker};
use objc2_app_kit::{NSApplication, NSSharingServicePicker};
use objc2_foundation::{NSArray, NSPoint, NSRect, NSRectEdge, NSSize, NSString, NSURL};

/// Opens the menu at the pointer. False when there is no window to open it over. Call it outside
/// any update of the app: the menu runs its own loop while it is open.
pub fn show(file: &Path) -> bool {
    let Some(main) = MainThreadMarker::new() else {
        return false;
    };
    let Some(window) = NSApplication::sharedApplication(main).keyWindow() else {
        return false;
    };
    let Some(view) = window.contentView() else {
        return false;
    };
    let url = NSURL::fileURLWithPath(&NSString::from_str(&file.to_string_lossy()));
    let url: Retained<AnyObject> = Retained::into_super(Retained::into_super(url));
    let items = NSArray::from_retained_slice(&[url]);
    // SAFETY: the picker takes an array of objects that can be shared; a file URL is one.
    #[allow(unsafe_code)]
    let picker =
        unsafe { NSSharingServicePicker::initWithItems(NSSharingServicePicker::alloc(), &items) };
    let at = view.convertPoint_fromView(window.mouseLocationOutsideOfEventStream(), None);
    let rect = NSRect::new(NSPoint::new(at.x, at.y), NSSize::new(1., 1.));
    picker.showRelativeToRect_ofView_preferredEdge(rect, &view, NSRectEdge::MinY);
    true
}
