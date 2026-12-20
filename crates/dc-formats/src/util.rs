//! Мелкие общие функции форматов.

/// Мусор от упаковщиков на macOS (`__MACOSX/._файл`): в контейнере сохраняется, но моделью не считается.
pub fn is_junk(name: &str) -> bool {
    name.starts_with("__MACOSX/") || name.rsplit('/').next().map_or(false, |f| f.starts_with("._"))
}

/// Имя записи в ZIP. Упаковщики macOS пишут кириллицу в UTF-8 без флага UTF-8, и библиотека zip
/// читает такое имя как CP437 («╨▒╨╡╨╜…»). Если сырые байты имени — корректный UTF-8, берём их.
/// Вызов: `entry_name(f.name_raw(), f.name())`.
pub fn entry_name(raw: &[u8], decoded: &str) -> String {
    match std::str::from_utf8(raw) {
        Ok(s) => s.to_string(),
        Err(_) => decoded.to_string(),
    }
}
