//! Кадровая («покадровая») анимация предмета — файл `animations_v2.txt` внутри `.ats`.
//!
//! Формат взят из оригинала: `units.SceneHelper.performSaveToPath` пишет
//! **JSON-массив** объектов `units.FBFAnimation[]` через Gson, а
//! `performLoadingFromPath` читает его обратно тем же типом. Поля Gson берёт
//! из полей класса, поэтому имена — `unitname`, `startFrameId`, `endFrameId`,
//! `period`, `loop`.
//!
//! Смысл (по `FBFAnimation.inRange` / `toIndices`): у юнита есть диапазон
//! кадров сцены (по `id` кадров, `-1` — без границы), внутри диапазона
//! внутренние картинки предмета (`state`) сменяются каждые `period` кадров
//! воспроизведения; `loop` включает повтор, назад кадры не идут никогда.

use serde::{Deserialize, Serialize};

use crate::ats::Ats;

pub const FILE: &str = "animations_v2.txt";
/// Пределы периода из оригинала (`FBFAnimation.MIN_PERIOD`/`MAX_PERIOD`);
/// в интерфейсе период задаётся ползунком 1…20.
pub const MIN_PERIOD: i64 = 1;
pub const MAX_PERIOD: i64 = 20;
/// Значение «границы нет» в `startFrameId`/`endFrameId`.
pub const NO_BOUND: i64 = -1;

/// Одна покадровая анимация юнита. Имена полей — как в Gson оригинала.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FbfAnimation {
    #[serde(default)]
    pub unitname: String,
    #[serde(default, rename = "startFrameId")]
    pub start_frame_id: i64,
    #[serde(default, rename = "endFrameId")]
    pub end_frame_id: i64,
    #[serde(default)]
    pub period: i64,
    /// Поле называется `loop`, но это ключевое слово Rust — поэтому имя поля
    /// другое, а в JSON пишется ровно как в оригинале.
    #[serde(default, rename = "loop")]
    pub loop_on: bool,
}

impl FbfAnimation {
    pub fn new(unit: &str, start: i64, end: i64, period: i64, loop_on: bool) -> FbfAnimation {
        FbfAnimation {
            unitname: unit.to_string(),
            start_frame_id: start,
            end_frame_id: end,
            period: period.clamp(MIN_PERIOD, MAX_PERIOD),
            loop_on,
        }
    }

    /// Номер внутренней картинки для кадра сцены `frame_index` (0 — первый).
    ///
    /// Без зацикливания последовательность доходит до последней картинки и
    /// стоит на ней — поэтому «туда-обратно» невозможно.
    pub fn picture_index(&self, frame_index: usize, pictures: usize) -> Option<usize> {
        if pictures == 0 {
            return None;
        }
        let period = self.period.max(MIN_PERIOD) as usize;
        let first = if self.start_frame_id == NO_BOUND {
            0
        } else {
            self.start_frame_id.max(0) as usize
        };
        let last = if self.end_frame_id == NO_BOUND {
            usize::MAX
        } else {
            self.end_frame_id.max(0) as usize
        };
        if frame_index < first || frame_index > last {
            return None;
        }
        let step = (frame_index - first) / period;
        Some(if self.loop_on {
            step % pictures
        } else {
            step.min(pictures - 1)
        })
    }
}

/// Читает анимации сцены. Битый JSON — ошибка, чтобы не затереть файл при сохранении.
///
/// Пустой файл и `{}` (так выглядит файл новой сцены) считаются пустым списком:
/// это не порча данных, анимаций там просто нет.
pub fn read(ats: &Ats) -> Result<Vec<FbfAnimation>, String> {
    let Some(bytes) = ats.files.get(FILE) else { return Ok(Vec::new()) };
    let text = std::str::from_utf8(bytes).map_err(|e| format!("{FILE} не в UTF-8: {e}"))?;
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed == "{}" || trimmed == "null" {
        return Ok(Vec::new());
    }
    serde_json::from_str(trimmed).map_err(|e| format!("{FILE} не разобран: {e}"))
}

/// Записывает анимации в сцену (файл и разобранное поле).
///
/// Пустой список — это `[]`, а не удаление файла: оригинал всегда пишет файл
/// целиком (`Gson` от пустого массива), и сцена без него читается только нами.
pub fn write(ats: &mut Ats, animations: &[FbfAnimation]) -> Result<(), String> {
    let text = serde_json::to_string(animations).map_err(|e| format!("{FILE} не собран: {e}"))?;
    ats.files.insert(FILE.to_string(), text.clone().into_bytes());
    if !ats.order.iter().any(|n| n == FILE) {
        ats.order.push(FILE.to_string());
    }
    ats.animations = serde_json::from_str(&text).ok();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn empty_ats() -> Ats {
        Ats {
            scene: crate::ats::Scene {
                version_code: 376,
                width: 480.0,
                height: 320.0,
                interframes: 24,
                no_interpolation: None,
                no_interpolation_frames: None,
                frames: Vec::new(),
                attrs: BTreeMap::new(),
            },
            metadata: None,
            animations: None,
            order: vec!["model.xml".into()],
            files: BTreeMap::new(),
        }
    }

    #[test]
    fn json_field_names_match_the_original() {
        let a = FbfAnimation::new("p:fire", 3, 9, 2, true);
        let text = serde_json::to_string(&a).unwrap();
        assert_eq!(
            text,
            r#"{"unitname":"p:fire","startFrameId":3,"endFrameId":9,"period":2,"loop":true}"#
        );
        let back: FbfAnimation = serde_json::from_str(&text).unwrap();
        assert_eq!(back, a);
    }

    #[test]
    fn empty_new_scene_file_is_not_an_error() {
        let mut ats = empty_ats();
        ats.files.insert(FILE.into(), b"{}".to_vec());
        assert!(read(&ats).unwrap().is_empty(), "{{}} значит «анимаций нет»");
        ats.files.insert(FILE.into(), b"".to_vec());
        assert!(read(&ats).unwrap().is_empty());
        ats.files.insert(FILE.into(), b"{oops".to_vec());
        assert!(read(&ats).is_err(), "порчу не прячем");
    }

    #[test]
    fn reads_an_array_like_the_original_writes_it() {
        let mut ats = empty_ats();
        ats.files.insert(
            FILE.into(),
            br#"[{"unitname":"p:fire","startFrameId":0,"endFrameId":7,"period":2,"loop":true}]"#.to_vec(),
        );
        let list = read(&ats).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].unitname, "p:fire");
        assert_eq!(list[0].end_frame_id, 7);
    }

    #[test]
    fn write_and_read_roundtrip_keeps_file_in_the_archive() {
        let mut ats = empty_ats();
        let list = vec![FbfAnimation::new("p:a", 1, 5, 3, false)];
        write(&mut ats, &list).unwrap();
        assert!(ats.files.contains_key(FILE));
        assert!(ats.order.iter().any(|n| n == FILE));
        assert_eq!(read(&ats).unwrap(), list);
        write(&mut ats, &[]).unwrap();
        assert_eq!(ats.files.get(FILE).map(|b| b.as_slice()), Some(&b"[]"[..]),
            "пустой список — это массив, а не удаление файла");
        assert!(read(&ats).unwrap().is_empty());
    }

    #[test]
    fn pictures_go_forward_only_without_ping_pong() {
        let a = FbfAnimation::new("p:a", 10, 30, 2, false);
        assert_eq!(a.picture_index(10, 3), Some(0));
        assert_eq!(a.picture_index(12, 3), Some(1));
        assert_eq!(a.picture_index(14, 3), Some(2));
        assert_eq!(a.picture_index(16, 3), Some(2), "дальше последней картинки не идём");
        assert_eq!(a.picture_index(20, 3), Some(2));
        assert_eq!(a.picture_index(29, 3), Some(2));
        assert_eq!(a.picture_index(9, 3), None, "до диапазона — как в файле");
        assert_eq!(a.picture_index(31, 3), None, "после диапазона — как в файле");
    }

    #[test]
    fn loop_wraps_around() {
        let a = FbfAnimation::new("p:a", 0, 20, 1, true);
        assert_eq!(a.picture_index(0, 3), Some(0));
        assert_eq!(a.picture_index(3, 3), Some(0));
        assert_eq!(a.picture_index(4, 3), Some(1));
    }

    #[test]
    fn no_bounds_means_whole_scene() {
        let a = FbfAnimation::new("p:a", NO_BOUND, NO_BOUND, 2, false);
        assert_eq!(a.picture_index(0, 2), Some(0));
        assert_eq!(a.picture_index(2, 2), Some(1));
        assert_eq!(a.picture_index(999, 2), Some(1));
    }
}
