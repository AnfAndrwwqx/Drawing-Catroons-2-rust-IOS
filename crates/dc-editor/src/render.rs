//! Отрисовка кадра в список «картинка + матрица». Порт `UnitDrawer.doDrawUnit` и `BonePictureStretch`.
//!
//! Для каждой кости юнита берётся картинка (`assets.xml`), которая рисуется в точке (0, 0) с матрицей:
//! масштаб юнита → сдвиг на начало кости плюс смещение картинки → поворот вокруг начала кости на
//! угол кости → растяжение вдоль кости (если конец растяжимый). Слои: юниты по `arrange`,
//! кости внутри юнита по весу картинки.

use crate::affine::Affine;
use crate::library::Library;
use dc_engine::camera::PictureMove;
use dc_engine::state::UnitState;
use dc_engine::timeline::{PlayFrame, PlayUnit};
use std::collections::BTreeMap;

/// Одна картинка на экране. `image` — идентификатор для `Session::image`.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderItem {
    pub image: String,
    pub m: [f32; 6],
}

/// Все картинки одного юнита (рисуются вместе, с общей прозрачностью).
#[derive(Debug, Clone, PartialEq)]
pub struct RenderGroup {
    pub unit: String,
    pub alpha: f32,
    pub items: Vec<RenderItem>,
}

/// Точка скелета (для рамок и перетаскивания в редакторе), в координатах сцены.
#[derive(Debug, Clone, PartialEq)]
pub struct Handle {
    pub unit: String,
    pub id: i64,
    pub x: f32,
    pub y: f32,
    pub parent: Option<i64>,
    pub base: bool,
}

#[derive(Debug, Clone, Default)]
pub struct FrameRender {
    pub width: f32,
    pub height: f32,
    /// Матрица камеры: сцена → итоговое видео.
    pub camera: [f32; 6],
    pub bg_color: Option<String>,
    pub bg_image: Option<String>,
    pub bg_matrix: [f32; 6],
    pub groups: Vec<RenderGroup>,
    pub handles: Vec<Handle>,
    /// Сколько картинок не нашлось (нет файла в модели).
    pub missing_images: usize,
    pub missing_items: Vec<String>,
}

pub fn picture_move_matrix(p: &PictureMove) -> Affine {
    Affine::scale(p.scale, p.scale).post_rotate(p.rotate, 0.0, 0.0).post_translate(p.tx, p.ty)
}

fn bone_angle_deg(sx: f32, sy: f32, ex: f32, ey: f32) -> f32 {
    (((ey - sy) as f64).atan2((ex - sx) as f64)).to_degrees() as f32
}

fn render_unit(u: &PlayUnit, lib: &mut Library, scene_files: &BTreeMap<String, Vec<u8>>, out: &mut FrameRender) {
    let Some(item) = lib.item_for(&u.name, scene_files) else {
        if !out.missing_items.contains(&u.name) {
            out.missing_items.push(u.name.clone());
        }
        return;
    };
    let st: &UnitState = &u.state;
    let s = st.scale;
    // Кости и их вес (как UnlinkedLayerComparator: нет картинки → вес -1).
    let mut edges: Vec<(i64, usize, usize)> = Vec::new();
    for (ci, p) in st.points.iter().enumerate() {
        if p.is_base {
            continue;
        }
        let Some(pi) = p.parent.and_then(|id| st.index_of(id)) else { continue };
        let w = item
            .drawable(st.points[pi].id, p.id, st.flipped, st.assets_state)
            .map_or(-1, |a| a.weight);
        edges.push((w, pi, ci));
    }
    edges.sort_by_key(|e| e.0);

    let mut group = RenderGroup { unit: u.name.clone(), alpha: st.alpha, items: Vec::new() };
    for (_, pi, ci) in edges {
        let start = &st.points[pi];
        let end = &st.points[ci];
        let Some(asset) = item.drawable(start.id, end.id, st.flipped, st.assets_state) else { continue };
        let Some(_png) = item.image(&asset.bm) else {
            out.missing_images += 1;
            continue;
        };
        let ox = asset.x_offset * s;
        let oy = asset.y_offset * s;
        let angle = bone_angle_deg(start.x, start.y, end.x, end.y);
        let mut m = if !st.flipped || asset.native_flipped {
            Affine::scale(s, s).post_translate(start.x + ox, start.y + oy)
        } else {
            Affine::scale(s, -s).post_translate(start.x + ox, start.y - oy)
        };
        m = m.post_rotate(angle, start.x, start.y);
        if item.stretchable.contains(&end.id) {
            if let Some(rest) = item.rest.get(&end.id).copied().filter(|r| *r > 0.0) {
                let scale = rest * s;
                if scale > 0.0 {
                    let len = ((end.x - start.x) as f64).hypot((end.y - start.y) as f64) as f32 / scale;
                    if len != 1.0 {
                        m = m
                            .post_rotate(-angle, start.x, start.y)
                            .post_scale(len, 1.0, start.x, start.y)
                            .post_rotate(angle, start.x, start.y);
                    }
                }
            }
        }
        group.items.push(RenderItem { image: format!("{}|{}", item.key, asset.bm), m: m.to_array() });
    }
    if !group.items.is_empty() {
        out.groups.push(group);
    }
    for p in &st.points {
        out.handles.push(crate::render::Handle {
            unit: u.name.clone(),
            id: p.id,
            x: p.x,
            y: p.y,
            parent: p.parent,
            base: p.is_base,
        });
    }
}

/// Строит картинку кадра. Юниты рисуются по возрастанию `arrange` (устойчивая сортировка).
pub fn render_frame(
    pf: &PlayFrame,
    width: f32,
    height: f32,
    lib: &mut Library,
    scene_files: &BTreeMap<String, Vec<u8>>,
) -> FrameRender {
    let mut out = FrameRender {
        width,
        height,
        camera: picture_move_matrix(&pf.camera).to_array(),
        bg_matrix: picture_move_matrix(&pf.background).to_array(),
        ..Default::default()
    };
    match pf.bg_name.as_deref() {
        Some(c) if c.starts_with('#') => out.bg_color = Some(c.to_string()),
        Some(name) if !name.is_empty() => {
            out.bg_image = Some(name.to_string());
        }
        _ => out.bg_color = Some("#ffffff".into()),
    }
    let mut units: Vec<&PlayUnit> = pf.units.iter().collect();
    units.sort_by_key(|u| u.state.arrange);
    for u in units {
        render_unit(u, lib, scene_files, &mut out);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_matrix_is_scale_then_rotate_then_translate() {
        let m = picture_move_matrix(&PictureMove { scale: 2.0, rotate: 90.0, tx: 10.0, ty: 5.0 });
        let (x, y) = m.apply(1.0, 0.0);
        assert!((x - 10.0).abs() < 1e-4 && (y - 7.0).abs() < 1e-4, "{x} {y}");
        assert_eq!(picture_move_matrix(&PictureMove::default()), Affine::IDENTITY);
    }

    #[test]
    fn bone_angle_points_along_the_bone() {
        assert!((bone_angle_deg(0.0, 0.0, 10.0, 0.0)).abs() < 1e-4);
        assert!((bone_angle_deg(0.0, 0.0, 0.0, 10.0) - 90.0).abs() < 1e-4);
        assert!((bone_angle_deg(0.0, 0.0, -10.0, 0.0).abs() - 180.0).abs() < 1e-4);
    }
}
