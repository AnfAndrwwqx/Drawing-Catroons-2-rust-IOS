//! Промежуточное состояние скелета. Порт `NlerpInterpolator.inbetweenStatesAt`.
//!
//! Кости считаются от базовой точки к краям: направление кости — угол, интерполированный по
//! кратчайшей дуге, длина — линейно между «длинами без масштаба», затем всё приводится к
//! интерполированному масштабу. Положение базовой точки интерполируется линейно.

use crate::state::{StatePoint, UnitState};

const MIN_EDGE_LENGTH: f32 = 1.0e-4;

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn hypot(dx: f32, dy: f32) -> f32 {
    (dx as f64).hypot(dy as f64) as f32
}

/// Угол вектора (в радианах): `atan2(y2 - y1, x2 - x1)` с вычитанием в f32, как в оригинале.
fn angle(x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    ((y2 - y1) as f64).atan2((x2 - x1) as f64) as f32
}

/// Порт `MathUtils.normalizeAngle(f, 0)`: приводит разницу углов к диапазону [-π, π).
fn normalize_angle(f: f32) -> f32 {
    let turns = (((f as f64 + std::f64::consts::PI) - 0.0) / 6.283_185_482_025_146_5).floor() as f32;
    f - turns * 6.283_185_5
}

struct Bone {
    sx: f32,
    sy: f32,
    ex: f32,
    ey: f32,
}

impl Bone {
    fn length(&self) -> f32 {
        hypot(self.sx - self.ex, self.sy - self.ey)
    }

    fn direction(&self) -> [f32; 2] {
        let len = self.length();
        if len <= MIN_EDGE_LENGTH {
            [0.0, 0.0]
        } else {
            [(self.ex - self.sx) / len, (self.ey - self.sy) / len]
        }
    }

    fn angle(&self) -> f32 {
        angle(self.sx, self.sy, self.ex, self.ey)
    }
}

fn interpolate_direction(a: &Bone, b: &Bone, f: f32) -> [f32; 2] {
    let la = a.length();
    let lb = b.length();
    if la <= MIN_EDGE_LENGTH && lb <= MIN_EDGE_LENGTH {
        return [0.0, 0.0];
    }
    if la <= MIN_EDGE_LENGTH {
        return b.direction();
    }
    if lb <= MIN_EDGE_LENGTH {
        return a.direction();
    }
    let a1 = a.angle();
    let delta = normalize_angle(b.angle() - a1);
    let na = (a1 + delta * f) as f64;
    [na.cos() as f32, na.sin() as f32]
}

fn unscaled_length(bone: &Bone, scale: f32) -> f32 {
    (bone.length() / scale).max(MIN_EDGE_LENGTH)
}

/// Кость `start→end` во втором состоянии; ищется в любом направлении, как `findEdgeByPointsId`.
fn bone_in(state: &UnitState, start: i64, end: i64) -> Option<Bone> {
    let s = state.point(start)?;
    let e = state.point(end)?;
    if e.parent == Some(start) {
        return Some(Bone { sx: s.x, sy: s.y, ex: e.x, ey: e.y });
    }
    if s.parent == Some(end) {
        // Кость записана в обратную сторону: начало и конец меняются местами.
        return Some(Bone { sx: e.x, sy: e.y, ex: s.x, ey: s.y });
    }
    None
}

/// Состояние между `a` (при `f = 0`) и `b` (при `f = 1`).
/// Ошибка, если скелеты разные или масштаб не положительный.
pub fn inbetween_states_at(a: &UnitState, b: &UnitState, f: f32) -> Result<UnitState, String> {
    if !(a.scale > 0.0) || !(b.scale > 0.0) {
        return Err(format!("масштаб должен быть больше нуля: {} и {}", a.scale, b.scale));
    }
    let base_a = a.base().ok_or("в первом состоянии нет базовой точки")?;
    let base_b = b.base().ok_or("во втором состоянии нет базовой точки")?;
    let bx = lerp(base_a.x, base_b.x, f);
    let by = lerp(base_a.y, base_b.y, f);
    let scale = lerp(a.scale, b.scale, f);
    let alpha = lerp(a.alpha, b.alpha, f);

    let mut out = UnitState {
        points: Vec::with_capacity(a.points.len()),
        scale: a.scale,
        alpha: a.alpha,
        flipped: a.flipped,
        arrange: a.arrange,
        assets_state: a.assets_state,
    };

    // Кости от базы к краям; сортировка устойчивая, как в оригинале.
    let mut edges: Vec<(usize, usize)> = Vec::new();
    for (ci, p) in a.points.iter().enumerate() {
        if p.is_base {
            continue;
        }
        let parent = p.parent.ok_or_else(|| format!("у точки {} нет родителя", p.id))?;
        let pi = a.index_of(parent).ok_or_else(|| format!("нет родителя {parent}"))?;
        edges.push((pi, ci));
    }
    let mut keyed: Vec<(usize, (usize, usize))> = Vec::with_capacity(edges.len());
    for e in &edges {
        let prox = a.proximity(e.0).ok_or("в скелете есть цикл")?;
        keyed.push((prox, *e));
    }
    keyed.sort_by_key(|(prox, _)| *prox);

    let dx = bx - base_a.x;
    let dy = by - base_a.y;

    if keyed.is_empty() {
        // Юнит из одной точки: просто смещаем.
        for p in &a.points {
            out.points.push(StatePoint { x: p.x + dx, y: p.y + dy, ..p.clone() });
        }
    }

    let mut base_added = false;
    for (_, (si, ei)) in keyed {
        let s = &a.points[si];
        let e = &a.points[ei];
        let bone_a = Bone { sx: s.x, sy: s.y, ex: e.x, ey: e.y };
        let bone_b = bone_in(b, s.id, e.id)
            .ok_or_else(|| format!("кости {}–{} нет во втором состоянии", s.id, e.id))?;

        let mut start = if s.is_base {
            s.clone()
        } else {
            out.point(s.id)
                .cloned()
                .ok_or_else(|| format!("точка {} ещё не посчитана", s.id))?
        };
        let mut end = e.clone();

        let la = unscaled_length(&bone_a, a.scale);
        let lb = unscaled_length(&bone_b, b.scale);
        let length = (la + (lb - la) * f) * a.scale;
        let dir = interpolate_direction(&bone_a, &bone_b, f);
        end.x = start.x + dir[0] * length;
        end.y = start.y + dir[1] * length;

        if s.is_base {
            start.x += dx;
            start.y += dy;
            end.x += dx;
            end.y += dy;
            if !base_added {
                out.points.push(start.clone());
                base_added = true;
            }
        }
        end.parent = Some(start.id);
        out.points.push(end);
    }

    if a.flipped != b.flipped {
        out.flipped = if f < 0.5 { a.flipped } else { b.flipped };
    }

    // Точки в порядке первого состояния — удобно сравнивать и рисовать.
    out.points.sort_by_key(|p| a.index_of(p.id).unwrap_or(usize::MAX));

    let (obx, oby) = {
        let base = out.base().ok_or("потеряна базовая точка")?;
        (base.x, base.y)
    };
    out.scale_at(obx, oby, scale);
    out.alpha = alpha.max(0.0).min(1.0);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::arm;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn endpoints_reproduce_the_inputs() {
        let a = arm((100.0, 100.0), (110.0, 100.0), (120.0, 105.0));
        let b = arm((130.0, 90.0), (130.0, 110.0), (150.0, 110.0));
        let s0 = inbetween_states_at(&a, &b, 0.0).unwrap();
        let s1 = inbetween_states_at(&a, &b, 1.0).unwrap();
        for (p, q) in s0.points.iter().zip(&a.points) {
            assert!(close(p.x, q.x) && close(p.y, q.y), "t=0 {p:?} vs {q:?}");
        }
        for (p, q) in s1.points.iter().zip(&b.points) {
            assert!(close(p.x, q.x) && close(p.y, q.y), "t=1 {p:?} vs {q:?}");
        }
    }

    #[test]
    fn bone_rotates_through_the_short_arc_keeping_its_length() {
        // Рука из (0,0) длиной 10: смотрела вправо, поворачивается вверх на 90 градусов.
        let a = arm((0.0, 0.0), (10.0, 0.0), (20.0, 0.0));
        let b = arm((0.0, 0.0), (0.0, 10.0), (0.0, 20.0));
        let m = inbetween_states_at(&a, &b, 0.5).unwrap();
        let e = &m.points[1];
        let h = 10.0f32 * std::f32::consts::FRAC_1_SQRT_2;
        assert!(close(e.x, h) && close(e.y, h), "{e:?}");
        let hand = &m.points[2];
        assert!(close(hand.x, 2.0 * h) && close(hand.y, 2.0 * h), "{hand:?}");
        // длина кости сохраняется, а не «сжимается по хорде»
        assert!(close(e.x.hypot(e.y), 10.0));
    }

    #[test]
    fn angles_wrap_the_short_way() {
        // от 170 к -170 градусов — это поворот на 20 градусов через 180, а не на 340
        let a_ang = 170.0f32.to_radians();
        let b_ang = (-170.0f32).to_radians();
        let a = arm((0.0, 0.0), (10.0 * a_ang.cos(), 10.0 * a_ang.sin()), (20.0 * a_ang.cos(), 20.0 * a_ang.sin()));
        let b = arm((0.0, 0.0), (10.0 * b_ang.cos(), 10.0 * b_ang.sin()), (20.0 * b_ang.cos(), 20.0 * b_ang.sin()));
        let m = inbetween_states_at(&a, &b, 0.5).unwrap();
        let e = &m.points[1];
        assert!(close(e.x, -10.0) && e.y.abs() < 1e-3, "{e:?}");
    }

    #[test]
    fn base_moves_linearly_and_everything_follows() {
        let a = arm((0.0, 0.0), (10.0, 0.0), (20.0, 0.0));
        let b = arm((100.0, 50.0), (110.0, 50.0), (120.0, 50.0));
        let m = inbetween_states_at(&a, &b, 0.25).unwrap();
        assert!(close(m.points[0].x, 25.0) && close(m.points[0].y, 12.5));
        assert!(close(m.points[2].x, 45.0) && close(m.points[2].y, 12.5));
    }

    #[test]
    fn bone_length_is_interpolated_linearly() {
        let a = arm((0.0, 0.0), (10.0, 0.0), (20.0, 0.0));
        let b = arm((0.0, 0.0), (30.0, 0.0), (60.0, 0.0));
        let m = inbetween_states_at(&a, &b, 0.5).unwrap();
        assert!(close(m.points[1].x, 20.0) && close(m.points[2].x, 40.0));
    }

    #[test]
    fn scale_alpha_and_flip_are_interpolated() {
        let mut a = arm((0.0, 0.0), (10.0, 0.0), (20.0, 0.0));
        let mut b = arm((0.0, 0.0), (20.0, 0.0), (40.0, 0.0));
        b.scale = 2.0;
        b.alpha = 0.0;
        b.flipped = true;
        a.alpha = 1.0;
        let m = inbetween_states_at(&a, &b, 0.5).unwrap();
        assert!(close(m.scale, 1.5));
        assert!(close(m.alpha, 0.5));
        assert!(m.flipped, "переключается на второй при f >= 0.5");
        let m = inbetween_states_at(&a, &b, 0.4).unwrap();
        assert!(!m.flipped);
        // длина без масштаба одна и та же (10), поэтому конец кости = 10 * 1.5
        let m = inbetween_states_at(&a, &b, 0.5).unwrap();
        assert!(close(m.points[1].x, 15.0), "{:?}", m.points[1]);
    }

    #[test]
    fn mismatching_skeletons_are_an_error() {
        let a = arm((0.0, 0.0), (10.0, 0.0), (20.0, 0.0));
        let mut b = arm((0.0, 0.0), (10.0, 0.0), (20.0, 0.0));
        b.points[2].id = 9;
        assert!(inbetween_states_at(&a, &b, 0.5).is_err());
        let mut c = a.clone();
        c.scale = 0.0;
        assert!(inbetween_states_at(&a, &c, 0.5).is_err());
    }

    #[test]
    fn single_point_unit_just_moves() {
        let one = |x: f32, y: f32| UnitState {
            points: vec![StatePoint { id: 1, x, y, parent: None, is_base: true, attachable: None, attached: None }],
            scale: 1.0,
            alpha: 1.0,
            flipped: false,
            arrange: 0,
            assets_state: 0,
        };
        let m = inbetween_states_at(&one(0.0, 0.0), &one(10.0, 20.0), 0.5).unwrap();
        assert!(close(m.points[0].x, 5.0) && close(m.points[0].y, 10.0));
    }
}
