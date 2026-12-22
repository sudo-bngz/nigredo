//! Pen pressure on macOS.
//!
//! The windowing layer reports a tablet pen as a plain mouse there, so pressure
//! is read from the native events as they pass through the application.

#[cfg(target_os = "macos")]
mod native {
    use std::ptr::NonNull;
    use std::sync::atomic::{AtomicU32, Ordering};

    use block2::RcBlock;
    use objc2_app_kit::{NSEvent, NSEventMask, NSEventSubtype};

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

    pub fn pressure() -> Option<f32> {
        let bits = PRESSURE.load(Ordering::Relaxed);
        (bits != NONE).then(|| f32::from_bits(bits))
    }
}

#[cfg(not(target_os = "macos"))]
mod native {
    pub fn watch() {}

    pub fn pressure() -> Option<f32> {
        None
    }
}

pub use native::{pressure, watch};
