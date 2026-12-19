//! Проверка на всех настоящих паках и сценах из приложения.
//! Запускается только если задана DC_ASSETS_DIR (папка assets из APK с .atp и .ats).
//! На GitHub без файлов тест пропускается: чужие модели в репозиторий не кладём.

use dc_formats::{ati, atp, ats};
use std::path::{Path, PathBuf};

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    if let Ok(rd) = std::fs::read_dir(dir) {
        let mut v: Vec<_> = rd.flatten().map(|e| e.path()).collect();
        v.sort();
        for p in v {
            if p.is_dir() {
                walk(&p, out);
            } else if matches!(p.extension().and_then(|e| e.to_str()), Some("atp" | "ats")) {
                out.push(p);
            }
        }
    }
}

/// Одинаковы ли два XML: порядок атрибутов не важен, числа сравниваются как числа.
fn same_xml(a: roxmltree::Node, b: roxmltree::Node) -> bool {
    if a.tag_name().name() != b.tag_name().name() {
        return false;
    }
    let mut x: Vec<(String, String)> = a.attributes().map(|t| (t.name().into(), t.value().into())).collect();
    let mut y: Vec<(String, String)> = b.attributes().map(|t| (t.name().into(), t.value().into())).collect();
    x.sort();
    y.sort();
    if x.len() != y.len() {
        return false;
    }
    for ((k1, v1), (k2, v2)) in x.iter().zip(&y) {
        let eq = v1 == v2
            || matches!((v1.trim().parse::<f64>(), v2.trim().parse::<f64>()), (Ok(p), Ok(q)) if p == q);
        if k1 != k2 || !eq {
            return false;
        }
    }
    let ca: Vec<_> = a.children().filter(|n| n.is_element()).collect();
    let cb: Vec<_> = b.children().filter(|n| n.is_element()).collect();
    ca.len() == cb.len() && ca.into_iter().zip(cb).all(|(p, q)| same_xml(p, q))
}

#[derive(Default)]
struct Stats {
    packs: usize,
    scenes: usize,
    items: usize,
    manifest_items: usize,
    frames: usize,
    units: usize,
    points: usize,
}

#[test]
fn real_packs_and_scenes_roundtrip() {
    let Ok(dir) = std::env::var("DC_ASSETS_DIR") else {
        println!("DC_ASSETS_DIR не задана, проверка на настоящих файлах пропущена");
        return;
    };
    let mut files = Vec::new();
    walk(Path::new(&dir), &mut files);
    assert!(!files.is_empty(), "в {dir} нет .atp/.ats файлов");
    let mut st = Stats::default();
    let mut failed: Vec<String> = Vec::new();

    for p in &files {
        let bytes = std::fs::read(p).unwrap();
        let is_pack = p.extension().map_or(false, |e| e == "atp");
        let label = p.display().to_string();
        if is_pack {
            match atp::read_atp(&bytes) {
                Err(e) => failed.push(format!("{label}: {e}")),
                Ok(a) => {
                    st.packs += 1;
                    st.manifest_items += a.items.len();
                    let out = atp::write_atp(&a).unwrap();
                    let b = atp::read_atp(&out).unwrap();
                    if a.files != b.files || a.order != b.order {
                        failed.push(format!("{label}: после записи файлы отличаются"));
                    }
                    for it in &a.items {
                        match a.read_item(it) {
                            Ok(m) => {
                                st.items += 1;
                                st.points += m.points.len();
                            }
                            Err(e) => failed.push(format!("{label}: {}: {e}", it.sname)),
                        }
                    }
                }
            }
        } else {
            match ats::read_ats(&bytes) {
                Err(e) => failed.push(format!("{label}: {e}")),
                Ok(a) => {
                    st.scenes += 1;
                    st.frames += a.scene.frames.len();
                    for f in &a.scene.frames {
                        st.units += f.units.len();
                        st.points += f.units.iter().map(|u| u.points.len()).sum::<usize>();
                    }
                    let out = ats::write_ats(&a).unwrap();
                    let b = ats::read_ats(&out).unwrap();
                    if a.files != b.files || a.order != b.order {
                        failed.push(format!("{label}: после записи файлы отличаются"));
                    }
                    // Разобранная сцена должна собираться обратно в тот же model.xml.
                    let orig = std::str::from_utf8(&a.files["model.xml"]).unwrap();
                    let rebuilt = ats::scene_to_xml(&a.scene);
                    let d1 = roxmltree::Document::parse(orig).unwrap();
                    let d2 = roxmltree::Document::parse(&rebuilt).unwrap();
                    if !same_xml(d1.root_element(), d2.root_element()) {
                        failed.push(format!("{label}: scene_to_xml не воспроизводит model.xml"));
                    }
                    if ats::parse_scene(&rebuilt).unwrap() != a.scene {
                        failed.push(format!("{label}: сцена изменилась после сборки в XML и разбора"));
                    }
                    for path in a.bundled_item_paths() {
                        match a.read_bundled_item(path) {
                            Ok(m) => {
                                st.items += 1;
                                st.points += m.points.len();
                            }
                            Err(e) => failed.push(format!("{label}: {path}: {e}")),
                        }
                    }
                }
            }
        }
    }
    // Одиночные .ati отдельно не проверяем: их покрывает samples.rs.
    let _ = ati::read_ati;
    println!(
        "паков {} (моделей в манифестах {}), сцен {} (кадров {}, юнитов {}), моделей прочитано {}, точек {}, ошибок {}",
        st.packs, st.manifest_items, st.scenes, st.frames, st.units, st.items, st.points, failed.len()
    );
    assert!(failed.is_empty(), "ошибки:\n{}", failed.join("\n"));
}
