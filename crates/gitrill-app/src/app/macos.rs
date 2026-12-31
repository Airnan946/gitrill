//! Align CPUI's integrated header to the native window controls.
use cpui::{
    TitleBarInsets, Ui,
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
};
use objc2_app_kit::{
    NSTitlebarSeparatorStyle, NSToolbar, NSView, NSWindowButton, NSWindowStyleMask,
    NSWindowToolbarStyle,
};
use objc2_foundation::MainThreadMarker;

#[allow(unsafe_code)]
pub(super) fn header_insets(ui: &Ui<'_>, height: f32) -> Option<TitleBarInsets> {
    let main = MainThreadMarker::new()?;
    let handle = ui.window_handle().ok()?;
    let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
        return None;
    };
    // SAFETY: CPUI lends a live NSView for this frame on the main thread.
    // AppKit retains the toolbar and the standard window buttons.
    let window = unsafe { appkit.ns_view.cast::<NSView>().as_ref() }.window()?;
    if window.styleMask().contains(NSWindowStyleMask::FullScreen) {
        // In full screen AppKit otherwise covers the CPUI controls with a blank toolbar.
        // SAFETY: This is the main window and the toolbar was installed below.
        unsafe {
            if window.toolbar().is_some() {
                window.setToolbar(None);
            }
        }
        return None;
    }
    // SAFETY: Only configure the main window, without replacing an existing toolbar.
    unsafe {
        if window.toolbar().is_none() {
            let toolbar = NSToolbar::new(main);
            window.setToolbarStyle(NSWindowToolbarStyle::Unified);
            window.setTitlebarSeparatorStyle(NSTitlebarSeparatorStyle::None);
            window.setToolbar(Some(&toolbar));
        }
    }
    let button = window.standardWindowButton(NSWindowButton::NSWindowCloseButton)?;
    // SAFETY: The retained standard button is a live NSView on the main thread.
    if unsafe { button.isHidden() } {
        return None;
    }
    // contentLayoutRect includes the toolbar's bottom padding. Measure the
    // actual control in window coordinates instead, independent of Retina scale.
    let rect = button.convertRect_toView(button.bounds(), None);
    let center = window.frame().size.height - rect.origin.y - rect.size.height * 0.5;
    // AppKit resets the button positions during layout. Apply just the remaining
    // offset so redraws never accumulate a translation.
    let delta = center - f64::from(height * ui.zoom()) * 0.5;
    if delta.abs() > 0.25 {
        for kind in [
            NSWindowButton::NSWindowCloseButton,
            NSWindowButton::NSWindowMiniaturizeButton,
            NSWindowButton::NSWindowZoomButton,
        ] {
            let control = window.standardWindowButton(kind)?;
            let mut origin = control.frame().origin;
            // SAFETY: The main-thread button is retained for this layout pass.
            let parent = unsafe { control.superview() }?;
            origin.y += if parent.isFlipped() { -delta } else { delta };
            // SAFETY: These are the live standard buttons of this main-thread window.
            unsafe { control.setFrameOrigin(origin) };
        }
    }
    // CPUI's insets can still reflect the old toolbar after leaving full
    // screen. Use the current margin on both sides of the button group.
    let zoom = window.standardWindowButton(NSWindowButton::NSWindowZoomButton)?;
    let last = zoom.convertRect_toView(zoom.bounds(), None);
    let left = (rect.origin.x + last.origin.x + last.size.width) as f32 / ui.zoom();
    Some(TitleBarInsets::new(left, 0., height))
}
