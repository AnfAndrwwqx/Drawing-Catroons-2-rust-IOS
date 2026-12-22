# Что подтверждено по коду приложения (12 dex, APK 0.5.41)

Источник: `dex 1-2-3.zip` и `dex 4-12.zip` с Google Drive (12 файлов `classes*.dex`),
прочитаны декомпилятором (androguard 4.1.4, чтение байткода). Файлы приложения в
репозиторий не кладём.

## Покадровая анимация предмета (пункты 3 и 9 списка)

| Факт | Где в APK |
| --- | --- |
| Есть отдельная сущность «покадровая анимация»: юнит, диапазон кадров сцены, период, повтор | `units.FBFAnimation` (поля `unitname`, `startFrameId`, `endFrameId`, `period`, `loop`; `MIN_PERIOD`/`MAX_PERIOD`/`NO_RANGE`) |
| Диапазон задаётся **id кадров сцены**, `-1` = границы нет | `FBFAnimation.toIndices` (через `Scene.getIndexOf`, `lastIndex`) |
| Попадание кадра в диапазон считается по индексу кадра сцены | `FBFAnimation.inRange` |
| Файл в архиве сцены — `animations_v2.txt`, это **JSON-массив** (`FBFAnimation[]` через Gson) | `SceneHelper.performSaveToPath` / `performLoadingFromPath`, `FBFAnimation.toString/fromString` |
| Редактор этой анимации — отдельный экран | `FBFAnimationFragment` (ключ `fbf`) |
| Скорость в редакторе **предмета** — интервал 100…500 мс шагом 100 (5 положений), подпись в секундах | `AnimateOverlay.progressToIntervalMs` (`progress*100+100`), `intervalMsToProgress`, `INTERVAL_*_MS` |
| Кадры кости предмета хранятся в БД с полями `state` и `state_weight`, порядок — `ORDER BY state_weight` | `BoneDAO_Impl` (`SELECT ... ORDER BY state_weight`), таблица `frame` |
| Флаг «много кадров» у предмета — `multiframed="true"` в `manifest.xml` пака | `ManifestHelper.parse` |

Проверено по 12 встроенным пакам: `multiframed="true"` стоит у 43 предметов, и у
всех 43 больше одного `state` (у остальных 31 предмета с несколькими `state` флаг
не выставлен). В `edgeAsset` реально присутствует `weight` (значения 0…7+).

Следствие для нашего кода: «кадры предмета» должны идти в порядке `weight`
(а не по номеру `state`), покадровая анимация — по диапазону кадров сцены,
только вперёд, с повтором по флагу. Придуманный ранее общий «лимит кадров»
(`auto_state_limit`) убран, вместо него — настоящая модель `FbfAnimation`.

## Привязка точек (пункт 6)

| Факт | Где в APK |
| --- | --- |
| Три состояния точки: `NON_ATTACHABLE`, `ATTACHABLE_MASTER`, `ATTACHABLE_SLAVE` | `units.SlavesRegistry$ATTACH` |
| Ссылка ведомой точки: имя мастера + id точки | `SlavesRegistry$Attachment` (`mMasterName`, `mMasterPointId`), `UPoint.mAttachedUnitName/mAttachedId` |
| Привязки образуют **дерево**, есть защита от цикла | `SlavesRegistry` (`mTrees`, `populateSlaves` — строка `Stuck in loop`) |
| Ведомый юнит нельзя тащить напрямую: он едет за мастером | `Frame.canBeDragged`, `PointManipulator.simpleMove`, `Unit.moveToMaster`, `UnitState.applyMatrix` |
| Привязка не входит в состояние кадра и снимается при копировании позы | `SlavesRegistry.stripAttachment(UnitState)` |
| Полный список атрибутов точки при сохранении предмета | `ItemRepositoryImpl.serializePoint`: `id, x, y, base, par, fixed, kinstart, kinstop, stretchable, head, name, attachable` |

## Прочие факты, полезные для пунктов 4, 5, 8, 13

* `manifest.xml`: у `<item>` бывают `sname`, `set`, `fullname`, `faceable`,
  `multiframed`, **`hidden`**, `age`, `scale`; у `<manifest>` — `def_scale`,
  `use_common_bg`, `editable_items` (`ManifestHelper.parse`). В 12 встроенных
  паках `hidden` не встречается, `multiframed` — 43 раза, `type` — 18.
* «Скрытые предметы» пользователя — отдельное хранилище `HiddenItems`
  (ключ `hidden_items`, наборы `sHiddenItems` и `sHiddenPacks`), это не атрибут кости.
* **Атрибута невидимости кости нет ни в файлах, ни в коде**: у `UPoint` поля
  `mFixed`, `mStretchable`, `mKinematicStart/Stop`, `mConstrained`, `mSemanticName`,
  `mAttachable`, `mAttachedId/Name` — флага видимости среди них нет.
  Единственное «скрытие» в редакторе — выбор показываемых точек привязки:
  `ExposedPointsUseCase.findPointsToExpose` (мастер-точки и базовая точка ведомого).
* Альфа кадра — атрибут `alpha` у юнита (`SceneHelper.parseUnitStateAttributes`
  / `serializeState`), отдельного «применить ко всем кадрам» в коде нет —
  это наше поведение по заданию пользователя.
