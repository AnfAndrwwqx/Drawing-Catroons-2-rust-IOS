//! Правка позы: перетаскивание точки скелета.
//!
//! Простая прямая кинематика: базовая точка двигает весь юнит; остальная точка поворачивает свою
//! кость вокруг родителя вместе со всеми «потомками», длина кости сохраняется. У растяжимой точки
//! (`stretchable`) длина кости меняется, потомки сдвигаются вместе с ней.

use dc_formats::ati::Point;

fn is_base(p: &Point) -> bool {
    p.attrs.get("base").map_or(false, |v| v.trim() == "true")
}

/// Индексы всех потомков точки `id`.
pub fn descendants(points: &[Point], id: i64) -> Vec<usize> {
    let mut out: Vec<usize> = Vec::new();
    let mut frontier = vec![id];
    while let Some(cur) = frontier.pop() {
        for (i, p) in points.iter().enumerate() {
            if p.parent == Some(cur) && !out.contains(&i) {
                out.push(i);
                frontier.push(p.id);
            }
        }
    }
    out
}

/// Тянет точку `id` к (tx, ty). Возвращает false, если ничего не изменилось.
pub fn drag_point(points: &mut [Point], id: i64, tx: f64, ty: f64, stretchable: bool) -> bool {
    let Some(idx) = points.iter().position(|p| p.id == id) else {
        return false;
    };
    if !tx.is_finite() || !ty.is_finite() {
        return false;
    }
    if is_base(&points[idx]) {
        let dx = tx - points[idx].x;
        let dy = ty - points[idx].y;
        if dx == 0.0 && dy == 0.0 {
            return false;
        }
        for p in points.iter_mut() {
            p.x += dx;
            p.y += dy;
        }
        return true;
    }
    let Some(parent_id) = points[idx].parent else {
        return false;
    };
    let Some(pi) = points.iter().position(|p| p.id == parent_id) else {
        return false;
    };
    let (px, py) = (points[pi].x, points[pi].y);
    let (cx, cy) = (points[idx].x, points[idx].y);
    let kids = descendants(points, id);

    if stretchable {
        let (dx, dy) = (tx - cx, ty - cy);
        if dx == 0.0 && dy == 0.0 {
            return false;
        }
        points[idx].x = tx;
        points[idx].y = ty;
        for k in kids {
            points[k].x += dx;
            points[k].y += dy;
        }
        return true;
    }

    let len = (cx - px).hypot(cy - py);
    let (dirx, diry) = (tx - px, ty - py);
    let dl = dirx.hypot(diry);
    if dl < 1e-9 || len < 1e-9 {
        return false;
    }
    let (nx, ny) = (px + dirx / dl * len, py + diry / dl * len);
    let delta = diry.atan2(dirx) - (cy - py).atan2(cx - px);
    if delta == 0.0 {
        return false;
    }
    let (s, c) = delta.sin_cos();
    points[idx].x = nx;
    points[idx].y = ny;
    for k in kids {
        let (rx, ry) = (points[k].x - px, points[k].y - py);
        points[k].x = px + rx * c - ry * s;
        points[k].y = py + rx * s + ry * c;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn pt(id: i64, x: f64, y: f64, parent: Option<i64>, base: bool) -> Point {
        let mut attrs = BTreeMap::new();
        if base {
            attrs.insert("base".to_string(), "true".to_string());
        }
        Point { id, x, y, parent, attrs }
    }

    fn arm() -> Vec<Point> {
        vec![
            pt(1, 0.0, 0.0, None, true),
            pt(2, 10.0, 0.0, Some(1), false),
            pt(3, 20.0, 0.0, Some(2), false),
            pt(4, 20.0, 10.0, Some(2), false),
        ]
    }

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    #[test]
    fn dragging_the_base_moves_everything() {
        let mut p = arm();
        assert!(drag_point(&mut p, 1, 5.0, 7.0, false));
        assert!(near(p[0].x, 5.0) && near(p[0].y, 7.0));
        assert!(near(p[2].x, 25.0) && near(p[2].y, 7.0));
    }

    #[test]
    fn dragging_a_joint_rotates_it_with_its_children_keeping_lengths() {
        let mut p = arm();
        assert!(drag_point(&mut p, 2, 0.0, 30.0, false));
        assert!(near(p[1].x, 0.0) && near(p[1].y, 10.0), "{:?}", p[1]);
        // дети повернулись на 90 градусов вокруг базы и сохранили длины
        assert!(near(p[2].x, 0.0) && near(p[2].y, 20.0), "{:?}", p[2]);
        assert!(near(p[3].x, -10.0) && near(p[3].y, 20.0), "{:?}", p[3]);
        assert!(near((p[3].x - p[1].x).hypot(p[3].y - p[1].y), 10.0_f64.hypot(10.0)));
    }

    #[test]
    fn stretchable_point_changes_the_bone_length() {
        let mut p = arm();
        assert!(drag_point(&mut p, 2, 30.0, 0.0, true));
        assert!(near(p[1].x, 30.0));
        assert!(near(p[2].x, 40.0), "дети едут вместе: {:?}", p[2]);
    }

    #[test]
    fn nothing_happens_for_unknown_or_degenerate_drags() {
        let mut p = arm();
        assert!(!drag_point(&mut p, 99, 1.0, 1.0, false));
        assert!(!drag_point(&mut p, 2, 10.0, 0.0, false));
        assert!(!drag_point(&mut p, 2, f64::NAN, 0.0, false));
        assert!(!drag_point(&mut p, 2, 0.0, 0.0, false), "цель в самом родителе");
        assert_eq!(p, arm());
    }

    #[test]
    fn descendants_are_collected_recursively() {
        let p = arm();
        let mut d = descendants(&p, 1);
        d.sort();
        assert_eq!(d, vec![1, 2, 3]);
        assert_eq!(descendants(&p, 3), Vec::<usize>::new());
    }
}
