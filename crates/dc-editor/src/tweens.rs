//! Загружает авто-твины сцены из побочных файлов в движок.
//!
//! Сцена хранит диапазоны как `unit_tweens_v1.txt`, `camera_tweens_v1.txt` и
//! `background_tweens_v1.txt`; `dc_formats::tweens` их разбирает, а здесь они
//! превращаются в `TweenManager` и отдаются таймлайну. Битые строки не ломают
//! открытие сцены: пропускаем и пишем в дев-лог.

use dc_engine::camera::DEFAULT_SHAKE_FREQUENCY;
use dc_engine::easing::Easing;
use dc_engine::tween::{AutoTweenRange, Span, TweenManager};
use dc_formats::ats::Ats;
use dc_formats::tweens::{self, PersistedSpan, SpanKind};

const SRC: &str = "tweens";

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
