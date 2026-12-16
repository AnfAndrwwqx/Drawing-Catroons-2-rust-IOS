//! ATP: пак моделей.
//!
//! Подтверждено по 5 образцам: ZIP с папкой `items/` (файлы `<sname>.ati`),
//! `manifest.xml` (список моделей), `meta.txt` (JSON), `translate_en.xml`, `logo.png`.
//! Как и в ATI, все файлы хранятся без изменений, поэтому при записи ничего не теряется.

use crate::ati::{read_ati, Ati};
use crate::util::is_junk;
use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};

const SRC: &str = "atp";

#[derive(Debug, Clone, PartialEq)]
pub struct PackItem {
    pub sname: String,
    pub set: String,
    pub fullname: String,
}

impl PackItem {
    /// Путь файла модели внутри пака.
    pub fn path(&self) -> String {
        format!("items/{}.ati", self.sname)
    }
}

#[derive(Debug, Clone)]
pub struct Atp {
    pub meta: Option<serde_json::Value>,
    /// Модели в порядке манифеста.
    pub items: Vec<PackItem>,
    pub order: Vec<String>,
    pub files: BTreeMap<String, Vec<u8>>,
}

impl Atp {
    fn meta_get(&self, key: &str) -> Option<&serde_json::Value> {
        self.meta.as_ref()?.get(key)
    }
    pub fn human_name(&self) -> Option<&str> {
        self.meta_get("mHumanName")?.as_str()
    }
    pub fn sys_name(&self) -> Option<&str> {
        self.meta_get("mSysName")?.as_str()
    }
    /// Автор как записан в файле. Бывает заготовка «<author>»: интерфейс должен показать «Не указано».
    pub fn author(&self) -> Option<&str> {
        self.meta_get("mAuthor")?.as_str()
    }
    pub fn version(&self) -> Option<i64> {
        self.meta_get("version")?.as_i64()
    }
    pub fn logo(&self) -> Option<&[u8]> {
        self.files.get("logo.png").map(|v| v.as_slice())
    }
    /// Путь модели внутри пака: обычно `items/<имя>.ati`, но в некоторых паках
    /// (например prehistoric.animals) модели лежат прямо в корне архива.
    pub fn item_path(&self, item: &PackItem) -> Option<String> {
        resolve_item(&self.files, item)
    }
    pub fn item_bytes(&self, item: &PackItem) -> Option<&[u8]> {
        let path = self.item_path(item)?;
        self.files.get(&path).map(|v| v.as_slice())
    }
    /// Фоны, которые лежат в паке (`bgs/*.zip`).
    pub fn background_paths(&self) -> Vec<&str> {
        self.files
            .keys()
            .filter(|k| k.starts_with("bgs/") && k.ends_with(".zip") && !is_junk(k))
            .map(|k| k.as_str())
            .collect()
    }
    /// Читает одну модель из пака.
    pub fn read_item(&self, item: &PackItem) -> Result<Ati, String> {
        let bytes = self
            .item_bytes(item)
            .ok_or_else(|| format!("в паке нет файла «{}»", item.path()))?;
        read_ati(bytes)
    }
    /// Поиск моделей по названию (без учёта регистра).
    pub fn search(&self, query: &str) -> Vec<&PackItem> {
        let q = query.trim().to_lowercase();
        self.items
            .iter()
            .filter(|i| q.is_empty() || i.sname.to_lowercase().contains(&q))
            .collect()
    }
}

fn resolve_item(files: &BTreeMap<String, Vec<u8>>, item: &PackItem) -> Option<String> {
    let in_items = item.path();
    if files.contains_key(&in_items) {
        return Some(in_items);
    }
    let in_root = format!("{}.ati", item.sname);
    if files.contains_key(&in_root) {
        return Some(in_root);
    }
    None
}

fn parse_manifest(xml: &str) -> Result<Vec<PackItem>, String> {
    let doc = roxmltree::Document::parse(xml).map_err(|e| format!("manifest.xml: {e}"))?;
    let mut items = Vec::new();
    for n in doc
        .root_element()
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "item")
    {
        let sname = n
            .attribute("sname")
            .ok_or("manifest.xml: у модели нет sname")?
            .to_string();
        items.push(PackItem {
            sname,
            set: n.attribute("set").unwrap_or("").to_string(),
            fullname: n.attribute("fullname").unwrap_or("").to_string(),
        });
    }
    Ok(items)
}

pub fn read_atp(bytes: &[u8]) -> Result<Atp, String> {
    dc_log::debug(SRC, format!("Открываю ATP, {} байт", bytes.len()));
    let result = read_atp_inner(bytes);
    match &result {
        Ok(a) => dc_log::info(
            SRC,
            format!(
                "ATP прочитан: «{}», моделей в манифесте {}, файлов в контейнере {}",
                a.human_name().unwrap_or("без названия"),
                a.items.len(),
                a.files.len()
            ),
        ),
        Err(e) => dc_log::error(SRC, format!("Не удалось прочитать ATP: {e}")),
    }
    result
}

fn read_atp_inner(bytes: &[u8]) -> Result<Atp, String> {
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

    let manifest_bytes = files
        .get("manifest.xml")
        .ok_or("в контейнере нет manifest.xml")?;
    let manifest_xml = std::str::from_utf8(manifest_bytes)
        .map_err(|e| format!("manifest.xml не в UTF-8: {e}"))?;
    let items = parse_manifest(manifest_xml)?;

    let meta = match files.get("meta.txt") {
        Some(b) => match serde_json::from_slice::<serde_json::Value>(b) {
            Ok(v) => Some(v),
            Err(e) => {
                dc_log::warn(SRC, format!("meta.txt не разобран как JSON: {e}"));
                None
            }
        },
        None => {
            dc_log::warn(SRC, "meta.txt отсутствует: название и автор пака неизвестны");
            None
        }
    };

    let missing = items.iter().filter(|i| resolve_item(&files, i).is_none()).count();
    if missing > 0 {
        dc_log::warn(
            SRC,
            format!("{missing} моделей из манифеста не найдены как файлы в паке"),
        );
    }
    let listed: std::collections::BTreeSet<String> =
        items.iter().filter_map(|i| resolve_item(&files, i)).collect();
    let extra = files
        .keys()
        .filter(|k| k.ends_with(".ati") && !is_junk(k) && !listed.contains(*k))
        .count();
    if extra > 0 {
        dc_log::warn(
            SRC,
            format!("{extra} файлов .ati есть в паке, но их нет в манифесте"),
        );
    }

    Ok(Atp { meta, items, order, files })
}

/// Записывает пак заново из сохранённых файлов (в исходном порядке).
pub fn write_atp(atp: &Atp) -> Result<Vec<u8>, String> {
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for name in &atp.order {
        let data = atp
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
        format!("ATP записан: файлов {}, {} байт", atp.order.len(), bytes.len()),
    );
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    const META: &str = r#"{"mAuthor":"<author>","mHumanName":"test.pack","mSysName":"test.pack","version":4}"#;
    const MANIFEST: &str = r#"<?xml version='1.0' encoding='UTF-8' standalone='yes' ?><manifest><items><item sname="(H) Big Cannon" set="" fullname="test.pack:(H) Big Cannon" /><item sname="Small Sword" set="" fullname="test.pack:Small Sword" /></items></manifest>"#;
    const MODEL: &str = r#"<?xml version='1.0' encoding='UTF-8' standalone='yes' ?><unit name="test.pack:A"><point id="0" x="0.0" y="0.0" base="true" /></unit>"#;

    fn build_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (n, d) in entries {
            w.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
            w.write_all(d).unwrap();
        }
        w.finish().unwrap().into_inner()
    }

    fn sample_ati() -> Vec<u8> {
        build_zip(&[("model.xml", MODEL.as_bytes())])
    }

    fn sample() -> Vec<u8> {
        let ati = sample_ati();
        build_zip(&[
            ("meta.txt", META.as_bytes()),
            ("manifest.xml", MANIFEST.as_bytes()),
            ("logo.png", &b"PNG-logo"[..]),
            ("items/(H) Big Cannon.ati", &ati[..]),
            ("items/Small Sword.ati", &ati[..]),
        ])
    }

    #[test]
    fn reads_manifest_and_meta() {
        let p = read_atp(&sample()).unwrap();
        assert_eq!(p.items.len(), 2);
        assert_eq!(p.items[0].sname, "(H) Big Cannon");
        assert_eq!(p.human_name(), Some("test.pack"));
        assert_eq!(p.author(), Some("<author>"));
        assert_eq!(p.version(), Some(4));
        assert!(p.logo().is_some());
    }

    #[test]
    fn search_ignores_case() {
        let p = read_atp(&sample()).unwrap();
        assert_eq!(p.search("cannon").len(), 1);
        assert_eq!(p.search("SWORD").len(), 1);
        assert_eq!(p.search("").len(), 2);
        assert_eq!(p.search("нет такого").len(), 0);
    }

    #[test]
    fn reads_single_model_from_pack() {
        let p = read_atp(&sample()).unwrap();
        let a = p.read_item(&p.items[1]).unwrap();
        assert_eq!(a.points.len(), 1);
    }

    #[test]
    fn finds_models_stored_in_archive_root() {
        let ati = sample_ati();
        let z = build_zip(&[
            ("meta.txt", META.as_bytes()),
            ("manifest.xml", MANIFEST.as_bytes()),
            ("(H) Big Cannon.ati", &ati[..]),
            ("items/Small Sword.ati", &ati[..]),
            ("__MACOSX/._manifest.xml", &b"junk"[..]),
        ]);
        let p = read_atp(&z).unwrap();
        assert_eq!(p.item_path(&p.items[0]).as_deref(), Some("(H) Big Cannon.ati"));
        assert_eq!(p.item_path(&p.items[1]).as_deref(), Some("items/Small Sword.ati"));
        assert!(p.read_item(&p.items[0]).is_ok());
    }

    #[test]
    fn missing_model_file_is_an_error() {
        let z = build_zip(&[
            ("manifest.xml", MANIFEST.as_bytes()),
            ("meta.txt", META.as_bytes()),
        ]);
        let p = read_atp(&z).unwrap();
        assert!(p.read_item(&p.items[0]).is_err());
    }

    #[test]
    fn roundtrip_keeps_every_file() {
        let a = read_atp(&sample()).unwrap();
        let bytes = write_atp(&a).unwrap();
        let b = read_atp(&bytes).unwrap();
        assert_eq!(a.files, b.files);
        assert_eq!(a.order, b.order);
    }

    #[test]
    fn rejects_missing_manifest() {
        let z = build_zip(&[("meta.txt", META.as_bytes())]);
        assert!(read_atp(&z).unwrap_err().contains("manifest.xml"));
    }
}
