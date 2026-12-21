//! Камера и фон. Порт `core.PictureMove` и `CameraMoveInterpolator`.
//! В сцене хранится строкой «масштаб поворот dx dy», например `1.0 0.0 0.0 0.0`.

use crate::easing::{sample, Easing};
use crate::state::UnitState;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PictureMove {
    pub scale: f32,
    /// Градусы.
    pub rotate: f32,
    pub tx: f32,
    pub ty: f32,
}

impl Default for PictureMove {
    fn default() -> Self {
        PictureMove { scale: 1.0, rotate: 0.0, tx: 0.0, ty: 0.0 }
    }
}

impl PictureMove {
    pub fn from_array(v: [f64; 4]) -> Self {
        PictureMove { scale: v[0] as f32, rotate: v[1] as f32, tx: v[2] as f32, ty: v[3] as f32 }
    }

    pub fn parse(s: &str) -> Option<Self> {
        let v: Vec<f32> = s.split_whitespace().map(|t| t.parse().ok()).collect::<Option<_>>()?;
        if v.len() == 4 {
            Some(PictureMove { scale: v[0], rotate: v[1], tx: v[2], ty: v[3] })
        } else {
            None
        }
    }

    pub fn serialize(&self) -> String {
        format!("{:?} {:?} {:?} {:?}", self.scale, self.rotate, self.tx, self.ty)
    }

    /// Камера стоит «по умолчанию» (оригинал сравнивает с допуском 0.01).
    pub fn is_zero(&self) -> bool {
        (self.scale - 1.0).abs() < 0.01 && self.tx.abs() < 0.01 && self.ty.abs() < 0.01 && self.rotate.abs() < 0.01
    }
}

pub const DEFAULT_SHAKE_FREQUENCY: f32 = 6.0;
pub const DEFAULT_CARTWHEEL_TURNS: f32 = 3.0;
const MIN_CARTWHEEL_TURNS: f32 = 1.0;
const MAX_CARTWHEEL_TURNS: f32 = 3.0;
const SHAKE_AMPLITUDE_SCALE: f64 = 1.0;
const SHAKE_BASE_AMPLITUDE: f32 = 3.0;
const SHAKE_DYNAMIC_FACTOR: f32 = 0.15;

pub fn clamp_cartwheel_turns(f: f32) -> f32 {
    f.max(MIN_CARTWHEEL_TURNS).min(MAX_CARTWHEEL_TURNS)
}

/// Смещение тряски: `distance` — расстояние между началом и концом, `strength` 0..1,
/// `frequency` — число колебаний, `t` 0..1.
pub fn compute_shake_offset(distance: f32, strength: f32, frequency: f32, t: f32) -> f32 {
    ((frequency as f64 * std::f64::consts::TAU * t as f64).sin()
        * (SHAKE_BASE_AMPLITUDE.max(distance * SHAKE_DYNAMIC_FACTOR)) as f64
        * strength.max(0.0).min(1.0) as f64
        * SHAKE_AMPLITUDE_SCALE) as f32
}

/// Плавный прогресс вращения «колеса».
pub fn cartwheel_spin_progress(t: f32, strength: f32) -> f32 {
    t + ((t * t * (3.0 - 2.0 * t)) - t) * strength.max(0.0).min(1.0)
}

/// Порт `CameraMoveInterpolator.applyUnitShake`: сдвигает юнит вдоль оси тряски.
/// Работает только для `SHAKE_X`/`SHAKE_Y`; амплитуда зависит от того, как далеко
/// уехал юнит между кадрами, и от силы кривой.
pub fn apply_unit_shake(
    state: &mut UnitState,
    a: &UnitState,
    b: &UnitState,
    easing: Easing,
    strength: f32,
    frequency: f32,
    t: f32,
) {
    let axis_x = match easing {
        Easing::ShakeX => true,
        Easing::ShakeY => false,
        _ => return,
    };
    let (Some(pa), Some(pb)) = (a.base(), b.base()) else {
        return;
    };
    let delta = if axis_x { (pa.x - pb.x).abs() } else { (pa.y - pb.y).abs() };
    let off = compute_shake_offset(delta, strength, frequency, t);
    if axis_x {
        state.shift(off, 0.0);
    } else {
        state.shift(0.0, off);
    }
}

/// Порт `CameraMoveInterpolator.applyUnitCartwheel`: проворачивает юнит вокруг
/// его базовой точки на `±360° * обороты * прогресс`.
pub fn apply_unit_cartwheel(state: &mut UnitState, easing: Easing, strength: f32, turns: f32, t: f32) {
    let dir = match easing {
        Easing::CartwheelCw => 1.0,
        Easing::CartwheelCcw => -1.0,
        _ => return,
    };
    let (bx, by) = match state.base() {
        Some(p) => (p.x, p.y),
        None => return,
    };
    let spin = cartwheel_spin_progress(t, strength);
    let angle = dir * 360.0 * clamp_cartwheel_turns(turns) * spin;
    state.rotate_around(bx, by, angle);
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Промежуточное положение камеры или фона между `a` и `b`; `t` от 0 до 1.
pub fn tween(a: &PictureMove, b: &PictureMove, easing: Easing, strength: f32, frequency: f32, t: f32) -> PictureMove {
    match easing {
        Easing::ShakeX | Easing::ShakeY => {
            let x = matches!(easing, Easing::ShakeX);
            let tx = lerp(a.tx, b.tx, t);
            let ty = lerp(a.ty, b.ty, t);
            let dist = if x { (b.tx - a.tx).abs() } else { (b.ty - a.ty).abs() };
            let off = compute_shake_offset(dist, strength, frequency, t);
            PictureMove {
                scale: lerp(a.scale, b.scale, t),
                rotate: lerp(a.rotate, b.rotate, t),
                tx: if x { tx + off } else { tx },
                ty: if x { ty } else { ty + off },
            }
        }
        Easing::CartwheelCw | Easing::CartwheelCcw => {
            let dir = if matches!(easing, Easing::CartwheelCw) { 1.0 } else { -1.0 };
            let turns = clamp_cartwheel_turns(frequency);
            let spin = cartwheel_spin_progress(t, strength);
            PictureMove {
                scale: lerp(a.scale, b.scale, t),
                rotate: a.rotate + (b.rotate - a.rotate) * t + dir * 360.0 * turns * spin,
                tx: lerp(a.tx, b.tx, t),
                ty: lerp(a.ty, b.ty, t),
            }
        }
        _ => {
            let s = sample(easing, t, strength);
            PictureMove {
                scale: lerp(a.scale, b.scale, s),
                rotate: lerp(a.rotate, b.rotate, s),
                tx: lerp(a.tx, b.tx, s),
                ty: lerp(a.ty, b.ty, s),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_serialize() {
        let p = PictureMove::parse("2.0 10.0 -5.0 0.5").unwrap();
        assert_eq!((p.scale, p.rotate, p.tx, p.ty), (2.0, 10.0, -5.0, 0.5));
        assert_eq!(PictureMove::parse(&p.serialize()), Some(p));
        assert!(PictureMove::parse("1 2 3").is_none());
        assert!(PictureMove::default().is_zero());
    }

    #[test]
    fn linear_tween_is_midpoint_at_half() {
        let a = PictureMove::default();
        let b = PictureMove { scale: 3.0, rotate: 90.0, tx: 10.0, ty: -20.0 };
        let m = tween(&a, &b, Easing::No, 0.5, 6.0, 0.5);
        assert_eq!((m.scale, m.rotate, m.tx, m.ty), (2.0, 45.0, 5.0, -10.0));
        assert_eq!(tween(&a, &b, Easing::No, 0.5, 6.0, 0.0), a);
        assert_eq!(tween(&a, &b, Easing::No, 0.5, 6.0, 1.0), b);
    }

    #[test]
    fn cartwheel_adds_full_turns_at_the_end() {
        let a = PictureMove::default();
        let b = PictureMove::default();
        let m = tween(&a, &b, Easing::CartwheelCw, 0.5, 3.0, 1.0);
        assert!((m.rotate - 1080.0).abs() < 1e-3);
        let m = tween(&a, &b, Easing::CartwheelCcw, 0.5, 3.0, 1.0);
        assert!((m.rotate + 1080.0).abs() < 1e-3);
    }

    #[test]
    fn shake_moves_only_along_its_axis_and_ends_in_place() {
        let a = PictureMove::default();
        let b = PictureMove { tx: 100.0, ..Default::default() };
        // при t = 1/8 и частоте 6 синус равен -1; расстояние берётся по оси тряски (Y): 0,
        // поэтому амплитуда минимальная: -max(3, 0 * 0.15) * 1 = -3
        let m = tween(&a, &b, Easing::ShakeY, 1.0, 6.0, 0.125);
        assert_eq!(m.tx, 12.5);
        assert!((m.ty + 3.0).abs() < 1e-3, "{}", m.ty);
        let end = tween(&a, &b, Easing::ShakeY, 1.0, 6.0, 1.0);
        assert!(end.ty.abs() < 1e-3);
    }
}
