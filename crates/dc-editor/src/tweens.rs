//! Загружает авто-твины сцены из побочных файлов в движок.
//!
//! Сцена хранит диапазоны как `unit_tweens_v1.txt`, `camera_tweens_v1.txt` и
//! `background_tweens_v1.txt`; `dc_formats::tweens` их разбирает, а здесь они
//! превращаются в `TweenManager` и отдаются таймлайну. Битые строки не ломают
//! открытие сцены: пропускаем и пишем в дев-лог.

use dc_engine::camera::DEFAULT_SHAKE_FREQUENCY;
use dc_engine::easing::{sample, Easing};
use dc_engine::tween::{AutoTweenRange, Span, TweenManager};
use dc_formats::ats::Ats;
use dc_formats::tweens::{self, PersistedSpan, SpanKind};
use serde_json::{json, Value};

const SRC: &str = "tweens";

/// Вид диапазона по имени из команды.
pub fn kind_from_name(name: &str) -> Result<SpanKind, String> {
    match name {
        "unit" => Ok(SpanKind::Unit),
        "camera" => Ok(SpanKind::Camera),
        "background" => Ok(SpanKind::Background),
        other => Err(format!("неизвестный вид диапазона «{other}»")),
    }
}

/// Имя вида диапазона для команд и экрана TWEEN.
pub fn kind_name(kind: SpanKind) -> &'static str {
    match kind {
        SpanKind::Unit => "unit",
        SpanKind::Camera => "camera",
        SpanKind::Background => "background",
    }
}

/// Подпись кривой для экрана TWEEN.
pub fn easing_title(easing: Easing) -> &'static str {
    match easing {
        Easing::No => "Линейно",
        Easing::BounceOut => "Отскок в конце",
        Easing::BounceIn => "Отскок в начале",
        Easing::InOutExpo => "Резкий старт и финиш",
        Easing::InOutBack => "С оттяжкой",
        Easing::InQuint => "Медленный старт",
        Easing::OutQuint => "Медленный финиш",
        Easing::ShakeX => "Тряска по X",
        Easing::ShakeY => "Тряска по Y",
        Easing::CartwheelCw => "Колесо по часовой",
        Easing::CartwheelCcw => "Колесо против часовой",
    }
}

/// Что означает поле частоты у кривой: `None` — не используется.
fn easing_parameter(easing: Easing) -> Option<&'static str> {
    match easing {
        Easing::ShakeX | Easing::ShakeY => Some("частота"),
        Easing::CartwheelCw | Easing::CartwheelCcw => Some("обороты"),
        _ => None,
    }
}

const CURVE_POINTS: usize = 16;

/// Все кривые для экрана TWEEN: имя, подпись, значение поля частоты и точки кривой
/// (17 значений от 0 до 1 при силе 1) — чтобы Swift мог нарисовать график, не повторяя формулы.
pub fn easing_catalog() -> Value {
    let items: Vec<Value> = Easing::ALL
        .iter()
        .map(|e| {
            let curve: Vec<f32> =
                (0..=CURVE_POINTS).map(|i| sample(*e, i as f32 / CURVE_POINTS as f32, 1.0)).collect();
            json!({
                "name": e.name(),
                "title": easing_title(*e),
                "parameter": easing_parameter(*e),
                "curve": curve,
            })
        })
        .collect();
    json!({"easings": items})
}

fn span_json(kind: SpanKind, unit: Option<&str>, span: &Span) -> Value {
    json!({
        "kind": kind_name(kind),
        "unit": unit,
        "from": span.from,
        "to": span.to,
        "easing": span.easing.name(),
        "title": easing_title(span.easing),
        "strength": span.strength,
        "frequency": span.frequency,
    })
}

/// Список диапазонов сцены для экрана TWEEN.
pub fn list_json(manager: &TweenManager) -> Value {
    let mut items = Vec::new();
    for unit in manager.units() {
        for range in manager.unit_ranges(unit) {
            items.push(span_json(SpanKind::Unit, Some(unit.as_str()), &range.span));
        }
    }
    for span in manager.camera_spans() {
        items.push(span_json(SpanKind::Camera, None, span));
    }
    for span in manager.background_spans() {
        items.push(span_json(SpanKind::Background, None, span));
    }
    items.sort_by(|a, b| {
        let key = |v: &Value| {
            (
                v["from"].as_u64().unwrap_or(0),
                v["kind"].as_str().unwrap_or("").to_string(),
                v["unit"].as_str().unwrap_or("").to_string(),
            )
        };
        key(a).cmp(&key(b))
    });
    json!({"tweens": items})
}

/// Тот же менеджер, но без одного диапазона (для `tween_remove`).
pub fn manager_without(
    manager: &TweenManager,
    kind: SpanKind,
    unit: Option<&str>,
    from: usize,
    to: usize,
) -> TweenManager {
    let mut out = TweenManager::new();
    match kind {
        SpanKind::Unit => {
            for name in manager.units() {
                for range in manager.unit_ranges(name) {
                    if Some(name.as_str()) == unit && range.span.from == from && range.span.to == to {
                        continue;
                    }
                    let _ = out.register_unit(AutoTweenRange::new(name, range.span));
                }
            }
        }
        SpanKind::Camera => {
            for span in manager.camera_spans() {
                if span.from == from && span.to == to {
                    continue;
                }
                let _ = out.register_camera(*span);
            }
        }
        SpanKind::Background => {
            for span in manager.background_spans() {
                if span.from == from && span.to == to {
                    continue;
                }
                let _ = out.register_background(*span);
            }
        }
    }
    out
}

fn persisted(kind: SpanKind, unit: Option<&str>, span: &Span) -> PersistedSpan {
    let mut p = PersistedSpan::new(span.from as i64, span.to as i64)
        .with_easing(span.easing.name(), span.strength as f64);
    if let Some(unit) = unit {
        p = p.for_unit(unit);
    }
    if easing_parameter(span.easing).is_some() {
        p = p.with_frequency(span.frequency as f64);
    }
    p.owner(kind.owner_type())
}

/// Записывает диапазоны данного вида в побочный файл сцены (пустой список удаляет файл).
pub fn save_kind(ats: &mut Ats, manager: &TweenManager, kind: SpanKind) {
    let mut spans: Vec<PersistedSpan> = Vec::new();
    match kind {
        SpanKind::Unit => {
            for unit in manager.units() {
                for range in manager.unit_ranges(unit) {
                    spans.push(persisted(kind, Some(unit.as_str()), &range.span));
                }
            }
        }
        SpanKind::Camera => {
            for span in manager.camera_spans() {
                spans.push(persisted(kind, None, span));
            }
        }
        SpanKind::Background => {
            for span in manager.background_spans() {
                spans.push(persisted(kind, None, span));
            }
        }
    }
    let name = kind.file_name().to_string();
    if spans.is_empty() {
        ats.files.remove(&name);
        ats.order.retain(|n| n != &name);
        return;
    }
    let text = tweens::write_spans(&spans);
    ats.files.insert(name.clone(), text.into_bytes());
    if !ats.order.iter().any(|n| n == &name) {
        ats.order.push(name);
    }
}

/// После вставки кадров сдвигает диапазоны: те, что правее вставки, переезжают,
/// а те, что накрывают саму вставку, снимаются (их концы больше не совпадают с кадрами).
pub fn shift_after_insert(ats: &mut Ats, at: usize, count: usize) {
    let manager = manager_from_ats(ats);
    let mut shifted = TweenManager::new();
    let mut dropped = 0;
    let shift = |span: Span| -> Option<Span> {
        if span.from > at {
            Some(Span { from: span.from + count, to: span.to + count, ..span })
        } else if span.to > at {
            None
        } else {
            Some(span)
        }
    };
    for unit in manager.units() {
        for range in manager.unit_ranges(unit) {
            match shift(range.span) {
                Some(span) => {
                    let _ = shifted.register_unit(AutoTweenRange::new(unit, span));
                }
                None => dropped += 1,
            }
        }
    }
    for span in manager.camera_spans() {
        match shift(*span) {
            Some(s2) => {
                let _ = shifted.register_camera(s2);
            }
            None => dropped += 1,
        }
    }
    for span in manager.background_spans() {
        match shift(*span) {
            Some(s2) => {
                let _ = shifted.register_background(s2);
            }
            None => dropped += 1,
        }
    }
    if dropped > 0 {
        dc_log::warn(SRC, format!("после вставки кадров снято диапазонов авто-твинов: {dropped}"));
    }
    save_kind(ats, &shifted, SpanKind::Unit);
    save_kind(ats, &shifted, SpanKind::Camera);
    save_kind(ats, &shifted, SpanKind::Background);
}

/// Все диапазоны сцены. Пустой менеджер — обычная линейная интерполяция.
pub fn manager_from_ats(ats: &Ats) -> TweenManager {
    let mut manager = TweenManager::new();
    read_file(&mut manager, ats, SpanKind::Unit);
    read_file(&mut manager, ats, SpanKind::Camera);
    read_file(&mut manager, ats, SpanKind::Background);
    if !manager.is_empty() {
        dc_log::info(SRC, format!("авто-твинов в сцене: {}", manager.len()));
    }
    manager
}

fn read_file(manager: &mut TweenManager, ats: &Ats, kind: SpanKind) {
    let name = kind.file_name();
    let Some(bytes) = ats.files.get(name) else {
        return;
    };
    let text = match std::str::from_utf8(bytes) {
        Ok(t) => t,
        Err(e) => {
            dc_log::warn(SRC, format!("{name}: не UTF-8: {e}"));
            return;
        }
    };
    let spans = match tweens::parse_spans(text) {
        Ok(s) => s,
        Err(e) => {
            dc_log::warn(SRC, format!("{name}: {e}"));
            return;
        }
    };
    if spans.is_empty() {
        return;
    }
    dc_log::info(SRC, format!("{name}: диапазонов {}", spans.len()));
    for span in spans {
        register(manager, kind, span);
    }
}

fn register(manager: &mut TweenManager, kind: SpanKind, persisted: PersistedSpan) {
    let name = kind.file_name();
    if !persisted.is_valid() {
        dc_log::warn(
            SRC,
            format!("{name}: диапазон {}..{} пропущен — конец должен быть правее начала", persisted.from_frame, persisted.to_frame),
        );
        return;
    }
    let Some(easing) = Easing::from_name(&persisted.easing) else {
        dc_log::warn(SRC, format!("{name}: кривая «{}» неизвестна, диапазон пропущен", persisted.easing));
        return;
    };
    let mut span = Span::new(persisted.from_frame as usize, persisted.to_frame as usize)
        .with_easing(easing, persisted.strength as f32);
    if let Some(f) = persisted.shake_frequency {
        span = span.with_frequency(f as f32);
    } else if matches!(easing, Easing::ShakeX | Easing::ShakeY) {
        span = span.with_frequency(DEFAULT_SHAKE_FREQUENCY);
    }
    let result = match kind {
        SpanKind::Unit => match &persisted.unit {
            Some(unit) => manager.register_unit(AutoTweenRange::new(unit, span)),
            None => {
                dc_log::warn(SRC, format!("{name}: у диапазона нет unitName, пропущен"));
                Ok(())
            }
        },
        SpanKind::Camera => manager.register_camera(span),
        SpanKind::Background => manager.register_background(span),
    };
    if let Err(e) = result {
        dc_log::warn(SRC, format!("{name}: {e}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn ats_with(file: &str, text: &str) -> Ats {
        let mut files = BTreeMap::new();
        files.insert(file.to_string(), text.as_bytes().to_vec());
        Ats {
            scene: dc_formats::ats::Scene {
                version_code: 288,
                width: 480.0,
                height: 320.0,
                interframes: 2,
                no_interpolation: None,
                no_interpolation_frames: None,
                frames: Vec::new(),
                attrs: BTreeMap::new(),
            },
            metadata: None,
            animations: None,
            order: vec![file.to_string()],
            files,
        }
    }

    const UNITS: &str = r#"{"spans":[
        {"unitName":"knight","fromFrameId":1,"toFrameId":5,"easingType":"BOUNCE_OUT","easingStrength":0.7},
        {"unitName":"knight","fromFrameId":5,"toFrameId":9,"easingType":"SHAKE_Y","easingStrength":1.0,"params":{"shakeFrequency":8.0}}
    ]}"#;

    #[test]
    fn unit_ranges_are_registered() {
        let ats = ats_with(tweens::UNIT_TWEENS_FILE, UNITS);
        let m = manager_from_ats(&ats);
        assert_eq!(m.len(), 2);
        let first = m.find_range_for_span("knight", 1, 2).expect("диапазон 1..5");
        assert_eq!(first.span.easing, Easing::BounceOut);
        assert!((first.span.strength - 0.7).abs() < 1e-6);
        let shake = m.find_range("knight", 7).expect("диапазон 5..9");
        assert_eq!(shake.span.easing, Easing::ShakeY);
        assert!((shake.span.frequency - 8.0).abs() < 1e-6);
    }

    #[test]
    fn camera_and_background_ranges_go_to_their_own_lists() {
        let mut files = BTreeMap::new();
        files.insert(
            tweens::CAMERA_TWEENS_FILE.to_string(),
            br#"{"spans":[{"fromFrameId":0,"toFrameId":4,"easingType":"IN_OUT_EXPO","easingStrength":1.0}]}"#.to_vec(),
        );
        files.insert(
            tweens::BACKGROUND_TWEENS_FILE.to_string(),
            br#"{"spans":[{"fromFrameId":2,"toFrameId":6,"easingType":"CARTWHEEL_CW","easingStrength":0.5,"params":{"shakeFrequency":2.0}}]}"#.to_vec(),
        );
        let mut ats = ats_with(tweens::UNIT_TWEENS_FILE, "");
        ats.files = files;
        let m = manager_from_ats(&ats);
        assert_eq!(m.len(), 2);
        assert_eq!(m.camera_spans()[0].easing, Easing::InOutExpo);
        assert_eq!(m.background_spans()[0].easing, Easing::CartwheelCw);
        assert!((m.background_spans()[0].frequency - 2.0).abs() < 1e-6);
    }

    #[test]
    fn junk_is_skipped_not_fatal() {
        let ats = ats_with(
            tweens::UNIT_TWEENS_FILE,
            r#"{"spans":[
                {"unitName":"a","fromFrameId":4,"toFrameId":4,"easingType":"NO"},
                {"unitName":"b","fromFrameId":0,"toFrameId":2,"easingType":"НЕ_КРИВАЯ"},
                {"fromFrameId":0,"toFrameId":2,"easingType":"NO"}
            ]}"#,
        );
        assert!(manager_from_ats(&ats).is_empty());
        assert!(manager_from_ats(&ats_with(tweens::UNIT_TWEENS_FILE, "мусор")).is_empty());
        assert!(manager_from_ats(&ats_with(tweens::UNIT_TWEENS_FILE, "")).is_empty());
    }

    #[test]
    fn scene_without_sidecars_has_no_tweens() {
        let ats = ats_with("model.xml", "<scene/>");
        assert!(manager_from_ats(&ats).is_empty());
    }
}
