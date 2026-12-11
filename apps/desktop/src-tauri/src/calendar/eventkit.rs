use super::{AppleCalendarInfo, CalendarEventItem, Range, Result};
use serde::de::DeserializeOwned;
use std::{
    ffi::{c_char, CStr, CString},
    ptr,
    sync::OnceLock,
};
use tauri::{AppHandle, Emitter};

extern "C" {
    fn bandito_ek_request_access(error_out: *mut *mut c_char) -> bool;
    fn bandito_ek_fetch_events(
        start_iso: *const c_char,
        end_iso: *const c_char,
        error_out: *mut *mut c_char,
    ) -> *mut c_char;
    fn bandito_ek_list_calendars(error_out: *mut *mut c_char) -> *mut c_char;
    fn bandito_ek_start_observer(callback: extern "C" fn());
    fn bandito_ek_free_string(ptr: *mut c_char);
}

// The bridge transfers each non-null, NUL-terminated output to the caller.
unsafe fn take_string(ptr: *mut c_char) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    let text = CStr::from_ptr(ptr).to_string_lossy().into_owned();
    bandito_ek_free_string(ptr);
    Some(text)
}

fn read_json<T: DeserializeOwned>(read: impl FnOnce(*mut *mut c_char) -> *mut c_char) -> Result<T> {
    let mut error = ptr::null_mut();
    let json = unsafe { take_string(read(&mut error)) };
    if let Some(message) = unsafe { take_string(error) } {
        return Err(message);
    }
    serde_json::from_str(&json.ok_or("Не удалось прочитать Календарь Apple.")?)
        .map_err(|_| "Не удалось обработать данные Календаря Apple.".into())
}

pub(super) fn request_access() -> Result<()> {
    let mut error = ptr::null_mut();
    let granted = unsafe { bandito_ek_request_access(&mut error) };
    let message = unsafe { take_string(error) };
    if granted {
        Ok(())
    } else {
        Err(message.unwrap_or_else(|| "Не удалось получить доступ к Календарю Apple.".into()))
    }
}

pub(super) fn apple_events(range: Range) -> Result<Vec<CalendarEventItem>> {
    // Range stores an exclusive upper bound. The native API accepts inclusive dates.
    let start = CString::new(range.from.to_string()).unwrap();
    let end = CString::new(range.until.pred_opt().unwrap().to_string()).unwrap();
    read_json(|error| unsafe { bandito_ek_fetch_events(start.as_ptr(), end.as_ptr(), error) })
}

pub(super) fn calendars() -> Result<Vec<AppleCalendarInfo>> {
    read_json(|error| unsafe { bandito_ek_list_calendars(error) })
}

static APP: OnceLock<AppHandle> = OnceLock::new();

extern "C" fn calendar_changed() {
    if let Some(app) = APP.get() {
        let _ = app.emit("calendar-changed", ());
    }
}

pub(super) fn start_observer(app: AppHandle) {
    if APP.set(app).is_ok() {
        unsafe { bandito_ek_start_observer(calendar_changed) };
    }
}
