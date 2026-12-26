//! The app icon where the OS shows it: the Dock on macOS; the title bar, taskbar and Alt+Tab
//! on Windows and Linux. The art is `assets/icon.svg`, rendered to the PNGs embedded here.

/// macOS: the icon inside Apple's icon grid margins (artwork in the middle 824 of 1024 px), so
/// it sits at the same size as other apps' icons in the Dock.
#[cfg(target_os = "macos")]
const DOCK_PNG: &[u8] = include_bytes!("../../../assets/png/icon-macos-1024.png");

/// Windows and Linux: the window icon; the OS scales it to each size it shows.
const WINDOW_PNG: &[u8] = include_bytes!("../../../assets/png/icon-256.png");

/// Sets the app icon for the native window `w`. Runs from `App::on_window`, on the UI thread
/// (the main thread on macOS), so never in headless runs.
pub fn apply(w: &rune::WindowHandle) {
    #[cfg(target_os = "macos")]
    {
        let _ = w;
        set_dock_icon();
    }
    #[cfg(not(target_os = "macos"))]
    set_window_icon(w);
}

#[cfg(target_os = "macos")]
fn set_dock_icon() {
    use rune_objc::app_kit::{NSApplication, NSImage};
    use rune_objc::foundation::NSData;
    let Some(image) = NSImage::with_data(&NSData::with_bytes(DOCK_PNG)) else {
        return;
    };
    // SAFETY: `on_window` runs on the main thread, as AppKit requires.
    let app = unsafe { NSApplication::shared_application() };
    app.set_application_icon_image(Some(&image));
}

/// The window icon, decoded from the embedded PNG.
fn window_icon() -> Option<rune_window::icon::Icon> {
    let (width, height, rgba) = rune::image::png_rgba_bytes(WINDOW_PNG)?;
    rune_window::icon::Icon::from_rgba(rgba, width, height).ok()
}

/// Sets the window's icon and, on Windows, the large one the taskbar and Alt+Tab use (Windows
/// keeps the two apart). Both calls do nothing on platforms without them, so this builds and is
/// tested everywhere; macOS uses the Dock icon instead.
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn set_window_icon(w: &rune::WindowHandle) {
    use rune_window::platform::windows::WindowExtWindows;
    let Ok(window) = w.window() else { return };
    window.set_window_icon(window_icon());
    window.set_taskbar_icon(window_icon());
}

#[cfg(test)]
mod tests {
    #[test]
    fn embedded_icons_decode() {
        assert!(
            super::window_icon().is_some(),
            "the window icon PNG decodes into an icon"
        );
        #[cfg(target_os = "macos")]
        assert!(
            rune::image::png_rgba_bytes(super::DOCK_PNG)
                .is_some_and(|(w, h, _)| w == 1024 && h == 1024)
        );
    }
}
