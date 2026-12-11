use serde::Serialize;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct DictationStartResult {
    started: bool,
    message: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct DictationStopResult {
    text: String,
    error: Option<String>,
}

#[cfg(target_os = "macos")]
mod native {
    use super::{DictationStartResult, DictationStopResult};
    use std::ffi::{c_char, c_int, CStr};
    use std::ptr;

    extern "C" {
        fn bandito_speech_start(message: *mut *mut c_char) -> c_int;
        fn bandito_speech_stop(text: *mut *mut c_char, error: *mut *mut c_char);
        fn bandito_speech_shutdown();
        fn bandito_speech_free(value: *mut c_char);
    }

    // The bridge transfers ownership of each non-null, NUL-terminated output.
    unsafe fn take_string(value: *mut c_char) -> Option<String> {
        if value.is_null() {
            return None;
        }
        let result = CStr::from_ptr(value).to_string_lossy().into_owned();
        bandito_speech_free(value);
        Some(result)
    }

    pub(super) fn start() -> DictationStartResult {
        let mut message = ptr::null_mut();
        unsafe {
            let started = bandito_speech_start(&mut message) != 0;
            DictationStartResult {
                started,
                message: take_string(message).unwrap_or_default(),
            }
        }
    }

    pub(super) fn stop() -> DictationStopResult {
        let mut text = ptr::null_mut();
        let mut error = ptr::null_mut();
        unsafe {
            bandito_speech_stop(&mut text, &mut error);
            DictationStopResult {
                text: take_string(text).unwrap_or_default(),
                error: take_string(error),
            }
        }
    }

    pub(super) fn shutdown() {
        unsafe { bandito_speech_shutdown() }
    }
}

#[cfg(not(target_os = "macos"))]
const UNAVAILABLE: &str = "Диктовка доступна в приложении для macOS.";

#[tauri::command]
pub(super) async fn start_dictation() -> Result<DictationStartResult, String> {
    #[cfg(target_os = "macos")]
    {
        tauri::async_runtime::spawn_blocking(native::start)
            .await
            .map_err(|_| "Не удалось запустить диктовку.".to_owned())
    }
    #[cfg(not(target_os = "macos"))]
    {
        Ok(DictationStartResult {
            started: false,
            message: UNAVAILABLE.to_owned(),
        })
    }
}

#[tauri::command]
pub(super) async fn stop_dictation() -> Result<DictationStopResult, String> {
    #[cfg(target_os = "macos")]
    {
        tauri::async_runtime::spawn_blocking(native::stop)
            .await
            .map_err(|_| "Не удалось завершить диктовку.".to_owned())
    }
    #[cfg(not(target_os = "macos"))]
    {
        Ok(DictationStopResult {
            text: String::new(),
            error: Some(UNAVAILABLE.to_owned()),
        })
    }
}

pub(super) fn shutdown_dictation() {
    #[cfg(target_os = "macos")]
    native::shutdown();
}
