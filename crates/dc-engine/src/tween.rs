//! Авто-твины: «после правки кадра юнит сам плавно едет к следующему» — диапазоны
//! кадров, внутри которых переход идёт по выбранной кривой (`EASING`) с её силой.
//!
//! Порт `units.TweenManager`, `units.Scene$AutoTweenRange`,
//! `units.Scene$CameraAutoTweenRange`, `units.Scene$BackgroundAutoTweenRange`
//! и `generator.interpolator.UnitStateInterpolator`.
//!
//! В оригинале диапазоны хранятся по имени юнита и не пересекаются; камера и фон
//! держат свои списки отдельно. В файле сцены это побочные файлы
//! `unit_tweens_v1.txt`, `camera_tweens_v1.txt`, `background_tweens_v1.txt`.

use crate::camera::{apply_unit_cartwheel, apply_unit_shake, DEFAULT_SHAKE_FREQUENCY};
use crate::easing::{sample, Easing, DEFAULT_STRENGTH};
use crate::nlerp::inbetween_states_at;
use crate::state::UnitState;
use std::collections::BTreeMap;

const SRC: &str = "tween";

fn clamp01(f: f32) -> f32 {
    f.max(0.0).min(1.0)
}

/// Диапазон кадров, внутри которого значение переходит от одного конца к другому.
/// `from` и `to` — номера ключевых кадров сцены, `from < to`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Span {
    pub from: usize,
    pub to: usize,
    pub easing: Easing,
    pub strength: f32,
    /// Для `SHAKE_*` — число колебаний, для `CARTWHEEL_*` — число оборотов.
    pub frequency: f32,
}

impl Span {
    pub fn new(from: usize, to: usize) -> Span {
        Span {
            from,
            to,
            easing: Easing::No,
            strength: DEFAULT_STRENGTH,
            frequency: DEFAULT_SHAKE_FREQUENCY,
        }
    }

    pub fn with_easing(mut self, easing: Easing, strength: f32) -> Span {
        self.easing = easing;
        self.strength = strength;
        self
    }

    pub fn with_frequency(mut self, frequency: f32) -> Span {
        self.frequency = frequency;
        self
    }

    /// Длина диапазона в кадрах (не меньше 1).
    pub fn length(&self) -> usize {
        self.to.saturating_sub(self.from).max(1)
    }

    /// Покрывает ли диапазон промежуток `from..=to`.
    pub fn contains_span(&self, from: usize, to: usize) -> bool {
        self.from <= from && to <= self.to
    }

    /// Покрывает ли диапазон кадр `frame`.
    pub fn contains(&self, frame: usize) -> bool {
        self.from <= frame && frame <= self.to
    }

    /// Локальный прогресс 0..1 внутри диапазона; `key_index` — предыдущий ключевой кадр,
    /// `t` — доля пути до следующего (шаг интерполяции).
    pub fn local_t(&self, key_index: usize, t: f32) -> f32 {
        let pos = key_index as f32 + clamp01(t);
        clamp01((pos - self.from as f32) / self.length() as f32)
    }
}

/// Авто-твин конкретного юнита.
#[derive(Debug, Clone, PartialEq)]
pub struct AutoTweenRange {
    pub unit: String,
    pub span: Span,
}

impl AutoTweenRange {
    pub fn new(unit: &str, span: Span) -> AutoTweenRange {
        AutoTweenRange { unit: unit.to_string(), span }
    }
}

/// Набор диапазонов сцены: по юнитам, для камеры и для фона.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TweenManager {
    units: BTreeMap<String, Vec<AutoTweenRange>>,
    camera: Vec<Span>,
    background: Vec<Span>,
}

fn insert_span(list: &mut Vec<Span>, span: Span, what: &str) -> Result<(), String> {
    if span.to <= span.from {
        return Err(format!("{what}: конец диапазона {} должен быть больше начала {}", span.to, span.from));
    }
    if let Some(other) = list.iter().find(|s| s.from < span.to && span.from < s.to) {
        return Err(format!(
            "{what}: диапазон {}..{} пересекается с {}..{}",
            span.from, span.to, other.from, other.to
        ));
    }
    list.push(span);
    list.sort_by_key(|s| s.from);
    Ok(())
}

fn find_span<'a>(list: &'a [Span], from: usize, to: usize) -> Option<&'a Span> {
    list.iter().find(|s| s.contains_span(from, to))
}

impl TweenManager {
    pub fn new() -> TweenManager {
        TweenManager::default()
    }

    pub fn is_empty(&self) -> bool {
        self.units.is_empty() && self.camera.is_empty() && self.background.is_empty()
    }

    pub fn clear(&mut self) {
        self.units.clear();
        self.camera.clear();
        self.background.clear();
    }

    /// Регистрирует авто-твин юнита. Пересекающиеся диапазоны — ошибка (как в оригинале).
    pub fn register_unit(&mut self, range: AutoTweenRange) -> Result<(), String> {
        let what = format!("юнит «{}»", range.unit);
        let span = range.span;
        if span.to <= span.from {
            return Err(format!("{what}: конец диапазона {} должен быть больше начала {}", span.to, span.from));
        }
        if let Some(existing) = self.units.get(&range.unit) {
            if let Some(other) = existing.iter().find(|r| r.span.from < span.to && span.from < r.span.to) {
                return Err(format!(
                    "{what}: диапазон {}..{} пересекается с {}..{}",
                    span.from, span.to, other.span.from, other.span.to
                ));
            }
        }
        let list = self.units.entry(range.unit.clone()).or_default();
        list.push(AutoTweenRange { unit: range.unit, span });
        list.sort_by_key(|r| r.span.from);
        Ok(())
    }

    pub fn register_camera(&mut self, span: Span) -> Result<(), String> {
        insert_span(&mut self.camera, span, "камера")
    }

    pub fn register_background(&mut self, span: Span) -> Result<(), String> {
        insert_span(&mut self.background, span, "фон")
    }

    /// Порт `findAutoTweenRangeForSpan`: диапазон юнита, покрывающий промежуток `from..=to`.
    pub fn find_range_for_span(&self, unit: &str, from: usize, to: usize) -> Option<&AutoTweenRange> {
        self.units.get(unit)?.iter().find(|r| r.span.contains_span(from, to))
    }

    /// Порт `findAutoTweenRange(name, frame)`: диапазон юнита, покрывающий кадр.
    pub fn find_range(&self, unit: &str, frame: usize) -> Option<&AutoTweenRange> {
        self.units.get(unit)?.iter().find(|r| r.span.contains(frame))
    }

    pub fn camera_span(&self, from: usize, to: usize) -> Option<&Span> {
        find_span(&self.camera, from, to)
    }

    pub fn background_span(&self, from: usize, to: usize) -> Option<&Span> {
        find_span(&self.background, from, to)
    }

    /// Имена юнитов, у которых есть авто-твины.
    pub fn units(&self) -> impl Iterator<Item = &String> {
        self.units.keys()
    }

    pub fn unit_ranges(&self, unit: &str) -> &[AutoTweenRange] {
        self.units.get(unit).map(|v| v.as_slice()).unwrap_or(&[])
    }

    pub fn camera_spans(&self) -> &[Span] {
        &self.camera
    }

    pub fn background_spans(&self) -> &[Span] {
        &self.background
    }

    /// Сколько всего диапазонов (юниты + камера + фон).
    pub fn len(&self) -> usize {
        self.units.values().map(|v| v.len()).sum::<usize>() + self.camera.len() + self.background.len()
    }
}

/// Порт `UnitStateInterpolator.inbetween`: промежуточное состояние юнита между
/// кадрами `key_index` и `key_index + 1` с учётом авто-твина.
///
/// Если диапазона нет, состояние считается обычным `nlerp` с шагом `t`.
pub fn unit_inbetween(
    tweens: &TweenManager,
    unit: &str,
    key_index: usize,
    a: &UnitState,
    b: &UnitState,
    t: f32,
) -> Result<UnitState, String> {
    let Some(range) = tweens.find_range_for_span(unit, key_index, key_index + 1) else {
        return inbetween_states_at(a, b, clamp01(t));
    };
    let span = range.span;
    let local = span.local_t(key_index, t);
    let eased = sample(span.easing, local, span.strength);
    let mut state = inbetween_states_at(a, b, eased)?;
    // Тряска и «колесо» включаются только в диапазоне со своей кривой и берут
    // не сглаженный прогресс, а линейный — как в оригинале.
    apply_unit_shake(&mut state, a, b, span.easing, span.strength, span.frequency, local);
    apply_unit_cartwheel(&mut state, span.easing, span.strength, span.frequency, local);
    Ok(state)
}

/// Кривая камеры или фона для промежутка `from..=to`: `(кривая, сила, частота, локальный прогресс)`.
pub fn span_curve(span: Option<&Span>, key_index: usize, t: f32) -> (Easing, f32, f32, f32) {
    match span {
        Some(s) => (s.easing, s.strength, s.frequency, s.local_t(key_index, t)),
        None => (Easing::No, DEFAULT_STRENGTH, DEFAULT_SHAKE_FREQUENCY, clamp01(t)),
    }
}

/// Диагностика для дев-лога: сколько диапазонов и по каким юнитам.
pub fn describe(tweens: &TweenManager) -> String {
    if tweens.is_empty() {
        return "авто-твинов нет".to_string();
    }
    let mut parts: Vec<String> = Vec::new();
    for (unit, ranges) in tweens.units.iter() {
        for r in ranges {
            parts.push(format!("{unit} {}..{} {:?}", r.span.from, r.span.to, r.span.easing));
        }
    }
    for s in &tweens.camera {
        parts.push(format!("камера {}..{} {:?}", s.from, s.to, s.easing));
    }
    for s in &tweens.background {
        parts.push(format!("фон {}..{} {:?}", s.from, s.to, s.easing));
    }
    let text = parts.join("; ");
    dc_log::info(SRC, format!("авто-твины: {text}"));
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{StatePoint, UnitState};

    fn unit_state(x: f32) -> UnitState {
        UnitState {
            points: vec![
                StatePoint { id: 1, x, y: 0.0, parent: None, is_base: true, attachable: None, attached: None },
                StatePoint { id: 2, x: x + 10.0, y: 0.0, parent: Some(1), is_base: false, attachable: None, attached: None },
            ],
            scale: 1.0,
            alpha: 1.0,
            flipped: false,
            arrange: 1,
            assets_state: 0,
        }
    }

    #[test]
    fn span_local_progress_follows_frames() {
        let span = Span::new(2, 6);
        assert_eq!(span.length(), 4);
        assert_eq!(span.local_t(2, 0.0), 0.0);
        assert_eq!(span.local_t(5, 1.0), 1.0);
        assert!((span.local_t(4, 0.0) - 0.5).abs() < 1e-6);
        assert!(span.contains_span(3, 4));
        assert!(!span.contains_span(1, 2));
    }

    #[test]
    fn overlapping_unit_ranges_are_rejected() {
        let mut t = TweenManager::new();
        t.register_unit(AutoTweenRange::new("a", Span::new(0, 4))).unwrap();
        assert!(t.register_unit(AutoTweenRange::new("a", Span::new(2, 6))).is_err());
        // соседний диапазон вплотную — можно
        t.register_unit(AutoTweenRange::new("a", Span::new(4, 8))).unwrap();
        // другой юнит независим
        t.register_unit(AutoTweenRange::new("b", Span::new(0, 8))).unwrap();
        assert_eq!(t.len(), 3);
        assert!(t.register_unit(AutoTweenRange::new("c", Span::new(3, 3))).is_err());
    }

    #[test]
    fn without_a_range_the_state_is_plain_nlerp() {
        let tweens = TweenManager::new();
        let a = unit_state(0.0);
        let b = unit_state(100.0);
        let mid = unit_inbetween(&tweens, "a", 0, &a, &b, 0.5).unwrap();
        assert!((mid.points[0].x - 50.0).abs() < 1e-3);
    }

    #[test]
    fn easing_inside_a_range_slows_the_start() {
        let mut tweens = TweenManager::new();
        tweens
            .register_unit(AutoTweenRange::new(
                "a",
                Span::new(0, 4).with_easing(Easing::InQuint, 1.0),
            ))
            .unwrap();
        let a = unit_state(0.0);
        let b = unit_state(100.0);
        let early = unit_inbetween(&tweens, "a", 0, &a, &b, 0.25).unwrap();
        // InQuint при t = 0.25 даёт 0.25^5 ≈ 0.00098
        assert!(early.points[0].x < 1.0, "{:?}", early.points[0].x);
        let late = unit_inbetween(&tweens, "a", 3, &a, &b, 1.0).unwrap();
        assert!((late.points[0].x - 100.0).abs() < 1e-3);
    }

    #[test]
    fn range_does_not_affect_spans_outside_it() {
        let mut tweens = TweenManager::new();
        tweens
            .register_unit(AutoTweenRange::new(
                "a",
                Span::new(2, 4).with_easing(Easing::InQuint, 1.0),
            ))
            .unwrap();
        let a = unit_state(0.0);
        let b = unit_state(100.0);
        // промежуток 0..1 вне диапазона: обычная линейная интерполяция
        let before = unit_inbetween(&tweens, "a", 0, &a, &b, 0.5).unwrap();
        assert!((before.points[0].x - 50.0).abs() < 1e-3, "{:?}", before.points[0].x);
        // промежуток 2..3 уже внутри: кривая тормозит начало
        let inside = unit_inbetween(&tweens, "a", 2, &a, &b, 0.5).unwrap();
        assert!(inside.points[0].x < 1.0, "{:?}", inside.points[0].x);
    }

    #[test]
    fn shake_shifts_the_unit_only_along_its_axis() {
        let mut tweens = TweenManager::new();
        tweens
            .register_unit(AutoTweenRange::new(
                "a",
                Span::new(0, 2).with_easing(Easing::ShakeX, 1.0).with_frequency(12.0),
            ))
            .unwrap();
        let a = unit_state(0.0);
        let b = unit_state(100.0);
        // локальный прогресс 0.0625, при частоте 12 синус равен -1,
        // амплитуда max(3, 100 * 0.15) = 15, сдвиг -15
        let mid = unit_inbetween(&tweens, "a", 0, &a, &b, 0.125).unwrap();
        assert!(mid.points[0].y.abs() < 1e-3);
        assert!((mid.points[0].x - (6.25 - 15.0)).abs() < 1e-2, "{:?}", mid.points[0].x);
    }

    #[test]
    fn cartwheel_turns_the_unit_around_its_base() {
        let mut tweens = TweenManager::new();
        tweens
            .register_unit(AutoTweenRange::new(
                "a",
                Span::new(0, 2).with_easing(Easing::CartwheelCw, 1.0).with_frequency(3.0),
            ))
            .unwrap();
        let a = unit_state(0.0);
        let b = unit_state(0.0);
        let end = unit_inbetween(&tweens, "a", 1, &a, &b, 1.0).unwrap();
        // база на месте, кость сделала 3 оборота и вернулась в исходное положение
        assert!((end.points[0].x).abs() < 1e-3);
        assert!((end.points[1].x - 10.0).abs() < 1e-2, "{:?}", end.points[1].x);
        let half = unit_inbetween(&tweens, "a", 0, &a, &b, 0.5).unwrap();
        // полтора оборота — кость смотрит в другую сторону
        assert!(half.points[1].x < -9.0, "{:?}", half.points[1].x);
    }

    #[test]
    fn camera_and_background_spans_are_kept_separately() {
        let mut t = TweenManager::new();
        t.register_camera(Span::new(0, 2).with_easing(Easing::BounceOut, 1.0)).unwrap();
        t.register_background(Span::new(1, 3)).unwrap();
        assert!(t.camera_span(0, 1).is_some());
        assert!(t.background_span(0, 1).is_none());
        assert!(t.background_span(1, 2).is_some());
        let (easing, strength, freq, local) = span_curve(t.camera_span(0, 1), 1, 0.5);
        assert_eq!(easing, Easing::BounceOut);
        assert!((local - 0.75).abs() < 1e-6, "{local} {strength} {freq}");
    }
}
