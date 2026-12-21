//! Кривые плавности. Порт `generator.interpolator.Easing` (вычисления в f32, как в оригинале).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Easing {
    No,
    BounceOut,
    BounceIn,
    InOutExpo,
    InOutBack,
    InQuint,
    OutQuint,
    ShakeX,
    ShakeY,
    CartwheelCw,
    CartwheelCcw,
}

pub const DEFAULT_STRENGTH: f32 = 0.5;

impl Easing {
    /// Имя как в файлах сцены (`BOUNCE_OUT`, `SHAKE_X`...).
    pub fn from_name(name: &str) -> Option<Easing> {
        Some(match name {
            "NO" => Easing::No,
            "BOUNCE_OUT" => Easing::BounceOut,
            "BOUNCE_IN" => Easing::BounceIn,
            "IN_OUT_EXPO" => Easing::InOutExpo,
            "IN_OUT_BACK" => Easing::InOutBack,
            "IN_QUINT" => Easing::InQuint,
            "OUT_QUINT" => Easing::OutQuint,
            "SHAKE_X" => Easing::ShakeX,
            "SHAKE_Y" => Easing::ShakeY,
            "CARTWHEEL_CW" => Easing::CartwheelCw,
            "CARTWHEEL_CCW" => Easing::CartwheelCcw,
            _ => return None,
        })
    }

    /// Имя кривой как в файлах сцены (`BOUNCE_OUT`, `SHAKE_X`…).
    pub fn name(self) -> &'static str {
        match self {
            Easing::No => "NO",
            Easing::BounceOut => "BOUNCE_OUT",
            Easing::BounceIn => "BOUNCE_IN",
            Easing::InOutExpo => "IN_OUT_EXPO",
            Easing::InOutBack => "IN_OUT_BACK",
            Easing::InQuint => "IN_QUINT",
            Easing::OutQuint => "OUT_QUINT",
            Easing::ShakeX => "SHAKE_X",
            Easing::ShakeY => "SHAKE_Y",
            Easing::CartwheelCw => "CARTWHEEL_CW",
            Easing::CartwheelCcw => "CARTWHEEL_CCW",
        }
    }

    /// Все кривые в том же порядке, что и в оригинале.
    pub const ALL: [Easing; 11] = [
        Easing::No,
        Easing::BounceOut,
        Easing::BounceIn,
        Easing::InOutExpo,
        Easing::InOutBack,
        Easing::InQuint,
        Easing::OutQuint,
        Easing::ShakeX,
        Easing::ShakeY,
        Easing::CartwheelCw,
        Easing::CartwheelCcw,
    ];

    pub fn is_shake(self) -> bool {
        matches!(self, Easing::ShakeX | Easing::ShakeY)
    }

    pub fn is_cartwheel(self) -> bool {
        matches!(self, Easing::CartwheelCw | Easing::CartwheelCcw)
    }
}

fn clamp01(f: f32) -> f32 {
    f.max(0.0).min(1.0)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn ease_out_bounce(f: f32) -> f32 {
    if f < 0.363_636_37 {
        7.5625 * f * f
    } else if f < 0.727_272_75 {
        let g = f - 0.545_454_56;
        7.5625 * g * g + 0.75
    } else if f < 0.909_090_94 {
        let g = f - 0.818_181_8;
        7.5625 * g * g + 0.9375
    } else {
        let g = f - 0.954_545_44;
        7.5625 * g * g + 0.984_375
    }
}

fn ease_in_bounce(f: f32) -> f32 {
    1.0 - ease_out_bounce(1.0 - f)
}

fn ease_in_out_back(f: f32, s: f32) -> f32 {
    let f3 = f * 2.0;
    let f4 = f3 - 2.0;
    let f5 = s * 1.525;
    if f3 < 1.0 {
        0.5 * f3 * f3 * ((1.0 + f5) * f3 - f5)
    } else {
        (f4 * f4 * ((1.0 + f5) * f4 + f5) + 2.0) * 0.5
    }
}

fn ease_in_out_expo(f: f32) -> f32 {
    if f == 0.0 || f == 1.0 {
        return f;
    }
    let f2 = f * 2.0;
    let f3 = f2 - 1.0;
    let v = if f2 < 1.0 {
        2.0f64.powf(f3 as f64 * 10.0) as f32
    } else {
        -(2.0f64.powf(f3 as f64 * -10.0) as f32) + 2.0
    };
    v * 0.5
}

fn ease_in_quint(f: f32) -> f32 {
    f * f * f * f * f
}

fn ease_out_quint(f: f32) -> f32 {
    let g = f - 1.0;
    g * g * g * g * g + 1.0
}

/// Прогресс анимации: `t` от 0 до 1 (вне диапазона обрезается), `strength` от 0 до 1 —
/// насколько кривая отличается от прямой линии.
pub fn sample(easing: Easing, t: f32, strength: f32) -> f32 {
    let t = clamp01(t);
    let s = clamp01(strength);
    match easing {
        Easing::No | Easing::ShakeX | Easing::ShakeY | Easing::CartwheelCw | Easing::CartwheelCcw => t,
        Easing::BounceOut => lerp(t, ease_out_bounce(t), s),
        Easing::BounceIn => lerp(t, ease_in_bounce(t), s),
        Easing::InOutExpo => lerp(t, ease_in_out_expo(t), s),
        Easing::InOutBack => lerp(t, ease_in_out_back(t, 1.70158), s),
        Easing::InQuint => lerp(t, ease_in_quint(t), s),
        Easing::OutQuint => lerp(t, ease_out_quint(t), s),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Easing; 11] = Easing::ALL;

    #[test]
    fn every_curve_starts_at_zero_and_ends_at_one() {
        for e in ALL {
            for s in [0.0, 0.5, 1.0] {
                assert!(sample(e, 0.0, s).abs() < 1e-5, "{e:?} start");
                assert!((sample(e, 1.0, s) - 1.0).abs() < 1e-5, "{e:?} end");
            }
        }
    }

    #[test]
    fn zero_strength_is_a_straight_line() {
        for e in ALL {
            for i in 0..=10 {
                let t = i as f32 / 10.0;
                assert!((sample(e, t, 0.0) - t).abs() < 1e-6, "{e:?} at {t}");
            }
        }
    }

    #[test]
    fn full_strength_quint_matches_formula() {
        assert!((sample(Easing::InQuint, 0.5, 1.0) - 0.03125).abs() < 1e-6);
        assert!((sample(Easing::OutQuint, 0.5, 1.0) - 0.96875).abs() < 1e-6);
    }

    #[test]
    fn bounce_out_overshoots_less_than_one_and_back_overshoots() {
        assert!(sample(Easing::BounceOut, 0.5, 1.0) <= 1.0);
        assert!(ALL.iter().all(|e| sample(*e, 0.3, 0.5).is_finite()));
        assert!(sample(Easing::InOutBack, 0.9, 1.0) > 1.0);
    }

    #[test]
    fn names_round_trip() {
        for e in Easing::ALL {
            assert_eq!(Easing::from_name(e.name()), Some(e), "{e:?}");
        }
    }

    #[test]
    fn names_from_files_are_understood() {
        assert_eq!(Easing::from_name("IN_OUT_EXPO"), Some(Easing::InOutExpo));
        assert_eq!(Easing::from_name("CARTWHEEL_CCW"), Some(Easing::CartwheelCcw));
        assert_eq!(Easing::from_name("nope"), None);
    }

    #[test]
    fn out_of_range_t_is_clamped() {
        assert_eq!(sample(Easing::No, -1.0, 0.5), 0.0);
        assert_eq!(sample(Easing::No, 2.0, 0.5), 1.0);
    }
}
