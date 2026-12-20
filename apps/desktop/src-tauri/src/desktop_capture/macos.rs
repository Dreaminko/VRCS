//! macOS desktop screenshot capture (`ScreenCaptureKit`, macOS 14.0+) and
//! borderless Retina-aware multi-monitor selection overlay (`AppKit`).

use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak, mpsc};
use std::time::{Duration, Instant};

use block2::RcBlock;
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSApplication, NSBackingStoreType, NSBezierPath, NSColor, NSCursor, NSEvent, NSFont,
    NSGraphicsContext, NSScreen, NSView, NSWindingRule, NSWindow, NSWindowCollectionBehavior,
    NSWindowStyleMask,
};
use objc2_foundation::{
    NSArray, NSDictionary, NSError, NSLocale, NSNumber, NSPoint, NSRect, NSSize, NSString,
};
use tauri::{AppHandle, Manager as _};
use tokio::sync::oneshot;

use super::PickerPermit;
use super::image::Image;
use super::selection::Region;

const SCREEN_SAVER_WINDOW_LEVEL: isize = 1000;
const KEY_CODE_ESCAPE: u16 = 53;
const SC_STREAM_ERROR_USER_DECLINED: isize = -3801;
const PIXEL_FORMAT_32_BGRA: u32 = 0x4247_5241; // 'BGRA'
const CG_IMAGE_ALPHA_PREMULTIPLIED_LAST_BIG_ENDIAN: u32 = 1 | (4 << 12);
const CAPTURE_TIMEOUT: Duration = Duration::from_secs(10);

#[link(name = "ScreenCaptureKit", kind = "framework")]
unsafe extern "C" {}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
    fn CGImageRetain(image: *mut c_void) -> *mut c_void;
    fn CGImageRelease(image: *mut c_void);
    fn CGImageGetWidth(image: *mut c_void) -> usize;
    fn CGImageGetHeight(image: *mut c_void) -> usize;
    fn CGImageCreateWithImageInRect(image: *mut c_void, rect: NSRect) -> *mut c_void;
    fn CGColorSpaceCreateDeviceRGB() -> *mut c_void;
    fn CGColorSpaceRelease(space: *mut c_void);
    fn CGBitmapContextCreate(
        data: *mut c_void,
        width: usize,
        height: usize,
        bits_per_component: usize,
        bytes_per_row: usize,
        space: *mut c_void,
        bitmap_info: u32,
    ) -> *mut c_void;
    fn CGContextRelease(context: *mut c_void);
    fn CGContextDrawImage(context: *mut c_void, rect: NSRect, image: *mut c_void);
}

/// Pure coordinate mapping from unflipped AppKit view coordinates (bottom-left
/// origin in logical points) to top-left pixel coordinates matching `CGImage` /
/// packed RGBA rows. Works for 1x, 2x Retina, and fractional scaled displays.
pub(crate) fn appkit_point_to_pixel(
    point: (f64, f64),
    view_size: (f64, f64),
    pixel_size: (u32, u32),
) -> (i32, i32) {
    if view_size.0 <= 0.0 || view_size.1 <= 0.0 || pixel_size.0 == 0 || pixel_size.1 == 0 {
        return (0, 0);
    }
    let px = ((point.0 / view_size.0) * f64::from(pixel_size.0))
        .round()
        .clamp(0.0, f64::from(pixel_size.0)) as i32;
    let py = (((view_size.1 - point.1) / view_size.1) * f64::from(pixel_size.1))
        .round()
        .clamp(0.0, f64::from(pixel_size.1)) as i32;
    (px, py)
}

pub(crate) fn normalize_macos_locale(tag: &str) -> &'static str {
    let lower = tag.trim().to_ascii_lowercase().replace('_', "-");
    if lower.starts_with("ja") {
        "ja-JP"
    } else if lower.starts_with("zh-hant")
        || lower.starts_with("zh-tw")
        || lower.starts_with("zh-hk")
        || lower.starts_with("zh-mo")
    {
        "zh-Hant"
    } else if lower.starts_with("zh") {
        "zh-CN"
    } else {
        "en-US"
    }
}

pub(crate) fn preferred_locale() -> String {
    let languages = NSLocale::preferredLanguages();
    for index in 0..languages.count() {
        let tag = languages.objectAtIndex(index).to_string();
        if !tag.is_empty() {
            return normalize_macos_locale(&tag).into();
        }
    }
    "en-US".into()
}

/// Read the CGWindowIDs (`NSWindow.windowNumber`) of existing Tauri windows so
/// ScreenCaptureKit excludes VRCS's own result/overlay windows from screenshots.
pub fn window_ids(app: &AppHandle, labels: &[&str]) -> Vec<u32> {
    let app_clone = app.clone();
    let owned_labels: Vec<String> = labels.iter().map(|label| (*label).to_owned()).collect();
    crate::run_on_main_thread_sync(app, move |_mtm| {
        let mut ids = Vec::new();
        for label in owned_labels {
            if let Some(window) = app_clone.get_webview_window(&label)
                && let Ok(ptr) = window.ns_window()
                && !ptr.is_null()
            {
                // SAFETY: Running on the AppKit main thread with a live NSWindow.
                let ns_window = unsafe { &*ptr.cast::<NSWindow>() };
                let number = ns_window.windowNumber();
                if number > 0
                    && let Ok(id) = u32::try_from(number)
                {
                    ids.push(id);
                }
            }
        }
        Ok(ids)
    })
    .unwrap_or_default()
}

struct CgImageGuard(*mut c_void);

// SAFETY: CGImage is immutable and ref-counted; retaining/releasing across threads is safe.
unsafe impl Send for CgImageGuard {}
unsafe impl Sync for CgImageGuard {}

impl CgImageGuard {
    unsafe fn retain(raw: *mut c_void) -> Option<Self> {
        if raw.is_null() {
            return None;
        }
        let retained = unsafe { CGImageRetain(raw) };
        (!retained.is_null()).then_some(Self(retained))
    }

    /// Wraps an already-owned `+1` `CGImageRef` (such as the result of
    /// `CGImageCreateWithImageInRect`) without an additional retain.
    unsafe fn from_owned(raw: *mut c_void) -> Option<Self> {
        (!raw.is_null()).then_some(Self(raw))
    }

    fn as_ptr(&self) -> *mut c_void {
        self.0
    }
}

impl Clone for CgImageGuard {
    fn clone(&self) -> Self {
        // SAFETY: self.0 is always a valid retained CGImageRef.
        let retained = unsafe { CGImageRetain(self.0) };
        Self(retained)
    }
}

impl Drop for CgImageGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                CGImageRelease(self.0);
            }
        }
    }
}

#[derive(Clone, Copy)]
struct ScreenDescriptor {
    display_id: u32,
    frame: NSRect,
    backing_scale: f64,
}

struct CapturedScreen {
    frame: NSRect,
    cg_image: CgImageGuard,
    pixel_width: u32,
    pixel_height: u32,
}

fn cg_image_dimensions(image: &CgImageGuard) -> Result<(u32, u32), String> {
    let width = unsafe { CGImageGetWidth(image.as_ptr()) };
    let height = unsafe { CGImageGetHeight(image.as_ptr()) };
    if width == 0 || height == 0 {
        return Err("desktop_ocr.capture_failed".into());
    }
    let pixel_width = u32::try_from(width).map_err(|_| "desktop_ocr.capture_failed".to_string())?;
    let pixel_height =
        u32::try_from(height).map_err(|_| "desktop_ocr.capture_failed".to_string())?;
    Ok((pixel_width, pixel_height))
}

fn crop_cg_image_to_rgba(
    image: &CgImageGuard,
    pixel_width: u32,
    pixel_height: u32,
    region: Region,
) -> Result<Image, String> {
    region.validate_bounds(pixel_width, pixel_height)?;
    // CoreGraphics uses top-left pixel coordinates for CGImageCreateWithImageInRect.
    let crop_rect = NSRect::new(
        NSPoint::new(f64::from(region.left), f64::from(region.top)),
        NSSize::new(f64::from(region.width), f64::from(region.height)),
    );
    let raw_cropped = unsafe { CGImageCreateWithImageInRect(image.as_ptr(), crop_rect) };
    // SAFETY: CGImageCreateWithImageInRect returns an owned (+1) CGImageRef or null.
    let cropped = unsafe { CgImageGuard::from_owned(raw_cropped) }
        .ok_or_else(|| "desktop_ocr.capture_failed".to_string())?;
    let (width, height, pixels) = cg_image_to_rgba(&cropped)?;
    if width != region.width || height != region.height {
        return Err("desktop_ocr.capture_failed".into());
    }
    Ok(Image {
        width,
        height,
        pixels,
    })
}

fn cg_image_to_rgba(image: &CgImageGuard) -> Result<(u32, u32, Vec<u8>), String> {
    let width = unsafe { CGImageGetWidth(image.as_ptr()) };
    let height = unsafe { CGImageGetHeight(image.as_ptr()) };
    if width == 0 || height == 0 {
        return Err("desktop_ocr.capture_failed".into());
    }
    let bytes_per_row = width
        .checked_mul(4)
        .ok_or_else(|| "desktop_ocr.capture_failed".to_string())?;
    let total_bytes = bytes_per_row
        .checked_mul(height)
        .ok_or_else(|| "desktop_ocr.capture_failed".to_string())?;
    let mut pixels = vec![0u8; total_bytes];
    let space = unsafe { CGColorSpaceCreateDeviceRGB() };
    if space.is_null() {
        return Err("desktop_ocr.capture_failed".into());
    }
    let context = unsafe {
        CGBitmapContextCreate(
            pixels.as_mut_ptr().cast(),
            width,
            height,
            8,
            bytes_per_row,
            space,
            CG_IMAGE_ALPHA_PREMULTIPLIED_LAST_BIG_ENDIAN,
        )
    };
    unsafe {
        CGColorSpaceRelease(space);
    }
    if context.is_null() {
        return Err("desktop_ocr.capture_failed".into());
    }
    let rect = NSRect::new(
        NSPoint::new(0.0, 0.0),
        NSSize::new(width as f64, height as f64),
    );
    unsafe {
        CGContextDrawImage(context, rect, image.as_ptr());
        CGContextRelease(context);
    }
    // Desktop screenshots are opaque; normalize alpha so encoders keep exact RGB.
    for px in pixels.as_chunks_mut::<4>().0 {
        px[3] = 255;
    }
    let pixel_width = u32::try_from(width).map_err(|_| "desktop_ocr.capture_failed".to_string())?;
    let pixel_height =
        u32::try_from(height).map_err(|_| "desktop_ocr.capture_failed".to_string())?;
    Ok((pixel_width, pixel_height, pixels))
}

fn error_code_from_ns_error(error: *mut NSError) -> String {
    if !error.is_null() {
        let code = unsafe { (*error).code() };
        if code == SC_STREAM_ERROR_USER_DECLINED {
            return "platform.screen_recording_permission_required".into();
        }
    }
    "desktop_ocr.capture_failed".into()
}

fn collect_screens(app: &AppHandle) -> Result<(Vec<ScreenDescriptor>, NSPoint), String> {
    crate::run_on_main_thread_sync(app, |mtm| {
        let screens = NSScreen::screens(mtm);
        let key = NSString::from_str("NSScreenNumber");
        let mut list = Vec::new();
        for index in 0..screens.count() {
            let screen = screens.objectAtIndex(index);
            let description = screen.deviceDescription();
            let Some(number_obj) = description.objectForKey(&key) else {
                continue;
            };
            let number: &AnyObject = &number_obj;
            let Some(ns_number) = number.downcast_ref::<NSNumber>() else {
                continue;
            };
            let display_id = ns_number.unsignedIntValue();
            let frame = screen.frame();
            let backing_scale = screen.backingScaleFactor().max(1.0);
            if frame.size.width > 0.0 && frame.size.height > 0.0 {
                list.push(ScreenDescriptor {
                    display_id,
                    frame,
                    backing_scale,
                });
            }
        }
        if list.is_empty() {
            return Err("desktop_ocr.capture_failed".into());
        }
        let mouse = NSEvent::mouseLocation();
        Ok((list, mouse))
    })
}

fn capture_screens(
    screens: &[ScreenDescriptor],
    excluded_window_ids: &[u32],
) -> Result<Vec<CapturedScreen>, String> {
    if !unsafe { CGPreflightScreenCaptureAccess() } {
        unsafe {
            let _ = CGRequestScreenCaptureAccess();
        }
        return Err("platform.screen_recording_permission_required".into());
    }

    let shareable_cls = AnyClass::get(c"SCShareableContent")
        .ok_or_else(|| "desktop_ocr.unavailable".to_string())?;
    let filter_cls =
        AnyClass::get(c"SCContentFilter").ok_or_else(|| "desktop_ocr.unavailable".to_string())?;
    let config_cls = AnyClass::get(c"SCStreamConfiguration")
        .ok_or_else(|| "desktop_ocr.unavailable".to_string())?;
    let manager_cls = AnyClass::get(c"SCScreenshotManager")
        .ok_or_else(|| "desktop_ocr.unavailable".to_string())?;

    let (content_tx, content_rx) = mpsc::sync_channel::<Result<Retained<AnyObject>, String>>(1);
    let content_tx = Mutex::new(Some(content_tx));
    let content_block = RcBlock::new(move |content: *mut AnyObject, error: *mut NSError| {
        let Some(tx) = content_tx.lock().unwrap_or_else(|e| e.into_inner()).take() else {
            return;
        };
        if content.is_null() {
            let _ = tx.send(Err(error_code_from_ns_error(error)));
            return;
        }
        match unsafe { Retained::retain(content) } {
            Some(retained) => {
                let _ = tx.send(Ok(retained));
            }
            None => {
                let _ = tx.send(Err("desktop_ocr.capture_failed".into()));
            }
        }
    });

    unsafe {
        let _: () = msg_send![
            shareable_cls,
            getShareableContentExcludingDesktopWindows: Bool::NO,
            onScreenWindowsOnly: Bool::YES,
            completionHandler: &*content_block
        ];
    }
    let content = content_rx
        .recv_timeout(CAPTURE_TIMEOUT)
        .map_err(|_| "desktop_ocr.capture_timeout".to_string())??;

    // Gather matching SCWindow objects to exclude VRCS's own floating/result windows.
    let mut excluded_windows: Vec<Retained<AnyObject>> = Vec::new();
    if !excluded_window_ids.is_empty() {
        let windows: Retained<NSArray<AnyObject>> = unsafe { msg_send![&*content, windows] };
        for index in 0..windows.count() {
            let window = windows.objectAtIndex(index);
            let window_id: u32 = unsafe { msg_send![&*window, windowID] };
            if excluded_window_ids.contains(&window_id) {
                excluded_windows.push(window);
            }
        }
    }
    let excluded_refs: Vec<&AnyObject> = excluded_windows.iter().map(|w| &**w).collect();
    let excluded_array = NSArray::from_slice(&excluded_refs);

    let displays: Retained<NSArray<AnyObject>> = unsafe { msg_send![&*content, displays] };
    let mut matched: Vec<(ScreenDescriptor, Retained<AnyObject>)> =
        Vec::with_capacity(screens.len());

    for &screen in screens {
        let mut matched_display: Option<Retained<AnyObject>> = None;
        for index in 0..displays.count() {
            let display = displays.objectAtIndex(index);
            let display_id: u32 = unsafe { msg_send![&*display, displayID] };
            if display_id == screen.display_id {
                matched_display = Some(display);
                break;
            }
        }
        if let Some(display) = matched_display {
            matched.push((screen, display));
        }
    }

    if matched.is_empty() {
        return Err("desktop_ocr.capture_failed".into());
    }

    let deadline = Instant::now() + CAPTURE_TIMEOUT;
    let (img_tx, img_rx) =
        mpsc::sync_channel::<(usize, Result<CgImageGuard, String>)>(matched.len());

    for (index, (screen, display)) in matched.iter().enumerate() {
        let target_width = (screen.frame.size.width * screen.backing_scale)
            .round()
            .max(1.0) as usize;
        let target_height = (screen.frame.size.height * screen.backing_scale)
            .round()
            .max(1.0) as usize;

        let filter_alloc: Allocated<AnyObject> = unsafe { msg_send![filter_cls, alloc] };
        let filter: Retained<AnyObject> = unsafe {
            msg_send![
                filter_alloc,
                initWithDisplay: &**display,
                excludingWindows: &*excluded_array
            ]
        };
        let config_alloc: Allocated<AnyObject> = unsafe { msg_send![config_cls, alloc] };
        let config: Retained<AnyObject> = unsafe { msg_send![config_alloc, init] };
        unsafe {
            let _: () = msg_send![&*config, setWidth: target_width];
            let _: () = msg_send![&*config, setHeight: target_height];
            let _: () = msg_send![&*config, setShowsCursor: Bool::NO];
            let _: () = msg_send![&*config, setScalesToFit: Bool::YES];
            let _: () = msg_send![&*config, setPixelFormat: PIXEL_FORMAT_32_BGRA];
        }

        let tx = Mutex::new(Some(img_tx.clone()));
        let img_block = RcBlock::new(move |cg_image: *mut c_void, error: *mut NSError| {
            let Some(tx) = tx.lock().unwrap_or_else(|e| e.into_inner()).take() else {
                return;
            };
            let result = if let Some(guard) = unsafe { CgImageGuard::retain(cg_image) } {
                Ok(guard)
            } else {
                Err(error_code_from_ns_error(error))
            };
            let _ = tx.send((index, result));
        });
        unsafe {
            let _: () = msg_send![
                manager_cls,
                captureImageWithFilter: &*filter,
                configuration: &*config,
                completionHandler: &*img_block
            ];
        }
    }
    drop(img_tx);

    let images = super::collect_concurrent_results(&img_rx, matched.len(), deadline)?;
    let mut captured = Vec::with_capacity(matched.len());
    for ((screen, _), cg_image) in matched.into_iter().zip(images) {
        let (pixel_width, pixel_height) = cg_image_dimensions(&cg_image)?;
        captured.push(CapturedScreen {
            frame: screen.frame,
            cg_image,
            pixel_width,
            pixel_height,
        });
    }
    Ok(captured)
}

struct OverlayInner {
    sender: Option<oneshot::Sender<Option<(usize, Region)>>>,
    windows: Vec<usize>,
    finished: bool,
}

struct OverlaySession {
    app: AppHandle,
    inner: Mutex<OverlayInner>,
}

impl OverlaySession {
    fn finish(&self, selection: Option<(usize, Region)>) {
        let (sender, windows) = {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if inner.finished {
                return;
            }
            inner.finished = true;
            let sender = inner.sender.take();
            let windows = std::mem::take(&mut inner.windows);
            (sender, windows)
        };
        if let Some(tx) = sender {
            let _ = tx.send(selection);
        }
        clear_active_picker_if_matches(self);
        close_overlay_windows(&self.app, windows);
    }
}

type ActivePickerSlot = Option<(usize, Weak<OverlaySession>)>;

fn active_picker() -> &'static Mutex<ActivePickerSlot> {
    static ACTIVE: OnceLock<Mutex<ActivePickerSlot>> = OnceLock::new();
    ACTIVE.get_or_init(|| Mutex::new(None))
}

fn clear_active_picker_if_matches(session: &OverlaySession) {
    let mut active = active_picker().lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, weak)) = active.as_ref()
        && let Some(current) = weak.upgrade()
        && std::ptr::eq(current.as_ref(), session)
    {
        *active = None;
    }
}

fn close_overlay_windows(app: &AppHandle, windows: Vec<usize>) {
    if windows.is_empty() {
        return;
    }
    let close = move || {
        for raw in windows {
            if raw == 0 {
                continue;
            }
            let ptr = raw as *mut NSWindow;
            // SAFETY: We hold an extra retain taken when storing `raw` in `OverlayInner.windows`.
            let window = unsafe { Retained::from_raw(ptr) };
            if let Some(window) = window {
                window.setContentView(None);
                window.orderOut(None);
                window.close();
            }
        }
    };
    if MainThreadMarker::new().is_some() {
        close();
    } else {
        let _ = app.run_on_main_thread(close);
    }
}

pub fn cancel_active(cancelled: &AtomicBool) {
    let owner = std::ptr::from_ref(cancelled) as usize;
    let session = {
        let mut active = active_picker().lock().unwrap_or_else(|e| e.into_inner());
        match active.as_ref() {
            Some((active_owner, weak)) if *active_owner == owner => {
                let upgraded = weak.upgrade();
                *active = None;
                upgraded
            }
            _ => None,
        }
    };
    if let Some(session) = session {
        session.finish(None);
    }
}

struct SessionCleanupGuard(Arc<OverlaySession>);

impl Drop for SessionCleanupGuard {
    fn drop(&mut self) {
        self.0.finish(None);
    }
}

struct SelectionViewIvars {
    session: Arc<OverlaySession>,
    screen_index: usize,
    cg_image: CgImageGuard,
    pixel_size: (u32, u32),
    hint: String,
    drag_start: RefCell<Option<NSPoint>>,
    drag_end: RefCell<NSPoint>,
}

define_class!(
    #[unsafe(super = NSWindow)]
    #[thread_kind = MainThreadOnly]
    #[name = "VRCSSelectionWindow"]
    struct SelectionWindow;

    impl SelectionWindow {
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key_window(&self) -> bool {
            true
        }

        #[unsafe(method(canBecomeMainWindow))]
        fn can_become_main_window(&self) -> bool {
            true
        }

        #[unsafe(method(constrainFrameRect:toScreen:))]
        fn constrain_frame_rect_to_screen(
            &self,
            frame_rect: NSRect,
            _screen: Option<&NSScreen>,
        ) -> NSRect {
            frame_rect
        }
    }
);

define_class!(
    #[unsafe(super = NSView)]
    #[thread_kind = MainThreadOnly]
    #[ivars = SelectionViewIvars]
    #[name = "VRCSSelectionView"]
    struct SelectionView;

    impl SelectionView {
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            true
        }

        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(resetCursorRects))]
        fn reset_cursor_rects(&self) {
            let bounds = self.bounds();
            let cursor = NSCursor::crosshairCursor();
            self.addCursorRect_cursor(bounds, &cursor);
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty_rect: NSRect) {
            let ivars = self.ivars();
            let bounds = self.bounds();

            if let Some(graphics) = NSGraphicsContext::currentContext() {
                let cg_ctx: *mut c_void = unsafe { msg_send![&*graphics, CGContext] };
                if !cg_ctx.is_null() {
                    unsafe {
                        CGContextDrawImage(cg_ctx, bounds, ivars.cg_image.as_ptr());
                    }
                }
            }

            let selection = (*ivars.drag_start.borrow()).map(|start| {
                let end = *ivars.drag_end.borrow();
                let x = start.x.min(end.x);
                let y = start.y.min(end.y);
                let w = (start.x - end.x).abs();
                let h = (start.y - end.y).abs();
                NSRect::new(NSPoint::new(x, y), NSSize::new(w, h))
            });

            // Dim entire screen with a 50% black overlay; punch out active selection.
            let dim = NSColor::colorWithCalibratedWhite_alpha(0.0, 0.5);
            dim.setFill();
            let path = NSBezierPath::bezierPathWithRect(bounds);
            if let Some(rect) = selection
                && rect.size.width > 0.0
                && rect.size.height > 0.0
            {
                path.appendBezierPathWithRect(rect);
                path.setWindingRule(NSWindingRule::EvenOdd);
            }
            path.fill();

            if let Some(rect) = selection
                && rect.size.width >= 1.0
                && rect.size.height >= 1.0
            {
                // Matches Windows border color #80BFF0 (RGB 128, 191, 240).
                let border = NSColor::colorWithCalibratedRed_green_blue_alpha(
                    128.0 / 255.0,
                    191.0 / 255.0,
                    240.0 / 255.0,
                    1.0,
                );
                border.setStroke();
                let frame = NSBezierPath::bezierPathWithRect(rect);
                frame.setLineWidth(2.0);
                frame.stroke();
            }

            draw_hint_pill(bounds, &ivars.hint);
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            let point = self.convertPoint_fromView(event.locationInWindow(), None);
            *self.ivars().drag_start.borrow_mut() = Some(point);
            *self.ivars().drag_end.borrow_mut() = point;
            self.setNeedsDisplay(true);
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, event: &NSEvent) {
            if self.ivars().drag_start.borrow().is_some() {
                let point = self.convertPoint_fromView(event.locationInWindow(), None);
                *self.ivars().drag_end.borrow_mut() = point;
                self.setNeedsDisplay(true);
            }
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            let ivars = self.ivars();
            let Some(start) = ivars.drag_start.borrow_mut().take() else {
                return;
            };
            let end = self.convertPoint_fromView(event.locationInWindow(), None);
            let bounds = self.bounds();
            let start_px = appkit_point_to_pixel(
                (start.x, start.y),
                (bounds.size.width, bounds.size.height),
                ivars.pixel_size,
            );
            let end_px = appkit_point_to_pixel(
                (end.x, end.y),
                (bounds.size.width, bounds.size.height),
                ivars.pixel_size,
            );
            if let Some(region) = Region::from_drag(
                start_px,
                end_px,
                ivars.pixel_size.0,
                ivars.pixel_size.1,
            ) {
                ivars.session.finish(Some((ivars.screen_index, region)));
            } else {
                self.setNeedsDisplay(true);
            }
        }

        #[unsafe(method(rightMouseDown:))]
        fn right_mouse_down(&self, _event: &NSEvent) {
            self.ivars().session.finish(None);
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            if event.keyCode() == KEY_CODE_ESCAPE {
                self.ivars().session.finish(None);
            }
        }
    }
);

fn draw_hint_pill(bounds: NSRect, hint: &str) {
    if hint.is_empty() {
        return;
    }
    let text = NSString::from_str(hint);
    let font = NSFont::systemFontOfSize(14.0);
    let text_color = NSColor::whiteColor();
    let font_key = NSString::from_str("NSFont");
    let color_key = NSString::from_str("NSColor");
    let keys: [&NSString; 2] = [&font_key, &color_key];
    let objects: [&AnyObject; 2] = [font.as_ref(), text_color.as_ref()];
    let attrs: Retained<NSDictionary<NSString, AnyObject>> =
        NSDictionary::from_slices(&keys, &objects);
    let size: NSSize = unsafe { msg_send![&*text, sizeWithAttributes: &*attrs] };
    let pad_x = 18.0;
    let pad_y = 10.0;
    let pill_w = (size.width + pad_x * 2.0).min((bounds.size.width - 32.0).max(0.0));
    let pill_h = size.height + pad_y * 2.0;
    if pill_w <= 0.0 || pill_h <= 0.0 {
        return;
    }
    let pill_x = bounds.origin.x + (bounds.size.width - pill_w) * 0.5;
    let pill_y = bounds.origin.y + bounds.size.height - pill_h - 36.0;
    let pill_rect = NSRect::new(NSPoint::new(pill_x, pill_y), NSSize::new(pill_w, pill_h));

    NSColor::colorWithCalibratedWhite_alpha(0.08, 0.82).setFill();
    let pill = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(pill_rect, 10.0, 10.0);
    pill.fill();

    let text_rect = NSRect::new(
        NSPoint::new(pill_x + pad_x, pill_y + pad_y),
        NSSize::new(size.width, size.height),
    );
    unsafe {
        let _: () = msg_send![&*text, drawInRect: text_rect, withAttributes: &*attrs];
    }
}

fn point_in_rect(point: NSPoint, rect: NSRect) -> bool {
    point.x >= rect.origin.x
        && point.x < rect.origin.x + rect.size.width
        && point.y >= rect.origin.y
        && point.y < rect.origin.y + rect.size.height
}

fn open_overlay_windows(
    mtm: MainThreadMarker,
    session: &Arc<OverlaySession>,
    screens: &[(NSRect, CgImageGuard, (u32, u32))],
    mouse_location: NSPoint,
    hint: &str,
) -> Vec<usize> {
    let mut raw_windows = Vec::with_capacity(screens.len());
    let mut active_index = 0usize;
    let behavior = NSWindowCollectionBehavior::CanJoinAllSpaces
        | NSWindowCollectionBehavior::FullScreenAuxiliary
        | NSWindowCollectionBehavior::Stationary
        | NSWindowCollectionBehavior::IgnoresCycle;

    for (index, (frame, cg_image, pixel_size)) in screens.iter().enumerate() {
        if point_in_rect(mouse_location, *frame) {
            active_index = index;
        }
        let local_rect = NSRect::new(NSPoint::new(0.0, 0.0), frame.size);
        let window_alloc = SelectionWindow::alloc(mtm);
        let window: Retained<SelectionWindow> = unsafe {
            msg_send![
                window_alloc,
                initWithContentRect: *frame,
                styleMask: NSWindowStyleMask::Borderless,
                backing: NSBackingStoreType::Buffered,
                defer: false
            ]
        };
        unsafe {
            window.setReleasedWhenClosed(false);
        }
        window.setLevel(SCREEN_SAVER_WINDOW_LEVEL);
        window.setCollectionBehavior(behavior);
        window.setHasShadow(false);
        window.setOpaque(true);
        window.setIgnoresMouseEvents(false);
        window.setAcceptsMouseMovedEvents(true);
        window.setFrame_display(*frame, false);

        let view_alloc = SelectionView::alloc(mtm).set_ivars(SelectionViewIvars {
            session: session.clone(),
            screen_index: index,
            cg_image: cg_image.clone(),
            pixel_size: *pixel_size,
            hint: hint.to_owned(),
            drag_start: RefCell::new(None),
            drag_end: RefCell::new(NSPoint::new(0.0, 0.0)),
        });
        let view: Retained<SelectionView> =
            unsafe { msg_send![super(view_alloc), initWithFrame: local_rect] };
        window.setContentView(Some(&view));
        let _ = window.makeFirstResponder(Some(&view));
        window.orderFrontRegardless();

        let ns_window: Retained<NSWindow> = unsafe { Retained::cast_unchecked(window) };
        let ptr = Retained::into_raw(ns_window);
        raw_windows.push(ptr as usize);
    }

    if let Some(&active_ptr) = raw_windows.get(active_index)
        && active_ptr != 0
    {
        let ns_window = unsafe { &*(active_ptr as *const NSWindow) };
        let app = NSApplication::sharedApplication(mtm);
        app.activate();
        ns_window.makeKeyAndOrderFront(None);
    }

    raw_windows
}

pub async fn capture_and_select(
    app: &AppHandle,
    excluded_window_ids: Vec<u32>,
    hint: String,
    cancelled: Arc<AtomicBool>,
    _picker: PickerPermit,
    on_selecting: impl FnOnce() -> bool,
) -> Result<Option<Image>, String> {
    if cancelled.load(Ordering::Acquire) {
        return Ok(None);
    }

    let (screens, mouse_location) = collect_screens(app)?;
    let captures = tauri::async_runtime::spawn_blocking(move || {
        capture_screens(&screens, &excluded_window_ids)
    })
    .await
    .map_err(|_| "desktop_ocr.capture_failed".to_string())??;

    if cancelled.load(Ordering::Acquire) || !on_selecting() {
        return Ok(None);
    }

    let (tx, rx) = oneshot::channel::<Option<(usize, Region)>>();
    let session = Arc::new(OverlaySession {
        app: app.clone(),
        inner: Mutex::new(OverlayInner {
            sender: Some(tx),
            windows: Vec::new(),
            finished: false,
        }),
    });
    let owner = std::ptr::from_ref(cancelled.as_ref()) as usize;
    *active_picker().lock().unwrap_or_else(|e| e.into_inner()) =
        Some((owner, Arc::downgrade(&session)));
    let _cleanup = SessionCleanupGuard(session.clone());

    if cancelled.load(Ordering::Acquire) {
        return Ok(None);
    }

    let overlay_specs: Vec<(NSRect, CgImageGuard, (u32, u32))> = captures
        .iter()
        .map(|screen| {
            (
                screen.frame,
                screen.cg_image.clone(),
                (screen.pixel_width, screen.pixel_height),
            )
        })
        .collect();
    let session_for_main = session.clone();
    crate::run_on_main_thread_sync(app, move |mtm| {
        let windows = open_overlay_windows(
            mtm,
            &session_for_main,
            &overlay_specs,
            mouse_location,
            &hint,
        );
        let close_immediately = {
            let mut inner = session_for_main
                .inner
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if inner.finished {
                true
            } else {
                inner.windows = windows.clone();
                false
            }
        };
        if close_immediately {
            close_overlay_windows(&session_for_main.app, windows);
        }
        Ok(())
    })?;

    let selection = rx.await.ok().flatten();
    if cancelled.load(Ordering::Acquire) {
        return Ok(None);
    }
    let Some((screen_index, region)) = selection else {
        return Ok(None);
    };
    let CapturedScreen {
        cg_image,
        pixel_width,
        pixel_height,
        ..
    } = captures
        .into_iter()
        .nth(screen_index)
        .ok_or_else(|| "desktop_ocr.capture_failed".to_string())?;
    let image = tauri::async_runtime::spawn_blocking(move || {
        crop_cg_image_to_rgba(&cg_image, pixel_width, pixel_height, region)
    })
    .await
    .map_err(|_| "desktop_ocr.capture_failed".to_string())??;
    if cancelled.load(Ordering::Acquire) {
        return Ok(None);
    }
    Ok(Some(image))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_appkit_bottom_left_points_to_top_left_pixels() {
        // 1x display: top-left point (10, 590) on 800x600 -> pixel (10, 10)
        assert_eq!(
            appkit_point_to_pixel((10.0, 590.0), (800.0, 600.0), (800, 600)),
            (10, 10)
        );
        // 2x Retina display: (100, 700) on 1440x900 pt -> (200, 400) on 2880x1800 px
        assert_eq!(
            appkit_point_to_pixel((100.0, 700.0), (1440.0, 900.0), (2880, 1800)),
            (200, 400)
        );
        // Fractional "More Space" scaled display: 1710x1112 pt backed by 3024x1964 px
        let (x, y) = appkit_point_to_pixel((855.0, 556.0), (1710.0, 1112.0), (3024, 1964));
        assert_eq!((x, y), (1512, 982));
        // Clamps out-of-bounds drag coordinates cleanly.
        assert_eq!(
            appkit_point_to_pixel((-50.0, 950.0), (1440.0, 900.0), (2880, 1800)),
            (0, 0)
        );
        assert_eq!(
            appkit_point_to_pixel((1600.0, -40.0), (1440.0, 900.0), (2880, 1800)),
            (2880, 1800)
        );
        assert_eq!(
            appkit_point_to_pixel((10.0, 10.0), (0.0, 900.0), (2880, 1800)),
            (0, 0)
        );
    }

    #[test]
    fn appkit_drag_maps_to_valid_top_left_crop_bounds() {
        let pixel_size = (2880, 1800);
        let start = appkit_point_to_pixel((100.0, 700.0), (1440.0, 900.0), pixel_size);
        let end = appkit_point_to_pixel((500.0, 400.0), (1440.0, 900.0), pixel_size);
        let region = Region::from_drag(start, end, pixel_size.0, pixel_size.1).unwrap();
        assert_eq!(
            region,
            Region {
                left: 200,
                top: 400,
                width: 800,
                height: 600,
            }
        );
        assert!(region.validate_bounds(pixel_size.0, pixel_size.1).is_ok());
    }

    #[test]
    fn normalizes_macos_preferred_locale_tags() {
        assert_eq!(normalize_macos_locale("zh-Hant-TW"), "zh-Hant");
        assert_eq!(normalize_macos_locale("zh_HK"), "zh-Hant");
        assert_eq!(normalize_macos_locale("zh-Hans-CN"), "zh-CN");
        assert_eq!(normalize_macos_locale("zh-SG"), "zh-CN");
        assert_eq!(normalize_macos_locale("ja-JP"), "ja-JP");
        assert_eq!(normalize_macos_locale("en-US"), "en-US");
        assert_eq!(normalize_macos_locale("fr-FR"), "en-US");
    }
}
