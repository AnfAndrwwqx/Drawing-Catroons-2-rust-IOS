//! Побочные файлы авто-твинов внутри сцены: `unit_tweens_v1.txt`,
//! `camera_tweens_v1.txt`, `background_tweens_v1.txt`.
//!
//! Оригинал пишет их как Gson-объект (`SceneHelper$UnitTweensArchiveV1` и родня):
//!
//! ```json
//! {"spans":[{"unitName":"vk.gr2:knight","fromFrameId":2,"toFrameId":8,
//!            "easingType":"BOUNCE_OUT","easingStrength":0.6,
//!            "ownerType":"UNIT","params":{"shakeFrequency":6.0}}]}
//! ```
//!
//! Свои поля есть только у юнитов (`unitName`); у камеры и фона вместо него
//! `ownerType`. Разбор нарочно терпимый: незнакомые поля игнорируются, отсутствующие
//! заменяются значениями по умолчанию, чтобы чужая сцена открывалась, а не падала.

pub const UNIT_TWEENS_FILE: &str = "unit_tweens_v1.txt";
pub const CAMERA_TWEENS_FILE: &str = "camera_tweens_v1.txt";
pub const BACKGROUND_TWEENS_FILE: &str = "background_tweens_v1.txt";

/// Кривая по умолчанию, если в файле её нет.
pub const DEFAULT_EASING_NAME: &str = "NO";
/// Сила кривой по умолчанию (`Easing.DEFAULT_STRENGTH` в оригинале — 0.5).
pub const DEFAULT_EASING_STRENGTH: f64 = 0.5;

/// Один сохранённый диапазон авто-твина.
#[derive(Debug, Clone, PartialEq)]
pub struct PersistedSpan {
    /// Имя юнита; у камеры и фона — `None`.
    pub unit: Option<String>,
    pub from_frame: i64,
    pub to_frame: i64,
    /// Имя кривой как в файле: `NO`, `BOUNCE_OUT`, `SHAKE_X`, `CARTWHEEL_CW`…
    pub easing: String,
    pub strength: f64,
    /// Из `params.shakeFrequency`; для тряски — число колебаний, для «колеса» — обороты.
    pub shake_frequency: Option<f64>,
    pub owner_type: Option<String>,
}

impl PersistedSpan {
    /// Новый диапазон с кривой по умолчанию.
    pub fn new(from_frame: i64, to_frame: i64) -> PersistedSpan {
        PersistedSpan {
            unit: None,
            from_frame,
            to_frame,
            easing: DEFAULT_EASING_NAME.to_string(),
            strength: DEFAULT_EASING_STRENGTH,
            shake_frequency: None,
            owner_type: None,
        }
    }

    pub fn for_unit(mut self, unit: &str) -> PersistedSpan {
        self.unit = Some(unit.to_string());
        self
    }

    pub fn with_easing(mut self, easing: &str, strength: f64) -> PersistedSpan {
        self.easing = easing.to_string();
        self.strength = strength;
        self
    }

    /// Кто владелец диапазона: `UNIT`, `CAMERA`, `BACKGROUND`.
    pub fn owner(mut self, owner: &str) -> PersistedSpan {
        self.owner_type = Some(owner.to_string());
        self
    }

    pub fn with_frequency(mut self, frequency: f64) -> PersistedSpan {
        self.shake_frequency = Some(frequency);
        self
    }

    /// Диапазон осмыслен: границы неотрицательны и конец правее начала.
    pub fn is_valid(&self) -> bool {
        self.from_frame >= 0 && self.to_frame > self.from_frame
    }
}

fn number(v: Option<&serde_json::Value>, default: f64) -> f64 {
    v.and_then(|v| v.as_f64()).unwrap_or(default)
}

fn int(v: Option<&serde_json::Value>, default: i64) -> i64 {
    v.and_then(|v| {
        if let Some(i) = v.as_i64() {
            Some(i)
        } else {
            v.as_f64().map(|f| f as i64)
        }
    })
    .unwrap_or(default)
}

fn text(v: Option<&serde_json::Value>) -> Option<String> {
    v.and_then(|v| v.as_str()).map(|s| s.to_string())
}

fn span_from_json(value: &serde_json::Value) -> PersistedSpan {
    let params = value.get("params");
    PersistedSpan {
        unit: text(value.get("unitName")),
        from_frame: int(value.get("fromFrameId"), 0),
        to_frame: int(value.get("toFrameId"), 1),
        easing: text(value.get("easingType")).unwrap_or_else(|| DEFAULT_EASING_NAME.to_string()),
        strength: number(value.get("easingStrength"), DEFAULT_EASING_STRENGTH),
        shake_frequency: params.and_then(|p| p.get("shakeFrequency")).and_then(|v| v.as_f64()),
        owner_type: text(value.get("ownerType")),
    }
}

/// Разбирает содержимое побочного файла. Пустой файл — это пустой список.
pub fn parse_spans(file_text: &str) -> Result<Vec<PersistedSpan>, String> {
    let trimmed = file_text.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let root: serde_json::Value =
        serde_json::from_str(trimmed).map_err(|e| format!("авто-твины: не разобрать JSON: {e}"))?;
    // Терпим к обоим вариантам: объект со `spans` и просто массив.
    let array = if let Some(spans) = root.get("spans") {
        spans
    } else {
        &root
    };
    let Some(items) = array.as_array() else {
        return Ok(Vec::new());
    };
    Ok(items.iter().map(span_from_json).collect())
}

fn span_to_json(span: &PersistedSpan) -> serde_json::Value {
    let mut object = serde_json::Map::new();
    if let Some(unit) = &span.unit {
        object.insert("unitName".into(), serde_json::Value::String(unit.clone()));
    }
    if let Some(owner) = &span.owner_type {
        object.insert("ownerType".into(), serde_json::Value::String(owner.clone()));
    }
    object.insert("fromFrameId".into(), serde_json::Value::from(span.from_frame));
    object.insert("toFrameId".into(), serde_json::Value::from(span.to_frame));
    object.insert("easingType".into(), serde_json::Value::String(span.easing.clone()));
    object.insert("easingStrength".into(), serde_json::Value::from(span.strength));
    if let Some(f) = span.shake_frequency {
        let mut params = serde_json::Map::new();
        params.insert("shakeFrequency".into(), serde_json::Value::from(f));
        object.insert("params".into(), serde_json::Value::Object(params));
    }
    serde_json::Value::Object(object)
}

/// Собирает содержимое побочного файла (для сохранения сцены).
pub fn write_spans(spans: &[PersistedSpan]) -> String {
    let mut root = serde_json::Map::new();
    let array = spans.iter().map(span_to_json).collect::<Vec<_>>();
    root.insert("spans".into(), serde_json::Value::Array(array));
    serde_json::Value::Object(root).to_string()
}

/// Какое имя файла соответствует какому виду диапазонов.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpanKind {
    Unit,
    Camera,
    Background,
}

impl SpanKind {
    pub fn file_name(self) -> &'static str {
        match self {
            SpanKind::Unit => UNIT_TWEENS_FILE,
            SpanKind::Camera => CAMERA_TWEENS_FILE,
            SpanKind::Background => BACKGROUND_TWEENS_FILE,
        }
    }

    /// `ownerType`, который пишет оригинал.
    pub fn owner_type(self) -> &'static str {
        match self {
            SpanKind::Unit => "UNIT",
            SpanKind::Camera => "CAMERA",
            SpanKind::Background => "BACKGROUND",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const UNITS: &str = r#"{"spans":[{"unitName":"vk.gr2:knight","fromFrameId":2,"toFrameId":8,
        "easingType":"BOUNCE_OUT","easingStrength":0.6,"params":{"shakeFrequency":6.0}}]}"#;

    #[test]
    fn reads_the_original_file() {
        let spans = parse_spans(UNITS).unwrap();
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].unit.as_deref(), Some("vk.gr2:knight"));
        assert_eq!((spans[0].from_frame, spans[0].to_frame), (2, 8));
        assert_eq!(spans[0].easing, "BOUNCE_OUT");
        assert!((spans[0].strength - 0.6).abs() < 1e-9);
        assert_eq!(spans[0].shake_frequency, Some(6.0));
    }

    #[test]
    fn missing_fields_get_defaults() {
        let spans = parse_spans(r#"{"spans":[{"fromFrameId":1,"toFrameId":3}]}"#).unwrap();
        assert_eq!(spans[0].easing, "NO");
        assert!((spans[0].strength - 0.5).abs() < 1e-9);
        assert_eq!(spans[0].unit, None);
        assert_eq!(spans[0].shake_frequency, None);
    }

    #[test]
    fn empty_and_broken_files_are_harmless() {
        assert!(parse_spans("").unwrap().is_empty());
        assert!(parse_spans("   ").unwrap().is_empty());
        assert!(parse_spans(r#"{"spans":[]}"#).unwrap().is_empty());
        assert!(parse_spans("не json").is_err());
    }

    #[test]
    fn camera_archive_without_unit_names_is_read() {
        let text = r#"[{"fromFrameId":0,"toFrameId":4,"easingType":"IN_OUT_EXPO","easingStrength":1.0}]"#;
        let spans = parse_spans(text).unwrap();
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].unit, None);
        assert_eq!(spans[0].easing, "IN_OUT_EXPO");
    }

    #[test]
    fn round_trip_keeps_the_data() {
        let spans = vec![
            PersistedSpan::new(0, 4).for_unit("a").with_easing("SHAKE_X", 0.8).with_frequency(9.0),
            PersistedSpan::new(4, 6).for_unit("b"),
        ];
        let text = write_spans(&spans);
        assert_eq!(parse_spans(&text).unwrap(), spans);
    }

    #[test]
    fn validity_of_bounds() {
        assert!(PersistedSpan::new(0, 2).is_valid());
        assert!(!PersistedSpan::new(2, 2).is_valid());
        assert!(!PersistedSpan::new(-1, 2).is_valid());
    }
}
