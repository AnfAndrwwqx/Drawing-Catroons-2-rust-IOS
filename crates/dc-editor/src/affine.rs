//! Аффинное преобразование в раскладке `CGAffineTransform` и `android.graphics.Matrix`:
//! x' = a·x + c·y + tx,  y' = b·x + d·y + ty.

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Affine {
    pub a: f32,
    pub b: f32,
    pub c: f32,
    pub d: f32,
    pub tx: f32,
    pub ty: f32,
}

impl Affine {
    pub const IDENTITY: Affine = Affine { a: 1.0, b: 0.0, c: 0.0, d: 1.0, tx: 0.0, ty: 0.0 };

    pub fn scale(sx: f32, sy: f32) -> Affine {
        Affine { a: sx, d: sy, ..Affine::IDENTITY }
    }

    pub fn translate(dx: f32, dy: f32) -> Affine {
        Affine { tx: dx, ty: dy, ..Affine::IDENTITY }
    }

    /// Поворот вокруг начала координат; положительный угол — по часовой стрелке на экране (y вниз).
    pub fn rotate_deg(deg: f32) -> Affine {
        let r = (deg as f64).to_radians();
        let (s, c) = (r.sin() as f32, r.cos() as f32);
        Affine { a: c, b: s, c: -s, d: c, tx: 0.0, ty: 0.0 }
    }

    /// Сначала `self`, потом `next` (то же, что `postConcat` в Android).
    pub fn then(&self, next: &Affine) -> Affine {
        Affine {
            a: next.a * self.a + next.c * self.b,
            b: next.b * self.a + next.d * self.b,
            c: next.a * self.c + next.c * self.d,
            d: next.b * self.c + next.d * self.d,
            tx: next.a * self.tx + next.c * self.ty + next.tx,
            ty: next.b * self.tx + next.d * self.ty + next.ty,
        }
    }

    pub fn post_translate(&self, dx: f32, dy: f32) -> Affine {
        self.then(&Affine::translate(dx, dy))
    }

    pub fn post_rotate(&self, deg: f32, px: f32, py: f32) -> Affine {
        let r = Affine::translate(-px, -py).then(&Affine::rotate_deg(deg)).then(&Affine::translate(px, py));
        self.then(&r)
    }

    pub fn post_scale(&self, sx: f32, sy: f32, px: f32, py: f32) -> Affine {
        let s = Affine::translate(-px, -py).then(&Affine::scale(sx, sy)).then(&Affine::translate(px, py));
        self.then(&s)
    }

    pub fn apply(&self, x: f32, y: f32) -> (f32, f32) {
        (self.a * x + self.c * y + self.tx, self.b * x + self.d * y + self.ty)
    }

    pub fn invert(&self) -> Option<Affine> {
        let det = self.a * self.d - self.b * self.c;
        if det.abs() < 1e-12 || !det.is_finite() {
            return None;
        }
        let a = self.d / det;
        let b = -self.b / det;
        let c = -self.c / det;
        let d = self.a / det;
        Some(Affine {
            a,
            b,
            c,
            d,
            tx: -(a * self.tx + c * self.ty),
            ty: -(b * self.tx + d * self.ty),
        })
    }

    pub fn to_array(&self) -> [f32; 6] {
        [self.a, self.b, self.c, self.d, self.tx, self.ty]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(p: (f32, f32), q: (f32, f32)) -> bool {
        (p.0 - q.0).abs() < 1e-4 && (p.1 - q.1).abs() < 1e-4
    }

    #[test]
    fn rotate_is_clockwise_on_a_y_down_screen() {
        assert!(close(Affine::rotate_deg(90.0).apply(1.0, 0.0), (0.0, 1.0)));
    }

    #[test]
    fn then_applies_in_order() {
        let m = Affine::scale(2.0, 2.0).then(&Affine::translate(10.0, 0.0));
        assert!(close(m.apply(1.0, 1.0), (12.0, 2.0)));
        let m = Affine::translate(10.0, 0.0).then(&Affine::scale(2.0, 2.0));
        assert!(close(m.apply(1.0, 1.0), (22.0, 2.0)));
    }

    #[test]
    fn post_rotate_keeps_the_pivot_in_place() {
        let m = Affine::IDENTITY.post_rotate(90.0, 5.0, 5.0);
        assert!(close(m.apply(5.0, 5.0), (5.0, 5.0)));
        assert!(close(m.apply(6.0, 5.0), (5.0, 6.0)));
    }

    #[test]
    fn post_scale_keeps_the_pivot_in_place() {
        let m = Affine::IDENTITY.post_scale(3.0, 1.0, 2.0, 2.0);
        assert!(close(m.apply(2.0, 2.0), (2.0, 2.0)));
        assert!(close(m.apply(3.0, 2.0), (5.0, 2.0)));
    }

    #[test]
    fn invert_roundtrips() {
        let m = Affine::scale(2.0, 3.0).post_rotate(30.0, 1.0, 2.0).post_translate(5.0, -7.0);
        let inv = m.invert().unwrap();
        let p = m.apply(4.0, 9.0);
        assert!(close(inv.apply(p.0, p.1), (4.0, 9.0)));
        assert!(Affine::scale(0.0, 1.0).invert().is_none());
    }
}
