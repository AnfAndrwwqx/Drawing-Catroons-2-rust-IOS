//! Команды и результаты в виде JSON — для вызова из Swift через `dc-ffi`.

use crate::render::FrameRender;
use crate::session::Session;
use serde_json::{json, Value};

fn num(v: f32) -> Value {
    if v.is_finite() {
        json!(v)
    } else {
        json!(0.0)
    }
}

fn arr(m: &[f32; 6]) -> Value {
    Value::Array(m.iter().map(|v| num(*v)).collect())
}

fn err(msg: impl Into<String>) -> String {
    json!({"ok": false, "error": msg.into()}).to_string()
}

fn str_arg<'a>(c: &'a Value, k: &str) -> Result<&'a str, String> {
    c.get(k).and_then(|v| v.as_str()).ok_or_else(|| format!("в команде нет строки «{k}»"))
}

fn f64_arg(c: &Value, k: &str) -> Result<f64, String> {
    c.get(k).and_then(|v| v.as_f64()).ok_or_else(|| format!("в команде нет числа «{k}»"))
}

fn i64_arg(c: &Value, k: &str) -> Result<i64, String> {
    c.get(k).and_then(|v| v.as_i64()).ok_or_else(|| format!("в команде нет целого «{k}»"))
}

/// Выполняет команду `{"op": "...", ...}`. Ответ: `{"ok":true,"state":{...}}` или `{"ok":false,"error":"..."}`.
pub fn exec(s: &mut Session, cmd: &str) -> String {
    let c: Value = match serde_json::from_str(cmd) {
        Ok(v) => v,
        Err(e) => return err(format!("команда не разобрана: {e}")),
    };
    let op = match c.get("op").and_then(|v| v.as_str()) {
        Some(o) => o.to_string(),
        None => return err("в команде нет поля op"),
    };
    let mut extra = Value::Null;
    let res: Result<(), String> = (|| {
        match op.as_str() {
            "state" => {}
            "select_frame" => s.select_frame(i64_arg(&c, "index")?.max(0) as usize)?,
            "add_frame" => s.add_frame(),
            "delete_frame" => s.delete_frame()?,
            "add_unit" => {
                let name = s.add_unit(str_arg(&c, "pack")?, str_arg(&c, "item")?)?;
                extra = json!({"unit": name});
            }
            "remove_unit" => s.remove_unit(str_arg(&c, "name")?)?,
            "begin_edit" => s.begin_edit(),
            "drag_point" => {
                let moved = s.drag_point(str_arg(&c, "unit")?, i64_arg(&c, "id")?, f64_arg(&c, "x")?, f64_arg(&c, "y")?)?;
                extra = json!({"moved": moved});
            }
            "flip_unit" => s.flip_unit(str_arg(&c, "name")?)?,
            "scale_unit" => s.scale_unit(str_arg(&c, "name")?, f64_arg(&c, "k")? as f32)?,
            "set_alpha" => s.set_alpha(str_arg(&c, "name")?, f64_arg(&c, "alpha")? as f32)?,
            "set_alpha_all" => {
                let n = s.set_alpha_all_frames(str_arg(&c, "name")?, f64_arg(&c, "alpha")? as f32)?;
                extra = json!({ "frames": n });
            }
            "item_states" => {
                let st = s.item_states(str_arg(&c, "unit")?)?;
                extra = json!({ "states": st });
            }
            "fbf_list" => {
                extra = json!(s.fbf_list()?);
            }
            "fbf_set" => s.fbf_set(
                str_arg(&c, "unit")?,
                i64_arg(&c, "start")?,
                i64_arg(&c, "end")?,
                i64_arg(&c, "period")?,
                c.get("loop").and_then(|v| v.as_bool()).unwrap_or(false),
            )?,
            "set_hide_service_bones" => {
                let v = s.set_hide_service_bones(c.get("hide").and_then(|x| x.as_bool()).unwrap_or(false));
                extra = json!({ "hide": v });
            }
            "fbf_remove" => {
                let had = s.fbf_remove(str_arg(&c, "unit")?)?;
                extra = json!({ "removed": had });
            }
            "layers" => {
                extra = s.layer_list(c.get("selected").and_then(|v| v.as_str()));
            }
            "arrange_unit" => s.arrange_unit(str_arg(&c, "name")?, i64_arg(&c, "delta")?)?,
            "transform_camera" => s.transform_camera(
                f64_arg(&c, "dx")? as f32,
                f64_arg(&c, "dy")? as f32,
                f64_arg(&c, "k")? as f32,
                f64_arg(&c, "rot")? as f32,
                f64_arg(&c, "px")? as f32,
                f64_arg(&c, "py")? as f32,
            )?,
            "reset_camera" => s.reset_camera(),
            "duplicate_unit" => {
                let n = s.duplicate_unit(str_arg(&c, "name")?)?;
                extra = json!({"unit": n});
            }
            "set_state" => s.set_state(str_arg(&c, "name")?, i64_arg(&c, "state")?)?,
            "unit_info" => {
                extra = s.unit_info(str_arg(&c, "name")?)?;
            }
            "copy_frame" => s.copy_frame(),
            "paste_frame" => s.paste_frame()?,
            "undo" => {
                extra = json!({"done": s.undo()});
            }
            "redo" => {
                extra = json!({"done": s.redo()});
            }
            "rename" => {
                let n = str_arg(&c, "name")?.trim().to_string();
                if n.is_empty() {
                    return Err("название не может быть пустым".into());
                }
                s.name = n;
                s.dirty = true;
            }
            "playback_info" => {
                let len = s.playback_len()?;
                extra = json!({"length": len});
            }
            "insert_inbetweens" => {
                let count = s.insert_inbetweens(i64_arg(&c, "count")?.clamp(1, 24) as usize)?;
                extra = json!({"inserted": count, "frame": s.current});
            }
            "tween_list" => {
                extra = s.tween_list();
            }
            "easing_list" => {
                extra = crate::tweens::easing_catalog();
            }
            "tween_set" => {
                let kind = str_arg(&c, "kind")?;
                let unit = c.get("unit").and_then(|v| v.as_str());
                s.tween_set(
                    kind,
                    unit,
                    i64_arg(&c, "from")?.max(0) as usize,
                    i64_arg(&c, "to")?.max(0) as usize,
                    str_arg(&c, "easing")?,
                    c.get("strength").and_then(|v| v.as_f64()).unwrap_or(0.5) as f32,
                    c.get("frequency").and_then(|v| v.as_f64()).map(|f| f as f32),
                )?;
                extra = s.tween_list();
            }
            "tween_remove" => {
                let kind = str_arg(&c, "kind")?;
                let unit = c.get("unit").and_then(|v| v.as_str());
                s.tween_remove(kind, unit, i64_arg(&c, "from")?.max(0) as usize, i64_arg(&c, "to")?.max(0) as usize)?;
                extra = s.tween_list();
            }
            "playback_key" => {
                let k = s.playback_key_index(i64_arg(&c, "index")?.max(0) as usize)?;
                extra = json!({"key": k});
            }
            other => return Err(format!("неизвестная команда «{other}»")),
        }
        Ok(())
    })();
    match res {
        Ok(()) => json!({"ok": true, "state": s.state_json(), "extra": extra}).to_string(),
        Err(e) => {
            dc_log::warn("editor", format!("команда «{op}» не выполнена: {e}"));
            err(e)
        }
    }
}

fn render_to_json(r: &FrameRender, s: &Session, with_handles: bool) -> Value {
    let uname = |id: u32| s.names.units.get(id).unwrap_or("").to_string();
    let groups: Vec<Value> = r
        .groups
        .iter()
        .map(|g| {
            json!({
                "unit": uname(g.unit),
                "alpha": num(g.alpha),
                "items": g.items.iter().map(|i| json!({"image": s.names.images.get(i.image).unwrap_or(""), "m": arr(&i.m)})).collect::<Vec<_>>()
            })
        })
        .collect();
    let handles: Vec<Value> = if with_handles {
        r.handles
            .iter()
            .map(|h| json!({"unit": uname(h.unit), "id": h.id, "x": num(h.x), "y": num(h.y), "parent": h.parent, "base": h.base}))
            .collect()
    } else {
        Vec::new()
    };
    json!({
        "w": num(r.width),
        "h": num(r.height),
        "camera": arr(&r.camera),
        "bg_color": r.bg_color,
        "bg_image": r.bg_image,
        "bg_matrix": arr(&r.bg_matrix),
        "groups": groups,
        "handles": handles,
        "missing_images": r.missing_images,
        "missing_items": r.missing_items
    })
}

/// `mode` 0 — ключевой кадр в редакторе (с точками), 1 — кадр воспроизведения `index`.
pub fn render_json(s: &mut Session, mode: i32, index: usize) -> String {
    let r = if mode == 0 { s.render_edit() } else { s.render_playback(index) };
    match r {
        Ok(r) => {
            if r.missing_images > 0 || !r.missing_items.is_empty() {
                dc_log::debug(
                    "render",
                    format!("кадр: нет картинок {}, нет моделей {:?}", r.missing_images, r.missing_items),
                );
            }
            json!({"ok": true, "frame": render_to_json(&r, s, mode == 0)}).to_string()
        }
        Err(e) => err(e),
    }
}

// ----- бинарный кадр -----

/// Метка формата бинарного кадра («CDC2»).
pub const BIN_MAGIC: u32 = 0x3343_4443;

fn put_u32(b: &mut Vec<u8>, v: u32) {
    b.extend_from_slice(&v.to_le_bytes());
}
fn put_i32(b: &mut Vec<u8>, v: i32) {
    b.extend_from_slice(&v.to_le_bytes());
}
fn put_f32(b: &mut Vec<u8>, v: f32) {
    b.extend_from_slice(&(if v.is_finite() { v } else { 0.0 }).to_le_bytes());
}
fn put_m(b: &mut Vec<u8>, m: &[f32; 6]) {
    for v in m {
        put_f32(b, *v);
    }
}

/// Кадр в компактном бинарном виде (все числа little-endian):
///
/// ```text
/// u32 магия, f32 ширина, f32 высота, f32[6] камера, f32[6] матрица фона, u32 цвет фона ARGB,
/// u32 id картинки фона (0xFFFFFFFF — фона-картинки нет),
/// u32 число групп, для каждой группы: u32 id юнита, f32 прозрачность, u32 число картинок,
///   для каждой картинки: u32 id картинки, f32[6] матрица;
/// u32 число точек, для каждой: u32 id юнита, i32 id точки, f32 x, f32 y, i32 родитель (-1 нет), u32 база (0/1)
/// ```
pub fn encode_frame(r: &FrameRender) -> Vec<u8> {
    let items: usize = r.groups.iter().map(|g| g.items.len()).sum();
    let mut b = Vec::with_capacity(96 + r.groups.len() * 12 + items * 28 + r.handles.len() * 24);
    put_u32(&mut b, BIN_MAGIC);
    put_f32(&mut b, r.width);
    put_f32(&mut b, r.height);
    put_m(&mut b, &r.camera);
    put_m(&mut b, &r.bg_matrix);
    put_u32(&mut b, r.bg_argb);
    put_u32(&mut b, r.bg_image_id);
    put_u32(&mut b, r.groups.len() as u32);
    for g in &r.groups {
        put_u32(&mut b, g.unit);
        put_f32(&mut b, g.alpha);
        put_u32(&mut b, g.items.len() as u32);
        for it in &g.items {
            put_u32(&mut b, it.image);
            put_m(&mut b, &it.m);
        }
    }
    put_u32(&mut b, r.handles.len() as u32);
    for h in &r.handles {
        put_u32(&mut b, h.unit);
        put_i32(&mut b, h.id as i32);
        put_f32(&mut b, h.x);
        put_f32(&mut b, h.y);
        put_i32(&mut b, h.parent.map_or(-1, |p| p as i32));
        put_u32(&mut b, h.base as u32);
    }
    b
}

/// Бинарный кадр: `mode` 0 — редактор (с точками), 1 — воспроизведение `index`.
pub fn render_bin(s: &mut Session, mode: i32, index: usize) -> Result<Vec<u8>, String> {
    let r = if mode == 0 { s.render_edit()? } else { s.render_playback(index)? };
    Ok(encode_frame(&r))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(s: &str) -> Value {
        let v: Value = serde_json::from_str(s).unwrap();
        assert_eq!(v["ok"], true, "{s}");
        v
    }

    #[test]
    fn commands_drive_the_session() {
        let mut s = Session::new_scene(480.0, 320.0, "api");
        let v = ok(&exec(&mut s, r#"{"op":"add_frame"}"#));
        assert_eq!(v["state"]["frames"], 2);
        let v = ok(&exec(&mut s, r#"{"op":"select_frame","index":0}"#));
        assert_eq!(v["state"]["current"], 0);
        let v = ok(&exec(&mut s, r#"{"op":"transform_camera","dx":10,"dy":0,"k":1,"rot":0,"px":0,"py":0}"#));
        assert!((v["state"]["camera"][2].as_f64().unwrap() - 10.0).abs() < 1e-4);
        // Жест камеры без begin_edit в отмену не попал, поэтому undo откатывает add_frame.
        let v = ok(&exec(&mut s, r#"{"op":"undo"}"#));
        assert_eq!(v["extra"]["done"], true);
        assert_eq!(v["state"]["frames"], 1);
        let v = ok(&exec(&mut s, r#"{"op":"redo"}"#));
        assert_eq!(v["state"]["frames"], 2);
    }

    #[test]
    fn bad_commands_return_errors_not_panics() {
        let mut s = Session::new_scene(480.0, 320.0, "api");
        for bad in [
            "не json",
            "{}",
            r#"{"op":"нет такой"}"#,
            r#"{"op":"select_frame"}"#,
            r#"{"op":"select_frame","index":99}"#,
            r#"{"op":"add_unit","pack":"x","item":"y"}"#,
            r#"{"op":"drag_point","unit":"a","id":1,"x":0,"y":0}"#,
            r#"{"op":"rename","name":"  "}"#,
        ] {
            let v: Value = serde_json::from_str(&exec(&mut s, bad)).unwrap();
            assert_eq!(v["ok"], false, "{bad}");
            assert!(v["error"].as_str().unwrap().len() > 3);
        }
    }

    #[test]
    fn render_json_has_camera_and_background() {
        let mut s = Session::new_scene(480.0, 320.0, "api");
        let v = ok(&render_json(&mut s, 0, 0));
        assert_eq!(v["frame"]["w"], 480.0);
        assert_eq!(v["frame"]["bg_color"], "#ffffff");
        assert_eq!(v["frame"]["camera"].as_array().unwrap().len(), 6);
        let v = ok(&render_json(&mut s, 1, 0));
        assert!(v["frame"]["handles"].as_array().unwrap().is_empty());
        let v: Value = serde_json::from_str(&render_json(&mut s, 1, 99)).unwrap();
        assert_eq!(v["ok"], false);
    }

    fn u32_at(b: &[u8], off: usize) -> u32 {
        u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
    }

    #[test]
    fn binary_frame_has_the_documented_layout() {
        let mut s = Session::new_scene(480.0, 320.0, "bin");
        let b = render_bin(&mut s, 0, 0).unwrap();
        assert_eq!(u32_at(&b, 0), BIN_MAGIC);
        assert_eq!(f32::from_le_bytes([b[4], b[5], b[6], b[7]]), 480.0);
        // магия, w, h, камера(6), фон(6), цвет = 4*(3+6+6+1) = 64 байта; дальше id фона и число групп
        assert_eq!(u32_at(&b, 60), 0xFFFF_FFFF, "белый фон");
        assert_eq!(u32_at(&b, 64), u32::MAX, "фона-картинки нет");
        assert_eq!(u32_at(&b, 68), 0, "групп нет");
        assert_eq!(u32_at(&b, 72), 0, "точек нет");
        assert_eq!(b.len(), 76);
        assert!(render_bin(&mut s, 1, 99).is_err());
    }

    #[test]
    fn new_ops_are_available_through_json() {
        let mut s = Session::new_scene(480.0, 320.0, "ops");
        ok(&exec(&mut s, r#"{"op":"copy_frame"}"#));
        let v = ok(&exec(&mut s, r#"{"op":"state"}"#));
        assert_eq!(v["state"]["can_paste"], true);
        ok(&exec(&mut s, r#"{"op":"paste_frame"}"#));
        let v: Value = serde_json::from_str(&exec(&mut s, r#"{"op":"unit_info","name":"нет"}"#)).unwrap();
        assert_eq!(v["ok"], false);
        let v: Value = serde_json::from_str(&exec(&mut s, r#"{"op":"set_state","name":"a:b","state":0}"#)).unwrap();
        assert_eq!(v["ok"], false);
        let v: Value = serde_json::from_str(&exec(&mut s, r#"{"op":"duplicate_unit","name":"a:b"}"#)).unwrap();
        assert_eq!(v["ok"], false);
    }

    #[test]
    fn rename_and_playback_info() {
        let mut s = Session::new_scene(480.0, 320.0, "api");
        let v = ok(&exec(&mut s, r#"{"op":"rename","name":"Новый"}"#));
        assert_eq!(v["state"]["name"], "Новый");
        let v = ok(&exec(&mut s, r#"{"op":"playback_info"}"#));
        assert_eq!(v["extra"]["length"], 1);
    }
}
