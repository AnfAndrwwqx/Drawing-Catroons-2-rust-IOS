//! Привязка точек (`attachable` / `attached`).
//!
//! Формат проверен по файлам оригинала: у ведомой точки в `.ats` стоит
//! `attachable="slave" attached="<имя юнита>&<id точки>"`, у ведущей —
//! `attachable="master"`. Имя юнита в ссылке — ровно то, что в `name` юнита
//! (с `#N` у копии и с `@:` у модели из самой сцены), поэтому сравнение идёт
//! по строке как есть. Непривязанная точка пишется как `attached="null&-1"`.
//!
//! Ведомая точка тянет за собой **все точки своего юнита**: сдвиг считается
//! так, чтобы ведомая точка попала ровно в точку мастера. Сдвиг — только
//! перенос (как в оригинале для точечной привязки); скелет ведомого юнита
//! не поворачивается и не масштабируется.

use std::collections::HashMap;

use crate::timeline::PlayFrame;

/// Разбирает `attached`. Возвращает `(имя юнита, id точки)` или `None`,
/// если точка не привязана (`null&-1`, пусто, мусор).
pub fn parse_attached(v: &str) -> Option<(String, i64)> {
    let v = v.trim();
    let (unit, id) = v.rsplit_once('&')?;
    let unit = unit.trim();
    if unit.is_empty() || unit == "null" {
        return None;
    }
    let id: i64 = id.trim().parse().ok()?;
    if id < 0 {
        return None;
    }
    Some((unit.to_string(), id))
}

/// Двигает ведомые точки (вместе с юнитами) к их мастерам. Возвращает число
/// сдвинутых юнитов. Вызывать после построения кадра и до отрисовки.
pub fn resolve_slaves(pf: &mut PlayFrame) -> usize {
    let mut moved_total = 0usize;
    // Цепочки привязок сходятся за число шагов не больше глубины цепочки;
    // 8 проходов с запасом покрывают реальные сцены.
    for _ in 0..8 {
        let snapshot = positions(&pf.units);
        let mut moved = 0usize;
        for u in pf.units.iter_mut() {
            for i in 0..u.state.points.len() {
                let slave = u.state.points[i].attachable.as_deref() == Some("slave");
                if !slave {
                    continue;
                }
                let Some(attached) = u.state.points[i].attached.clone() else { continue };
                let Some((master_name, master_id)) = parse_attached(&attached) else { continue };
                let Some(master) = snapshot.get(&master_name) else { continue };
                let Some((mx, my)) = master.get(&master_id).copied() else { continue };
                let (sx, sy) = (u.state.points[i].x, u.state.points[i].y);
                let (dx, dy) = (mx - sx, my - sy);
                if dx.abs() < 1e-4 && dy.abs() < 1e-4 {
                    continue;
                }
                for p in u.state.points.iter_mut() {
                    p.x += dx;
                    p.y += dy;
                }
                moved += 1;
                break; // у юнита одна ведомая точка — дальше его точки уже сдвинуты
            }
        }
        moved_total += moved;
        if moved == 0 {
            break;
        }
    }
    moved_total
}

fn positions(units: &[crate::timeline::PlayUnit]) -> HashMap<String, HashMap<i64, (f32, f32)>> {
    units
        .iter()
        .map(|u| {
            let pts = u.state.points.iter().map(|p| (p.id, (p.x, p.y))).collect();
            (u.name.clone(), pts)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{StatePoint, UnitState};
    use crate::timeline::{PlayFrame, PlayUnit};
    use crate::camera::PictureMove;

    fn pt(id: i64, x: f32, y: f32, attachable: Option<&str>, attached: Option<&str>) -> StatePoint {
        StatePoint {
            id,
            x,
            y,
            parent: None,
            is_base: id == 1,
            attachable: attachable.map(|s| s.to_string()),
            attached: attached.map(|s| s.to_string()),
        }
    }

    fn unit(name: &str, points: Vec<StatePoint>) -> PlayUnit {
        PlayUnit {
            name: name.to_string(),
            kind: None,
            meta: None,
            state: UnitState {
                points,
                scale: 1.0,
                alpha: 1.0,
                flipped: false,
                arrange: 0,
                assets_state: 0,
            },
        }
    }

    fn frame(units: Vec<PlayUnit>) -> PlayFrame {
        PlayFrame {
            index: 0,
            key_index: 0,
            is_key: true,
            units,
            camera: PictureMove::default(),
            background: PictureMove::default(),
            bg_name: None,
        }
    }

    #[test]
    fn attached_values_are_parsed_like_the_original() {
        assert_eq!(parse_attached("null&-1"), None);
        assert_eq!(parse_attached(""), None);
        assert_eq!(parse_attached("@:stick#2&7"), Some(("@:stick#2".to_string(), 7)));
        assert_eq!(parse_attached("vk.gr2:knight&3"), Some(("vk.gr2:knight".to_string(), 3)));
    }

    #[test]
    fn slave_unit_moves_so_its_point_meets_the_master() {
        let mut pf = frame(vec![
            unit(
                "master",
                vec![pt(1, 100.0, 100.0, Some("master"), None), pt(2, 150.0, 100.0, Some("master"), None)],
            ),
            unit(
                "slave",
                vec![pt(1, 0.0, 0.0, None, None), pt(9, 10.0, 10.0, Some("slave"), Some("master&2"))],
            ),
        ]);
        assert_eq!(resolve_slaves(&mut pf), 1);
        let s = &pf.units[1];
        assert!((s.state.points[1].x - 150.0).abs() < 1e-4, "{:?}", s.state.points[1]);
        assert!((s.state.points[1].y - 100.0).abs() < 1e-4);
        // Весь скелет сдвинулся на ту же дельту.
        assert!((s.state.points[0].x - 140.0).abs() < 1e-4);
        assert!((s.state.points[0].y - 90.0).abs() < 1e-4);
    }

    #[test]
    fn chain_of_slaves_settles() {
        let mut pf = frame(vec![
            unit("a", vec![pt(1, 0.0, 0.0, Some("master"), None)]),
            unit("b", vec![pt(1, 50.0, 0.0, Some("slave"), Some("a&1"))]),
            unit("c", vec![pt(1, 80.0, 0.0, Some("slave"), Some("b&1"))]),
        ]);
        resolve_slaves(&mut pf);
        assert!(pf.units[1].state.points[0].x.abs() < 1e-4);
        assert!(pf.units[2].state.points[0].x.abs() < 1e-4);
    }

    #[test]
    fn unattached_slave_stays_put() {
        let mut pf = frame(vec![unit(
            "s",
            vec![pt(1, 10.0, 20.0, Some("slave"), Some("null&-1"))],
        )]);
        assert_eq!(resolve_slaves(&mut pf), 0);
        assert!((pf.units[0].state.points[0].x - 10.0).abs() < 1e-4);
    }
}
