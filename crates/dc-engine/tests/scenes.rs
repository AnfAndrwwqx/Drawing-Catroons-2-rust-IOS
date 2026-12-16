//! Проверка движка на настоящих сценах из приложения.
//! Запускается только если задана DC_ASSETS_DIR (папка assets из APK с .ats).

use dc_engine::timeline::{build_timeline, playback_length};
use dc_engine::state::UnitState;
use dc_formats::ats::read_ats;
use std::path::{Path, PathBuf};

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    if let Ok(rd) = std::fs::read_dir(dir) {
        let mut v: Vec<_> = rd.flatten().map(|e| e.path()).collect();
        v.sort();
        for p in v {
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().map_or(false, |e| e == "ats") {
                out.push(p);
            }
        }
    }
}

#[test]
fn real_scenes_build_timelines() {
    let Ok(dir) = std::env::var("DC_ASSETS_DIR") else {
        println!("DC_ASSETS_DIR не задана, проверка на настоящих сценах пропущена");
        return;
    };
    let mut files = Vec::new();
    walk(Path::new(&dir), &mut files);
    assert!(!files.is_empty(), "в {dir} нет .ats");
    let mut failed = Vec::new();
    let (mut scenes, mut play, mut keys, mut held_total) = (0, 0, 0, 0);
    for p in &files {
        let label = p.display().to_string();
        let ats = match read_ats(&std::fs::read(p).unwrap()) {
            Ok(a) => a,
            Err(e) => {
                failed.push(format!("{label}: {e}"));
                continue;
            }
        };
        let tl = match build_timeline(&ats.scene) {
            Ok(t) => t,
            Err(e) => {
                failed.push(format!("{label}: {e}"));
                continue;
            }
        };
        scenes += 1;
        keys += ats.scene.frames.len();
        play += tl.len();
        held_total += tl.held_units.len();
        let n = ats.scene.interframes.max(0) as usize;
        if tl.len() != playback_length(ats.scene.frames.len(), n) {
            failed.push(format!("{label}: кадров {} вместо {}", tl.len(), playback_length(ats.scene.frames.len(), n)));
        }
        for f in &tl.frames {
            for u in &f.units {
                let ok = u.state.scale > 0.0
                    && u.state.alpha.is_finite()
                    && u.state.points.iter().all(|q| q.x.is_finite() && q.y.is_finite());
                if !ok {
                    failed.push(format!("{label}: кадр {} юнит «{}» с нечисловыми координатами", f.index, u.name));
                    break;
                }
            }
            let c = f.camera;
            if ![c.scale, c.rotate, c.tx, c.ty].iter().all(|v| v.is_finite()) {
                failed.push(format!("{label}: кадр {} камера не число", f.index));
            }
        }
        // Ключевые кадры в таймлайне совпадают с кадрами сцены.
        for (k, fr) in ats.scene.frames.iter().enumerate() {
            let pf = tl.frames.iter().find(|f| f.is_key && f.key_index == k).unwrap();
            if pf.units.len() != fr.units.len() {
                failed.push(format!("{label}: ключевой кадр {k} потерял юниты"));
                continue;
            }
            for (pu, su) in pf.units.iter().zip(&fr.units) {
                if pu.state != UnitState::from_unit(su).unwrap() {
                    failed.push(format!("{label}: ключевой кадр {k} юнит «{}» изменился", su.name));
                }
            }
        }
        // Первый промежуточный кадр между первой парой не выбивается за размер сцены в разы.
        if tl.len() > 1 && n > 0 {
            let w = tl.width * 20.0;
            if tl.frames[1].units.iter().any(|u| u.state.points.iter().any(|q| q.x.abs() > w)) {
                failed.push(format!("{label}: промежуточный кадр далеко за пределами сцены"));
            }
        }
        if !tl.held_units.is_empty() {
            println!("{label}: не интерполируются (остаются на месте): {:?}", tl.held_units);
        }
    }
    println!(
        "сцен {scenes}, ключевых кадров {keys}, кадров воспроизведения {play}, юнитов «на месте» {held_total}, ошибок {}",
        failed.len()
    );
    assert!(failed.is_empty(), "ошибки:\n{}", failed.join("\n"));
}
