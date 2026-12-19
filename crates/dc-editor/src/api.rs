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

fn render_to_json(r: &FrameRender, with_handles: bool) -> Value {
    let groups: Vec<Value> = r
        .groups
        .iter()
        .map(|g| {
            json!({
                "unit": g.unit,
                "alpha": num(g.alpha),
                "items": g.items.iter().map(|i| json!({"image": i.image, "m": arr(&i.m)})).collect::<Vec<_>>()
            })
        })
        .collect();
    let handles: Vec<Value> = if with_handles {
        r.handles
            .iter()
            .map(|h| json!({"unit": h.unit, "id": h.id, "x": num(h.x), "y": num(h.y), "parent": h.parent, "base": h.base}))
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
            json!({"ok": true, "frame": render_to_json(&r, mode == 0)}).to_string()
        }
        Err(e) => err(e),
    }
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

    #[test]
    fn rename_and_playback_info() {
        let mut s = Session::new_scene(480.0, 320.0, "api");
        let v = ok(&exec(&mut s, r#"{"op":"rename","name":"Новый"}"#));
        assert_eq!(v["state"]["name"], "Новый");
        let v = ok(&exec(&mut s, r#"{"op":"playback_info"}"#));
        assert_eq!(v["extra"]["length"], 1);
    }
}
