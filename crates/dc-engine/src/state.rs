//! Состояние юнита на одном кадре. Порт `units.UnitState`.

use dc_formats::ats::Unit;

#[derive(Debug, Clone, PartialEq)]
pub struct StatePoint {
    pub id: i64,
    pub x: f32,
    pub y: f32,
    /// Родительская точка; у базовой точки нет родителя.
    pub parent: Option<i64>,
    pub is_base: bool,
    /// `attachable` из файла (`master`/`slave`); для привязки точек.
    pub attachable: Option<String>,
    /// `attached` из файла: `<имя юнита>&<id точки>` у ведомой точки.
    pub attached: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UnitState {
    pub points: Vec<StatePoint>,
    /// Координаты точек уже умножены на этот масштаб.
    pub scale: f32,
    pub alpha: f32,
    pub flipped: bool,
    /// Порядок слоёв юнита (`arrange`).
    pub arrange: i64,
    /// Номер набора картинок (`state` в сцене).
    pub assets_state: i64,
}

impl UnitState {
    /// Собирает состояние из юнита сцены. Ошибка, если скелет некорректен.
    pub fn from_unit(u: &Unit) -> Result<UnitState, String> {
        let mut points = Vec::with_capacity(u.points.len());
        for p in &u.points {
            let is_base = p.attrs.get("base").map_or(false, |v| v.trim() == "true");
            points.push(StatePoint {
                id: p.id,
                x: p.x as f32,
                y: p.y as f32,
                parent: p.parent,
                is_base,
                attachable: p.attrs.get("attachable").map(|v| v.trim().to_string()),
                attached: p.attrs.get("attached").map(|v| v.trim().to_string()),
            });
        }
        let st = UnitState {
            points,
            scale: u.scale as f32,
            alpha: u.alpha as f32,
            flipped: u.flipped,
            arrange: u.arrange,
            assets_state: u.state.unwrap_or(0),
        };
        st.validate().map_err(|e| format!("юнит «{}»: {e}", u.name))?;
        Ok(st)
    }

    /// Проверяет скелет: есть базовая точка, родители существуют, цикла нет.
    pub fn validate(&self) -> Result<(), String> {
        if !self.points.iter().any(|p| p.is_base) {
            return Err("нет базовой точки".into());
        }
        for p in &self.points {
            if p.is_base {
                continue;
            }
            let parent = p.parent.ok_or_else(|| format!("у точки {} нет родителя", p.id))?;
            if self.index_of(parent).is_none() {
                return Err(format!("родитель {parent} точки {} не найден", p.id));
            }
        }
        for i in 0..self.points.len() {
            if self.proximity(i).is_none() {
                return Err("в скелете есть цикл".into());
            }
        }
        Ok(())
    }

    pub fn index_of(&self, id: i64) -> Option<usize> {
        self.points.iter().position(|p| p.id == id)
    }

    pub fn point(&self, id: i64) -> Option<&StatePoint> {
        self.index_of(id).map(|i| &self.points[i])
    }

    /// Первая базовая точка.
    pub fn base(&self) -> Option<&StatePoint> {
        self.points.iter().find(|p| p.is_base)
    }

    /// Сколько костей от точки до базовой (`UPoint.getProximity`). `None`, если цепочка ведёт в никуда.
    pub fn proximity(&self, index: usize) -> Option<usize> {
        let mut cur = index;
        let mut hops = 0usize;
        while !self.points[cur].is_base {
            let parent = self.points[cur].parent?;
            cur = self.index_of(parent)?;
            hops += 1;
            if hops > self.points.len() {
                return None;
            }
        }
        Some(hops)
    }

    /// Порт `UnitState.scaleBy`: растягивает точки от (bx, by) в `k` раз и домножает масштаб.
    pub fn scale_by(&mut self, bx: f32, by: f32, k: f32) {
        for p in &mut self.points {
            let dx = bx - p.x;
            let dy = (by - p.y) * k;
            p.x = bx - dx * k;
            p.y = by - dy;
        }
        self.scale *= k;
    }

    /// Порт `UnitState.shiftBy(dx, dy, withSlaves)`: переносит все точки юнита.
    pub fn shift(&mut self, dx: f32, dy: f32) {
        for p in &mut self.points {
            p.x += dx;
            p.y += dy;
        }
    }

    /// Порт `UnitState.applyMatrix(setRotate(...))`: поворот всех точек вокруг (bx, by) на `degrees`.
    pub fn rotate_around(&mut self, bx: f32, by: f32, degrees: f32) {
        let rad = degrees.to_radians();
        let (sin, cos) = (rad.sin(), rad.cos());
        for p in &mut self.points {
            let dx = p.x - bx;
            let dy = p.y - by;
            p.x = bx + dx * cos - dy * sin;
            p.y = by + dx * sin + dy * cos;
        }
    }

    /// Порт `UnitState.scaleAt`: приводит юнит к новому масштабу `new_scale` относительно (bx, by).
    pub fn scale_at(&mut self, bx: f32, by: f32, new_scale: f32) {
        let k = 1.0 / self.scale;
        self.scale_by(bx, by, k);
        self.scale = new_scale;
        let s = self.scale;
        for p in &mut self.points {
            let dx = bx - p.x;
            let dy = by - p.y;
            p.x = bx - dx * s;
            p.y = by - dy * s;
        }
    }

    /// Записывает состояние обратно в юнит сцены (точки ищутся по id).
    pub fn apply_to_unit(&self, u: &mut Unit) -> Result<(), String> {
        for sp in &self.points {
            let p = u
                .points
                .iter_mut()
                .find(|p| p.id == sp.id)
                .ok_or_else(|| format!("в юните «{}» нет точки {}", u.name, sp.id))?;
            p.x = sp.x as f64;
            p.y = sp.y as f64;
            p.parent = sp.parent;
        }
        u.scale = self.scale as f64;
        u.alpha = self.alpha as f64;
        u.flipped = self.flipped;
        u.arrange = self.arrange;
        u.state = Some(self.assets_state);
        Ok(())
    }
}

#[cfg(test)]
pub(crate) fn arm(base: (f32, f32), elbow: (f32, f32), hand: (f32, f32)) -> UnitState {
    UnitState {
        points: vec![
            StatePoint { id: 1, x: base.0, y: base.1, parent: None, is_base: true, attachable: None, attached: None },
            StatePoint { id: 2, x: elbow.0, y: elbow.1, parent: Some(1), is_base: false, attachable: None, attached: None },
            StatePoint { id: 3, x: hand.0, y: hand.1, parent: Some(2), is_base: false, attachable: None, attached: None },
        ],
        scale: 1.0,
        alpha: 1.0,
        flipped: false,
        arrange: 0,
        assets_state: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proximity_counts_bones_from_base() {
        let s = arm((0.0, 0.0), (10.0, 0.0), (20.0, 0.0));
        assert_eq!(s.proximity(0), Some(0));
        assert_eq!(s.proximity(1), Some(1));
        assert_eq!(s.proximity(2), Some(2));
    }

    #[test]
    fn broken_skeletons_are_rejected() {
        let mut s = arm((0.0, 0.0), (10.0, 0.0), (20.0, 0.0));
        s.points[1].parent = Some(3);
        s.points[2].parent = Some(2);
        assert!(s.validate().is_err());
        let mut s = arm((0.0, 0.0), (10.0, 0.0), (20.0, 0.0));
        s.points[1].parent = Some(99);
        assert!(s.validate().is_err());
        let mut s = arm((0.0, 0.0), (10.0, 0.0), (20.0, 0.0));
        s.points[0].is_base = false;
        assert!(s.validate().is_err());
    }

    #[test]
    fn scale_at_rescales_around_base() {
        let mut s = arm((100.0, 100.0), (110.0, 100.0), (120.0, 100.0));
        s.scale_at(100.0, 100.0, 2.0);
        assert_eq!(s.scale, 2.0);
        assert_eq!(s.points[2].x, 140.0);
        s.scale_at(100.0, 100.0, 1.0);
        assert!((s.points[2].x - 120.0).abs() < 1e-4);
        assert_eq!(s.points[0].x, 100.0);
    }
}
