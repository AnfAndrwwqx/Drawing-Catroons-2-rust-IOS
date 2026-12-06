//! Проверка на настоящих образцах. Запускается только если задана переменная
//! DC_SAMPLES_DIR (папка с .ati файлами). На GitHub без образцов тест пропускается.

use std::path::{Path, PathBuf};

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().map(|x| x == "ati").unwrap_or(false) {
                out.push(p);
            }
        }
    }
}

#[test]
fn real_ati_samples_roundtrip() {
    let Ok(dir) = std::env::var("DC_SAMPLES_DIR") else {
        println!("DC_SAMPLES_DIR не задана, проверка на образцах пропущена");
        return;
    };
    let mut files = Vec::new();
    walk(Path::new(&dir), &mut files);
    assert!(!files.is_empty(), "в {dir} нет .ati файлов");
    let mut failed = Vec::new();
    for p in &files {
        let bytes = std::fs::read(p).unwrap();
        match dc_formats::ati::read_ati(&bytes) {
            Ok(a) => {
                let out = dc_formats::ati::write_ati(&a).unwrap();
                let b = dc_formats::ati::read_ati(&out).unwrap();
                if a.files != b.files {
                    failed.push(format!("{}: после записи файлы отличаются", p.display()));
                }
            }
            Err(e) => failed.push(format!("{}: {e}", p.display())),
        }
    }
    println!("проверено {} ATI, ошибок {}", files.len(), failed.len());
    assert!(failed.is_empty(), "ошибки:\n{}", failed.join("\n"));
}
