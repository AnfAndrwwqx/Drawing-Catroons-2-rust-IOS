//! Мелкие общие функции форматов.

/// Мусор от упаковщиков на macOS (`__MACOSX/._файл`): в контейнере сохраняется, но моделью не считается.
pub fn is_junk(name: &str) -> bool {
    name.starts_with("__MACOSX/") || name.rsplit('/').next().map_or(false, |f| f.starts_with("._"))
}

/// Имя записи в ZIP по сырым байтам.
///
/// Упаковщики macOS пишут кириллицу в UTF-8, не ставя флаг UTF-8, и библиотека `zip` читает такое
/// имя как CP437 («╨▒╨╡╨╜…»). Поэтому берём сырые байты: сначала пробуем UTF-8, а если не вышло —
/// раскладываем их как CP437 (именно так поступает и сама `zip`).
///
/// Вызов: `entry_name(f.name_raw())`. Метод `f.name()` намеренно не используем: в `zip` 9 его
/// сигнатура менялась (`&str` → `Result<Cow<str>>`), и код не должен зависеть от версии.
pub fn entry_name(raw: &[u8]) -> String {
    if let Ok(s) = std::str::from_utf8(raw) {
        return s.to_string();
    }
    raw.iter().map(|b| cp437(*b)).collect()
}

/// Верхняя половина CP437 (символы 0x80…0xFF); 0x00…0x7F совпадают с ASCII.
const CP437_HIGH: [char; 128] = [
    'Ç', 'ü', 'é', 'â', 'ä', 'à', 'å', 'ç', 'ê', 'ë', 'è', 'ï', 'î', 'ì', 'Ä', 'Å',
    'É', 'æ', 'Æ', 'ô', 'ö', 'ò', 'û', 'ù', 'ÿ', 'Ö', 'Ü', '¢', '£', '¥', '₧', 'ƒ',
    'á', 'í', 'ó', 'ú', 'ñ', 'Ñ', 'ª', 'º', '¿', '⌐', '¬', '½', '¼', '¡', '«', '»',
    '░', '▒', '▓', '│', '┤', '╡', '╢', '╖', '╕', '╣', '║', '╗', '╝', '╜', '╛', '┐',
    '└', '┴', '┬', '├', '─', '┼', '╞', '╟', '╚', '╔', '╩', '╦', '╠', '═', '╬', '╧',
    '╨', '╤', '╥', '╙', '╘', '╒', '╓', '╫', '╪', '┘', '┌', '█', '▄', '▌', '▐', '▀',
    'α', 'ß', 'Γ', 'π', 'Σ', 'σ', 'µ', 'τ', 'Φ', 'Θ', 'Ω', 'δ', '∞', 'φ', 'ε', '∩',
    '≡', '±', '≥', '≤', '⌠', '⌡', '÷', '≈', '°', '∙', '·', '√', 'ⁿ', '²', '■', ' ',
];

fn cp437(b: u8) -> char {
    if b < 0x80 {
        b as char
    } else {
        CP437_HIGH[(b - 0x80) as usize]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_names_win_over_cp437() {
        assert_eq!(entry_name("сцена.ati".as_bytes()), "сцена.ati");
    }

    #[test]
    fn broken_utf8_is_decoded_as_cp437() {
        // байты 0x8A 0xE1 в UTF-8 невалидны, в CP437 это «èß»
        assert_eq!(entry_name(&[0x8A, 0xE1]), "èß");
        assert_eq!(entry_name(b"plain.png"), "plain.png");
    }

    #[test]
    fn junk_names_are_recognised() {
        assert!(is_junk("__MACOSX/._model.xml"));
        assert!(is_junk("packs/._manifest.xml"));
        assert!(!is_junk("items/knight.ati"));
    }
}
