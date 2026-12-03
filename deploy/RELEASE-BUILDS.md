# Сборка клиента Wormland

Установите Rust через rustup, клонируйте репозиторий и выполняйте команды из его корня. Пакеты появятся в `dist/`. GitHub Actions собирает пакеты для трёх ОС и прикрепляет их к запуску **Client bundles**.

| ОС | Команда | Результат |
|---|---|---|
| macOS, Apple Silicon или Intel | `bash scripts/package.sh` | `Wormland.app` и ZIP для архитектуры текущей сборки |
| Windows x64 | `powershell -ExecutionPolicy Bypass -File scripts/package.ps1` | `Wormland.exe` со встроенной иконкой и ZIP |
| Ubuntu / Debian | `bash scripts/package.sh` | пакет `.deb` с иконкой и ярлыком в меню приложений |

На macOS нужны Xcode Command Line Tools (`xcode-select --install`). Пакет подписывается локальной подписью ad hoc. Для публичной загрузки с обычным запуском через Gatekeeper нужны подпись Developer ID и нотаризация Apple.

На Windows нужны Visual Studio Build Tools с компонентом **Desktop development with C++** и цель Rust `rustup target add x86_64-pc-windows-msvc`.

На Ubuntu / Debian установите зависимости:

```sh
sudo apt-get install build-essential dpkg-dev pkg-config libasound2-dev libudev-dev libx11-dev libxi-dev libxcursor-dev libxrandr-dev libxinerama-dev libwayland-dev libxkbcommon-dev
```

Пакет Linux устанавливается командой `sudo apt install ./dist/wormland_1.0.0_amd64.deb`. Используйте имя файла, полученное при сборке. Для графики нужен рабочий Vulkan драйвер. Пакет рассчитан на систему сборки или совместимую с ней по версиям системных библиотек.

Для VPS собирайте серверные бинарники отдельно командой `cargo build --locked --release -p worms3d-directory -p worms3d-server`. Они появятся в `target/release/`.

## Проверки и публикация

На pull request в `main`, при пуше в `main` и при ручном запуске **Client bundles** проверяет все цели Cargo, запускает тесты общих и серверных компонентов без графики, собирает и инспектирует пакеты для трёх платформ. Linux дополнительно собирает бинарники игрового сервера и каталога. Графический клиент и многопользовательский матч на CI не запускаются.

После успешной проверки итоговую проверку `Wormland CI required` можно сделать обязательной в правилах ветки GitHub. Артефакты запусков сохраняются 14 дней; результаты PR не публикуются как релизы.

Для публичного релиза обновите версию `[workspace.package]` в `Cargo.toml` и синхронизируйте `Cargo.lock`. После слияния и проверки `main` поставьте тег `vMAJOR.MINOR.PATCH`, совпадающий с версией. Например, для версии `1.0.0`:

```sh
git switch main
git pull --ff-only
git tag -a v1.0.0 -m "Wormland v1.0.0"
git push origin refs/tags/v1.0.0
```

Публикация повторно запускает проверки и прикрепляет к GitHub Release три клиентских пакета и `SHA256SUMS.txt`. Она не подписывает пакеты Developer ID, не нотарифицирует код и не разворачивает изменения на VPS. Для сервера остаётся отдельный [порядок развёртывания](Hestia-Registry.md).
