//! Сессия редактирования одной сцены.

use crate::affine::Affine;
use crate::intern::Interners;
use crate::kinematics;
use crate::library::{remove_number, Library};
use crate::render::{picture_move_matrix, render_frame, FrameRender};
use dc_engine::camera::{tween as camera_tween, PictureMove};
use dc_engine::easing::Easing;
use dc_engine::state::UnitState;
use dc_engine::tween::{span_curve, unit_inbetween, AutoTweenRange, Span};
use dc_engine::timeline::{key_frame, LazyTimeline, PlayFrame};
use dc_formats::ati::Point;
use dc_formats::ats::{read_ats, write_ats, Ats, Frame, Scene, Unit};
use dc_formats::fbf::FbfAnimation;
use dc_formats::tweens::SpanKind;
use serde_json::{json, Value};
use std::collections::BTreeMap;

const SRC: &str = "editor";
/// Старый (наш собственный) атрибут сцены «кадров на одно состояние предмета».
/// Оригинал его не знает; при открытии переносим значение в `animations_v2.txt`.
const LEGACY_STATE_LIMIT_ATTR: &str = "auto_state_limit";
const MAX_UNDO: usize = 100;
/// Версия формата сцены, с которой приложение сохраняет новые сцены (самая новая в демо).
const SCENE_VERSION_CODE: i64 = 376;
pub const DEFAULT_INTERFRAMES: i64 = 24;
/// Растяжение костей мышью выключено (пункт 7 списка): атрибут `stretchable`
/// остаётся в файлах и учитывается при отрисовке, но редактор не меняет длину
/// кости жестом. Поставить `true`, чтобы вернуть прежнее поведение.
const STRETCH_ON_DRAG: bool = false;


#[derive(Clone)]
struct Snapshot {
    frames: Vec<Frame>,
    current: usize,
}

pub struct Session {
    pub ats: Ats,
    pub lib: Library,
    pub current: usize,
    pub name: String,
    pub dirty: bool,
    /// Идентификаторы имён картинок и юнитов для бинарного кадра.
    pub names: Interners,
    /// Скрывать ли служебные кости (у которых нет ни одной картинки).
    /// Это только вид редактора: в файлы сцены флаг не пишется.
    hide_service_bones: bool,
    timeline: Option<LazyTimeline>,
    clipboard: Option<Frame>,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn empty_frame(id: i64) -> Frame {
    Frame {
        id,
        bg: Some([1.0, 0.0, 0.0, 0.0]),
        camera: Some([1.0, 0.0, 0.0, 0.0]),
        bg_name: Some("#ffffff".into()),
        units: Vec::new(),
        attrs: BTreeMap::new(),
    }
}

fn is_base(p: &Point) -> bool {
    p.attrs.get("base").map_or(false, |v| v.trim() == "true")
}

impl Session {
    pub fn new_scene(width: f64, height: f64, name: &str) -> Session {
        let scene = Scene {
            version_code: SCENE_VERSION_CODE,
            width,
            height,
            interframes: DEFAULT_INTERFRAMES,
            no_interpolation: None,
            no_interpolation_frames: None,
            frames: vec![empty_frame(0)],
            attrs: BTreeMap::new(),
        };
        let metadata = json!({
            "audioFormat": 1,
            "mAppName": "com.zalivka.animation2",
            "mAppVersion": "0.5.41",
            "mAuthor": "<no author>",
            "mContentVersion": 0,
            "mCreatedAt": now_ms(),
            "mName": name,
            "speechUsed": false
        });
        let mut ats = Ats {
            scene,
            metadata: Some(metadata),
            animations: Some(json!([])),
            order: Vec::new(),
            files: BTreeMap::new(),
        };
        ats.update_model_xml();
        for (f, body) in [("metadata.txt", "{}"), ("animations_v2.txt", "[]")] {
            ats.files.insert(f.to_string(), body.as_bytes().to_vec());
            ats.order.push(f.to_string());
        }
        dc_log::info(SRC, format!("Новая сцена «{name}» {width}×{height}"));
        Session {
            ats,
            lib: Library::new(),
            current: 0,
            name: name.to_string(),
            dirty: true,
            names: Interners::default(),
            hide_service_bones: false,
            timeline: None,
            clipboard: None,
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }

    pub fn open(bytes: &[u8], fallback_name: &str) -> Result<Session, String> {
        let ats = read_ats(bytes)?;
        let name = ats.name().unwrap_or(fallback_name).to_string();
        if ats.scene.frames.is_empty() {
            return Err("в сцене нет ни одного кадра".into());
        }
        let mut ats = ats;
        migrate_legacy_animations(&mut ats);
        dc_log::info(SRC, format!("Открыта сцена «{name}», кадров {}", ats.scene.frames.len()));
        Ok(Session {
            ats,
            lib: Library::new(),
            current: 0,
            name,
            dirty: false,
            names: Interners::default(),
            hide_service_bones: false,
            timeline: None,
            clipboard: None,
            undo: Vec::new(),
            redo: Vec::new(),
        })
    }

    pub fn save(&mut self) -> Result<Vec<u8>, String> {
        self.ats.update_model_xml();
        if let Some(m) = &mut self.ats.metadata {
            if let Some(o) = m.as_object_mut() {
                o.insert("mName".into(), Value::String(self.name.clone()));
            }
            let bytes = serde_json::to_vec(m).map_err(|e| e.to_string())?;
            if !self.ats.files.contains_key("metadata.txt") {
                self.ats.order.push("metadata.txt".into());
            }
            self.ats.files.insert("metadata.txt".into(), bytes);
        }
        if let Some(a) = &self.ats.animations {
            let bytes = serde_json::to_vec(a).map_err(|e| e.to_string())?;
            if !self.ats.files.contains_key("animations_v2.txt") {
                self.ats.order.push("animations_v2.txt".into());
            }
            self.ats.files.insert("animations_v2.txt".into(), bytes);
        }
        let out = write_ats(&self.ats)?;
        self.dirty = false;
        dc_log::info(SRC, format!("Сцена «{}» сохранена, {} байт", self.name, out.len()));
        Ok(out)
    }

    // ----- недоступные снаружи помощники -----

    fn snapshot(&self) -> Snapshot {
        Snapshot { frames: self.ats.scene.frames.clone(), current: self.current }
    }

    fn push_undo(&mut self) {
        let s = self.snapshot();
        self.undo.push(s);
        if self.undo.len() > MAX_UNDO {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    fn changed(&mut self) {
        self.dirty = true;
        self.timeline = None;
    }

    fn renumber(&mut self) {
        for (i, f) in self.ats.scene.frames.iter_mut().enumerate() {
            f.id = i as i64;
        }
    }

    fn frame_mut(&mut self) -> &mut Frame {
        let i = self.current.min(self.ats.scene.frames.len() - 1);
        &mut self.ats.scene.frames[i]
    }

    fn unit_mut(&mut self, name: &str) -> Result<&mut Unit, String> {
        self.frame_mut()
            .units
            .iter_mut()
            .find(|u| u.name == name)
            .ok_or_else(|| format!("на этом кадре нет юнита «{name}»"))
    }

    // ----- кадры -----

    pub fn frame_count(&self) -> usize {
        self.ats.scene.frames.len()
    }

    pub fn select_frame(&mut self, i: usize) -> Result<(), String> {
        if i >= self.frame_count() {
            return Err(format!("кадра {i} нет, всего {}", self.frame_count()));
        }
        self.current = i;
        Ok(())
    }

    /// Копия текущего кадра вставляется после него и становится текущей.
    pub fn add_frame(&mut self) {
        self.push_undo();
        let copy = self.ats.scene.frames[self.current].clone();
        self.ats.scene.frames.insert(self.current + 1, copy);
        self.current += 1;
        self.renumber();
        self.changed();
    }

    /// Вставляет `count` настоящих промежуточных кадров между текущим и следующим кадром.
    ///
    /// Позы считает движок (с учётом авто-твинов), исходные кадры не меняются, движение
    /// раскладывается равномерно: при трёх кадрах это 25%, 50% и 75% пути.
    pub fn insert_inbetweens(&mut self, count: usize) -> Result<usize, String> {
        if count == 0 || count > 24 {
            return Err("промежуточных кадров — от 1 до 24".into());
        }
        let i = self.current.min(self.frame_count().saturating_sub(1));
        if i + 1 >= self.frame_count() {
            return Err("промежуточные вставляются между текущим и следующим кадром — следующего нет".into());
        }
        let tweens = crate::tweens::manager_from_ats(&self.ats);
        let a = key_frame(i, i, &self.ats.scene.frames[i])?;
        let b = key_frame(i + 1, i + 1, &self.ats.scene.frames[i + 1])?;
        let step = (count + 1) as f32;
        let mut made: Vec<Frame> = Vec::with_capacity(count);
        for k in 1..=count {
            let t = k as f32 / step;
            let mut frame = self.ats.scene.frames[i].clone();
            frame.id = i as i64;
            frame.units.clear();
            for ua in &a.units {
                let Some(ub) = b.units.iter().find(|u| u.name == ua.name) else {
                    continue;
                };
                let state = match unit_inbetween(&tweens, &ua.name, i, &ua.state, &ub.state, t) {
                    Ok(st) => st,
                    Err(e) => {
                        dc_log::warn(SRC, format!("кадр {i}→{}: юнит «{}» не интерполирован: {e}", i + 1, ua.name));
                        ua.state.clone()
                    }
                };
                let Some(mut unit) = self.ats.scene.frames[i].units.iter().find(|u| u.name == ua.name).cloned() else {
                    continue;
                };
                state.apply_to_unit(&mut unit)?;
                unit.scale = state.scale as f64;
                unit.alpha = state.alpha as f64;
                unit.flipped = state.flipped;
                unit.arrange = state.arrange;
                unit.state = Some(state.assets_state);
                frame.units.push(unit);
            }
            let (easing, strength, frequency, local) = span_curve(tweens.camera_span(i, i + 1), i, t);
            let camera = camera_tween(&a.camera, &b.camera, easing, strength, frequency, local);
            frame.camera = Some([camera.scale as f64, camera.rotate as f64, camera.tx as f64, camera.ty as f64]);
            if a.bg_name == b.bg_name {
                let (be, bs, bf, bt) = span_curve(tweens.background_span(i, i + 1), i, t);
                let bg = camera_tween(&a.background, &b.background, be, bs, bf, bt);
                frame.bg = Some([bg.scale as f64, bg.rotate as f64, bg.tx as f64, bg.ty as f64]);
            }
            made.push(frame);
        }
        self.push_undo();
        for (n, frame) in made.into_iter().enumerate() {
            self.ats.scene.frames.insert(i + 1 + n, frame);
        }
        self.renumber();
        crate::tweens::shift_after_insert(&mut self.ats, i, count);
        self.current = i + 1;
        self.changed();
        dc_log::info(SRC, format!("вставлено промежуточных кадров: {count} между {i} и {}", i + 1));
        Ok(count)
    }

    pub fn delete_frame(&mut self) -> Result<(), String> {
        if self.frame_count() <= 1 {
            return Err("нельзя удалить единственный кадр".into());
        }
        self.push_undo();
        self.ats.scene.frames.remove(self.current);
        self.current = self.current.min(self.frame_count() - 1);
        self.renumber();
        self.changed();
        Ok(())
    }

    // ----- юниты -----

    fn unique_name(&self, base: &str) -> String {
        let used = |n: &str| self.ats.scene.frames.iter().any(|f| f.units.iter().any(|u| u.name == n));
        if !used(base) {
            return base.to_string();
        }
        (1..)
            .map(|n| format!("{base}#{n}"))
            .find(|n| !used(n))
            .unwrap_or_else(|| base.to_string())
    }

    /// Добавляет модель из пака в центр сцены на текущем кадре (как в оригинале: фигура ставится
    /// на выделенный диапазон кадров, по умолчанию это один текущий кадр).
    pub fn add_unit(&mut self, pack: &str, sname: &str) -> Result<String, String> {
        let bytes = self
            .lib
            .pack_item_bytes(pack, sname)
            .ok_or_else(|| format!("в паке «{pack}» нет модели «{sname}»"))?;
        let ati = dc_formats::ati::read_ati(&bytes)?;
        let scale = ati.scale().unwrap_or(1.0);
        let base = ati
            .points
            .iter()
            .find(|p| is_base(p))
            .ok_or("у модели нет базовой точки")?;
        let (cx, cy) = (self.ats.scene.width / 2.0, self.ats.scene.height / 2.0);
        let points: Vec<Point> = ati
            .points
            .iter()
            .map(|p| {
                let mut attrs = p.attrs.clone();
                for k in ["id", "x", "y", "par"] {
                    attrs.remove(k);
                }
                Point {
                    id: p.id,
                    x: cx + (p.x - base.x) * scale,
                    y: cy + (p.y - base.y) * scale,
                    parent: p.parent,
                    attrs,
                }
            })
            .collect();
        let full = format!("{pack}:{sname}");
        let name = self.unique_name(&full);
        let arrange = self
            .ats
            .scene
            .frames
            .iter()
            .flat_map(|f| f.units.iter().map(|u| u.arrange))
            .max()
            .map_or(0, |m| m + 1);
        let unit = Unit {
            name: name.clone(),
            kind: Some("unit".into()),
            flipped: false,
            arrange,
            scale,
            alpha: 1.0,
            state: Some(0),
            points,
            attrs: BTreeMap::new(),
        };
        UnitState::from_unit(&unit).map_err(|e| format!("модель «{full}» не подходит: {e}"))?;
        self.push_undo();
        let path = format!("{pack}/items/{sname}.ati");
        if !self.ats.files.contains_key(&path) {
            self.ats.order.push(path.clone());
            self.ats.files.insert(path, bytes);
        }
        let at = self.current.min(self.frame_count() - 1);
        self.ats.scene.frames[at].units.push(unit);
        self.lib.clear_cache();
        self.changed();
        dc_log::info(SRC, format!("Добавлен юнит «{name}» на кадр {at}"));
        Ok(name)
    }

    /// Убирает юнит с текущего кадра.
    pub fn remove_unit(&mut self, name: &str) -> Result<(), String> {
        self.unit_mut(name)?;
        self.push_undo();
        self.frame_mut().units.retain(|u| u.name != name);
        self.changed();
        Ok(())
    }

    /// Копия юнита рядом с оригиналом (на текущем кадре): кнопка «КОПИР.».
    pub fn duplicate_unit(&mut self, name: &str) -> Result<String, String> {
        let src = self.unit_mut(name)?.clone();
        let key = remove_number(name).to_string();
        let new_name = self.unique_name(&key);
        self.push_undo();
        let mut copy = src;
        copy.name = new_name.clone();
        copy.arrange += 1;
        for p in &mut copy.points {
            p.x += 24.0;
            p.y += 24.0;
        }
        self.frame_mut().units.push(copy);
        self.changed();
        Ok(new_name)
    }

    /// Выбирает «кадр предмета» (набор картинок, `state`).
    pub fn set_state(&mut self, name: &str, state: i64) -> Result<(), String> {
        let key = remove_number(name).to_string();
        let states = self
            .lib
            .item_for(&key, &self.ats.files)
            .map(|it| it.states())
            .ok_or_else(|| format!("модель «{key}» не найдена"))?;
        if !states.contains(&state) {
            return Err(format!("у предмета нет кадра {state}"));
        }
        self.push_undo();
        self.unit_mut(name)?.state = Some(state);
        self.changed();
        Ok(())
    }

    /// Сведения о предмете для окна «Информация о предмете».
    pub fn unit_info(&mut self, name: &str) -> Result<Value, String> {
        let (scale_now, state, flipped, alpha) = {
            let u = self.unit_mut(name)?;
            (u.scale, u.state.unwrap_or(0), u.flipped, u.alpha)
        };
        let key = remove_number(name).to_string();
        let (pack, sname) = key.split_once(':').map(|(a, b)| (a.to_string(), b.to_string())).unwrap_or_default();
        let mut v = json!({
            "name": name,
            "key": key,
            "pack": pack,
            "item": sname,
            "scale_now": scale_now,
            "state": state,
            "flipped": flipped,
            "alpha": alpha,
            "found": false
        });
        if let Some(it) = self.lib.item_for(&key, &self.ats.files) {
            let states = it.states();
            let multiframed = it.ati.meta.as_ref().and_then(|m| m.get("multiframed")).map_or(false, |x| {
                x.as_bool().unwrap_or_else(|| x.as_str().map_or(false, |t| t.eq_ignore_ascii_case("true")))
            });
            v["found"] = json!(true);
            v["item_name"] = json!(it.ati.name().unwrap_or(&sname));
            v["author"] = json!(it.ati.author().unwrap_or(""));
            v["scale_default"] = json!(it.ati.scale().unwrap_or(1.0));
            v["states"] = json!(states);
            v["frames"] = json!(states.len());
            v["multiframed"] = json!(multiframed || states.len() > 1);
        }
        if let Some(p) = self.lib.pack_info(&pack) {
            v["pack_human"] = json!(p.human_name);
            if let Some((_, _, set)) = p.items.iter().find(|(s, _, _)| *s == sname) {
                v["set"] = json!(set);
            }
        }
        Ok(v)
    }

    // ----- буфер кадра -----

    pub fn copy_frame(&mut self) {
        self.clipboard = Some(self.ats.scene.frames[self.current.min(self.frame_count() - 1)].clone());
    }

    pub fn has_clipboard(&self) -> bool {
        self.clipboard.is_some()
    }

    /// Заменяет содержимое текущего кадра скопированным.
    pub fn paste_frame(&mut self) -> Result<(), String> {
        let src = self.clipboard.clone().ok_or("буфер пуст: сначала скопируйте кадр")?;
        self.push_undo();
        let f = self.frame_mut();
        let id = f.id;
        *f = src;
        f.id = id;
        self.changed();
        Ok(())
    }

    /// Вызвать один раз в начале жеста: запоминает состояние для отмены.
    pub fn begin_edit(&mut self) {
        self.push_undo();
    }

    pub fn drag_point(&mut self, unit: &str, id: i64, x: f64, y: f64) -> Result<bool, String> {
        let key = remove_number(unit).to_string();
        let stretchable = STRETCH_ON_DRAG
            && self
                .lib
                .item_for(&key, &self.ats.files)
                .map_or(false, |it| it.stretchable.contains(&id));
        let u = self.unit_mut(unit)?;
        let moved = kinematics::drag_point(&mut u.points, id, x, y, stretchable);
        if moved {
            self.changed();
        }
        Ok(moved)
    }

    pub fn flip_unit(&mut self, name: &str) -> Result<(), String> {
        self.push_undo();
        let u = self.unit_mut(name)?;
        let bx = u.points.iter().find(|p| is_base(p)).map(|p| p.x).ok_or("нет базовой точки")?;
        for p in &mut u.points {
            p.x = bx - (p.x - bx);
        }
        u.flipped = !u.flipped;
        self.changed();
        Ok(())
    }

    /// Умножает масштаб юнита на `k` (вокруг базовой точки).
    pub fn scale_unit(&mut self, name: &str, k: f32) -> Result<(), String> {
        if !(k.is_finite() && k > 0.0) {
            return Err("масштаб должен быть положительным".into());
        }
        let u = self.unit_mut(name)?;
        let mut st = UnitState::from_unit(u)?;
        let b = st.base().ok_or("нет базовой точки")?.clone();
        let target = (st.scale * k).max(0.02).min(20.0);
        st.scale_at(b.x, b.y, target);
        st.apply_to_unit(u)?;
        self.changed();
        Ok(())
    }

    pub fn set_alpha(&mut self, name: &str, alpha: f32) -> Result<(), String> {
        let u = self.unit_mut(name)?;
        u.alpha = alpha.max(0.0).min(1.0) as f64;
        self.changed();
        Ok(())
    }

    /// Та же прозрачность во всех кадрах сцены — только для этого юнита
    /// (у копий `#N` имя своё). Возвращает число кадров, где юнит был найден.
    pub fn set_alpha_all_frames(&mut self, name: &str, alpha: f32) -> Result<usize, String> {
        let a = alpha.max(0.0).min(1.0) as f64;
        self.push_undo();
        let mut n = 0usize;
        for f in self.ats.scene.frames.iter_mut() {
            for u in f.units.iter_mut() {
                if u.name == name {
                    u.alpha = a;
                    n += 1;
                }
            }
        }
        if n == 0 {
            self.undo.pop();
            return Err(format!("юнита «{name}» нет ни в одном кадре"));
        }
        self.changed();
        Ok(n)
    }

    /// PNG логотипа пака из `.atp` — для списка «Добавить» (пункт 4).
    pub fn pack_logo(&self, pack: &str) -> Option<Vec<u8>> {
        self.lib.pack_logo(pack)
    }

    /// Слои сцены в порядке отрисовки (снизу вверх) — для списка без выделения.
    pub fn layer_list(&self, selected: Option<&str>) -> Value {
        let f = &self.ats.scene.frames[self.current.min(self.frame_count() - 1)];
        let mut units: Vec<&Unit> = f.units.iter().collect();
        units.sort_by_key(|u| u.arrange);
        json!(
            units
                .iter()
                .enumerate()
                .map(|(i, u)| json!({
                    "index": i,
                    "name": u.name,
                    "arrange": u.arrange,
                    "alpha": u.alpha,
                    "selected": selected == Some(u.name.as_str()),
                }))
                .collect::<Vec<_>>()
        )
    }

    /// Двигает юнит по слоям: `delta` > 0 — выше.
    pub fn arrange_unit(&mut self, name: &str, delta: i64) -> Result<(), String> {
        self.push_undo();
        let u = self.unit_mut(name)?;
        u.arrange += delta;
        self.changed();
        Ok(())
    }

    // ----- камера -----

    pub fn camera(&self) -> PictureMove {
        let f = &self.ats.scene.frames[self.current.min(self.frame_count() - 1)];
        f.camera.map(PictureMove::from_array).unwrap_or_default()
    }

    /// Накладывает на камеру текущего кадра жест: сдвиг (dx, dy) в единицах сцены, масштаб `k`
    /// и поворот в градусах вокруг точки (px, py) итогового кадра.
    pub fn transform_camera(&mut self, dx: f32, dy: f32, k: f32, rot_deg: f32, px: f32, py: f32) -> Result<(), String> {
        if !(k.is_finite() && k > 0.0 && dx.is_finite() && dy.is_finite() && rot_deg.is_finite()) {
            return Err("некорректный жест камеры".into());
        }
        let cur = picture_move_matrix(&self.camera());
        let delta = Affine::IDENTITY.post_scale(k, k, px, py).post_rotate(rot_deg, px, py).post_translate(dx, dy);
        let m = cur.then(&delta);
        let scale = (m.a as f64).hypot(m.b as f64) as f32;
        if scale < 0.05 || scale > 20.0 {
            return Ok(());
        }
        let rotate = (m.b as f64).atan2(m.a as f64).to_degrees() as f32;
        let pm = PictureMove { scale, rotate, tx: m.tx, ty: m.ty };
        self.frame_mut().camera = Some([pm.scale as f64, pm.rotate as f64, pm.tx as f64, pm.ty as f64]);
        self.changed();
        Ok(())
    }

    pub fn reset_camera(&mut self) {
        self.push_undo();
        self.frame_mut().camera = Some([1.0, 0.0, 0.0, 0.0]);
        self.changed();
    }

    // ----- отмена и повтор -----

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        let Some(s) = self.undo.pop() else { return false };
        let now = self.snapshot();
        self.redo.push(now);
        self.ats.scene.frames = s.frames;
        self.current = s.current.min(self.ats.scene.frames.len() - 1);
        self.changed();
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(s) = self.redo.pop() else { return false };
        let now = self.snapshot();
        self.undo.push(now);
        self.ats.scene.frames = s.frames;
        self.current = s.current.min(self.ats.scene.frames.len() - 1);
        self.changed();
        true
    }

    // ----- отрисовка -----

    /// Текущий ключевой кадр в редакторе.
    pub fn render_edit(&mut self) -> Result<FrameRender, String> {
        let i = self.current.min(self.frame_count() - 1);
        let mut pf = key_frame(i, i, &self.ats.scene.frames[i])?;
        self.prepare_frame(&mut pf, false);
        let (w, h) = (self.ats.scene.width as f32, self.ats.scene.height as f32);
        Ok(render_frame(
            &pf,
            w,
            h,
            &mut self.lib,
            &self.ats.files,
            &mut self.names,
            true,
            self.hide_service_bones,
        ))
    }

    /// Общая подготовка кадра к отрисовке: привязка точек и покадровая
    /// анимация предметов (пункты 3, 6, 9 списка).
    fn prepare_frame(&mut self, pf: &mut PlayFrame, with_fbf: bool) {
        dc_engine::attach::resolve_slaves(pf);
        if with_fbf {
            // Покадровая анимация — только на воспроизведении: в редакторе
            // картинка должна соответствовать `state` из файла.
            self.apply_fbf(pf);
        }
    }

    /// Внутренние картинки предмета (номера `state`) — для панели покадровой анимации.
    pub fn item_states(&mut self, unit: &str) -> Result<Vec<i64>, String> {
        let item = self
            .lib
            .item_for(unit, &self.ats.files)
            .ok_or_else(|| format!("модель юнита «{unit}» не найдена"))?;
        Ok(item.states())
    }

    /// Покадровые анимации сцены (`animations_v2.txt`, порт `units.FBFAnimation`).
    pub fn fbf_list(&self) -> Result<Vec<FbfAnimation>, String> {
        dc_formats::fbf::read(&self.ats)
    }

    /// Задать/заменить анимацию юнита: диапазон кадров сцены (по `id`), период 1–20, повтор.
    pub fn fbf_set(&mut self, unit: &str, start: i64, end: i64, period: i64, loop_on: bool) -> Result<(), String> {
        if unit.trim().is_empty() {
            return Err("не указан юнит".into());
        }
        let ids: Vec<i64> = self.ats.scene.frames.iter().map(|f| f.id).collect();
        for v in [start, end] {
            if v != dc_formats::fbf::NO_BOUND && !ids.contains(&v) {
                return Err(format!("кадра {v} нет в сцене"));
            }
        }
        if start != dc_formats::fbf::NO_BOUND && end != dc_formats::fbf::NO_BOUND && start > end {
            return Err("начало диапазона позже конца".into());
        }
        if !(dc_formats::fbf::MIN_PERIOD..=dc_formats::fbf::MAX_PERIOD).contains(&period) {
            return Err(format!(
                "период {period} вне диапазона {}…{}",
                dc_formats::fbf::MIN_PERIOD,
                dc_formats::fbf::MAX_PERIOD
            ));
        }
        self.push_undo();
        let mut list = dc_formats::fbf::read(&self.ats)?;
        list.retain(|a| a.unitname != unit);
        list.push(FbfAnimation::new(unit, start, end, period, loop_on));
        dc_formats::fbf::write(&mut self.ats, &list)?;
        self.changed();
        Ok(())
    }

    /// Убрать анимацию юнита. Возвращает `true`, если она была.
    pub fn fbf_remove(&mut self, unit: &str) -> Result<bool, String> {
        let mut list = dc_formats::fbf::read(&self.ats)?;
        let before = list.len();
        list.retain(|a| a.unitname != unit);
        if list.len() == before {
            return Ok(false);
        }
        self.push_undo();
        dc_formats::fbf::write(&mut self.ats, &list)?;
        self.changed();
        Ok(true)
    }

    /// Проставляет картинки юнитов по покадровой анимации для этого кадра.
    ///
    /// Как в оригинале (`OngoingAnimations.startAnimationFor` + `Unit.nextState`):
    /// анимация работает, пока кадр попадает в диапазон (по ключевым кадрам),
    /// картинка меняется каждые `period` кадров воспроизведения, порядок —
    /// по возрастанию `state`; с флагом `loop` картинки чередуются
    /// «вперёд-назад», без него идут по кругу только вперёд.
    ///
    /// Трогаем только те юниты, у которых есть запись в `animations_v2.txt`
    /// и больше одной картинки: остальные остаются как в файле сцены.
    fn apply_fbf(&mut self, pf: &mut PlayFrame) {
        if pf.units.is_empty() {
            return;
        }
        let Ok(anims) = dc_formats::fbf::read(&self.ats) else {
            dc_log::warn(SRC, "animations_v2.txt не разобран: покадровая анимация пропущена");
            return;
        };
        if anims.is_empty() {
            return;
        }
        // Кадр воспроизведения → номер кадра внутри диапазона. В таймлайне
        // после каждого ключевого кадра идёт `interframes` промежуточных,
        // поэтому ключевой кадр `k` начинается с кадра `k * (interframes + 1)`.
        let span = (self.ats.scene.interframes.max(0) as usize) + 1;
        let key = pf.key_index;
        for u in pf.units.iter_mut() {
            let Some(anim) = anims.iter().find(|a| a.unitname == u.name) else { continue };
            if !anim.covers_index(key) {
                continue;
            }
            let Some(item) = self.lib.item_for(&u.name, &self.ats.files) else { continue };
            let states = item.states();
            if states.len() < 2 {
                continue;
            }
            let first_key = if anim.start_frame_id < 0 { 0 } else { anim.start_frame_id as usize };
            let start_movie = first_key * span;
            let offset = pf.index.saturating_sub(start_movie);
            let idx = anim.picture_index(offset, states.len()).min(states.len() - 1);
            u.state.assets_state = states[idx];
        }
    }

    /// Скрывать ли кости без картинки (служебные). Возвращает новое значение.
    pub fn set_hide_service_bones(&mut self, hide: bool) -> bool {
        self.hide_service_bones = hide;
        hide
    }

    pub fn hide_service_bones(&self) -> bool {
        self.hide_service_bones
    }

    fn ensure_timeline(&mut self) -> Result<(), String> {
        if self.timeline.is_none() {
            let tweens = crate::tweens::manager_from_ats(&self.ats);
            self.timeline = Some(LazyTimeline::with_tweens(&self.ats.scene, tweens)?);
        }
        Ok(())
    }

    // ----- авто-твины -----

    /// Диапазоны авто-твинов сцены — для экрана TWEEN.
    pub fn tween_list(&self) -> Value {
        crate::tweens::list_json(&crate::tweens::manager_from_ats(&self.ats))
    }

    /// Создаёт диапазон авто-твина и сразу сохраняет его в побочный файл сцены.
    pub fn tween_set(
        &mut self,
        kind: &str,
        unit: Option<&str>,
        from: usize,
        to: usize,
        easing: &str,
        strength: f32,
        frequency: Option<f32>,
    ) -> Result<(), String> {
        let kind = crate::tweens::kind_from_name(kind)?;
        let curve = Easing::from_name(easing).ok_or_else(|| format!("кривая «{easing}» неизвестна"))?;
        if to <= from {
            return Err(format!("конец диапазона {to} должен быть правее начала {from}"));
        }
        let frames = self.frame_count();
        if to >= frames {
            return Err(format!("кадр {to} за пределами сцены: всего кадров {frames}"));
        }
        let mut span = Span::new(from, to).with_easing(curve, strength.clamp(0.0, 1.0));
        if let Some(f) = frequency {
            span = span.with_frequency(f);
        }
        let mut manager = crate::tweens::manager_from_ats(&self.ats);
        match kind {
            SpanKind::Unit => {
                let unit = unit.ok_or("для диапазона юнита нужно имя юнита")?;
                manager.register_unit(AutoTweenRange::new(unit, span))?;
            }
            SpanKind::Camera => manager.register_camera(span)?,
            SpanKind::Background => manager.register_background(span)?,
        }
        crate::tweens::save_kind(&mut self.ats, &manager, kind);
        dc_log::info(
            SRC,
            format!("авто-твин: {} {from}..{to} {easing} ({strength:.2})", crate::tweens::kind_name(kind)),
        );
        self.changed();
        Ok(())
    }

    /// Удаляет диапазон авто-твина (и его запись в файле сцены).
    pub fn tween_remove(&mut self, kind: &str, unit: Option<&str>, from: usize, to: usize) -> Result<(), String> {
        let kind = crate::tweens::kind_from_name(kind)?;
        let manager = crate::tweens::manager_from_ats(&self.ats);
        let rest = crate::tweens::manager_without(&manager, kind, unit, from, to);
        if rest.len() == manager.len() {
            return Err(format!("диапазона {from}..{to} нет"));
        }
        crate::tweens::save_kind(&mut self.ats, &rest, kind);
        self.changed();
        Ok(())
    }

    pub fn playback_len(&mut self) -> Result<usize, String> {
        self.ensure_timeline()?;
        Ok(self.timeline.as_ref().map_or(0, |t| t.len()))
    }

    /// Кадр воспроизведения: ключевые и промежуточные, с камерой.
    pub fn render_playback(&mut self, i: usize) -> Result<FrameRender, String> {
        self.ensure_timeline()?;
        let t = self.timeline.as_ref().ok_or("нет таймлайна")?;
        let mut pf = t.frame(i).ok_or_else(|| format!("кадра воспроизведения {i} нет"))?;
        let (w, h) = (t.width, t.height);
        self.prepare_frame(&mut pf, true);
        Ok(render_frame(
            &pf,
            w,
            h,
            &mut self.lib,
            &self.ats.files,
            &mut self.names,
            false,
            self.hide_service_bones,
        ))
    }

    /// Ключевой кадр, к которому относится кадр воспроизведения `i` (для подсветки в ленте).
    pub fn playback_key_index(&mut self, i: usize) -> Result<usize, String> {
        self.ensure_timeline()?;
        let t = self.timeline.as_ref().ok_or("нет таймлайна")?;
        Ok(t.key_index(i))
    }

    /// PNG картинки по числовому идентификатору из бинарного кадра.
    pub fn image_by_id(&mut self, id: u32) -> Option<Vec<u8>> {
        let name = self.names.images.get(id)?.to_string();
        self.image(&name)
    }

    /// PNG картинки по строке `ключ|файл`.
    pub fn image(&mut self, id: &str) -> Option<Vec<u8>> {
        let (key, bm) = id.split_once('|')?;
        // Фон сцены (`bg="картинка.png"`) лежит в корне контейнера сцены, а не в модели.
        if key == "@scene" {
            return self.ats.files.get(bm).cloned();
        }
        let item = self.lib.item_for(key, &self.ats.files)?;
        item.image(bm).map(|b| b.to_vec())
    }

    // ----- состояние для интерфейса -----

    pub fn state_json(&self) -> Value {
        let i = self.current.min(self.frame_count() - 1);
        let f = &self.ats.scene.frames[i];
        let units: Vec<Value> = f
            .units
            .iter()
            .map(|u| {
                json!({
                    "name": u.name,
                    "flipped": u.flipped,
                    "scale": u.scale,
                    "alpha": u.alpha,
                    "arrange": u.arrange
                })
            })
            .collect();
        let packs: Vec<Value> = self
            .lib
            .packs()
            .iter()
            .map(|p| {
                json!({
                    "name": p.name,
                    "human_name": p.human_name,
                    "author": p.author,
                    "has_logo": p.has_logo,
                    "items": p.items.iter().map(|(s, full, set)| json!({"sname": s, "fullname": full, "set": set})).collect::<Vec<_>>()
                })
            })
            .collect();
        let cam = self.camera();
        json!({
            "name": self.name,
            "width": self.ats.scene.width,
            "height": self.ats.scene.height,
            "interframes": self.ats.scene.interframes,
            "frames": self.frame_count(),
            "current": i,
            "units": units,
            "packs": packs,
            "fbf": self.fbf_list().unwrap_or_default(),
            "hide_service_bones": self.hide_service_bones,
            "camera": [cam.scale, cam.rotate, cam.tx, cam.ty],
            "can_undo": self.can_undo(),
            "can_redo": self.can_redo(),
            "can_paste": self.has_clipboard(),
            "dirty": self.dirty
        })
    }
}

/// Перенос «старых анимаций» в формат оригинала (`animations_v2.txt`).
///
/// Раньше (до появления настоящего формата) авто-смена кадров предмета хранилась
/// в атрибуте сцены `auto_state_limit` — «сколько кадров держится одна картинка»
/// для всех предметов сразу. Оригинал так не умеет: у него анимация заводится
/// каждому юниту отдельно. Чтобы сцены, сохранённые старыми сборками, не теряли
/// настройку, при открытии раскладываем её по юнитам, у которых больше одной
/// картинки: диапазон — вся сцена, период — прежний лимит, без чередования.
fn migrate_legacy_animations(ats: &mut Ats) {
    if !dc_formats::fbf::read(ats).unwrap_or_default().is_empty() {
        return;
    }
    let limit: i64 = match ats.scene.attrs.get(LEGACY_STATE_LIMIT_ATTR).and_then(|v| v.trim().parse().ok()) {
        Some(v) if v > 0 => v,
        _ => return,
    };
    let period = limit.clamp(dc_formats::fbf::MIN_PERIOD, dc_formats::fbf::MAX_PERIOD);
    let mut names: Vec<String> = Vec::new();
    for f in &ats.scene.frames {
        for u in &f.units {
            if !names.contains(&u.name) {
                names.push(u.name.clone());
            }
        }
    }
    let anims: Vec<FbfAnimation> = names
        .iter()
        .map(|n| FbfAnimation::new(n, dc_formats::fbf::NO_BOUND, dc_formats::fbf::NO_BOUND, period, false))
        .collect();
    if anims.is_empty() {
        return;
    }
    match dc_formats::fbf::write(ats, &anims) {
        Ok(()) => dc_log::info(
            SRC,
            format!("старая анимация (лимит {limit}) перенесена в animations_v2.txt: юнитов {}", anims.len()),
        ),
        Err(e) => dc_log::warn(SRC, format!("старую анимацию перенести не удалось: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dc_formats::ats::Unit as SUnit;

    fn arm_unit(name: &str) -> SUnit {
        let mk = |id: i64, x: f64, y: f64, par: Option<i64>, base: bool| {
            let mut attrs = BTreeMap::new();
            if base {
                attrs.insert("base".to_string(), "true".to_string());
            }
            Point { id, x, y, parent: par, attrs }
        };
        SUnit {
            name: name.into(),
            kind: Some("unit".into()),
            flipped: false,
            arrange: 1,
            scale: 1.0,
            alpha: 1.0,
            state: Some(0),
            points: vec![mk(1, 100.0, 100.0, None, true), mk(2, 110.0, 100.0, Some(1), false), mk(3, 120.0, 100.0, Some(2), false)],
            attrs: BTreeMap::new(),
        }
    }

    fn session_with_unit() -> Session {
        let mut s = Session::new_scene(480.0, 320.0, "t");
        s.ats.scene.frames[0].units.push(arm_unit("p:arm"));
        s
    }

    /// Юнит из двух точек: базовая и ведомая (`attachable`/`attached`).
    fn slave_unit(name: &str, master: &str, x: f64, y: f64) -> SUnit {
        let mut base = BTreeMap::new();
        base.insert("base".to_string(), "true".to_string());
        let mut slave = BTreeMap::new();
        slave.insert("attachable".to_string(), "slave".to_string());
        slave.insert("attached".to_string(), format!("{master}&2"));
        SUnit {
            name: name.into(),
            kind: Some("unit".into()),
            flipped: false,
            arrange: 2,
            scale: 1.0,
            alpha: 1.0,
            state: Some(0),
            points: vec![
                Point { id: 1, x, y, parent: None, attrs: base },
                Point { id: 5, x: x + 5.0, y, parent: Some(1), attrs: slave },
            ],
            attrs: BTreeMap::new(),
        }
    }

    #[test]
    fn slave_point_attrs_survive_save_and_reopen() {
        let mut s = Session::new_scene(480.0, 320.0, "крепление");
        s.ats.scene.frames[0].units.push(arm_unit("p:arm"));
        s.ats.scene.frames[0].units.push(slave_unit("p:hand#1", "p:arm", 300.0, 200.0));
        let bytes = s.save().unwrap();
        let back = Session::open(&bytes, "x").unwrap();
        let u = back.ats.scene.frames[0].units.iter().find(|u| u.name == "p:hand#1").unwrap();
        let p = u.points.iter().find(|p| p.id == 5).unwrap();
        assert_eq!(p.attrs.get("attachable").map(|s| s.as_str()), Some("slave"));
        assert_eq!(p.attrs.get("attached").map(|s| s.as_str()), Some("p:arm&2"));
    }

    #[test]
    fn fbf_animation_is_written_to_the_scene_and_survives_save() {
        let mut s = session_with_unit();
        s.add_frame();
        assert!(s.fbf_list().unwrap().is_empty());
        s.fbf_set("p:arm", 0, 1, 3, true).unwrap();
        let list = s.fbf_list().unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].period, 3);
        let bytes = s.save().unwrap();
        let back = Session::open(&bytes, "x").unwrap();
        let list = back.fbf_list().unwrap();
        assert_eq!(list.len(), 1, "анимация переживает сохранение");
        assert_eq!(list[0].unitname, "p:arm");
        assert!(list[0].loop_on);
        assert_eq!(back.state_json()["fbf"].as_array().map(|a| a.len()), Some(1));
        // повторная установка заменяет, а не дублирует
        let mut s2 = Session::open(&bytes, "x").unwrap();
        s2.fbf_set("p:arm", 0, 1, 5, false).unwrap();
        assert_eq!(s2.fbf_list().unwrap().len(), 1);
        assert_eq!(s2.fbf_list().unwrap()[0].period, 5);
        assert!(s2.fbf_remove("p:arm").unwrap());
        assert!(s2.fbf_list().unwrap().is_empty());
        assert!(!s2.fbf_remove("p:arm").unwrap());
    }

    #[test]
    fn legacy_state_limit_is_carried_into_the_new_animation_file() {
        // Сцены, сохранённые до появления настоящего формата, хранили «сколько кадров
        // держится картинка» в атрибуте auto_state_limit. При открытии настройка
        // должна переехать в animations_v2.txt, иначе старая анимация потеряется.
        let mut s = session_with_unit();
        s.ats.scene.attrs.insert("auto_state_limit".into(), "4".into());
        let bytes = s.save().unwrap();
        let mut back = Session::open(&bytes, "x").unwrap();
        let list = back.fbf_list().unwrap();
        assert_eq!(list.len(), 1, "появилась запись анимации");
        assert_eq!(list[0].unitname, "p:arm");
        assert_eq!(list[0].period, 4);
        assert_eq!(list[0].start_frame_id, dc_formats::fbf::NO_BOUND);
        assert!(!back.hide_service_bones());

        // Повторное открытие ничего не дублирует.
        let again = Session::open(&back.save().unwrap(), "x").unwrap();
        assert_eq!(again.fbf_list().unwrap().len(), 1);
    }

    #[test]
    fn fbf_set_rejects_bad_ranges() {
        let mut s = session_with_unit();
        s.add_frame();
        assert!(s.fbf_set("p:arm", 1, 0, 2, false).is_err(), "начало позже конца");
        assert!(s.fbf_set("p:arm", 0, 99, 2, false).is_err(), "такого кадра нет");
        assert!(s.fbf_set("", 0, 1, 2, false).is_err(), "пустое имя");
        assert!(s.fbf_set("p:arm", 0, 1, 0, false).is_err(), "период меньше минуты");
        assert!(s.fbf_set("p:arm", 0, 1, 99, false).is_err(), "период больше предела");
    }

    #[test]
    fn alpha_all_frames_changes_only_that_unit_in_every_frame() {
        let mut s = session_with_unit();
        s.add_frame();
        s.ats.scene.frames[1].units.push(arm_unit("p:leg"));
        let n = s.set_alpha_all_frames("p:arm", 0.25).unwrap();
        assert_eq!(n, 2, "юнит есть в двух ключевых кадрах");
        for f in &s.ats.scene.frames {
            let arm = f.units.iter().find(|u| u.name == "p:arm").unwrap();
            assert!((arm.alpha - 0.25).abs() < 1e-6);
            if let Some(leg) = f.units.iter().find(|u| u.name == "p:leg") {
                assert!((leg.alpha - 1.0).abs() < 1e-6, "другие юниты не тронуты");
            }
        }
        assert!(s.set_alpha_all_frames("p:none", 0.5).is_err());
    }

    #[test]
    fn layer_list_is_in_draw_order() {
        let mut s = session_with_unit();
        let mut top = arm_unit("p:top");
        top.arrange = 5;
        s.ats.scene.frames[0].units.push(top);
        let layers = s.layer_list(Some("p:top"));
        assert_eq!(layers[0]["name"], "p:arm");
        assert_eq!(layers[1]["name"], "p:top");
        assert_eq!(layers[1]["selected"], true);
    }

    #[test]
    fn new_scene_saves_and_reopens() {
        let mut s = Session::new_scene(480.0, 320.0, "Мой мультик");
        let bytes = s.save().unwrap();
        let again = Session::open(&bytes, "x").unwrap();
        assert_eq!(again.name, "Мой мультик");
        assert_eq!(again.frame_count(), 1);
        assert_eq!(again.ats.scene.version_code, SCENE_VERSION_CODE);
    }

    #[test]
    fn frames_are_added_deleted_and_renumbered() {
        let mut s = session_with_unit();
        s.add_frame();
        s.add_frame();
        assert_eq!((s.frame_count(), s.current), (3, 2));
        assert_eq!(s.ats.scene.frames.iter().map(|f| f.id).collect::<Vec<_>>(), vec![0, 1, 2]);
        s.select_frame(0).unwrap();
        s.delete_frame().unwrap();
        assert_eq!(s.frame_count(), 2);
        assert_eq!(s.ats.scene.frames[0].id, 0);
        s.delete_frame().unwrap();
        assert!(s.delete_frame().is_err(), "единственный кадр удалить нельзя");
        assert!(s.select_frame(5).is_err());
    }

    #[test]
    fn dragging_a_point_only_changes_the_current_frame_and_can_be_undone() {
        let mut s = session_with_unit();
        s.add_frame();
        s.select_frame(0).unwrap();
        s.begin_edit();
        assert!(s.drag_point("p:arm", 2, 100.0, 130.0).unwrap());
        let p = &s.ats.scene.frames[0].units[0].points[1];
        assert!((p.x - 100.0).abs() < 1e-9 && (p.y - 110.0).abs() < 1e-9);
        let other = &s.ats.scene.frames[1].units[0].points[1];
        assert_eq!(other.x, 110.0, "соседний кадр не затронут");
        assert!(s.undo());
        assert_eq!(s.ats.scene.frames[0].units[0].points[1].x, 110.0);
        assert!(s.redo());
        assert!((s.ats.scene.frames[0].units[0].points[1].y - 110.0).abs() < 1e-9);
        assert!(s.drag_point("нет такого", 1, 0.0, 0.0).is_err());
    }

    #[test]
    fn flip_mirrors_points_around_the_base_and_toggles_the_flag() {
        let mut s = session_with_unit();
        s.flip_unit("p:arm").unwrap();
        let u = &s.ats.scene.frames[0].units[0];
        assert!(u.flipped);
        assert!((u.points[2].x - 80.0).abs() < 1e-9);
        s.flip_unit("p:arm").unwrap();
        assert!((s.ats.scene.frames[0].units[0].points[2].x - 120.0).abs() < 1e-9);
    }

    #[test]
    fn scale_unit_keeps_the_base_in_place() {
        let mut s = session_with_unit();
        s.scale_unit("p:arm", 2.0).unwrap();
        let u = &s.ats.scene.frames[0].units[0];
        assert!((u.scale - 2.0).abs() < 1e-6);
        assert!((u.points[0].x - 100.0).abs() < 1e-6);
        assert!((u.points[2].x - 140.0).abs() < 1e-3);
        assert!(s.scale_unit("p:arm", -1.0).is_err());
    }

    #[test]
    fn camera_gestures_compose_and_decompose_exactly() {
        let mut s = Session::new_scene(480.0, 320.0, "c");
        s.transform_camera(10.0, 20.0, 1.0, 0.0, 0.0, 0.0).unwrap();
        let c = s.camera();
        assert!((c.tx - 10.0).abs() < 1e-4 && (c.ty - 20.0).abs() < 1e-4 && (c.scale - 1.0).abs() < 1e-5);
        // масштаб вокруг центра кадра оставляет центр на месте
        s.reset_camera();
        s.transform_camera(0.0, 0.0, 2.0, 0.0, 240.0, 160.0).unwrap();
        let c = s.camera();
        assert!((c.scale - 2.0).abs() < 1e-5);
        let m = picture_move_matrix(&c);
        let (x, y) = m.apply(240.0, 160.0);
        assert!((x - 240.0).abs() < 1e-3 && (y - 160.0).abs() < 1e-3);
        // поворот на 90 градусов
        s.reset_camera();
        s.transform_camera(0.0, 0.0, 1.0, 90.0, 0.0, 0.0).unwrap();
        assert!((s.camera().rotate - 90.0).abs() < 1e-3);
        assert!(s.transform_camera(0.0, 0.0, 0.0, 0.0, 0.0, 0.0).is_err());
    }

    #[test]
    fn camera_is_per_frame() {
        let mut s = Session::new_scene(480.0, 320.0, "c");
        s.add_frame();
        s.transform_camera(50.0, 0.0, 1.0, 0.0, 0.0, 0.0).unwrap();
        s.select_frame(0).unwrap();
        assert_eq!(s.camera().tx, 0.0);
        s.select_frame(1).unwrap();
        assert!((s.camera().tx - 50.0).abs() < 1e-4);
    }

    #[test]
    fn playback_has_inbetween_frames_and_camera_moves_between_keys() {
        let mut s = Session::new_scene(480.0, 320.0, "c");
        s.ats.scene.interframes = 3;
        s.add_frame();
        s.transform_camera(40.0, 0.0, 1.0, 0.0, 0.0, 0.0).unwrap();
        assert_eq!(s.playback_len().unwrap(), 5);
        let mid = s.render_playback(2).unwrap();
        assert!((mid.camera[4] - 20.0).abs() < 1e-3, "{:?}", mid.camera);
        assert_eq!(s.playback_key_index(1).unwrap(), 0);
        assert_eq!(s.playback_key_index(4).unwrap(), 1);
        // правка сбрасывает таймлайн
        s.transform_camera(40.0, 0.0, 1.0, 0.0, 0.0, 0.0).unwrap();
        let end = s.render_playback(4).unwrap();
        assert!((end.camera[4] - 80.0).abs() < 1e-3);
    }

    #[test]
    fn state_json_describes_the_current_frame() {
        let mut s = session_with_unit();
        s.add_frame();
        let st = s.state_json();
        assert_eq!(st["frames"], 2);
        assert_eq!(st["current"], 1);
        assert_eq!(st["units"][0]["name"], "p:arm");
        assert_eq!(st["can_undo"], true);
        assert_eq!(st["can_redo"], false);
    }

    #[test]
    fn tween_set_writes_the_sidecar_and_shows_up_in_the_list() {
        let mut s = Session::new_scene(480.0, 320.0, "t");
        s.ats.scene.frames[0].units.push(arm_unit("p:arm"));
        s.add_frame();
        s.drag_point("p:arm", 1, 300.0, 100.0).unwrap();
        s.tween_set("unit", Some("p:arm"), 0, 1, "IN_QUINT", 1.0, None).unwrap();
        assert!(s.ats.files.contains_key("unit_tweens_v1.txt"));
        assert!(s.ats.order.iter().any(|n| n == "unit_tweens_v1.txt"));
        let list = s.tween_list();
        assert_eq!(list["tweens"].as_array().unwrap().len(), 1);
        assert_eq!(list["tweens"][0]["easing"], "IN_QUINT");
        assert_eq!(list["tweens"][0]["kind"], "unit");
        assert_eq!(list["tweens"][0]["unit"], "p:arm");
        // диапазоны переживают сохранение и открытие сцены
        let bytes = s.save().unwrap();
        let again = Session::open(&bytes, "copy").unwrap();
        let loaded = crate::tweens::manager_from_ats(&again.ats);
        assert_eq!(loaded.len(), 1);
        assert!(loaded.find_range_for_span("p:arm", 0, 1).is_some());
    }

    #[test]
    fn tween_set_rejects_junk_and_keeps_the_scene_intact() {
        let mut s = session_with_unit();
        assert!(s.tween_set("unit", Some("p:arm"), 0, 0, "NO", 0.5, None).is_err());
        assert!(s.tween_set("unit", Some("p:arm"), 0, 9, "NO", 0.5, None).is_err());
        assert!(s.tween_set("unit", Some("p:arm"), 0, 1, "НЕТ_ТАКОЙ", 0.5, None).is_err());
        assert!(s.tween_set("unit", None, 0, 1, "NO", 0.5, None).is_err());
        assert!(s.tween_set("звёзды", None, 0, 1, "NO", 0.5, None).is_err());
        assert!(!s.ats.files.contains_key("unit_tweens_v1.txt"));
        assert!(!s.ats.files.contains_key("camera_tweens_v1.txt"));
        assert!(s.tween_list()["tweens"].as_array().unwrap().is_empty());
    }

    #[test]
    fn overlapping_ranges_are_refused_and_remove_cleans_the_file() {
        let mut s = Session::new_scene(480.0, 320.0, "t");
        for _ in 0..3 {
            s.add_frame();
        }
        s.tween_set("camera", None, 0, 2, "IN_OUT_EXPO", 1.0, None).unwrap();
        assert!(s.tween_set("camera", None, 1, 3, "NO", 0.5, None).is_err());
        s.tween_set("camera", None, 2, 3, "SHAKE_Y", 0.8, Some(12.0)).unwrap();
        assert_eq!(s.tween_list()["tweens"].as_array().unwrap().len(), 2);
        s.tween_remove("camera", None, 0, 2).unwrap();
        s.tween_remove("camera", None, 2, 3).unwrap();
        assert!(!s.ats.files.contains_key("camera_tweens_v1.txt"));
        assert!(s.tween_remove("camera", None, 2, 3).is_err());
    }

    #[test]
    fn insert_inbetweens_bakes_real_frames_between_keys() {
        let mut s = Session::new_scene(480.0, 320.0, "t");
        s.ats.scene.frames[0].units.push(arm_unit("p:arm"));
        s.add_frame();
        s.drag_point("p:arm", 1, 300.0, 100.0).unwrap();
        s.select_frame(0).unwrap();
        let before = s.frame_count();
        assert_eq!(s.insert_inbetweens(3).unwrap(), 3);
        assert_eq!(s.frame_count(), before + 3);
        // исходные кадры не изменились
        assert!((s.ats.scene.frames[0].units[0].points[0].x - 100.0).abs() < 1e-6);
        assert!((s.ats.scene.frames[4].units[0].points[0].x - 300.0).abs() < 1e-6);
        // движение разложено равномерно: 25, 50 и 75 % пути
        let xs: Vec<f64> = (1..=3).map(|k| s.ats.scene.frames[k].units[0].points[0].x).collect();
        for (got, want) in xs.iter().zip([150.0, 200.0, 250.0]) {
            assert!((got - want).abs() < 1e-3, "{xs:?}");
        }
        assert_eq!(s.current, 1);
        assert!(s.undo());
        assert_eq!(s.frame_count(), before);
    }

    #[test]
    fn insert_inbetweens_needs_a_next_frame_and_a_sane_count() {
        let mut s = session_with_unit();
        assert!(s.insert_inbetweens(2).is_err());
        s.add_frame();
        assert!(s.insert_inbetweens(0).is_err());
        assert!(s.insert_inbetweens(25).is_err());
    }

    #[test]
    fn unique_names_get_hash_suffixes() {
        let s = session_with_unit();
        assert_eq!(s.unique_name("p:arm"), "p:arm#1");
        assert_eq!(s.unique_name("q:other"), "q:other");
    }

    #[test]
    fn undo_stack_is_limited() {
        let mut s = session_with_unit();
        for _ in 0..(MAX_UNDO + 20) {
            s.begin_edit();
        }
        assert_eq!(s.undo.len(), MAX_UNDO);
    }

    #[test]
    fn removing_a_unit_affects_only_the_current_frame() {
        let mut s = session_with_unit();
        s.add_frame();
        s.add_frame();
        s.select_frame(1).unwrap();
        s.remove_unit("p:arm").unwrap();
        assert_eq!(s.ats.scene.frames[0].units.len(), 1);
        assert_eq!(s.ats.scene.frames[1].units.len(), 0);
        assert_eq!(s.ats.scene.frames[2].units.len(), 1);
        assert!(s.remove_unit("p:arm").is_err());
    }

    #[test]
    fn duplicate_unit_makes_an_offset_copy_with_a_new_name() {
        let mut s = session_with_unit();
        let n = s.duplicate_unit("p:arm").unwrap();
        assert_eq!(n, "p:arm#1");
        let f = &s.ats.scene.frames[0];
        assert_eq!(f.units.len(), 2);
        assert_eq!(f.units[1].points[0].x, 124.0);
        assert_eq!(f.units[1].arrange, f.units[0].arrange + 1);
        assert_eq!(s.duplicate_unit("p:arm").unwrap(), "p:arm#2");
        assert!(s.duplicate_unit("нет").is_err());
    }

    #[test]
    fn frame_copy_and_paste_replace_the_current_frame_keeping_its_id() {
        let mut s = session_with_unit();
        assert!(s.paste_frame().is_err(), "буфер пуст");
        s.add_frame();
        s.drag_point("p:arm", 2, 100.0, 130.0).unwrap();
        s.transform_camera(10.0, 0.0, 1.0, 0.0, 0.0, 0.0).unwrap();
        s.copy_frame();
        assert!(s.has_clipboard());
        s.select_frame(0).unwrap();
        s.paste_frame().unwrap();
        let f = &s.ats.scene.frames[0];
        assert_eq!(f.id, 0);
        assert!((f.units[0].points[1].y - 110.0).abs() < 1e-9);
        assert!((s.camera().tx - 10.0).abs() < 1e-4);
        assert!(s.undo());
        assert_eq!(s.ats.scene.frames[0].units[0].points[1].x, 110.0);
    }

    #[test]
    fn unit_info_for_a_missing_model_is_still_reported() {
        let mut s = session_with_unit();
        let v = s.unit_info("p:arm").unwrap();
        assert_eq!(v["found"], false);
        assert_eq!(v["pack"], "p");
        assert_eq!(v["item"], "arm");
        assert!(s.unit_info("нет").is_err());
        assert!(s.set_state("p:arm", 1).is_err(), "у ненайденной модели нет кадров");
    }
}
