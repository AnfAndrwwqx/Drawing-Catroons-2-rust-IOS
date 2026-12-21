//! Из ключевых кадров сцены получает все кадры воспроизведения.
//!
//! Между каждыми двумя соседними кадрами сцены вставляется `interframes` промежуточных
//! (шаг `(i + 1) / (interframes + 1)`), как в `NlerpInterpolator.interpolate`. Юниты, которых нет
//! в одном из двух кадров, в промежуточных не показываются. Камера и фон меняются линейно
//! (фон — только если у обоих кадров одинаковое название фона).
//!
//! Авто-твины (`unit_tweens_v1.txt`, `camera_tweens_v1.txt`, `background_tweens_v1.txt`)
//! учитываются, если их передать в `LazyTimeline::with_tweens`: внутри диапазона переход
//! идёт по своей кривой, включая тряску и «колесо».
//!
//! Пока не учтено: прикреплённые юниты (slaves) двигаются независимо, а не вслед за хозяином;
//! переменная скорость кадров.

use crate::camera::{tween, PictureMove};
use crate::state::UnitState;
use crate::tween::{span_curve, unit_inbetween, TweenManager};
use dc_formats::ats::{Frame, Scene};
use std::cell::RefCell;

const SRC: &str = "engine";

#[derive(Debug, Clone, PartialEq)]
pub struct PlayUnit {
    /// Имя юнита в сцене, например `vk.gr2:knight` или с номером копии.
    pub name: String,
    pub kind: Option<String>,
    pub meta: Option<String>,
    pub state: UnitState,
}

#[derive(Debug, Clone)]
pub struct PlayFrame {
    /// Номер кадра в воспроизведении (с нуля).
    pub index: usize,
    /// Номер ключевого кадра сцены: для ключевого — он сам, для промежуточного — предыдущий.
    pub key_index: usize,
    pub is_key: bool,
    pub units: Vec<PlayUnit>,
    pub camera: PictureMove,
    pub background: PictureMove,
    pub bg_name: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Timeline {
    pub width: f32,
    pub height: f32,
    pub interframes: usize,
    pub frames: Vec<PlayFrame>,
    /// Юниты, которые не удалось интерполировать (разные скелеты): в таких кадрах они стоят на месте.
    pub held_units: Vec<String>,
}

impl Timeline {
    pub fn len(&self) -> usize {
        self.frames.len()
    }
    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }
}

/// Сколько кадров воспроизведения получится из `keys` ключевых кадров.
pub fn playback_length(keys: usize, interframes: usize) -> usize {
    if keys == 0 {
        0
    } else {
        1 + (keys - 1) * (interframes + 1)
    }
}

pub fn key_frame(index: usize, key_index: usize, f: &Frame) -> Result<PlayFrame, String> {
    let mut units = Vec::with_capacity(f.units.len());
    for u in &f.units {
        units.push(PlayUnit {
            name: u.name.clone(),
            kind: u.kind.clone(),
            meta: u.attrs.get("meta").cloned(),
            state: UnitState::from_unit(u).map_err(|e| format!("кадр {}: {e}", f.id))?,
        });
    }
    Ok(PlayFrame {
        index,
        key_index,
        is_key: true,
        units,
        camera: f.camera.map(PictureMove::from_array).unwrap_or_default(),
        background: f.bg.map(PictureMove::from_array).unwrap_or_default(),
        bg_name: f.bg_name.clone(),
    })
}

fn inbetween(
    index: usize,
    key_index: usize,
    a: &PlayFrame,
    b: &PlayFrame,
    t: f32,
    held: &mut Vec<String>,
    tweens: &TweenManager,
) -> PlayFrame {
    let mut units = Vec::with_capacity(a.units.len());
    for ua in &a.units {
        let Some(ub) = b.units.iter().find(|u| u.name == ua.name) else {
            continue;
        };
        match unit_inbetween(tweens, &ua.name, key_index, &ua.state, &ub.state, t) {
            Ok(state) => units.push(PlayUnit { state, ..ua.clone() }),
            Err(e) => {
                if !held.contains(&ua.name) {
                    dc_log::warn(SRC, format!("юнит «{}» не интерполируется, остаётся на месте: {e}", ua.name));
                    held.push(ua.name.clone());
                }
                units.push(ua.clone());
            }
        }
    }
    let background = if a.bg_name == b.bg_name {
        let (easing, strength, frequency, local) =
            span_curve(tweens.background_span(key_index, key_index + 1), key_index, t);
        tween(&a.background, &b.background, easing, strength, frequency, local)
    } else {
        a.background
    };
    let (cam_easing, cam_strength, cam_frequency, cam_t) =
        span_curve(tweens.camera_span(key_index, key_index + 1), key_index, t);
    PlayFrame {
        index,
        key_index,
        is_key: false,
        units,
        camera: tween(&a.camera, &b.camera, cam_easing, cam_strength, cam_frequency, cam_t),
        background,
        bg_name: a.bg_name.clone(),
    }
}

/// Таймлайн, который считает промежуточные кадры по требованию.
/// Хранятся только ключевые кадры; кадр воспроизведения `i` собирается из двух соседних ключевых.
/// Для сцены на сотни ключевых кадров это в тысячи раз меньше памяти, чем `Timeline`.
pub struct LazyTimeline {
    pub width: f32,
    pub height: f32,
    pub interframes: usize,
    keys: Vec<PlayFrame>,
    held: RefCell<Vec<String>>,
    /// Авто-твины сцены; пустой набор — обычная линейная интерполяция.
    pub tweens: TweenManager,
}

impl LazyTimeline {
    pub fn new(scene: &Scene) -> Result<LazyTimeline, String> {
        let n = scene.interframes.max(0) as usize;
        let mut keys = Vec::with_capacity(scene.frames.len());
        for (i, f) in scene.frames.iter().enumerate() {
            let mut kf = key_frame(0, i, f)?;
            kf.index = i * (n + 1);
            keys.push(kf);
        }
        dc_log::info(
            SRC,
            format!("Таймлайн: ключевых кадров {}, промежуточных на шаг {n}, всего кадров {}", keys.len(), playback_length(keys.len(), n)),
        );
        Ok(LazyTimeline {
            width: scene.width as f32,
            height: scene.height as f32,
            interframes: n,
            keys,
            held: RefCell::new(Vec::new()),
            tweens: TweenManager::new(),
        })
    }

    /// Тот же таймлайн, но с авто-твинами сцены (кривые, тряска, «колесо»).
    pub fn with_tweens(scene: &Scene, tweens: TweenManager) -> Result<LazyTimeline, String> {
        let mut lt = LazyTimeline::new(scene)?;
        crate::tween::describe(&tweens);
        lt.tweens = tweens;
        Ok(lt)
    }

    pub fn len(&self) -> usize {
        playback_length(self.keys.len(), self.interframes)
    }

    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    /// Номер ключевого кадра, к которому относится кадр воспроизведения `i`.
    pub fn key_index(&self, i: usize) -> usize {
        i / (self.interframes + 1)
    }

    /// Кадр воспроизведения `i` (ключевой или промежуточный).
    pub fn frame(&self, i: usize) -> Option<PlayFrame> {
        if i >= self.len() {
            return None;
        }
        let step = self.interframes + 1;
        let (k, r) = (i / step, i % step);
        if r == 0 {
            let mut f = self.keys[k].clone();
            f.index = i;
            return Some(f);
        }
        let t = r as f32 / step as f32;
        Some(inbetween(
            i,
            k,
            &self.keys[k],
            &self.keys[k + 1],
            t,
            &mut self.held.borrow_mut(),
            &self.tweens,
        ))
    }

    /// Юниты, которые не удалось интерполировать (остаются на месте).
    pub fn held_units(&self) -> Vec<String> {
        self.held.borrow().clone()
    }
}

/// Все кадры воспроизведения сразу (удобно для тестов; для больших сцен используйте `LazyTimeline`)
/// с учётом авто-твинов сцены.
pub fn build_timeline_with_tweens(scene: &Scene, tweens: TweenManager) -> Result<Timeline, String> {
    let lt = LazyTimeline::with_tweens(scene, tweens)?;
    let frames: Vec<PlayFrame> = (0..lt.len()).filter_map(|i| lt.frame(i)).collect();
    Ok(Timeline {
        width: lt.width,
        height: lt.height,
        interframes: lt.interframes,
        frames,
        held_units: lt.held_units(),
    })
}

/// Все кадры воспроизведения сразу без авто-твинов.
pub fn build_timeline(scene: &Scene) -> Result<Timeline, String> {
    let lt = LazyTimeline::new(scene)?;
    let frames: Vec<PlayFrame> = (0..lt.len()).filter_map(|i| lt.frame(i)).collect();
    Ok(Timeline {
        width: lt.width,
        height: lt.height,
        interframes: lt.interframes,
        frames,
        held_units: lt.held_units(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use dc_formats::ats::{Frame as SFrame, Scene as SScene, Unit as SUnit};
    use dc_formats::ati::Point;
    use std::collections::BTreeMap;

    fn point(id: i64, x: f64, y: f64, parent: Option<i64>, base: bool) -> Point {
        let mut attrs = BTreeMap::new();
        if base {
            attrs.insert("base".to_string(), "true".to_string());
        }
        Point { id, x, y, parent, attrs }
    }

    fn unit(name: &str, dx: f64) -> SUnit {
        SUnit {
            name: name.into(),
            kind: None,
            flipped: false,
            arrange: 1,
            scale: 1.0,
            alpha: 1.0,
            state: Some(0),
            points: vec![
                point(1, dx, 0.0, None, true),
                point(2, dx + 10.0, 0.0, Some(1), false),
            ],
            attrs: BTreeMap::new(),
        }
    }

    fn frame(id: i64, units: Vec<SUnit>, camera: Option<[f64; 4]>) -> SFrame {
        SFrame { id, bg: None, camera, bg_name: None, units, attrs: BTreeMap::new() }
    }

    fn scene(frames: Vec<SFrame>, interframes: i64) -> SScene {
        SScene {
            version_code: 288,
            width: 480.0,
            height: 320.0,
            interframes,
            no_interpolation: None,
            no_interpolation_frames: None,
            frames,
            attrs: BTreeMap::new(),
        }
    }

    #[test]
    fn playback_length_formula() {
        assert_eq!(playback_length(0, 24), 0);
        assert_eq!(playback_length(1, 24), 1);
        assert_eq!(playback_length(2, 24), 26);
        assert_eq!(playback_length(3, 4), 11);
    }

    #[test]
    fn inbetweens_are_evenly_spaced() {
        let s = scene(vec![frame(0, vec![unit("a", 0.0)], None), frame(1, vec![unit("a", 100.0)], None)], 3);
        let t = build_timeline(&s).unwrap();
        assert_eq!(t.len(), 5);
        let xs: Vec<f32> = t.frames.iter().map(|f| f.units[0].state.points[0].x).collect();
        for (got, want) in xs.iter().zip([0.0, 25.0, 50.0, 75.0, 100.0]) {
            assert!((got - want).abs() < 1e-3, "{xs:?}");
        }
        assert!(t.frames[0].is_key && !t.frames[1].is_key && t.frames[4].is_key);
        assert_eq!(t.frames[2].key_index, 0);
        assert_eq!(t.frames[4].key_index, 1);
        assert!(t.frames.iter().enumerate().all(|(i, f)| f.index == i));
    }

    #[test]
    fn camera_moves_between_keyframes() {
        let s = scene(
            vec![
                frame(0, vec![unit("a", 0.0)], Some([1.0, 0.0, 0.0, 0.0])),
                frame(1, vec![unit("a", 0.0)], Some([2.0, 0.0, 40.0, 0.0])),
            ],
            1,
        );
        let t = build_timeline(&s).unwrap();
        assert_eq!(t.frames[1].camera, PictureMove { scale: 1.5, rotate: 0.0, tx: 20.0, ty: 0.0 });
    }

    #[test]
    fn units_present_in_only_one_frame_skip_the_inbetweens() {
        let s = scene(
            vec![frame(0, vec![unit("a", 0.0), unit("b", 0.0)], None), frame(1, vec![unit("a", 10.0)], None)],
            2,
        );
        let t = build_timeline(&s).unwrap();
        assert_eq!(t.frames[0].units.len(), 2);
        assert_eq!(t.frames[1].units.len(), 1);
        assert_eq!(t.frames[2].units.len(), 1);
        assert_eq!(t.frames[3].units.len(), 1);
    }

    #[test]
    fn different_skeletons_hold_the_unit_in_place() {
        let mut b = unit("a", 50.0);
        b.points[1].id = 7;
        b.points[1].parent = Some(1);
        let s = scene(vec![frame(0, vec![unit("a", 0.0)], None), frame(1, vec![b], None)], 1);
        let t = build_timeline(&s).unwrap();
        assert_eq!(t.held_units, vec!["a".to_string()]);
        assert_eq!(t.frames[1].units[0].state.points[0].x, 0.0);
    }

    #[test]
    fn lazy_timeline_gives_the_same_frames_as_the_eager_one() {
        let s = scene(
            vec![
                frame(0, vec![unit("a", 0.0)], Some([1.0, 0.0, 0.0, 0.0])),
                frame(1, vec![unit("a", 100.0)], Some([2.0, 0.0, 40.0, 0.0])),
                frame(2, vec![unit("a", 50.0)], None),
            ],
            4,
        );
        let eager = build_timeline(&s).unwrap();
        let lazy = LazyTimeline::new(&s).unwrap();
        assert_eq!(lazy.len(), eager.len());
        for i in 0..lazy.len() {
            let (a, b) = (&eager.frames[i], lazy.frame(i).unwrap());
            assert_eq!((a.index, a.key_index, a.is_key), (b.index, b.key_index, b.is_key), "кадр {i}");
            assert_eq!(a.units, b.units, "кадр {i}");
            assert_eq!(a.camera, b.camera, "кадр {i}");
            assert_eq!(lazy.key_index(i), a.key_index);
        }
        assert!(lazy.frame(lazy.len()).is_none());
    }

    #[test]
    fn zero_interframes_means_only_keyframes() {
        let s = scene(vec![frame(0, vec![unit("a", 0.0)], None), frame(1, vec![unit("a", 10.0)], None)], 0);
        assert_eq!(build_timeline(&s).unwrap().len(), 2);
        assert!(build_timeline(&scene(vec![], 24)).unwrap().is_empty());
    }
}
