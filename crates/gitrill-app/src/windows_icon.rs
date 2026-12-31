//! CPUI's window icon only sets ICON_SMALL on Windows. The taskbar and
//! Alt+Tab also need ICON_BIG. Both use the same resource as Explorer.
use cpui::{
    Ui,
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_SHARED, LoadImageW, SendMessageW, WM_SETICON,
};

// Each invocation (main, editor or askpass) runs one top-level CPUI window.
#[allow(unsafe_code)]
pub(crate) fn install(ui: &Ui<'_>) {
    static INSTALLED: std::sync::Once = std::sync::Once::new();
    if INSTALLED.is_completed() {
        return;
    }
    let Ok(handle) = ui.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(win) = handle.as_raw() else {
        return;
    };
    let Some(instance) = win.hinstance else {
        return;
    };
    let hwnd = win.hwnd.get() as *mut _;
    INSTALLED.call_once(|| {
        // SAFETY: CPUI lends a live HWND on its UI thread. Resource 1 is
        // embedded by windows.rc. Windows owns the shared icon for its lifetime.
        unsafe {
            let icon = LoadImageW(
                instance.get() as *mut _,
                std::ptr::without_provenance(1), // MAKEINTRESOURCEW(1)
                IMAGE_ICON,
                64,
                64,
                LR_SHARED,
            );
            if !icon.is_null() {
                for kind in [ICON_BIG, ICON_SMALL] {
                    SendMessageW(hwnd, WM_SETICON, kind as usize, icon as isize);
                }
            }
        }
    });
}
