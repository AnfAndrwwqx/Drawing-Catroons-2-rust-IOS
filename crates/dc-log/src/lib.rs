//! Дев-лог: единый журнал событий приложения.
//!
//! Любой модуль пишет сюда через `dc_log::info("источник", "что произошло")`.
//! Экран «Дев-лог» в приложении показывает эти записи.
//! Журнал хранится в памяти и ограничен по размеру: старые записи вытесняются,
//! а счётчик `dropped` показывает, сколько записей было вытеснено.

use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Debug = 0,
    Info = 1,
    Warn = 2,
    Error = 3,
}

impl Level {
    pub fn as_str(self) -> &'static str {
        match self {
            Level::Debug => "DEBUG",
            Level::Info => "INFO",
            Level::Warn => "WARN",
            Level::Error => "ERROR",
        }
    }

    pub fn from_u8(v: u8) -> Level {
        match v {
            0 => Level::Debug,
            1 => Level::Info,
            2 => Level::Warn,
            _ => Level::Error,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Entry {
    pub id: u64,
    /// Время в миллисекундах от 1970 года (UTC).
    pub time_ms: u64,
    pub level: Level,
    pub source: String,
    pub message: String,
}

/// Кольцевой буфер записей. Отдельно от глобального журнала, чтобы его можно было тестировать.
pub struct LogBuffer {
    entries: VecDeque<Entry>,
    next_id: u64,
    capacity: usize,
    dropped: u64,
}

impl LogBuffer {
    pub fn new(capacity: usize) -> Self {
        LogBuffer {
            entries: VecDeque::new(),
            next_id: 1,
            capacity: capacity.max(1),
            dropped: 0,
        }
    }

    pub fn push(&mut self, level: Level, source: &str, message: String, time_ms: u64) {
        let entry = Entry {
            id: self.next_id,
            time_ms,
            level,
            source: source.to_string(),
            message,
        };
        self.next_id += 1;
        self.entries.push_back(entry);
        while self.entries.len() > self.capacity {
            self.entries.pop_front();
            self.dropped += 1;
        }
    }

    /// Записи не ниже уровня `min_level` и с номером больше `after_id`.
    pub fn snapshot(&self, min_level: Level, after_id: u64) -> Vec<Entry> {
        self.entries
            .iter()
            .filter(|e| e.level >= min_level && e.id > after_id)
            .cloned()
            .collect()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn dropped(&self) -> u64 {
        self.dropped
    }

    pub fn set_capacity(&mut self, capacity: usize) {
        self.capacity = capacity.max(1);
        while self.entries.len() > self.capacity {
            self.entries.pop_front();
            self.dropped += 1;
        }
    }
}

// ---------- глобальный журнал ----------

static GLOBAL: OnceLock<Mutex<LogBuffer>> = OnceLock::new();
/// Файл журнала (если включён). Отдельный замок: сначала буфер, потом файл — обратного порядка нет.
static FILE: OnceLock<Mutex<Option<FileSink>>> = OnceLock::new();
/// Сколько байт разрешено файлу журнала, прежде чем он начнёт заново.
pub const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;

fn global() -> MutexGuard<'static, LogBuffer> {
    GLOBAL
        .get_or_init(|| Mutex::new(LogBuffer::new(5000)))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Файл журнала: пишет строки и сам следит за размером.
pub struct FileSink {
    file: File,
}

impl FileSink {
    /// Открыть файл для дописывания. Если он больше [`MAX_FILE_BYTES`], старый уезжает в `<путь>.old`.
    pub fn open(path: &str) -> Result<FileSink, String> {
        let p = Path::new(path);
        if let Some(dir) = p.parent() {
            if !dir.as_os_str().is_empty() {
                std::fs::create_dir_all(dir).map_err(|e| format!("каталог журнала: {e}"))?;
            }
        }
        let big = std::fs::metadata(p).map(|m| m.len() > MAX_FILE_BYTES).unwrap_or(false);
        if big {
            let old = format!("{path}.old");
            let _ = std::fs::remove_file(&old);
            let _ = std::fs::rename(p, &old);
        }
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(p)
            .map_err(|e| format!("файл журнала: {e}"))?;
        Ok(FileSink { file })
    }

    pub fn write_line(&mut self, line: &str) {
        let _ = self.file.write_all(line.as_bytes());
        let _ = self.file.write_all(b"\n");
        let _ = self.file.flush();
    }
}

fn file_sink() -> &'static Mutex<Option<FileSink>> {
    FILE.get_or_init(|| Mutex::new(None))
}

fn write_to_file(line: &str) {
    let mut guard = file_sink().lock().unwrap_or_else(|p| p.into_inner());
    if let Some(f) = guard.as_mut() {
        f.write_line(line);
    }
}

/// Начать писать журнал в файл (в конец). Старый файл сохраняется как `<путь>.old`,
/// если он больше [`MAX_FILE_BYTES`]. Пустой путь выключает запись.
pub fn set_file(path: &str) -> Result<(), String> {
    let mut guard = file_sink().lock().unwrap_or_else(|p| p.into_inner());
    if path.trim().is_empty() {
        *guard = None;
        return Ok(());
    }
    *guard = Some(FileSink::open(path)?);
    Ok(())
}

/// Выключить запись в файл.
pub fn disable_file() {
    *file_sink().lock().unwrap_or_else(|p| p.into_inner()) = None;
}

pub fn log(level: Level, source: &str, message: impl Into<String>) {
    let message = message.into();
    let time_ms = now_ms();
    global().push(level, source, message.clone(), time_ms);
    write_to_file(&format!(
        "{} [{}] {}: {}",
        format_time(time_ms),
        level.as_str(),
        source,
        message
    ));
}

pub fn debug(source: &str, message: impl Into<String>) {
    log(Level::Debug, source, message);
}

pub fn info(source: &str, message: impl Into<String>) {
    log(Level::Info, source, message);
}

pub fn warn(source: &str, message: impl Into<String>) {
    log(Level::Warn, source, message);
}

pub fn error(source: &str, message: impl Into<String>) {
    log(Level::Error, source, message);
}

pub fn snapshot(min_level: Level, after_id: u64) -> Vec<Entry> {
    global().snapshot(min_level, after_id)
}

pub fn clear() {
    global().clear();
}

pub fn dropped() -> u64 {
    global().dropped()
}

pub fn set_capacity(capacity: usize) {
    global().set_capacity(capacity);
}

/// Записывать в дев-лог все аварии (panic) программы.
pub fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        error("panic", format!("Авария программы: {info}"));
    }));
}

// ---------- оформление ----------

/// Время вида `12:03:04.123` (UTC).
pub fn format_time(time_ms: u64) -> String {
    let secs = time_ms / 1000;
    let ms = time_ms % 1000;
    format!(
        "{:02}:{:02}:{:02}.{:03}",
        (secs / 3600) % 24,
        (secs / 60) % 60,
        secs % 60,
        ms
    )
}

pub fn format_entry(e: &Entry) -> String {
    format!(
        "{} [{}] {}: {}",
        format_time(e.time_ms),
        e.level.as_str(),
        e.source,
        e.message
    )
}

pub fn entries_to_text(entries: &[Entry]) -> String {
    entries
        .iter()
        .map(format_entry)
        .collect::<Vec<_>>()
        .join("\n")
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// JSON для экрана дев-лога: `{"dropped":N,"entries":[{"id":..,"t":..,"level":"..","source":"..","message":".."}]}`
pub fn entries_to_json(entries: &[Entry], dropped: u64) -> String {
    let items: Vec<String> = entries
        .iter()
        .map(|e| {
            format!(
                "{{\"id\":{},\"t\":{},\"level\":\"{}\",\"source\":\"{}\",\"message\":\"{}\"}}",
                e.id,
                e.time_ms,
                e.level.as_str(),
                json_escape(&e.source),
                json_escape(&e.message)
            )
        })
        .collect();
    format!("{{\"dropped\":{},\"entries\":[{}]}}", dropped, items.join(","))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_grow_and_filter_by_level() {
        let mut b = LogBuffer::new(10);
        b.push(Level::Debug, "a", "d".into(), 0);
        b.push(Level::Info, "a", "i".into(), 0);
        b.push(Level::Error, "a", "e".into(), 0);
        assert_eq!(b.snapshot(Level::Debug, 0).len(), 3);
        assert_eq!(b.snapshot(Level::Warn, 0).len(), 1);
        let after = b.snapshot(Level::Debug, 2);
        assert_eq!(after.len(), 1);
        assert_eq!(after[0].id, 3);
    }

    #[test]
    fn old_entries_are_dropped_and_counted() {
        let mut b = LogBuffer::new(3);
        for i in 0..5 {
            b.push(Level::Info, "x", format!("m{i}"), 0);
        }
        assert_eq!(b.len(), 3);
        assert_eq!(b.dropped(), 2);
        let all = b.snapshot(Level::Debug, 0);
        assert_eq!(all[0].message, "m2");
    }

    #[test]
    fn clear_empties_buffer() {
        let mut b = LogBuffer::new(3);
        b.push(Level::Info, "x", "m".into(), 0);
        b.clear();
        assert!(b.is_empty());
    }

    #[test]
    fn json_is_escaped() {
        let mut b = LogBuffer::new(3);
        b.push(Level::Warn, "src", "кавычка \" и слэш \\ и\nперенос".into(), 1000);
        let json = entries_to_json(&b.snapshot(Level::Debug, 0), 0);
        assert!(json.contains("кавычка \\\" и слэш \\\\ и\\nперенос"));
        assert!(json.starts_with("{\"dropped\":0,\"entries\":["));
    }

    #[test]
    fn time_format() {
        // 1 час 2 минуты 3 секунды 456 мс
        let ms = ((1 * 3600 + 2 * 60 + 3) * 1000 + 456) as u64;
        assert_eq!(format_time(ms), "01:02:03.456");
    }

    #[test]
    fn file_sink_writes_lines_and_rotates() {
        let dir = std::env::temp_dir().join("dc_log_test_file");
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("app.log");
        let p = path.to_string_lossy().to_string();
        let mut sink = FileSink::open(&p).unwrap();
        sink.write_line("[INFO] file-test: строка в файле");
        drop(sink);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("[INFO] file-test: строка в файле"), "{text}");
        // большой файл при новом открытии уезжает в .old
        let big = "x".repeat(MAX_FILE_BYTES as usize + 10);
        std::fs::write(&path, &big).unwrap();
        let mut sink = FileSink::open(&p).unwrap();
        sink.write_line("[WARN] file-test: после ротации");
        drop(sink);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("после ротации"), "{text}");
        assert!(std::fs::read_to_string(format!("{p}.old")).unwrap().len() > 1000);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Пункт 1 списка: строка должна быть в файле сразу после записи, без
    /// закрытия журнала — тогда при сбое приложения лог не теряется.
    #[test]
    fn every_line_is_flushed_to_disk_immediately() {
        let dir = std::env::temp_dir().join("dc_log_test_flush");
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("app.log");
        let p = path.to_string_lossy().to_string();
        let mut sink = FileSink::open(&p).unwrap();
        sink.write_line("[INFO] flush: первая");
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("первая"), "строки нет в файле до закрытия журнала: {text:?}");
        sink.write_line("[INFO] flush: вторая");
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("первая") && text.contains("вторая"), "{text:?}");
        assert_eq!(text.lines().count(), 2, "{text:?}");
        drop(sink);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn global_log_works() {
        info("test-global", "привет");
        let all = snapshot(Level::Debug, 0);
        assert!(all.iter().any(|e| e.source == "test-global" && e.message == "привет"));
    }
}
