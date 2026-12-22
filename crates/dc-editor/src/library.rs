//! Библиотека моделей: паки (`.atp`) и модели, лежащие внутри сцены.
//!
//! Имя юнита в сцене: `пак:модель` (с суффиксом `#N` у копий) или `@:модель` для моделей,
//! созданных пользователем (лежат в корне сцены как `модель.ati`).

use dc_formats::ati::{read_ati, Ati};
use dc_formats::atp::{read_atp, Atp};
use crate::intern::Interner;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

const SRC: &str = "library";

/// Картинка, привязанная к кости.
#[derive(Debug, Clone, PartialEq)]
pub struct Asset {
    pub start: i64,
    pub end: i64,
    pub bm: String,
    pub x_offset: f32,
    pub y_offset: f32,
    pub weight: i64,
    pub state: i64,
    /// `flipped="true"` в assets.xml: картинка уже нарисована для отзеркаленного юнита.
    pub native_flipped: bool,
}

#[derive(Debug)]
pub struct Item {
    pub key: String,
    pub ati: Ati,
    pub assets: Vec<Asset>,
    /// Длина кости в покое (по модели) для каждой конечной точки.
    pub rest: HashMap<i64, f32>,
    /// Точки, у которых кость растягивается (`stretchable="true"`).
    pub stretchable: HashSet<i64>,
    /// Кэш идентификаторов картинок (индекс в `assets` → id в `Interner`), чтобы не собирать строки на каждом кадре.
    image_ids: RefCell<Vec<u32>>,
}

impl Item {
    pub fn from_ati(key: &str, ati: Ati) -> Item {
        let assets: Vec<Asset> = ati
            .edge_assets
            .iter()
            .filter_map(|e| {
                let a = &e.attrs;
                Some(Asset {
                    start: a.get("start")?.trim().parse().ok()?,
                    end: a.get("end")?.trim().parse().ok()?,
                    bm: a.get("bm")?.clone(),
                    x_offset: a.get("x_offset").and_then(|v| v.trim().parse().ok()).unwrap_or(0.0),
                    y_offset: a.get("y_offset").and_then(|v| v.trim().parse().ok()).unwrap_or(0.0),
                    weight: a.get("weight").and_then(|v| v.trim().parse::<f64>().ok()).map_or(0, |v| v as i64),
                    state: a.get("state").and_then(|v| v.trim().parse::<f64>().ok()).map_or(0, |v| v as i64),
                    native_flipped: a.get("flipped").map_or(false, |v| v.trim() == "true"),
                })
            })
            .collect();
        let mut rest = HashMap::new();
        let mut stretchable = HashSet::new();
        for p in &ati.points {
            if p.attrs.get("stretchable").map_or(false, |v| v.trim() == "true") {
                stretchable.insert(p.id);
            }
            if let Some(par) = p.parent.and_then(|id| ati.points.iter().find(|q| q.id == id)) {
                rest.insert(p.id, (p.x - par.x).hypot(p.y - par.y) as f32);
            }
        }
        let image_ids = RefCell::new(vec![u32::MAX; assets.len()]);
        Item { key: key.to_string(), ati, assets, rest, stretchable, image_ids }
    }

    /// Порт `UnitAssets.getDrawable`: ищет картинку для кости; у отзеркаленного юнита сначала
    /// «родные» отзеркаленные, затем обычные (тогда картинку нужно отразить при рисовании).
    /// Возвращает индекс в `assets`.
    /// Картинка кости для состояния `state`.
    ///
    /// Если у этой кости такого состояния нет, берём ближайшее по номеру
    /// (в первую очередь состояние 0, затем просто ближайшее). Иначе при
    /// смене кадра предмета кость с «дыркой» в состояниях исчезала бы совсем —
    /// именно так пропадали текстуры.
    pub fn drawable_idx(&self, start: i64, end: i64, flipped: bool, state: i64) -> Option<usize> {
        // Один проход: (есть ли такая кость, точное совпадение, состояние 0, ближайшее состояние).
        let scan = |native: bool| -> (bool, Option<usize>, Option<usize>, Option<(i64, usize)>) {
            let (mut any, mut exact, mut zero, mut near) = (false, None, None, None);
            for (i, a) in self.assets.iter().enumerate() {
                if a.native_flipped != native {
                    continue;
                }
                if !((a.start == start && a.end == end) || (a.start == end && a.end == start)) {
                    continue;
                }
                any = true;
                if a.state == state && exact.is_none() {
                    exact = Some(i);
                }
                if a.state == 0 && zero.is_none() {
                    zero = Some(i);
                }
                let d = (a.state - state).abs();
                if near.map_or(true, |(bd, _)| d < bd) {
                    near = Some((d, i));
                }
            }
            (any, exact, zero, near)
        };
        let (mut any, mut exact, mut zero, mut near) = scan(flipped);
        if !any && flipped {
            (any, exact, zero, near) = scan(false);
        }
        let _ = any;
        exact.or(zero).or(near.map(|(_, i)| i))
    }

    pub fn drawable(&self, start: i64, end: i64, flipped: bool, state: i64) -> Option<&Asset> {
        self.drawable_idx(start, end, flipped, state).map(|i| &self.assets[i])
    }

    /// Идентификатор картинки `ключ|файл` для асета с индексом `idx`.
    pub fn image_id(&self, idx: usize, names: &mut Interner) -> u32 {
        let mut ids = self.image_ids.borrow_mut();
        if ids[idx] == u32::MAX {
            ids[idx] = names.intern(&format!("{}|{}", self.key, self.assets[idx].bm));
        }
        ids[idx]
    }

    /// «Кадры предмета» — номера состояний (`state`) по возрастанию.
    ///
    /// Порядок взят из оригинала: `Unit.nextState` берёт
    /// `UnitAssets.getStates(name)`, а это `TreeSet<Integer>` — то есть
    /// состояния всегда идут по возрастанию номера. `weight` у `edgeAsset` —
    /// это порядок **отрисовки** картинок внутри предмета (слой), а не порядок
    /// кадров анимации, поэтому на последовательность он не влияет.
    pub fn states(&self) -> Vec<i64> {
        let mut v: Vec<i64> = Vec::new();
        for a in &self.assets {
            if !v.contains(&a.state) {
                v.push(a.state);
            }
        }
        v.sort_unstable();
        v
    }

    /// Точки (id), у которых есть хоть одна картинка — то есть видимые кости.
    ///
    /// Остальные точки в предмете служебные: они нужны для поворотов, но
    /// ничего не рисуют. В редакторе такие кости можно скрыть.
    pub fn drawn_points(&self) -> std::collections::HashSet<i64> {
        let mut set = std::collections::HashSet::new();
        for a in &self.assets {
            set.insert(a.start);
            set.insert(a.end);
        }
        set
    }

    pub fn image(&self, bm: &str) -> Option<&[u8]> {
        self.ati.files.get(bm).map(|v| v.as_slice())
    }
}

/// Убирает суффикс копии: `newstickman:bullet#2` → `newstickman:bullet`.
pub fn remove_number(name: &str) -> &str {
    match name.rfind('#') {
        Some(i) if name[i + 1..].chars().all(|c| c.is_ascii_digit()) && i + 1 < name.len() => &name[..i],
        _ => name,
    }
}

#[derive(Debug, Clone)]
pub struct PackInfo {
    pub name: String,
    pub human_name: String,
    /// Автор из `meta.txt` (`mAuthor`). У паков из сообщества бывает пустым.
    pub author: String,
    /// Есть ли в паке `logo.png` (картинка пака для списка «Добавить»).
    pub has_logo: bool,
    pub items: Vec<(String, String, String)>,
}

#[derive(Default)]
pub struct Library {
    packs: BTreeMap<String, Atp>,
    cache: HashMap<String, Option<Rc<Item>>>,
    warned: HashSet<String>,
}

impl Library {
    pub fn new() -> Library {
        Library::default()
    }

    /// Добавляет пак из байт `.atp`. Возвращает его системное имя.
    pub fn add_pack(&mut self, bytes: &[u8]) -> Result<String, String> {
        let atp = read_atp(bytes)?;
        let name = atp
            .sys_name()
            .map(|s| s.to_string())
            .filter(|s| !s.is_empty())
            .ok_or("у пака нет системного имени (mSysName)")?;
        dc_log::info(SRC, format!("Пак «{name}» добавлен: моделей {}", atp.items.len()));
        self.packs.insert(name.clone(), atp);
        self.cache.clear();
        Ok(name)
    }

    pub fn pack_names(&self) -> Vec<String> {
        self.packs.keys().cloned().collect()
    }

    pub fn packs(&self) -> Vec<PackInfo> {
        self.packs
            .iter()
            .map(|(name, p)| PackInfo {
                name: name.clone(),
                human_name: p.human_name().unwrap_or("").to_string(),
                author: p.author().unwrap_or("").to_string(),
                has_logo: p.logo().is_some(),
                items: p.items.iter().map(|i| (i.sname.clone(), i.fullname.clone(), i.set.clone())).collect(),
            })
            .collect()
    }

    /// Байты `logo.png` пака — для списка «Добавить».
    pub fn pack_logo(&self, name: &str) -> Option<Vec<u8>> {
        self.packs.get(name)?.logo().map(|b| b.to_vec())
    }

    pub fn pack_info(&self, name: &str) -> Option<PackInfo> {
        self.packs().into_iter().find(|p| p.name == name)
    }

    /// Сбросить кэш (при смене сцены: у каждой сцены свои вложенные модели).
    pub fn clear_cache(&mut self) {
        self.cache.clear();
    }

    /// Байты `.ati` модели `пак:имя` из пака (для копирования в сцену).
    pub fn pack_item_bytes(&self, pack: &str, sname: &str) -> Option<Vec<u8>> {
        let atp = self.packs.get(pack)?;
        let item = atp.items.iter().find(|i| i.sname == sname)?;
        atp.item_bytes(item).map(|b| b.to_vec())
    }

    /// Находит модель по имени юнита: сначала внутри сцены, потом в паках.
    pub fn item_for(&mut self, unit_name: &str, scene_files: &BTreeMap<String, Vec<u8>>) -> Option<Rc<Item>> {
        let key = remove_number(unit_name).to_string();
        if let Some(hit) = self.cache.get(&key) {
            return hit.clone();
        }
        let loaded = self.load(&key, scene_files);
        if loaded.is_none() && self.warned.insert(key.clone()) {
            dc_log::warn(SRC, format!("Модель «{key}» не найдена ни в сцене, ни в паках"));
        }
        self.cache.insert(key, loaded.clone());
        loaded
    }

    fn load(&self, key: &str, scene_files: &BTreeMap<String, Vec<u8>>) -> Option<Rc<Item>> {
        let (pack, sname) = key.split_once(':')?;
        let in_scene = if pack == "@" {
            scene_files.get(&format!("{sname}.ati"))
        } else {
            scene_files.get(&format!("{pack}/items/{sname}.ati"))
        };
        let ati = if let Some(bytes) = in_scene {
            read_ati(bytes).ok()?
        } else {
            let atp = self.packs.get(pack)?;
            let item = atp.items.iter().find(|i| i.sname == sname)?;
            atp.read_item(item).ok()?
        };
        Some(Rc::new(Item::from_ati(key, ati)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn number_suffix_is_removed_only_when_it_is_a_copy_number() {
        assert_eq!(remove_number("newstickman:bullet#2"), "newstickman:bullet");
        assert_eq!(remove_number("@:Чёрный_СтикМан#10"), "@:Чёрный_СтикМан");
        assert_eq!(remove_number("vk.gr2:knight"), "vk.gr2:knight");
        assert_eq!(remove_number("a#b"), "a#b");
        assert_eq!(remove_number("a#"), "a#");
    }

    fn asset(start: i64, end: i64, state: i64, native: bool, bm: &str) -> Asset {
        Asset { start, end, bm: bm.into(), x_offset: 0.0, y_offset: 0.0, weight: 0, state, native_flipped: native }
    }

    fn item(assets: Vec<Asset>) -> Item {
        Item {
            key: "p:i".into(),
            ati: Ati {
                unit_name: "p:i".into(),
                points: vec![],
                edge_assets: vec![],
                meta: None,
                order: vec![],
                files: Default::default(),
            },
            image_ids: RefCell::new(vec![u32::MAX; assets.len()]),
            assets,
            rest: Default::default(),
            stretchable: Default::default(),
        }
    }

    #[test]
    fn drawable_picks_state_then_falls_back_to_state_zero() {
        let it = item(vec![asset(1, 2, 0, false, "a0"), asset(1, 2, 1, false, "a1")]);
        assert_eq!(it.drawable(1, 2, false, 1).unwrap().bm, "a1");
        assert_eq!(it.drawable(1, 2, false, 7).unwrap().bm, "a0");
        assert_eq!(it.drawable(2, 1, false, 0).unwrap().bm, "a0", "кость находится в обе стороны");
        assert!(it.drawable(1, 3, false, 0).is_none());
    }

    #[test]
    fn flipped_units_prefer_native_flipped_images() {
        let it = item(vec![asset(1, 2, 0, false, "plain"), asset(1, 2, 0, true, "mirror")]);
        assert_eq!(it.drawable(1, 2, true, 0).unwrap().bm, "mirror");
        assert_eq!(it.drawable(1, 2, false, 0).unwrap().bm, "plain");
        let only_plain = item(vec![asset(1, 2, 0, false, "plain")]);
        assert_eq!(only_plain.drawable(1, 2, true, 0).unwrap().bm, "plain");
    }

    /// Порядок кадров предмета — по возрастанию номера `state`.
    /// Так в оригинале: `UnitAssets.getStates` возвращает `TreeSet<Integer>`.
    #[test]
    fn states_go_by_state_number_like_the_original_tree_set() {
        let mut a2 = asset(1, 2, 2, false, "st2");
        a2.weight = 1;
        let mut a0 = asset(1, 2, 0, false, "st0");
        a0.weight = 5;
        let mut a1 = asset(1, 2, 1, false, "st1");
        a1.weight = 3;
        let it = item(vec![a2, a0, a1]);
        assert_eq!(it.states(), vec![0, 1, 2], "номер состояния, а не вес");

        let it = item(vec![asset(1, 2, 4, false, "x"), asset(1, 2, 3, false, "y")]);
        assert_eq!(it.states(), vec![3, 4]);
    }

    /// Если у кости нет запрошенного состояния, картинка не пропадает:
    /// берётся ближайшее (раньше в таком случае кость исчезала).
    #[test]
    fn missing_state_falls_back_to_the_closest_one() {
        let it = item(vec![asset(1, 2, 3, false, "a3"), asset(1, 2, 7, false, "a7")]);
        assert_eq!(it.drawable(1, 2, false, 5).unwrap().bm, "a3", "ближе состояние 3");
        assert_eq!(it.drawable(1, 2, false, 99).unwrap().bm, "a7");
        // состояние 0 в приоритете, как в оригинале
        let it = item(vec![asset(1, 2, 0, false, "a0"), asset(1, 2, 5, false, "a5")]);
        assert_eq!(it.drawable(1, 2, false, 5).unwrap().bm, "a5");
        assert_eq!(it.drawable(1, 2, false, 9).unwrap().bm, "a0");
    }

    #[test]
    fn drawn_points_lists_bones_with_pictures() {
        let it = item(vec![asset(1, 2, 0, false, "a"), asset(2, 3, 0, false, "b")]);
        let pts = it.drawn_points();
        assert!(pts.contains(&1) && pts.contains(&2) && pts.contains(&3));
        assert!(!pts.contains(&9), "кость без картинки — служебная");
    }
}
