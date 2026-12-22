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

/// Писать журнал ещё и в файл (в конец). Старый большой файл уедет в `<путь>.old`.
/// Освобождать ничего не нужно; пустая строка выключает запись.
///
/// # Safety
/// `path` — корректная C-строка или null.
#[no_mangle]
pub unsafe extern "C" fn dc_log_set_file(path: *const c_char) -> bool {
    let p = if path.is_null() { String::new() } else { from_c(path) };
    match dc_log::set_file(&p) {
        Ok(()) => true,
        Err(e) => {
            dc_log::warn("log", format!("Файл журнала не открыт: {e}"));
            false
        }
    }
}

/// Выключить запись журнала в файл.
#[no_mangle]
pub extern "C" fn dc_log_disable_file() {
    dc_log::disable_file();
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

// ----- редактор сцены (crates/dc-editor) -----

use dc_editor::session::Session;

/// Непрозрачный указатель на сессию редактирования.
pub struct DcEditor(Session);

fn editor<'a>(e: *mut DcEditor) -> Option<&'a mut Session> {
    if e.is_null() {
        None
    } else {
        Some(unsafe { &mut (*e).0 })
    }
}

fn err_json(msg: &str) -> *mut c_char {
    to_c(format!("{{\"ok\":false,\"error\":{}}}", serde_json_string(msg)))
}

fn serde_json_string(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c if (c as u32) < 0x20 => out.push(' '),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Не дать панике Rust уронить всё приложение: ловим её на границе C и возвращаем ошибку.
fn caught<T>(what: &str, f: impl FnOnce() -> T) -> Option<T> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(v) => Some(v),
        Err(e) => {
            let msg = if let Some(s) = e.downcast_ref::<&str>() {
                (*s).to_string()
            } else if let Some(s) = e.downcast_ref::<String>() {
                s.clone()
            } else {
                "неизвестная ошибка".to_string()
            };
            dc_log::error("panic", format!("Сбой в {what}: {msg}"));
            None
        }
    }
}

fn leak_bytes(v: Vec<u8>, out_len: *mut usize) -> *mut u8 {
    let b = v.into_boxed_slice();
    if !out_len.is_null() {
        unsafe { *out_len = b.len() };
    }
    Box::into_raw(b) as *mut u8
}

/// Новая пустая сцена. Освободить через `dc_editor_free`.
///
/// # Safety
/// `name` — корректная C-строка или null.
#[no_mangle]
pub unsafe extern "C" fn dc_editor_new(width: f64, height: f64, name: *const c_char) -> *mut DcEditor {
    let n = from_c(name);
    let n = if n.is_empty() { "Мой мультфильм".to_string() } else { n };
    Box::into_raw(Box::new(DcEditor(Session::new_scene(width, height, &n))))
}

/// Открыть сцену из байт `.ats`. Вернёт null при ошибке (причина в дев-логе).
///
/// # Safety
/// `bytes` указывает на `len` читаемых байт; `fallback_name` — C-строка или null.
#[no_mangle]
pub unsafe extern "C" fn dc_editor_open(bytes: *const u8, len: usize, fallback_name: *const c_char) -> *mut DcEditor {
    if bytes.is_null() {
        return std::ptr::null_mut();
    }
    let data = std::slice::from_raw_parts(bytes, len);
    match Session::open(data, &from_c(fallback_name)) {
        Ok(s) => Box::into_raw(Box::new(DcEditor(s))),
        Err(e) => {
            dc_log::error("editor", format!("Не удалось открыть сцену: {e}"));
            std::ptr::null_mut()
        }
    }
}

/// # Safety
/// Указатель из `dc_editor_new`/`dc_editor_open`, не освобождённый ранее.
#[no_mangle]
pub unsafe extern "C" fn dc_editor_free(e: *mut DcEditor) {
    if !e.is_null() {
        drop(Box::from_raw(e));
    }
}

/// Добавить пак (`.atp`). Ответ JSON `{"ok":true,"name":"..."}`; освободить `dc_log_free_string`.
///
/// # Safety
/// `bytes` указывает на `len` читаемых байт.
#[no_mangle]
pub unsafe extern "C" fn dc_editor_add_pack(e: *mut DcEditor, bytes: *const u8, len: usize) -> *mut c_char {
    let Some(s) = editor(e) else { return err_json("нет сессии") };
    if bytes.is_null() {
        return err_json("нет данных");
    }
    let data = std::slice::from_raw_parts(bytes, len);
    match caught("add_pack", || s.lib.add_pack(data)) {
        Some(Ok(name)) => to_c(format!("{{\"ok\":true,\"name\":{}}}", serde_json_string(&name))),
        Some(Err(err)) => {
            dc_log::error("editor", format!("Пак не добавлен: {err}"));
            err_json(&err)
        }
        None => err_json("сбой разбора пака, подробности в дев-логе"),
    }
}

/// Выполнить команду JSON (см. dc-editor/src/api.rs). Ответ освободить `dc_log_free_string`.
///
/// # Safety
/// `cmd` — корректная C-строка.
#[no_mangle]
pub unsafe extern "C" fn dc_editor_exec(e: *mut DcEditor, cmd: *const c_char) -> *mut c_char {
    let Some(s) = editor(e) else { return err_json("нет сессии") };
    let cmd = from_c(cmd);
    match caught("exec", || dc_editor::api::exec(s, &cmd)) {
        Some(out) => to_c(out),
        None => err_json("сбой в ядре, подробности в дев-логе"),
    }
}

/// Кадр в виде JSON: `mode` 0 — ключевой кадр редактора, 1 — кадр воспроизведения `index`.
#[no_mangle]
pub extern "C" fn dc_editor_render(e: *mut DcEditor, mode: i32, index: i32) -> *mut c_char {
    let Some(s) = editor(e) else { return err_json("нет сессии") };
    match caught("render", || dc_editor::api::render_json(s, mode, index.max(0) as usize)) {
        Some(out) => to_c(out),
        None => err_json("сбой отрисовки, подробности в дев-логе"),
    }
}

/// PNG картинки по идентификатору из кадра. Вернёт null, если нет. Освободить `dc_bytes_free`.
///
/// # Safety
/// `id` — корректная C-строка, `out_len` — указатель на usize.
#[no_mangle]
pub unsafe extern "C" fn dc_editor_image(e: *mut DcEditor, id: *const c_char, out_len: *mut usize) -> *mut u8 {
    let Some(s) = editor(e) else { return std::ptr::null_mut() };
    match s.image(&from_c(id)) {
        Some(b) => leak_bytes(b, out_len),
        None => std::ptr::null_mut(),
    }
}

/// Сохранить сцену в байты `.ats`. Вернёт null при ошибке. Освободить `dc_bytes_free`.
///
/// # Safety
/// `out_len` — указатель на usize.
#[no_mangle]
pub unsafe extern "C" fn dc_editor_save(e: *mut DcEditor, out_len: *mut usize) -> *mut u8 {
    let Some(s) = editor(e) else { return std::ptr::null_mut() };
    match caught("save", || s.save()) {
        Some(Ok(b)) => leak_bytes(b, out_len),
        Some(Err(err)) => {
            dc_log::error("editor", format!("Не удалось сохранить сцену: {err}"));
            std::ptr::null_mut()
        }
        None => std::ptr::null_mut(),
    }
}

/// Кадр в компактном бинарном виде (формат — `dc_editor::api::encode_frame`).
/// `mode` 0 — ключевой кадр редактора (с точками), 1 — кадр воспроизведения `index`.
/// Вернёт null при ошибке. Освободить `dc_bytes_free`.
///
/// # Safety
/// `out_len` — указатель на usize.
#[no_mangle]
pub unsafe extern "C" fn dc_editor_render_bin(e: *mut DcEditor, mode: i32, index: i32, out_len: *mut usize) -> *mut u8 {
    let Some(s) = editor(e) else { return std::ptr::null_mut() };
    match caught("render_bin", || dc_editor::api::render_bin(s, mode, index.max(0) as usize)) {
        Some(Ok(b)) => leak_bytes(b, out_len),
        Some(Err(err)) => {
            dc_log::warn("editor", format!("Кадр не построен: {err}"));
            std::ptr::null_mut()
        }
        None => std::ptr::null_mut(),
    }
}

/// Строка по числовому идентификатору из бинарного кадра: `kind` 0 — картинка (`ключ|файл`), 1 — имя юнита.
/// Вернёт null, если такого id нет. Освободить `dc_log_free_string`.
#[no_mangle]
pub extern "C" fn dc_editor_name(e: *mut DcEditor, kind: i32, id: u32) -> *mut c_char {
    let Some(s) = editor(e) else { return std::ptr::null_mut() };
    let name = if kind == 0 { s.names.images.get(id) } else { s.names.units.get(id) };
    match name {
        Some(n) => to_c(n.to_string()),
        None => std::ptr::null_mut(),
    }
}

/// PNG картинки по числовому идентификатору из бинарного кадра. Освободить `dc_bytes_free`.
///
/// # Safety
/// `out_len` — указатель на usize.
#[no_mangle]
pub unsafe extern "C" fn dc_editor_image_by_id(e: *mut DcEditor, id: u32, out_len: *mut usize) -> *mut u8 {
    let Some(s) = editor(e) else { return std::ptr::null_mut() };
    match caught("image_by_id", || s.image_by_id(id)) {
        Some(Some(b)) => leak_bytes(b, out_len),
        _ => std::ptr::null_mut(),
    }
}

/// PNG логотипа пака (`logo.png` внутри `.atp`) по системному имени пака.
/// Освободить `dc_bytes_free`. Пустой пак/нет логотипа — null.
///
/// # Safety
/// `name` — C-строка, `out_len` — указатель на usize.
#[no_mangle]
pub unsafe extern "C" fn dc_editor_pack_logo(e: *mut DcEditor, name: *const c_char, out_len: *mut usize) -> *mut u8 {
    let Some(s) = editor(e) else { return std::ptr::null_mut() };
    if name.is_null() {
        return std::ptr::null_mut();
    }
    let Ok(name) = CStr::from_ptr(name).to_str() else { return std::ptr::null_mut() };
    match caught("pack_logo", || s.pack_logo(name)) {
        Some(Some(b)) => leak_bytes(b, out_len),
        _ => std::ptr::null_mut(),
    }
}

/// # Safety
/// Указатель и длина из `dc_editor_image` / `dc_editor_save`.
#[no_mangle]
pub unsafe extern "C" fn dc_bytes_free(p: *mut u8, len: usize) {
    if !p.is_null() {
        drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(p, len)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editor_roundtrip_through_ffi() {
        unsafe {
            let name = CString::new("Через мост").unwrap();
            let e = dc_editor_new(480.0, 320.0, name.as_ptr());
            assert!(!e.is_null());
            let cmd = CString::new(r#"{"op":"add_frame"}"#).unwrap();
            let r = dc_editor_exec(e, cmd.as_ptr());
            let json = CStr::from_ptr(r).to_string_lossy().into_owned();
            dc_log_free_string(r);
            assert!(json.contains("\"ok\":true") && json.contains("\"frames\":2"), "{json}");
            let r = dc_editor_render(e, 0, 0);
            let frame = CStr::from_ptr(r).to_string_lossy().into_owned();
            dc_log_free_string(r);
            assert!(frame.contains("\"bg_color\":\"#ffffff\""), "{frame}");
            let mut len = 0usize;
            let bytes = dc_editor_save(e, &mut len);
            assert!(!bytes.is_null() && len > 100);
            let again = dc_editor_open(bytes, len, name.as_ptr());
            assert!(!again.is_null());
            dc_bytes_free(bytes, len);
            // бинарный кадр и имена
            let mut blen = 0usize;
            let frame = dc_editor_render_bin(again, 0, 0, &mut blen);
            assert!(!frame.is_null() && blen >= 72);
            dc_bytes_free(frame, blen);
            assert!(dc_editor_render_bin(again, 1, 99, &mut blen).is_null());
            assert!(dc_editor_name(again, 0, 12345).is_null());
            assert!(dc_editor_image_by_id(again, 12345, &mut blen).is_null());
            // ошибочные вызовы не падают
            let bad = CString::new("плохо").unwrap();
            let r = dc_editor_exec(again, bad.as_ptr());
            assert!(CStr::from_ptr(r).to_string_lossy().contains("\"ok\":false"));
            dc_log_free_string(r);
            assert!(dc_editor_open(std::ptr::null(), 0, name.as_ptr()).is_null());
            let r = dc_editor_exec(std::ptr::null_mut(), bad.as_ptr());
            dc_log_free_string(r);
            dc_editor_free(again);
            dc_editor_free(e);
            dc_editor_free(std::ptr::null_mut());
        }
    }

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
