//! Проверка редактора на настоящих сценах и паках из приложения (нужна DC_ASSETS_DIR).

use dc_editor::session::Session;
use std::path::{Path, PathBuf};

fn walk(dir: &Path, ext: &str, out: &mut Vec<PathBuf>) {
    if let Ok(rd) = std::fs::read_dir(dir) {
        let mut v: Vec<_> = rd.flatten().map(|e| e.path()).collect();
        v.sort();
        for p in v {
            if p.is_dir() {
                walk(&p, ext, out);
            } else if p.extension().map_or(false, |e| e == ext) {
                out.push(p);
            }
        }
    }
}

fn png_size(b: &[u8]) -> Option<(f32, f32)> {
    if b.len() < 24 || &b[1..4] != b"PNG" {
        return None;
    }
    let w = u32::from_be_bytes([b[16], b[17], b[18], b[19]]) as f32;
    let h = u32::from_be_bytes([b[20], b[21], b[22], b[23]]) as f32;
    Some((w, h))
}

fn assets_dir() -> Option<PathBuf> {
    std::env::var("DC_ASSETS_DIR").ok().map(PathBuf::from)
}

fn load_packs(s: &mut Session, dir: &Path) -> usize {
    let mut packs = Vec::new();
    walk(dir, "atp", &mut packs);
    let mut n = 0;
    for p in packs {
        if s.lib.add_pack(&std::fs::read(&p).unwrap()).is_ok() {
            n += 1;
        }
    }
    n
}

#[test]
fn real_scenes_render_with_all_images_found() {
    let Some(dir) = assets_dir() else {
        println!("DC_ASSETS_DIR не задана, проверка пропущена");
        return;
    };
    let mut scenes = Vec::new();
    walk(&dir, "ats", &mut scenes);
    assert!(!scenes.is_empty());
    let (mut groups, mut items, mut missing_img, mut far, mut checked) = (0usize, 0usize, 0usize, 0usize, 0usize);
    let mut missing_items: Vec<String> = Vec::new();
    let mut failed = Vec::new();
    for p in &scenes {
        let label = p.file_name().unwrap().to_string_lossy().to_string();
        let mut s = match Session::open(&std::fs::read(p).unwrap(), &label) {
            Ok(s) => s,
            Err(e) => {
                failed.push(format!("{label}: {e}"));
                continue;
            }
        };
        load_packs(&mut s, &dir);
        for i in 0..s.frame_count() {
            s.select_frame(i).unwrap();
            let r = match s.render_edit() {
                Ok(r) => r,
                Err(e) => {
                    failed.push(format!("{label} кадр {i}: {e}"));
                    continue;
                }
            };
            missing_img += r.missing_images;
            for m in &r.missing_items {
                if !missing_items.contains(&format!("{label}:{m}")) {
                    missing_items.push(format!("{label}:{m}"));
                }
            }
            for g in &r.groups {
                groups += 1;
                for it in &g.items {
                    items += 1;
                    if !it.m.iter().all(|v| v.is_finite()) {
                        failed.push(format!("{label} кадр {i}: матрица не число у картинки {}", it.image));
                        continue;
                    }
                    let Some(png) = s.image_by_id(it.image) else {
                        failed.push(format!("{label} кадр {i}: нет картинки id {}", it.image));
                        continue;
                    };
                    if let Some((w, h)) = png_size(&png) {
                        // центр картинки должен лежать рядом с точками юнита
                        let m = dc_editor::affine::Affine { a: it.m[0], b: it.m[1], c: it.m[2], d: it.m[3], tx: it.m[4], ty: it.m[5] };
                        let (cx, cy) = m.apply(w / 2.0, h / 2.0);
                        let scale = (it.m[0] as f64).hypot(it.m[1] as f64) as f32;
                        let reach = (w + h) * scale.max(0.05) + 40.0;
                        let near = r
                            .handles
                            .iter()
                            .filter(|hd| hd.unit == g.unit)
                            .any(|hd| (hd.x - cx).hypot(hd.y - cy) <= reach);
                        checked += 1;
                        if !near {
                            far += 1;
                        }
                    }
                }
            }
        }
        // воспроизведение: первый, средний и последний кадры без ошибок
        match s.playback_len() {
            Ok(n) if n > 0 => {
                for i in [0, n / 2, n - 1] {
                    if let Err(e) = s.render_playback(i) {
                        failed.push(format!("{label} воспроизведение {i}: {e}"));
                    }
                }
            }
            Ok(_) => {}
            Err(e) => failed.push(format!("{label}: таймлайн: {e}")),
        }
    }
    println!(
        "сцен {}, групп {groups}, картинок {items}, не найдено файлов картинок {missing_img}, моделей не найдено {} {:?}, далеко от скелета {far} из {checked}",
        scenes.len(),
        missing_items.len(),
        missing_items.iter().take(6).collect::<Vec<_>>()
    );
    assert!(failed.is_empty(), "ошибки:\n{}", failed.join("\n"));
    assert!(items > 1000, "слишком мало картинок: {items}");
    assert!((far as f64) < 0.02 * (checked as f64), "картинки лежат далеко от скелета: {far} из {checked}");
}

#[test]
fn add_unit_from_a_pack_to_a_new_scene_and_save_roundtrip() {
    let Some(dir) = assets_dir() else {
        println!("DC_ASSETS_DIR не задана, проверка пропущена");
        return;
    };
    let mut s = Session::new_scene(480.0, 320.0, "Проба");
    assert!(load_packs(&mut s, &dir) >= 1);
    let (pack, sname) = {
        let packs = s.lib.packs();
        let p = packs.iter().find(|p| p.name == "vk.gr2").expect("в assets есть пак vk.gr2");
        (p.name.clone(), p.items.iter().find(|i| i.0 == "knight").unwrap().0.clone())
    };
    let name = s.add_unit(&pack, &sname).unwrap();
    assert_eq!(name, "vk.gr2:knight");
    let r = s.render_edit().unwrap();
    assert!(r.missing_items.is_empty());
    let n_items: usize = r.groups.iter().map(|g| g.items.len()).sum();
    assert!(n_items >= 8, "у рыцаря должно быть много частей, а их {n_items}");
    // добавление второй копии получает суффикс
    assert_eq!(s.add_unit(&pack, &sname).unwrap(), "vk.gr2:knight#1");
    // правка позы, второй кадр (копия первого), камера, сохранение, повторное открытие
    s.add_frame();
    s.begin_edit();
    let hand = s.state_json()["units"][0]["name"].as_str().unwrap().to_string();
    assert!(s.drag_point(&hand, 9, 300.0, 100.0).unwrap_or(false));
    s.transform_camera(30.0, 0.0, 1.2, 0.0, 240.0, 160.0).unwrap();
    let bytes = s.save().unwrap();
    let mut again = Session::open(&bytes, "x").unwrap();
    load_packs(&mut again, &dir);
    assert_eq!(again.frame_count(), 2);
    assert!(again.ats.files.keys().any(|k| k == "vk.gr2/items/knight.ati"), "модель скопирована в сцену");
    // модель берётся из самой сцены, даже без паков
    let mut alone = Session::open(&bytes, "y").unwrap();
    let r1 = alone.render_edit().unwrap();
    assert!(r1.missing_items.is_empty(), "{:?}", r1.missing_items);
    assert!(again.playback_len().unwrap() > 20);
}

#[test]
fn playback_frames_render_fast_enough_for_60_fps() {
    let Some(dir) = assets_dir() else {
        println!("DC_ASSETS_DIR не задана, проверка скорости пропущена");
        return;
    };
    let mut scenes = Vec::new();
    walk(&dir, "ats", &mut scenes);
    let mut worst_avg = 0.0f64;
    for p in &scenes {
        let label = p.file_name().unwrap().to_string_lossy().to_string();
        let mut s = Session::open(&std::fs::read(p).unwrap(), &label).unwrap();
        load_packs(&mut s, &dir);
        let n = s.playback_len().unwrap();
        // прогрев: подгрузка моделей
        for i in (0..n).step_by((n / 20).max(1)) {
            dc_editor::api::render_bin(&mut s, 1, i).unwrap();
        }
        let t0 = std::time::Instant::now();
        let frames = n.min(600);
        let mut bytes = 0usize;
        for i in 0..frames {
            bytes += dc_editor::api::render_bin(&mut s, 1, i).unwrap().len();
        }
        let avg_ms = t0.elapsed().as_secs_f64() * 1000.0 / frames as f64;
        let g0 = s.render_playback(n / 2).unwrap();
        println!(
            "{label}: кадров {frames}, в среднем {avg_ms:.3} мс на кадр, {} байт на кадр, групп в середине {}, картинок {}",
            bytes / frames,
            g0.groups.len(),
            g0.groups.iter().map(|g| g.items.len()).sum::<usize>()
        );
        worst_avg = worst_avg.max(avg_ms);
    }
    assert!(worst_avg < 5.0, "кадр считается слишком долго: {worst_avg:.2} мс");
}
