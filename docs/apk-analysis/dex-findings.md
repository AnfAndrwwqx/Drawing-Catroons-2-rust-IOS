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
| Редактор этой анимации — диалог «АНИМАЦИЯ» | `FBFAnimationFragment` (ключ `fbf`): `mSetupRange`, `mSpeedSeeker`, `mLoop`, `mAnimationToggle`, `mOk`, рабочая копия `mWorkCopy: FBFAnimation` |
| Ползунок скорости — **11 положений** (0…10), период `53 - 5·скорость`: 53, 48, …, 3 кадра; в подписи «Скорость анимации N» показывается скорость+1, то есть 1…11 | `updateWidgets` (`setMax(10)`, `getSpeed`), `getPeriod(I)I` (`53 - 5*i`), строка `Скорость анимации` |
| Галочка `mLoop` — это «Чередовать прямой и обратный порядок кадров», то есть **пинг-понг**, а не простой повтор | `updateWidgets` (`mWorkCopy.loop` → `mLoop.setChecked`), `OngoingAnimations.startAnimationFor` передаёт `loop` в `Unit.nextState` |
| Картинки меняются каждые `period` кадров воспроизведения | `AnimationState.counter`, `counter = (counter + 1) % period` |
| Порядок картинок — **по возрастанию номера состояния** (`TreeSet`), вес `state_weight` — это слой отрисовки | `Unit.nextState`: `new LinkedList(unitAssets.getStates(name))`, `getStates` возвращает `TreeSet` |
| Без галочки картинки идут по кругу вперёд (`Collections.rotate`), с галочкой направление разворачивается на границах | `Unit.nextState(UnitAssets, Pair<state, direction>, loop)` |
| Анимации сцены — `Scene.mUnitAnimations: HashMap<String, FBFAnimation>`, в файл пишется `FBFAnimation[]` | `SceneHelper.getSceneAnimations` / `setSceneAnimations`, `performSaveToPath` (`const-class [L...FBFAnimation;` → `Gson.toJson`) |
| Другого файла анимаций нет: `animations.txt` в APK не встречается | поиск по строкам всех 12 dex |
| Скорость в редакторе **предмета** — интервал 100…500 мс шагом 100 (5 положений), подпись в секундах | `AnimateOverlay.progressToIntervalMs` (`progress*100+100`), `intervalMsToProgress`, `INTERVAL_*_MS` |
| Кадры кости предмета хранятся в БД с полями `state` и `state_weight`, порядок — `ORDER BY state_weight` | `BoneDAO_Impl` (`SELECT ... ORDER BY state_weight`), таблица `frame` |
| Флаг «много кадров» у предмета — `multiframed="true"` в `manifest.xml` пака | `ManifestHelper.parse` |

Проверено по 12 встроенным пакам: `multiframed="true"` стоит у 43 предметов, и у
всех 43 больше одного `state` (у остальных 31 предмета с несколькими `state` флаг
не выставлен). В `edgeAsset` реально присутствует `weight` (значения 0…7+).

Следствие для нашего кода: «кадры предмета» идут по возрастанию `state`,
покадровая анимация — по диапазону кадров сцены, картинки меняются каждые
`period` кадров воспроизведения, по кругу; флаг `loop` — чередование вперёд/назад.
Придуманный ранее общий «лимит кадров» (`auto_state_limit`) убран, вместо него —
настоящая модель `FbfAnimation`; значение старого атрибута при открытии сцены
переносится в `animations_v2.txt` (см. `migrate_legacy_animations`).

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
* Отдельного «пака образцов» `utsm.packbyherttyimo.atp` (папка `file exmaplses`
  на Диске): 22 предмета, 271 точка, 149 из них с `fixed="true"`, `kinstop` — 19,
  `attachable` — 51; картинка есть у каждой точки (то есть «костей без картинки»
  в этом паке нет). Состояния (`state`) у предметов идут 0…3, у одной кости может
  не быть части состояний — например у `(H) Upgraded Titan Speakerman v4 Head`
  есть `bm_1358_state_0/1/2`, а `state_1` у соседних костей отсутствует.
