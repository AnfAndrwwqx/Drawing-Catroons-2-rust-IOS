//! Из ключевых кадров сцены получает все кадры воспроизведения.
//!
//! Между каждыми двумя соседними кадрами сцены вставляется `interframes` промежуточных
//! (шаг `(i + 1) / (interframes + 1)`), как в `NlerpInterpolator.interpolate`. Юниты, которых нет
//! в одном из двух кадров, в промежуточных не показываются. Камера и фон меняются линейно
//! (фон — только если у обоих кадров одинаковое название фона).
//!
//! Пока не учтено: прикреплённые юниты (slaves) двигаются независимо, а не вслед за хозяином;
//! диапазоны авто-твинов из `unit_tweens_v1.txt`; переменная скорость кадров.

use crate::camera::{tween, PictureMove, DEFAULT_SHAKE_FREQUENCY};
use crate::easing::{Easing, DEFAULT_STRENGTH};
use crate::nlerp::inbetween_states_at;
use crate::state::UnitState;
use dc_formats::ats::{Frame, Scene};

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

fn inbetween(index: usize, key_index: usize, a: &PlayFrame, b: &PlayFrame, t: f32, held: &mut Vec<String>) -> PlayFrame {
    let mut units = Vec::with_capacity(a.units.len());
    for ua in &a.units {
        let Some(ub) = b.units.iter().find(|u| u.name == ua.name) else {
            continue;
        };
        match inbetween_states_at(&ua.state, &ub.state, t) {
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
        tween(&a.background, &b.background, Easing::No, DEFAULT_STRENGTH, DEFAULT_SHAKE_FREQUENCY, t)
    } else {
        a.background
    };
    PlayFrame {
        index,
        key_index,
        is_key: false,
        units,
        camera: tween(&a.camera, &b.camera, Easing::No, DEFAULT_STRENGTH, DEFAULT_SHAKE_FREQUENCY, t),
        background,
        bg_name: a.bg_name.clone(),
    }
}

pub fn build_timeline(scene: &Scene) -> Result<Timeline, String> {
    let n = scene.interframes.max(0) as usize;
    let mut keys = Vec::with_capacity(scene.frames.len());
    for (i, f) in scene.frames.iter().enumerate() {
        keys.push(key_frame(0, i, f)?);
    }
    let mut frames: Vec<PlayFrame> = Vec::with_capacity(playback_length(keys.len(), n));
    let mut held = Vec::new();
    for k in 0..keys.len() {
        if k > 0 {
            for i in 0..n {
                let t = (i as f32 + 1.0) / (n as f32 + 1.0);
                let idx = frames.len();
                frames.push(inbetween(idx, k - 1, &keys[k - 1], &keys[k], t, &mut held));
            }
        }
        let mut kf = keys[k].clone();
        kf.index = frames.len();
        frames.push(kf);
    }
    dc_log::info(
        SRC,
        format!(
            "Таймлайн: ключевых кадров {}, промежуточных на шаг {n}, всего кадров {}",
            keys.len(),
            frames.len()
        ),
    );
    Ok(Timeline {
        width: scene.width as f32,
        height: scene.height as f32,
        interframes: n,
        frames,
        held_units: held,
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
    fn zero_interframes_means_only_keyframes() {
        let s = scene(vec![frame(0, vec![unit("a", 0.0)], None), frame(1, vec![unit("a", 10.0)], None)], 0);
        assert_eq!(build_timeline(&s).unwrap().len(), 2);
        assert!(build_timeline(&scene(vec![], 24)).unwrap().is_empty());
    }
}
