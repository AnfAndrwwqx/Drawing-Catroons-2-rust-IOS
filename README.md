# Cartoon Studio (Рисуем Мультфильмы 2 для iOS)

Редактор мультфильмов: открывает сцены `.ats`, паки моделей `.atp` и модели `.ati`
оригинального формата, показывает скелет персонажа, даёт двигать точки, кадры, камеру
и проигрывать анимацию с промежуточными кадрами.

* Ядро — Rust (форматы, движок анимации, редактор) в `crates/`.
* Интерфейс — Swift/UIKit в `ios/`, проект Xcode генерируется из `ios/project.yml`.
* Свои модели и сцены в репозиторий не кладутся: набор собирается из assets своего APK
  скриптом `tools/make_content.py`.

Подробности для разработчика: [docs/dev.md](docs/dev.md).
Отчёт по 13 пунктам доработки: [docs/report-13-items.md](docs/report-13-items.md).
Что подтверждено по коду приложения (12 dex): [docs/apk-analysis/dex-findings.md](docs/apk-analysis/dex-findings.md).

## Сборка

```bash
cargo build -p dc-ffi --release --target aarch64-apple-ios
cd ios && xcodegen generate
xcodebuild -project CartoonStudio.xcodeproj -scheme CartoonStudio -sdk iphoneos \
  -configuration Release CODE_SIGNING_ALLOWED=NO build
```

Готовый `.ipa` без подписи публикуется в Releases workflow «Сборка IPA» (push в `main`).
