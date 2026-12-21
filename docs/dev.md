# Для разработчика

Коротко: как собрать, где смотреть логи и что уже сделано «для себя».

## Структура

| Что | Где |
| --- | --- |
| Журнал событий (общий буфер + файл) | `crates/dc-log` |
| Форматы `.ati` / `.atp` / `.ats` | `crates/dc-formats` |
| Анимация: easing, камера, nlerp, таймлайн | `crates/dc-engine` |
| Сессия редактора, команды JSON, отрисовка кадра | `crates/dc-editor` |
| Мост C ↔ Swift | `crates/dc-ffi` + `ios/App/ios/DevLog/dc_ffi.h` |
| Экраны | `ios/Editor` (редактор), `ios/DevLog` (журнал, диагностика) |
| Проект Xcode | `ios/project.yml` (генерируется `xcodegen`) |
| Сборка набора из своего APK | `tools/make_content.py` |

## Сборка

```bash
# ядро под iPhone
cargo build -p dc-ffi --release --target aarch64-apple-ios

# проект и приложение (на macOS)
cd ios && xcodegen generate
xcodebuild -project CartoonStudio.xcodeproj -scheme CartoonStudio \
  -sdk iphoneos -configuration Release CODE_SIGNING_ALLOWED=NO build
```

## CI

* **Проверки** (`.github/workflows/ci.yml`) — `cargo test --workspace` на каждый push и PR.
* **Сборка IPA** (`.github/workflows/build-ios.yml`) — на push в `main`, кладёт `.ipa` в Releases.
* **Проверка iOS** (`.github/workflows/ios-check.yml`) — сборка приложения под iPhone без подписи
  на каждый PR и по кнопке; `.ipa` лежит в артефактах прогона. Ошибки Swift видно до мержа.

## Как поставить .ipa на телефон

**Важно:** `.ipa` из CI **не подписан** (`CODE_SIGNING_ALLOWED=NO`). iOS такой файл не примет
сам по себе — его надо подписать своим Apple ID. Проще всего так:

1. Скачать архив: вкладка **Actions** → нужный прогон → внизу **Artifacts** → `CartoonStudio-ipa`.
   Внутри лежит `CartoonStudio-check.ipa` (архив в архиве — разархивировать оба).
2. Подписать и установить одним из инструментов:
   * **Sideloadly** (Windows/macOS) — перетащить `.ipa`, ввести Apple ID, «Start».
     Самый простой путь без Mac.
   * **AltStore / SideStore** — то же самое, но подпись обновляется по Wi-Fi.
   * **Feather / ESign** на самом телефоне — нужен свой сертификат (`.p12` + профиль).
   * **TrollStore** — подпись вообще не нужна, но только на уязвимых версиях iOS.
3. На телефоне: «Настройки → Конфиденциальность и безопасность → **Режим разработчика**» → включить
   (iOS 16+), затем «Настройки → Основные → VPN и управление устройством» → **доверять** профилю.

Что учесть:

* Бесплатный Apple ID: приложение живёт **7 дней**, потом переподписать (данные сцен при
  переподписании не теряются, если bundle id тот же). Платный аккаунт разработчика — год.
* `PRODUCT_BUNDLE_IDENTIFIER` в `ios/project.yml` — `com.example.cartoonstudio`. Для своего аккаунта
  лучше поменять на уникальный (например `com.твойник.cartoonstudio`), иначе возможны конфликты
  и «не удалось проверить приложение».
* Finder и Apple Configurator неподписанный `.ipa` не установят (`ApplicationVerificationFailed`).

**Если есть Mac с Xcode** — можно не возиться с подписью снаружи:

```bash
cd ios && xcodegen generate
open CartoonStudio.xcodeproj
```

Выбрать свой Team в Signing & Capabilities, подключить iPhone и нажать Run.

## Дев-лог

Всё, что пишет Rust (`dc_log::info/warn/error`) и Swift (`devLog(level, source, message)`),
попадает в общий буфер (5000 записей) и **в файл**:

* `Documents/DevLog/app.log` — журнал, до 2 МБ, затем уезжает в `app.log.old`;
* `Documents/DevLog/crash.log` — аварии: необработанные исключения и сигналы
  (SIGSEGV/SIGABRT/…). Пишется минимальным кодом, без выделения памяти.

Файлы видно в приложении «Файлы» (в Info.plist включён общий доступ). На экране **«Дев-лог»**
есть кнопки «Файл журнала» и «Аварии» — можно сразу отправить разработчику.
Из редактора журнал открывается через меню → «ДЕВ-ЛОГ».

При запуске в журнал пишется версия, модель устройства, версия iOS, размер экрана,
свободное место и занятая память; при нехватке памяти и уходе в фон — сколько занято.

Rust ловит паники на границе FFI (`caught(...)` в `crates/dc-ffi`): вместо падения
приложение получает ошибку `{"ok":false,"error":...}` и запись в журнале.

## Камера

Кадр рисуется так: `world` (вписывание в экран) → `cameraClip` (прямоугольник кадра,
за край ничего не видно) → `cameraContent` (матрица камеры) → фон + юниты.

* В правке позы камера не применяется: видна вся сцена и пунктирная рамка кадра.
* В правке камеры и на воспроизведении применяется матрица камеры **ко всему кадру**
  (фон и юниты вместе), кадр занимает весь холст без полей.
* Фон двигается своей матрицей (`bg`) и может быть картинкой из корня сцены.

## Зависимости

| Крейт | Версия | Зачем |
| --- | --- | --- |
| `zip` | 9 (feature `deflate-flate2-zlib-rs`) | контейнеры `.ati/.atp/.ats` — это ZIP |
| `roxmltree` | 0.21 | разбор `model.xml`, `assets.xml`, `manifest.xml` |
| `serde_json` | 1 | `meta.txt`, `metadata.txt`, `animations_v2.txt`, команды |

Внешних зависимостей у Swift-части нет (UIKit, SwiftUI, ImageIO, CoreAnimation).

## Известные пробелы

* Кнопки ЭКСПОРТ, АУДИО, ФОН, ЭФФЕКТЫ, СОЗДАТЬ ПРЕДМЕТ, TWEEN, ВЫДЕЛИТЬ — заглушки.
* Привязанные юниты (slaves) не едут за хозяином; переменная скорость кадров не поддержана.
* Авто-твины: побочные файлы `unit_tweens_v1.txt` / `camera_tweens_v1.txt` /
  `background_tweens_v1.txt` читаются при открытии сцены (`dc-formats::tweens` →
  `dc-editor::tweens` → `dc-engine::tween`), и воспроизведение идёт по их кривым,
  с тряской и «колесом». Создавать и править диапазоны в приложении пока нельзя —
  кнопка TWEEN остаётся заглушкой.
* Звук не читается и не пишется.
