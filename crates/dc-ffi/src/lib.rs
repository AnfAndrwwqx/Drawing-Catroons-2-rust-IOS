//! Мост между Rust и Swift (iOS). Функции с простыми типами, описаны в ios/DevLog/dc_ffi.h.

use std::ffi::{c_char, CStr, CString};

fn to_c(s: String) -> *mut c_char {
    CString::new(s.replace('\0', ""))
        .map(CString::into_raw)
        .unwrap_or(std::ptr::null_mut())
}

unsafe fn from_c(p: *const c_char) -> String {
    if p.is_null() {
        String::new()
    } else {
        CStr::from_ptr(p).to_string_lossy().into_owned()
    }
}

/// Вызвать один раз при запуске приложения.
#[no_mangle]
pub extern "C" fn dc_init() {
    dc_log::install_panic_hook();
    dc_log::info("app", "Ядро Rust запущено");
}

/// Все записи дев-лога не ниже уровня (0 debug, 1 info, 2 warn, 3 error) как JSON.
/// Строку нужно вернуть через `dc_log_free_string`.
#[no_mangle]
pub extern "C" fn dc_log_snapshot_json(min_level: u8) -> *mut c_char {
    let entries = dc_log::snapshot(dc_log::Level::from_u8(min_level), 0);
    to_c(dc_log::entries_to_json(&entries, dc_log::dropped()))
}

/// Освободить строку, полученную из `dc_log_snapshot_json`.
///
/// # Safety
/// Указатель должен прийти из этой библиотеки и не освобождаться дважды.
#[no_mangle]
pub unsafe extern "C" fn dc_log_free_string(p: *mut c_char) {
    if !p.is_null() {
        drop(CString::from_raw(p));
    }
}

#[no_mangle]
pub extern "C" fn dc_log_clear() {
    dc_log::clear();
}

/// Записать сообщение из Swift в общий дев-лог.
///
/// # Safety
/// `source` и `message` должны быть корректными C-строками или null.
#[no_mangle]
pub unsafe extern "C" fn dc_log_write(level: u8, source: *const c_char, message: *const c_char) {
    let s = from_c(source);
    let m = from_c(message);
    dc_log::log(dc_log::Level::from_u8(level), &s, m);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_and_read_json_through_ffi() {
        let src = CString::new("swift").unwrap();
        let msg = CString::new("проверка моста").unwrap();
        unsafe { dc_log_write(1, src.as_ptr(), msg.as_ptr()) };
        let p = dc_log_snapshot_json(0);
        assert!(!p.is_null());
        let json = unsafe { CStr::from_ptr(p).to_string_lossy().into_owned() };
        unsafe { dc_log_free_string(p) };
        assert!(json.contains("проверка моста"));
        assert!(json.contains("\"source\":\"swift\""));
    }
}
