//! macOS global shortcuts backed by Carbon `RegisterEventHotKey` (HIToolbox).
//! Does not require Accessibility or Input Monitoring permissions.

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::{Mutex, OnceLock};

use tauri::{AppHandle, Manager as _};

#[derive(Clone, Copy, Debug)]
pub enum Action {
    Ocr,
    Vision(u64),
    CompactLock,
}

impl Action {
    fn error(self, code: &str) -> String {
        let prefix = match self {
            Self::Ocr => "desktop_ocr",
            Self::Vision(_) => "desktop_vision",
            Self::CompactLock => "compact_lock",
        };
        format!("{prefix}.{code}")
    }

    fn report(self, app: &AppHandle, error: Option<String>) {
        match self {
            Self::Ocr => app
                .state::<crate::desktop_ocr::Manager>()
                .shortcut_error(error),
            Self::Vision(lifecycle) => app
                .state::<crate::desktop_vision::Manager>()
                .shortcut_error_for(lifecycle, error),
            Self::CompactLock => {}
        }
    }

    fn trigger(self, app: &AppHandle) {
        match self {
            Self::Ocr => {
                if let Err(error) = app.state::<crate::desktop_ocr::Manager>().scan() {
                    tracing::warn!(%error, "Desktop OCR shortcut trigger failed");
                }
            }
            Self::Vision(lifecycle) => {
                if let Err(error) = app
                    .state::<crate::desktop_vision::Manager>()
                    .capture_for(lifecycle)
                {
                    tracing::warn!(%error, "Desktop vision shortcut trigger failed");
                }
            }
            Self::CompactLock => crate::compact_lock::toggle(app),
        }
    }
}

#[derive(Default)]
struct Binding {
    shortcut: Option<String>,
    preflight_error: Option<String>,
    paused: bool,
}

impl Binding {
    fn registration(&self) -> Option<Result<Option<super::shortcut::Shortcut>, String>> {
        (!self.paused).then(|| {
            self.shortcut
                .as_deref()
                .map(super::shortcut::Shortcut::parse)
                .transpose()
        })
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct EventTypeSpec {
    event_class: u32,
    event_kind: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct EventHotKeyID {
    signature: u32,
    id: u32,
}

const K_EVENT_CLASS_KEYBOARD: u32 = u32::from_be_bytes(*b"keyb");
const K_EVENT_HOT_KEY_PRESSED: u32 = 5;
const K_EVENT_PARAM_DIRECT_OBJECT: u32 = u32::from_be_bytes(*b"----");
const TYPE_EVENT_HOT_KEY_ID: u32 = u32::from_be_bytes(*b"hkid");
const K_EVENT_HOT_KEY_EXCLUSIVE: u32 = 1;
const VRCS_HOT_KEY_SIGNATURE: u32 = u32::from_be_bytes(*b"VRCS");
const EVENT_NOT_HANDLED_ERR: i32 = -9874;
const NO_ERR: i32 = 0;

type EventTargetRef = *mut c_void;
type EventHandlerRef = *mut c_void;
type EventHandlerCallRef = *mut c_void;
type EventRef = *mut c_void;
type EventHotKeyRef = *mut c_void;
type EventHandlerUPP = unsafe extern "C" fn(EventHandlerCallRef, EventRef, *mut c_void) -> i32;

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn GetApplicationEventTarget() -> EventTargetRef;
    fn InstallEventHandler(
        in_target: EventTargetRef,
        in_handler: EventHandlerUPP,
        in_num_types: usize,
        in_list: *const EventTypeSpec,
        in_user_data: *mut c_void,
        out_ref: *mut EventHandlerRef,
    ) -> i32;
    fn RegisterEventHotKey(
        in_hot_key_code: u32,
        in_hot_key_modifiers: u32,
        in_hot_key_id: EventHotKeyID,
        in_target: EventTargetRef,
        in_options: u32,
        out_ref: *mut EventHotKeyRef,
    ) -> i32;
    fn UnregisterEventHotKey(in_hot_key: EventHotKeyRef) -> i32;
    fn GetEventParameter(
        in_event: EventRef,
        in_name: u32,
        in_desired_type: u32,
        out_actual_type: *mut u32,
        in_buffer_size: usize,
        out_actual_size: *mut usize,
        out_data: *mut c_void,
    ) -> i32;
}

struct Entry {
    app: AppHandle,
    action: Action,
    binding: Binding,
    registered_binding: Option<(u32, u32)>,
    hotkey_ref: usize,
}

#[derive(Default)]
struct Registry {
    handler_installed: bool,
    next_id: u32,
    entries: HashMap<u32, Entry>,
}

fn registry() -> &'static Mutex<Registry> {
    static REGISTRY: OnceLock<Mutex<Registry>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(Registry::default()))
}

unsafe extern "C" fn hotkey_callback(
    _next_handler: EventHandlerCallRef,
    event: EventRef,
    _user_data: *mut c_void,
) -> i32 {
    let mut hot_key_id = EventHotKeyID {
        signature: 0,
        id: 0,
    };
    let status = unsafe {
        GetEventParameter(
            event,
            K_EVENT_PARAM_DIRECT_OBJECT,
            TYPE_EVENT_HOT_KEY_ID,
            std::ptr::null_mut(),
            std::mem::size_of::<EventHotKeyID>(),
            std::ptr::null_mut(),
            (&mut hot_key_id as *mut EventHotKeyID).cast(),
        )
    };
    if status != NO_ERR || hot_key_id.signature != VRCS_HOT_KEY_SIGNATURE {
        return EVENT_NOT_HANDLED_ERR;
    }
    let dispatched = {
        let reg = registry().lock().unwrap_or_else(|e| e.into_inner());
        reg.entries
            .get(&hot_key_id.id)
            .filter(|entry| entry.hotkey_ref != 0 && !entry.binding.paused)
            .map(|entry| (entry.app.clone(), entry.action))
    };
    let Some((app, action)) = dispatched else {
        return EVENT_NOT_HANDLED_ERR;
    };
    if !app.state::<super::ShortcutRecording>().is_active() {
        action.trigger(&app);
    }
    NO_ERR
}

/// Must only be called on the AppKit/Carbon main thread.
fn ensure_handler_installed() -> Result<(), String> {
    {
        let reg = registry().lock().unwrap_or_else(|e| e.into_inner());
        if reg.handler_installed {
            return Ok(());
        }
    }
    let spec = EventTypeSpec {
        event_class: K_EVENT_CLASS_KEYBOARD,
        event_kind: K_EVENT_HOT_KEY_PRESSED,
    };
    let mut handler_ref: EventHandlerRef = std::ptr::null_mut();
    let status = unsafe {
        InstallEventHandler(
            GetApplicationEventTarget(),
            hotkey_callback,
            1,
            &spec,
            std::ptr::null_mut(),
            &mut handler_ref,
        )
    };
    if status != NO_ERR {
        return Err(format!("Carbon InstallEventHandler failed: {status}"));
    }
    let mut reg = registry().lock().unwrap_or_else(|e| e.into_inner());
    reg.handler_installed = true;
    Ok(())
}

/// Must only be called on the AppKit/Carbon main thread.
fn unregister_ref(hotkey_ref: usize) {
    if hotkey_ref != 0 {
        unsafe {
            let _ = UnregisterEventHotKey(hotkey_ref as EventHotKeyRef);
        }
    }
}

/// Must only be called on the AppKit/Carbon main thread.
fn apply_on_main_thread(id: u32) -> Result<(), String> {
    let (app, action, prev_ref, desired, preflight_error, same_app_conflict) = {
        let mut reg = registry().lock().unwrap_or_else(|e| e.into_inner());
        let Some(entry) = reg.entries.get_mut(&id) else {
            return Ok(());
        };
        let prev_ref = std::mem::take(&mut entry.hotkey_ref);
        entry.registered_binding = None;
        let app = entry.app.clone();
        let action = entry.action;
        let preflight_error = entry.binding.preflight_error.clone();
        let Some(parsed) = entry.binding.registration() else {
            drop(reg);
            unregister_ref(prev_ref);
            return Err(action.error("shortcut_paused"));
        };
        let desired =
            parsed.map(|opt| opt.map(|shortcut| (shortcut, shortcut.macos_carbon_binding())));
        let same_app_conflict = match &desired {
            Ok(Some((_, Some(carbon)))) => reg.entries.iter().any(|(&other_id, other)| {
                other_id != id && other.registered_binding == Some(*carbon)
            }),
            _ => false,
        };
        (
            app,
            action,
            prev_ref,
            desired,
            preflight_error,
            same_app_conflict,
        )
    };

    unregister_ref(prev_ref);

    let (registered_ref, registered_binding, error) = match desired {
        Ok(None) => (0usize, None, None),
        Err(_) | Ok(Some((_, None))) => (0usize, None, Some(action.error("invalid_shortcut"))),
        Ok(Some((_, Some(_)))) if same_app_conflict => {
            (0usize, None, Some(action.error("shortcut_conflict")))
        }
        Ok(Some((_, Some((modifiers, keycode))))) => {
            if let Err(err) = ensure_handler_installed() {
                tracing::warn!(?action, %err, "Carbon hotkey handler install failed");
                (0usize, None, Some(action.error("unavailable")))
            } else {
                let mut out_ref: EventHotKeyRef = std::ptr::null_mut();
                let hot_key_id = EventHotKeyID {
                    signature: VRCS_HOT_KEY_SIGNATURE,
                    id,
                };
                let status = unsafe {
                    RegisterEventHotKey(
                        keycode,
                        modifiers,
                        hot_key_id,
                        GetApplicationEventTarget(),
                        K_EVENT_HOT_KEY_EXCLUSIVE,
                        &mut out_ref,
                    )
                };
                if status == NO_ERR && !out_ref.is_null() {
                    (out_ref as usize, Some((modifiers, keycode)), None)
                } else {
                    tracing::warn!(?action, status, "RegisterEventHotKey failed");
                    (0usize, None, Some(action.error("shortcut_conflict")))
                }
            }
        }
    };

    {
        let mut reg = registry().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = reg.entries.get_mut(&id) {
            entry.hotkey_ref = registered_ref;
            entry.registered_binding = registered_binding;
        } else {
            drop(reg);
            unregister_ref(registered_ref);
        }
    }

    let error = error.or(preflight_error);
    if let Some(error) = &error {
        tracing::warn!(?action, %error, "Desktop shortcut registration failed");
    } else if registered_ref != 0 {
        tracing::info!(?action, "Desktop shortcut registered");
    }
    action.report(&app, error.clone());
    error.map_or(Ok(()), Err)
}

pub struct Hotkey {
    app: AppHandle,
    id: u32,
}

impl Hotkey {
    pub fn new(app: AppHandle, action: Action) -> Result<Self, String> {
        let paused = app.state::<super::ShortcutRecording>().is_active();
        let id = {
            let mut reg = registry().lock().unwrap_or_else(|e| e.into_inner());
            reg.next_id = reg.next_id.wrapping_add(1).max(1);
            let id = reg.next_id;
            reg.entries.insert(
                id,
                Entry {
                    app: app.clone(),
                    action,
                    binding: Binding {
                        paused,
                        ..Binding::default()
                    },
                    registered_binding: None,
                    hotkey_ref: 0,
                },
            );
            id
        };
        Ok(Self { app, id })
    }

    pub fn update(&self, shortcut: Option<String>) -> Result<(), String> {
        self.update_with_error(shortcut, None)
    }

    pub fn update_with_error(
        &self,
        shortcut: Option<String>,
        error: Option<String>,
    ) -> Result<(), String> {
        {
            let mut reg = registry().lock().unwrap_or_else(|e| e.into_inner());
            let Some(entry) = reg.entries.get_mut(&self.id) else {
                return Err("Desktop shortcut handle is closed".into());
            };
            entry.binding.shortcut = shortcut;
            entry.binding.preflight_error = error;
        }
        let id = self.id;
        if objc2::MainThreadMarker::new().is_some() {
            let _ = apply_on_main_thread(id);
            Ok(())
        } else {
            self.app
                .run_on_main_thread(move || {
                    let _ = apply_on_main_thread(id);
                })
                .map_err(|error| error.to_string())
        }
    }

    pub fn register(&self, shortcut: String) -> Result<(), String> {
        {
            let mut reg = registry().lock().unwrap_or_else(|e| e.into_inner());
            let Some(entry) = reg.entries.get_mut(&self.id) else {
                return Err("Desktop shortcut handle is closed".into());
            };
            entry.binding.shortcut = Some(shortcut);
            entry.binding.preflight_error = None;
        }
        let id = self.id;
        crate::run_on_main_thread_sync(&self.app, move |_mtm| apply_on_main_thread(id))
    }

    pub fn set_paused(&self, paused: bool) -> Result<(), String> {
        let id = self.id;
        crate::run_on_main_thread_sync(&self.app, move |_mtm| {
            let (changed, prev_ref) = {
                let mut reg = registry().lock().unwrap_or_else(|e| e.into_inner());
                if let Some(entry) = reg.entries.get_mut(&id) {
                    if entry.binding.paused == paused {
                        (false, 0)
                    } else {
                        entry.binding.paused = paused;
                        let prev = if paused {
                            entry.registered_binding = None;
                            std::mem::take(&mut entry.hotkey_ref)
                        } else {
                            0
                        };
                        (true, prev)
                    }
                } else {
                    (false, 0)
                }
            };
            if paused {
                unregister_ref(prev_ref);
                return Ok(());
            }
            if changed {
                let _ = apply_on_main_thread(id);
            }
            Ok(())
        })
    }
}

impl Drop for Hotkey {
    fn drop(&mut self) {
        let prev_ref = {
            let mut reg = registry().lock().unwrap_or_else(|e| e.into_inner());
            reg.entries
                .remove(&self.id)
                .map(|entry| entry.hotkey_ref)
                .unwrap_or(0)
        };
        if prev_ref == 0 {
            return;
        }
        if objc2::MainThreadMarker::new().is_some() {
            unregister_ref(prev_ref);
        } else {
            let _ = self.app.run_on_main_thread(move || {
                unregister_ref(prev_ref);
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paused_binding_keeps_latest_shortcut_without_registering() {
        let mut binding = Binding {
            shortcut: Some("Ctrl+Alt+O".into()),
            paused: true,
            ..Binding::default()
        };
        assert!(binding.registration().is_none());
        binding.shortcut = Some("Cmd+Shift+V".into());
        assert!(binding.registration().is_none());
        binding.paused = false;
        let expected = super::super::shortcut::Shortcut::parse("Cmd+Shift+V").unwrap();
        assert_eq!(binding.registration().unwrap().unwrap(), Some(expected));
        assert_eq!(
            expected.macos_carbon_binding(),
            Some(((1 << 8) | (1 << 9), 0x09))
        );
    }

    #[test]
    fn resume_keeps_disabled_binding_and_preflight_error() {
        let mut binding = Binding {
            shortcut: Some("Ctrl+Alt+V".into()),
            paused: true,
            ..Binding::default()
        };
        binding.shortcut = None;
        binding.preflight_error = Some("desktop_vision.shortcut_conflict".into());
        assert!(binding.registration().is_none());
        binding.paused = false;
        assert_eq!(binding.registration().unwrap().unwrap(), None);
        assert_eq!(
            binding.preflight_error.as_deref(),
            Some("desktop_vision.shortcut_conflict")
        );
    }

    #[test]
    fn resume_validates_latest_shortcut() {
        let mut binding = Binding {
            shortcut: Some("Ctrl+Alt+O".into()),
            paused: true,
            ..Binding::default()
        };
        binding.shortcut = Some("Ctrl+Space".into());
        assert!(binding.registration().is_none());
        binding.paused = false;
        assert!(binding.registration().unwrap().is_err());
    }
}
