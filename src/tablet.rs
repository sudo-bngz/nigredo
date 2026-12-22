//! What only macOS tells in its own way: pen pressure, and the wish to quit.
//!
//! The windowing layer reports a tablet pen as a plain mouse there, so pressure
//! is read from the native events as they pass through the application.

#[cfg(target_os = "macos")]
mod native {
    use std::ptr::NonNull;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

    use block2::RcBlock;
    use eframe::egui::Context;
    use objc2_app_kit::{NSEvent, NSEventMask, NSEventModifierFlags, NSEventSubtype};

    const NONE: u32 = u32::MAX;
    static PRESSURE: AtomicU32 = AtomicU32::new(NONE);

    pub fn watch() {
        let handler = RcBlock::new(|event: NonNull<NSEvent>| -> *mut NSEvent {
            // SAFETY: AppKit passes a valid event that outlives this call.
            let e = unsafe { event.as_ref() };
            // The mask only lets mouse events in, for which `subtype` is valid.
            // Mice and trackpads also report a pressure, but a meaningless one.
            let bits = if e.subtype() == NSEventSubtype::TabletPoint {
                e.pressure().to_bits()
            } else {
                NONE
            };
            PRESSURE.store(bits, Ordering::Relaxed);
            event.as_ptr()
        });
        let mask = NSEventMask::LeftMouseDown | NSEventMask::LeftMouseDragged;
        // SAFETY: the handler returns the event it was given, a valid pointer.
        let monitor =
            unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &handler) };
        // Watches for the whole life of the application.
        std::mem::forget(monitor);
    }

    static QUIT: AtomicBool = AtomicBool::new(false);

    /// Takes Cmd Q before the menu of the application, which would end the
    /// program at once, without asking whether to save.
    pub fn watch_quit(ctx: Context) {
        let handler = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
            // SAFETY: AppKit passes a valid event that outlives this call.
            let e = unsafe { event.as_ref() };
            // The mask only lets keys in, which have characters.
            let key = e.charactersIgnoringModifiers().map(|c| c.to_string().to_lowercase());
            let held = e.modifierFlags().contains(NSEventModifierFlags::Command);
            if !held || key.as_deref() != Some("q") {
                return event.as_ptr();
            }
            QUIT.store(true, Ordering::Relaxed);
            ctx.request_repaint();
            std::ptr::null_mut()
        });
        // SAFETY: the handler returns the event it was given, or null to stop it.
        let monitor = unsafe {
            NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &handler)
        };
        // Watches for the whole life of the application.
        std::mem::forget(monitor);
    }

    /// Whether Cmd Q was pressed since the last time.
    pub fn wants_to_quit() -> bool {
        QUIT.swap(false, Ordering::Relaxed)
    }

    pub fn pressure() -> Option<f32> {
        let bits = PRESSURE.load(Ordering::Relaxed);
        (bits != NONE).then(|| f32::from_bits(bits))
    }
}

#[cfg(not(target_os = "macos"))]
mod native {
    use eframe::egui::Context;

    pub fn watch() {}

    pub fn watch_quit(_: Context) {}

    pub fn wants_to_quit() -> bool {
        false
    }

    pub fn pressure() -> Option<f32> {
        None
    }
}

pub use native::{pressure, wants_to_quit, watch, watch_quit};
