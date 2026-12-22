//! Кадровая («покадровая») анимация предмета — файл `animations_v2.txt` внутри `.ats`.
//!
//! Формат взят из оригинала: `units.SceneHelper.performSaveToPath` пишет
//! **JSON-массив** объектов `units.FBFAnimation[]` через Gson, а
//! `performLoadingFromPath` читает его обратно тем же типом. Поля Gson берёт
//! из полей класса, поэтому имена — `unitname`, `startFrameId`, `endFrameId`,
//! `period`, `loop`.
//!
//! Смысл (по `FBFAnimation.inRange` / `toIndices` и `OngoingAnimations.startAnimationFor`
//! вместе с `Unit.nextState`): у юнита есть диапазон кадров сцены (по `id` кадров,
//! `-1` — без границы). Внутри диапазона картинки предмета (`state`) меняются
//! каждые `period` кадров воспроизведения и идут **по кругу** (после последней
//! снова первая). Флаг `loop` — это галочка «Чередовать прямой и обратный порядок
//! кадров» в оригинале: с ней после последней картинки порядок разворачивается
//! и картинки идут назад до первой (`Unit.nextState` крутит список и меняет
//! направление на границах).

use serde::{Deserialize, Serialize};

use crate::ats::Ats;

pub const FILE: &str = "animations_v2.txt";
/// Пределы периода: ползунок оригинала даёт 53…3 (`getPeriod`), ниже 1 период
/// не бывает — иначе деление на ноль. `MAX_PERIOD` — самый медленный край ползунка.
pub const MIN_PERIOD: i64 = 1;
pub const MAX_PERIOD: i64 = 53;

/// Ползунок скорости в оригинале (`FBFAnimationFragment`): 11 положений,
/// `getPeriod(скорость) = 53 - 5 * скорость` при скорости 0…10, а в подписи
/// «Скорость анимации N» показывается скорость+1, то есть 1…11.
pub const SPEED_MIN: i64 = 1;
pub const SPEED_MAX: i64 = 11;

/// Период (кадров на картинку) для положения ползунка 1…11 — как `getPeriod`.
pub fn period_for_speed(speed: i64) -> i64 {
    MAX_PERIOD - 5 * (speed.clamp(SPEED_MIN, SPEED_MAX) - 1)
}

/// Положение ползунка 1…11 для периода — как `getSpeed(period)` (обратная к предыдущей).
pub fn speed_for_period(period: i64) -> i64 {
    let p = period.clamp(period_for_speed(SPEED_MAX), MAX_PERIOD);
    ((MAX_PERIOD - p) / 5 + 1).clamp(SPEED_MIN, SPEED_MAX)
}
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

    /// Номер внутренней картинки для смещения `offset` кадров от начала диапазона.
    ///
    /// Шаг — каждые `period` кадров (как счётчик `AnimationState.counter` в
    /// оригинале). Без `loop` картинки идут по кругу вперёд; с `loop` — вперёд
    /// до последней и назад до первой («чередовать прямой и обратный порядок»).
    pub fn picture_index(&self, offset: usize, pictures: usize) -> usize {
        if pictures <= 1 {
            return 0;
        }
        let period = self.period.clamp(MIN_PERIOD, MAX_PERIOD) as usize;
        let step = offset / period;
        if self.loop_on {
            let cycle = 2 * (pictures - 1);
            let pos = step % cycle;
            if pos < pictures {
                pos
            } else {
                cycle - pos
            }
        } else {
            step % pictures
        }
    }

    /// Попадает ли ключевой кадр сцены (индекс) в диапазон анимации.
    pub fn covers_index(&self, key_index: usize) -> bool {
        let first = if self.start_frame_id == NO_BOUND {
            return true;
        } else {
            self.start_frame_id.max(0) as usize
        };
        let last = if self.end_frame_id == NO_BOUND {
            usize::MAX
        } else {
            self.end_frame_id.max(0) as usize
        };
        key_index >= first && key_index <= last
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
    fn without_loop_pictures_go_round_forward() {
        // Как `Unit.nextState`: список картинок крутится, после последней идёт первая.
        let a = FbfAnimation::new("p:a", 10, 30, 2, false);
        assert_eq!(a.picture_index(0, 3), 0);
        assert_eq!(a.picture_index(2, 3), 1);
        assert_eq!(a.picture_index(4, 3), 2);
        assert_eq!(a.picture_index(6, 3), 0, "после последней — снова первая");
        assert_eq!(a.picture_index(5, 3), 2, "смена ровно каждые period кадров");
        assert_eq!(a.picture_index(0, 1), 0, "одна картинка — менять нечего");
    }

    #[test]
    fn loop_means_back_and_forth_like_the_original_checkbox() {
        let a = FbfAnimation::new("p:a", 0, 20, 1, true);
        let seq: Vec<usize> = (0..9).map(|i| a.picture_index(i, 3)).collect();
        assert_eq!(seq, vec![0, 1, 2, 1, 0, 1, 2, 1, 0], "чередование прямого и обратного");
    }

    #[test]
    fn speed_matches_the_original_slider() {
        // getPeriod(0)=53 … getPeriod(10)=3, подпись — скорость+1 (1…11).
        assert_eq!(period_for_speed(1), 53);
        assert_eq!(period_for_speed(11), 3);
        assert_eq!(period_for_speed(6), 28);
        for s in SPEED_MIN..=SPEED_MAX {
            assert_eq!(speed_for_period(period_for_speed(s)), s, "скорость {s} туда и обратно");
        }
    }

    #[test]
    fn range_is_checked_by_key_frame_index() {
        let a = FbfAnimation::new("p:a", 3, 7, 2, false);
        assert!(!a.covers_index(2));
        assert!(a.covers_index(3));
        assert!(a.covers_index(7));
        assert!(!a.covers_index(8));
        assert!(FbfAnimation::new("p:a", NO_BOUND, NO_BOUND, 2, false).covers_index(999));
    }
}
