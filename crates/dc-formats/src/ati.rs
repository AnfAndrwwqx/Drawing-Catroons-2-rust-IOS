//! ATI: модель (кости-точки + картинки).
//!
//! Что подтверждено по образцам: ATI — это ZIP с файлами `model.xml` (точки),
//! `assets.xml` (привязка картинок к рёбрам между точками), `meta.txt` (JSON), PNG/SVG.
//!
//! Важно: все файлы контейнера хранятся байт-в-байт в `files`, поэтому при
//! «прочитал → записал» ничего не теряется, даже то, чего мы пока не понимаем.

use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};

const SRC: &str = "ati";

#[derive(Debug, Clone, PartialEq)]
pub struct Point {
    pub id: i64,
    pub x: f64,
    pub y: f64,
    pub parent: Option<i64>,
    /// Все атрибуты точки как в файле (в том числе неизвестные нам).
    pub attrs: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EdgeAsset {
    /// Все атрибуты как в файле: start, end, state, bm, svg, x_offset и т.д.
    pub attrs: BTreeMap<String, String>,
}

#[derive(Debug, Clone)]
pub struct Ati {
    pub unit_name: String,
    pub points: Vec<Point>,
    pub edge_assets: Vec<EdgeAsset>,
    pub meta: Option<serde_json::Value>,
    /// Порядок файлов в контейнере.
    pub order: Vec<String>,
    /// Все файлы контейнера без изменений.
    pub files: BTreeMap<String, Vec<u8>>,
}

impl Ati {
    fn meta_get(&self, key: &str) -> Option<&serde_json::Value> {
        self.meta.as_ref()?.get(key)
    }
    pub fn name(&self) -> Option<&str> {
        self.meta_get("name")?.as_str()
    }
    pub fn author(&self) -> Option<&str> {
        self.meta_get("author")?.as_str()
    }
    pub fn scale(&self) -> Option<f64> {
        self.meta_get("scale")?.as_f64()
    }
    pub fn app_version(&self) -> Option<i64> {
        self.meta_get("appVersion")?.as_i64()
    }
}

fn attrs_of(node: roxmltree::Node) -> BTreeMap<String, String> {
    node.attributes()
        .map(|a| (a.name().to_string(), a.value().to_string()))
        .collect()
}

fn parse_model(xml: &str) -> Result<(String, Vec<Point>), String> {
    let doc = roxmltree::Document::parse(xml).map_err(|e| format!("model.xml: {e}"))?;
    let root = doc.root_element();
    if root.tag_name().name() != "unit" {
        return Err(format!(
            "model.xml: корневой тег <{}>, ожидался <unit>",
            root.tag_name().name()
        ));
    }
    let unit_name = root.attribute("name").unwrap_or("").to_string();
    let mut points = Vec::new();
    let mut unknown_tags = 0usize;
    for n in root.children().filter(|n| n.is_element()) {
        if n.tag_name().name() != "point" {
            unknown_tags += 1;
            continue;
        }
        let attrs = attrs_of(n);
        let id = attrs
            .get("id")
            .and_then(|v| v.parse::<i64>().ok())
            .ok_or("model.xml: точка без числового id")?;
        let x = attrs
            .get("x")
            .and_then(|v| v.parse::<f64>().ok())
            .ok_or_else(|| format!("model.xml: у точки {id} нет числового x"))?;
        let y = attrs
            .get("y")
            .and_then(|v| v.parse::<f64>().ok())
            .ok_or_else(|| format!("model.xml: у точки {id} нет числового y"))?;
        let parent = attrs.get("par").and_then(|v| v.parse::<i64>().ok());
        points.push(Point { id, x, y, parent, attrs });
    }
    if unknown_tags > 0 {
        dc_log::warn(
            SRC,
            format!("model.xml: {unknown_tags} неизвестных тегов пропущено при разборе (в файле они сохранены)"),
        );
    }
    Ok((unit_name, points))
}

fn parse_assets(xml: &str) -> Result<Vec<EdgeAsset>, String> {
    let doc = roxmltree::Document::parse(xml).map_err(|e| format!("assets.xml: {e}"))?;
    let root = doc.root_element();
    let mut out = Vec::new();
    let mut unknown_tags = 0usize;
    for n in root.children().filter(|n| n.is_element()) {
        if n.tag_name().name() == "edgeAsset" {
            out.push(EdgeAsset { attrs: attrs_of(n) });
        } else {
            unknown_tags += 1;
        }
    }
    if unknown_tags > 0 {
        dc_log::warn(
            SRC,
            format!("assets.xml: {unknown_tags} неизвестных тегов пропущено при разборе (в файле они сохранены)"),
        );
    }
    Ok(out)
}

pub fn read_ati(bytes: &[u8]) -> Result<Ati, String> {
    dc_log::debug(SRC, format!("Открываю ATI, {} байт", bytes.len()));
    let result = read_ati_inner(bytes);
    match &result {
        Ok(a) => dc_log::info(
            SRC,
            format!(
                "ATI прочитан: «{}», точек {}, привязок картинок {}, файлов в контейнере {}",
                a.name().unwrap_or(&a.unit_name),
                a.points.len(),
                a.edge_assets.len(),
                a.files.len()
            ),
        ),
        Err(e) => dc_log::error(SRC, format!("Не удалось прочитать ATI: {e}")),
    }
    result
}

fn read_ati_inner(bytes: &[u8]) -> Result<Ati, String> {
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

    let model_bytes = files.get("model.xml").ok_or("в контейнере нет model.xml")?;
    let model_xml =
        std::str::from_utf8(model_bytes).map_err(|e| format!("model.xml не в UTF-8: {e}"))?;
    let (unit_name, points) = parse_model(model_xml)?;

    let edge_assets = match files.get("assets.xml") {
        Some(b) => {
            let xml = std::str::from_utf8(b).map_err(|e| format!("assets.xml не в UTF-8: {e}"))?;
            parse_assets(xml)?
        }
        None => {
            dc_log::warn(SRC, "assets.xml отсутствует: у модели нет картинок");
            Vec::new()
        }
    };

    let meta = match files.get("meta.txt") {
        Some(b) => match serde_json::from_slice::<serde_json::Value>(b) {
            Ok(v) => Some(v),
            Err(e) => {
                dc_log::warn(SRC, format!("meta.txt не разобран как JSON: {e}"));
                None
            }
        },
        None => {
            dc_log::warn(SRC, "meta.txt отсутствует: название, автор и масштаб неизвестны");
            None
        }
    };

    Ok(Ati { unit_name, points, edge_assets, meta, order, files })
}

/// Записывает контейнер заново из сохранённых файлов (в исходном порядке).
pub fn write_ati(ati: &Ati) -> Result<Vec<u8>, String> {
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for name in &ati.order {
        let data = ati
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
        format!("ATI записан: файлов {}, {} байт", ati.order.len(), bytes.len()),
    );
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODEL: &str = r#"<?xml version='1.0' encoding='UTF-8' standalone='yes' ?><unit name="pack:Test"><point id="0" x="0.0" y="0.0" base="true" kinstop="true" attachable="slave" /><point id="117" x="256.365" y="-76.50815" par="0" attachable="master" /></unit>"#;
    const ASSETS: &str = r#"<?xml version='1.0' encoding='UTF-8' standalone='yes' ?><unit name="pack:Test" version="73"><edgeAsset start="0" end="117" weight="0" x_offset="-61.96" y_offset="-162.89" state="0" bm="bm_154_state_0.png" /><edgeAsset start="0" end="117" weight="0" x_offset="-0.0" y_offset="-0.0" state="1" bm="bm_154_state_1.png" /></unit>"#;
    const META: &str = r#"{"appVersion":73,"author":"spritetrap","face_len":0,"kinematicDefault":false,"multiframed":true,"name":"Test model","pack":"@","scale":0.5}"#;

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
            ("meta.txt", META.as_bytes()),
            ("model.xml", MODEL.as_bytes()),
            ("assets.xml", ASSETS.as_bytes()),
            ("bm_154_state_0.png", &b"PNG-fake-1"[..]),
            ("bm_154_state_1.png", &b"PNG-fake-2"[..]),
        ])
    }

    #[test]
    fn reads_points_assets_and_meta() {
        let a = read_ati(&sample()).unwrap();
        assert_eq!(a.points.len(), 2);
        assert_eq!(a.points[1].id, 117);
        assert_eq!(a.points[1].parent, Some(0));
        assert!((a.points[1].x - 256.365).abs() < 1e-9);
        assert_eq!(a.points[0].attrs.get("base").map(String::as_str), Some("true"));
        assert_eq!(a.edge_assets.len(), 2);
        assert_eq!(a.edge_assets[1].attrs.get("state").map(String::as_str), Some("1"));
        assert_eq!(a.name(), Some("Test model"));
        assert_eq!(a.author(), Some("spritetrap"));
        assert_eq!(a.scale(), Some(0.5));
        assert_eq!(a.app_version(), Some(73));
    }

    #[test]
    fn roundtrip_keeps_every_file() {
        let a = read_ati(&sample()).unwrap();
        let bytes = write_ati(&a).unwrap();
        let b = read_ati(&bytes).unwrap();
        assert_eq!(a.files, b.files);
        assert_eq!(a.order, b.order);
    }

    #[test]
    fn rejects_non_zip() {
        assert!(read_ati(b"not a zip at all").is_err());
    }

    #[test]
    fn rejects_missing_model() {
        let z = build_zip(&[("meta.txt", META.as_bytes())]);
        let err = read_ati(&z).unwrap_err();
        assert!(err.contains("model.xml"));
    }

    #[test]
    fn missing_meta_is_allowed_but_logged() {
        let z = build_zip(&[("model.xml", MODEL.as_bytes())]);
        let a = read_ati(&z).unwrap();
        assert!(a.meta.is_none());
        assert_eq!(a.name(), None);
    }

    #[test]
    fn reading_writes_to_dev_log() {
        read_ati(&sample()).unwrap();
        let all = dc_log::snapshot(dc_log::Level::Debug, 0);
        assert!(all.iter().any(|e| e.source == "ati" && e.message.contains("ATI прочитан")));
    }
}
