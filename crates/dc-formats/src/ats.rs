//! ATS: сцена (проект мультфильма).
//!
//! Подтверждено по 16 демо-сценам из приложения: ZIP с файлами `model.xml` (кадры → юниты → точки),
//! `metadata.txt` (JSON), `animations_v2.txt` (JSON), `thumb.png`, `thumb_big.png`, папкой `audio_v1/`
//! и моделями (`.ati`), которые сцена использует (в корне или в папке пака).
//!
//! Как и в ATI/ATP, все файлы контейнера хранятся без изменений. Разобранная сцена (`scene`) нужна
//! движку и редактору; чтобы сохранить правки, вызовите `update_model_xml` перед `write_ats`.

use crate::ati::{read_ati, Ati, Point};
use crate::util::is_junk;
use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};
use std::str::FromStr;

const SRC: &str = "ats";

/// Один юнит (персонаж или предмет) на одном кадре: где стоят его точки.
#[derive(Debug, Clone, PartialEq)]
pub struct Unit {
    /// Например `vk.gr2:knight` (пак:модель).
    pub name: String,
    /// Атрибут `type` (бывает не у всех).
    pub kind: Option<String>,
    pub flipped: bool,
    /// Порядок слоёв.
    pub arrange: i64,
    pub scale: f64,
    pub alpha: f64,
    /// Номер состояния картинок (`state`).
    pub state: Option<i64>,
    /// Точки юнита. В `attrs` каждой точки только неразобранные атрибуты (id, x, y, par — в полях).
    pub points: Vec<Point>,
    /// Атрибуты, которые мы пока не разбираем (например `meta`). Пишутся обратно как есть.
    pub attrs: BTreeMap<String, String>,
}

/// Кадр сцены.
#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    pub id: i64,
    /// Преобразование фона: четыре числа из `bg="1.0 0.0 0.0 0.0"`.
    pub bg: Option<[f64; 4]>,
    /// Преобразование камеры: четыре числа из `camera="1.0 0.0 0.0 0.0"`.
    pub camera: Option<[f64; 4]>,
    /// Название фона (`#ffffff` или имя файла).
    pub bg_name: Option<String>,
    pub units: Vec<Unit>,
    pub attrs: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Scene {
    pub version_code: i64,
    pub width: f64,
    pub height: f64,
    /// Сколько промежуточных кадров между ключевыми (в демо везде 24).
    pub interframes: i64,
    pub no_interpolation: Option<bool>,
    pub no_interpolation_frames: Option<i64>,
    pub frames: Vec<Frame>,
    pub attrs: BTreeMap<String, String>,
}

#[derive(Debug, Clone)]
pub struct Ats {
    pub scene: Scene,
    pub metadata: Option<serde_json::Value>,
    pub animations: Option<serde_json::Value>,
    pub order: Vec<String>,
    pub files: BTreeMap<String, Vec<u8>>,
}

impl Ats {
    fn meta_get(&self, key: &str) -> Option<&serde_json::Value> {
        self.metadata.as_ref()?.get(key)
    }
    pub fn name(&self) -> Option<&str> {
        self.meta_get("mName")?.as_str()
    }
    /// Автор как записан в файле. Бывает заглушка «<no author>»: интерфейс должен показать «Не указано».
    pub fn author(&self) -> Option<&str> {
        self.meta_get("mAuthor")?.as_str()
    }
    pub fn app_name(&self) -> Option<&str> {
        self.meta_get("mAppName")?.as_str()
    }
    pub fn app_version(&self) -> Option<&str> {
        self.meta_get("mAppVersion")?.as_str()
    }
    /// Время создания, миллисекунды с 1970 года.
    pub fn created_at(&self) -> Option<i64> {
        self.meta_get("mCreatedAt")?.as_i64()
    }
    pub fn thumb(&self) -> Option<&[u8]> {
        self.files.get("thumb.png").map(|v| v.as_slice())
    }
    pub fn thumb_big(&self) -> Option<&[u8]> {
        self.files.get("thumb_big.png").map(|v| v.as_slice())
    }
    /// Пути моделей `.ati`, которые лежат внутри сцены.
    pub fn bundled_item_paths(&self) -> Vec<&str> {
        self.files
            .keys()
            .filter(|k| k.ends_with(".ati") && !is_junk(k))
            .map(|k| k.as_str())
            .collect()
    }
    pub fn read_bundled_item(&self, path: &str) -> Result<Ati, String> {
        let bytes = self
            .files
            .get(path)
            .ok_or_else(|| format!("в сцене нет файла «{path}»"))?;
        read_ati(bytes)
    }
    /// Перезаписывает `model.xml` из разобранной сцены (вызывать после правок, перед `write_ats`).
    pub fn update_model_xml(&mut self) {
        let xml = scene_to_xml(&self.scene);
        if !self.files.contains_key("model.xml") {
            self.order.push("model.xml".to_string());
        }
        self.files.insert("model.xml".to_string(), xml.into_bytes());
    }
}

type Attrs = BTreeMap<String, String>;

fn attrs_of(node: roxmltree::Node) -> Attrs {
    node.attributes()
        .map(|a| (a.name().to_string(), a.value().to_string()))
        .collect()
}

fn req<T: FromStr>(attrs: &mut Attrs, tag: &str, key: &str) -> Result<T, String> {
    let v = attrs
        .remove(key)
        .ok_or_else(|| format!("model.xml: у <{tag}> нет атрибута {key}"))?;
    v.trim()
        .parse::<T>()
        .map_err(|_| format!("model.xml: у <{tag}> {key}=«{v}» не разобрать"))
}

fn opt<T: FromStr>(attrs: &mut Attrs, tag: &str, key: &str) -> Result<Option<T>, String> {
    match attrs.remove(key) {
        None => Ok(None),
        Some(v) => v
            .trim()
            .parse::<T>()
            .map(Some)
            .map_err(|_| format!("model.xml: у <{tag}> {key}=«{v}» не разобрать")),
    }
}

fn four(s: &str) -> Option<[f64; 4]> {
    let v: Vec<f64> = s.split_whitespace().filter_map(|t| t.parse().ok()).collect();
    if v.len() == 4 && s.split_whitespace().count() == 4 {
        Some([v[0], v[1], v[2], v[3]])
    } else {
        None
    }
}

/// Берёт четыре числа из атрибута; если формат неожиданный, оставляет строку в `attrs`.
fn take_four(attrs: &mut Attrs, key: &str) -> Option<[f64; 4]> {
    let parsed = attrs.get(key).and_then(|s| four(s));
    if parsed.is_some() {
        attrs.remove(key);
    }
    parsed
}

fn parse_point(n: roxmltree::Node) -> Result<Point, String> {
    let attrs = attrs_of(n);
    let id = attrs
        .get("id")
        .and_then(|v| v.parse::<i64>().ok())
        .ok_or("model.xml: точка без числового id")?;
    let x = attrs
        .get("x")
        .and_then(|v| v.trim().parse::<f64>().ok())
        .ok_or_else(|| format!("model.xml: у точки {id} нет числового x"))?;
    let y = attrs
        .get("y")
        .and_then(|v| v.trim().parse::<f64>().ok())
        .ok_or_else(|| format!("model.xml: у точки {id} нет числового y"))?;
    let parent = attrs.get("par").and_then(|v| v.parse::<i64>().ok());
    // У точек сцены в `attrs` остаются только неразобранные атрибуты (base, attachable, attached...):
    // id, x, y и par живут в типизированных полях, чтобы правки координат не расходились с `attrs`.
    let mut attrs = attrs;
    for k in ["id", "x", "y", "par"] {
        attrs.remove(k);
    }
    Ok(Point { id, x, y, parent, attrs })
}

fn parse_unit(n: roxmltree::Node) -> Result<Unit, String> {
    let mut attrs = attrs_of(n);
    let name = attrs
        .remove("name")
        .ok_or("model.xml: у <unit> нет атрибута name")?;
    let mut u = Unit {
        kind: attrs.remove("type"),
        flipped: req(&mut attrs, "unit", "flipped")?,
        arrange: req(&mut attrs, "unit", "arrange")?,
        scale: req(&mut attrs, "unit", "scale")?,
        alpha: req(&mut attrs, "unit", "alpha")?,
        state: opt(&mut attrs, "unit", "state")?,
        points: Vec::new(),
        attrs,
        name,
    };
    let mut unknown = 0usize;
    for c in n.children().filter(|c| c.is_element()) {
        if c.tag_name().name() == "point" {
            u.points.push(parse_point(c)?);
        } else {
            unknown += 1;
        }
    }
    if unknown > 0 {
        dc_log::warn(
            SRC,
            format!("model.xml: в юните «{}» {unknown} неизвестных тегов пропущено при разборе", u.name),
        );
    }
    Ok(u)
}

fn parse_frame(n: roxmltree::Node) -> Result<Frame, String> {
    let mut attrs = attrs_of(n);
    let id = req(&mut attrs, "frame", "id")?;
    let mut f = Frame {
        id,
        bg: take_four(&mut attrs, "bg"),
        camera: take_four(&mut attrs, "camera"),
        bg_name: attrs.remove("bg_name"),
        units: Vec::new(),
        attrs,
    };
    let mut unknown = 0usize;
    for c in n.children().filter(|c| c.is_element()) {
        if c.tag_name().name() == "unit" {
            f.units.push(parse_unit(c)?);
        } else {
            unknown += 1;
        }
    }
    if unknown > 0 {
        dc_log::warn(
            SRC,
            format!("model.xml: в кадре {} {unknown} неизвестных тегов пропущено при разборе", f.id),
        );
    }
    Ok(f)
}

pub fn parse_scene(xml: &str) -> Result<Scene, String> {
    let doc = roxmltree::Document::parse(xml).map_err(|e| format!("model.xml: {e}"))?;
    let root = doc.root_element();
    if root.tag_name().name() != "scene" {
        return Err(format!(
            "model.xml: корневой тег <{}>, ожидался <scene>",
            root.tag_name().name()
        ));
    }
    let mut attrs = attrs_of(root);
    let mut scene = Scene {
        version_code: req(&mut attrs, "scene", "version_code")?,
        width: req(&mut attrs, "scene", "w")?,
        height: req(&mut attrs, "scene", "h")?,
        interframes: req(&mut attrs, "scene", "interframes")?,
        no_interpolation: opt(&mut attrs, "scene", "no_interpolation")?,
        no_interpolation_frames: opt(&mut attrs, "scene", "no_interpolation_frames")?,
        frames: Vec::new(),
        attrs,
    };
    let mut unknown = 0usize;
    for c in root.children().filter(|c| c.is_element()) {
        if c.tag_name().name() == "frame" {
            scene.frames.push(parse_frame(c)?);
        } else {
            unknown += 1;
        }
    }
    if unknown > 0 {
        dc_log::warn(SRC, format!("model.xml: {unknown} неизвестных тегов в <scene> пропущено при разборе"));
    }
    Ok(scene)
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\n', "&#10;")
        .replace('\r', "&#13;")
        .replace('\t', "&#9;")
}

fn num(v: f64) -> String {
    format!("{:?}", v)
}

fn four_s(v: &[f64; 4]) -> String {
    format!("{:?} {:?} {:?} {:?}", v[0], v[1], v[2], v[3])
}

fn put(o: &mut String, k: &str, v: &str) {
    o.push(' ');
    o.push_str(k);
    o.push_str("=\"");
    o.push_str(&esc(v));
    o.push('"');
}

fn put_extra(o: &mut String, attrs: &Attrs, skip: &[&str]) {
    for (k, v) in attrs {
        if !skip.contains(&k.as_str()) {
            put(o, k, v);
        }
    }
}

fn point_to_xml(p: &Point, o: &mut String) {
    o.push_str("<point");
    put(o, "id", &p.id.to_string());
    put(o, "x", &num(p.x));
    put(o, "y", &num(p.y));
    if let Some(par) = p.parent {
        put(o, "par", &par.to_string());
    }
    put_extra(o, &p.attrs, &["id", "x", "y", "par"]);
    o.push_str("/>");
}

/// Собирает `model.xml` из разобранной сцены.
pub fn scene_to_xml(s: &Scene) -> String {
    let mut o = String::from("<?xml version='1.0' encoding='UTF-8' standalone='yes' ?><scene");
    put(&mut o, "version_code", &s.version_code.to_string());
    put(&mut o, "w", &num(s.width));
    put(&mut o, "h", &num(s.height));
    put(&mut o, "interframes", &s.interframes.to_string());
    if let Some(v) = s.no_interpolation {
        put(&mut o, "no_interpolation", &v.to_string());
    }
    if let Some(v) = s.no_interpolation_frames {
        put(&mut o, "no_interpolation_frames", &v.to_string());
    }
    put_extra(&mut o, &s.attrs, &[]);
    o.push('>');
    for f in &s.frames {
        o.push_str("<frame");
        put(&mut o, "id", &f.id.to_string());
        if let Some(b) = &f.bg {
            put(&mut o, "bg", &four_s(b));
        }
        if let Some(c) = &f.camera {
            put(&mut o, "camera", &four_s(c));
        }
        if let Some(n) = &f.bg_name {
            put(&mut o, "bg_name", n);
        }
        put_extra(&mut o, &f.attrs, &[]);
        o.push('>');
        for u in &f.units {
            o.push_str("<unit");
            put(&mut o, "name", &u.name);
            if let Some(k) = &u.kind {
                put(&mut o, "type", k);
            }
            put(&mut o, "flipped", &u.flipped.to_string());
            put(&mut o, "arrange", &u.arrange.to_string());
            put(&mut o, "scale", &num(u.scale));
            put(&mut o, "alpha", &num(u.alpha));
            if let Some(st) = u.state {
                put(&mut o, "state", &st.to_string());
            }
            put_extra(&mut o, &u.attrs, &[]);
            o.push('>');
            for p in &u.points {
                point_to_xml(p, &mut o);
            }
            o.push_str("</unit>");
        }
        o.push_str("</frame>");
    }
    o.push_str("</scene>");
    o
}

fn read_json(files: &BTreeMap<String, Vec<u8>>, name: &str) -> Option<serde_json::Value> {
    let b = files.get(name)?;
    match serde_json::from_slice::<serde_json::Value>(b) {
        Ok(v) => Some(v),
        Err(e) => {
            dc_log::warn(SRC, format!("{name} не разобран как JSON: {e}"));
            None
        }
    }
}

pub fn read_ats(bytes: &[u8]) -> Result<Ats, String> {
    dc_log::debug(SRC, format!("Открываю ATS, {} байт", bytes.len()));
    let result = read_ats_inner(bytes);
    match &result {
        Ok(a) => dc_log::info(
            SRC,
            format!(
                "ATS прочитан: «{}», кадров {}, моделей внутри {}, файлов в контейнере {}",
                a.name().unwrap_or("без названия"),
                a.scene.frames.len(),
                a.bundled_item_paths().len(),
                a.files.len()
            ),
        ),
        Err(e) => dc_log::error(SRC, format!("Не удалось прочитать ATS: {e}")),
    }
    result
}

fn read_ats_inner(bytes: &[u8]) -> Result<Ats, String> {
    let mut archive =
        zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| format!("это не ZIP-контейнер: {e}"))?;
    let mut files = BTreeMap::new();
    let mut order = Vec::new();
    for i in 0..archive.len() {
        let mut f = archive
            .by_index(i)
            .map_err(|e| format!("не удалось открыть запись №{i}: {e}"))?;
        if f.is_dir() {
            continue;
        }
        let name = crate::util::entry_name(f.name_raw(), f.name());
        let mut buf = Vec::new();
        f.read_to_end(&mut buf)
            .map_err(|e| format!("не удалось прочитать «{name}»: {e}"))?;
        order.push(name.clone());
        files.insert(name, buf);
    }
    let model = files.get("model.xml").ok_or("в контейнере нет model.xml")?;
    let xml = std::str::from_utf8(model).map_err(|e| format!("model.xml не в UTF-8: {e}"))?;
    let scene = parse_scene(xml)?;
    let metadata = read_json(&files, "metadata.txt");
    if metadata.is_none() {
        dc_log::warn(SRC, "metadata.txt отсутствует или повреждён: название и автор сцены неизвестны");
    }
    let animations = read_json(&files, "animations_v2.txt");
    Ok(Ats { scene, metadata, animations, order, files })
}

/// Записывает сцену заново из сохранённых файлов (в исходном порядке).
pub fn write_ats(ats: &Ats) -> Result<Vec<u8>, String> {
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for name in &ats.order {
        let data = ats
            .files
            .get(name)
            .ok_or_else(|| format!("файл «{name}» есть в порядке, но нет в данных"))?;
        w.start_file(name.as_str(), zip::write::SimpleFileOptions::default())
            .map_err(|e| format!("не удалось начать запись «{name}»: {e}"))?;
        w.write_all(data)
            .map_err(|e| format!("не удалось записать «{name}»: {e}"))?;
    }
    let cursor = w.finish().map_err(|e| format!("не удалось закончить ZIP: {e}"))?;
    let bytes = cursor.into_inner();
    dc_log::info(
        SRC,
        format!("ATS записан: файлов {}, {} байт", ats.order.len(), bytes.len()),
    );
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODEL: &str = r##"<?xml version='1.0' encoding='UTF-8' standalone='yes' ?><scene version_code="288" w="480" h="320" interframes="24" no_interpolation="false" no_interpolation_frames="0"><frame id="0" bg="1.0 0.0 0.0 0.0" camera="1.0 0.0 0.0 0.0" bg_name="#ffffff"><unit name="vk.gr2:knight" type="unit" flipped="false" arrange="1" scale="0.5" alpha="1.0" state="0"><point id="9" x="141.0" y="289.0" par="8" /><point id="1" x="113.0" y="166.0" base="true" attachable="slave" attached="null&amp;-1" /></unit></frame><frame id="1" bg="1.0 0.0 0.0 0.0" camera="2.0 10.0 -5.0 0.0"><unit name="vk.gr2:knight" flipped="true" arrange="2" scale="0.5" alpha="0.5" meta="x"><point id="9" x="1.5" y="2.5" par="8" /></unit></frame></scene>"##;
    const META: &str = r#"{"audioFormat":1,"mAppName":"com.zalivka.animation2","mAppVersion":"0.22.19","mAuthor":"<no author>","mContentVersion":0,"mCreatedAt":1714165434980,"mName":"Cartoon_819","speechUsed":false}"#;

    fn build_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (n, d) in entries {
            w.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
            w.write_all(d).unwrap();
        }
        w.finish().unwrap().into_inner()
    }

    fn sample() -> Vec<u8> {
        build_zip(&[
            ("model.xml", MODEL.as_bytes()),
            ("metadata.txt", META.as_bytes()),
            ("animations_v2.txt", b"[]"),
            ("thumb.png", &b"PNG"[..]),
        ])
    }

    #[test]
    fn reads_scene_frames_units_points() {
        let a = read_ats(&sample()).unwrap();
        assert_eq!(a.scene.version_code, 288);
        assert_eq!(a.scene.width, 480.0);
        assert_eq!(a.scene.interframes, 24);
        assert_eq!(a.scene.frames.len(), 2);
        let f1 = &a.scene.frames[1];
        assert_eq!(f1.camera, Some([2.0, 10.0, -5.0, 0.0]));
        assert_eq!(f1.bg_name, None);
        let u = &a.scene.frames[0].units[0];
        assert_eq!(u.name, "vk.gr2:knight");
        assert_eq!(u.points.len(), 2);
        assert_eq!(u.points[0].parent, Some(8));
        assert_eq!(u.points[1].attrs.get("attached").map(String::as_str), Some("null&-1"));
        assert_eq!(f1.units[0].attrs.get("meta").map(String::as_str), Some("x"));
        assert!(f1.units[0].flipped);
    }

    #[test]
    fn reads_metadata() {
        let a = read_ats(&sample()).unwrap();
        assert_eq!(a.name(), Some("Cartoon_819"));
        assert_eq!(a.author(), Some("<no author>"));
        assert_eq!(a.app_version(), Some("0.22.19"));
        assert_eq!(a.created_at(), Some(1714165434980));
        assert!(a.thumb().is_some());
    }

    #[test]
    fn scene_xml_roundtrip_keeps_everything() {
        let a = read_ats(&sample()).unwrap();
        let again = parse_scene(&scene_to_xml(&a.scene)).unwrap();
        assert_eq!(a.scene, again);
    }

    #[test]
    fn container_roundtrip_keeps_every_file() {
        let a = read_ats(&sample()).unwrap();
        let bytes = write_ats(&a).unwrap();
        let b = read_ats(&bytes).unwrap();
        assert_eq!(a.files, b.files);
        assert_eq!(a.order, b.order);
    }

    #[test]
    fn edits_are_saved_after_update_model_xml() {
        let mut a = read_ats(&sample()).unwrap();
        a.scene.frames[0].units[0].points[0].x = 300.0;
        a.update_model_xml();
        let b = read_ats(&write_ats(&a).unwrap()).unwrap();
        assert_eq!(b.scene.frames[0].units[0].points[0].x, 300.0);
    }

    #[test]
    fn rejects_missing_model_and_wrong_root() {
        assert!(read_ats(&build_zip(&[("metadata.txt", META.as_bytes())])).is_err());
        assert!(parse_scene("<unit name=\"x\"/>").unwrap_err().contains("<scene>"));
        assert!(read_ats(b"not a zip").is_err());
    }

    #[test]
    fn missing_attribute_is_a_clear_error() {
        let err = parse_scene(r#"<scene w="1" h="1" interframes="1"/>"#).unwrap_err();
        assert!(err.contains("version_code"));
    }
}
