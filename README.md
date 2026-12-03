# Wormland

[English](README.en.md)

Пошаговая 3D-игра на разрушаемых островах. Играйте в одиночку с ботами или в сетевом матче до 10 участников. В игре семь биомов, шесть режимов, 18 видов оружия и гаджетов, а также 3D-гардероб со скинами за W-Coins. Клиент написан на Rust с Bevy и Egui.

## Установка и сборка

Готовые пакеты прикрепляются к успешным запускам [Client bundles](https://github.com/Sharzhukov/wormland/actions/workflows/client-bundles.yml). Пакеты из PR предназначены для проверки изменений. Для установки используйте [релизы](https://github.com/Sharzhukov/wormland/releases) или, если подходящего релиза ещё нет, артефакты успешного запуска ветки `main`. Для локальной сборки клонируйте репозиторий и запустите команду из его корня.

| ОС | Команда | Файл в `dist/` |
| --- | --- | --- |
| macOS (CI: Apple Silicon) | `bash scripts/package.sh` | `Wormland.app` и ZIP |
| Windows x64 | `powershell -ExecutionPolicy Bypass -File scripts/package.ps1` | `Wormland.exe` и ZIP |
| Ubuntu / Debian | `bash scripts/package.sh` | Пакет `.deb` |

Системные зависимости и требования к подписи macOS описаны в [руководстве по сборке](deploy/RELEASE-BUILDS.md).

Для запуска клиента из исходников:

```sh
cargo run --locked --release -p worms3d-client
```

## Как играть по сети

- **Публичные лобби.** Выберите сессию в меню «Публичные лобби» или нажмите «Создать на VPS». Активные комнаты также видны в [каталоге Wormland](https://wormland.clashcloud.dev/).
- **LAN или Radmin VPN.** На компьютере хоста выберите «Создать локальный сервер (LAN / Radmin)». Остальные игроки открывают «Публичные лобби» → «Подключиться по имени / адресу» и вводят адрес хоста с игровым портом.

## Развёртывание на VPS

[Инструкция для HestiaCP](deploy/Hestia-Registry.md) описывает DNS, Nginx, systemd, игровой диапазон TCP и доступ к админке через SSH. Шаблоны Nginx и файл службы находятся в [deploy/hestia-registry](deploy/hestia-registry/).

```sh
cargo build --locked --release -p worms3d-directory -p worms3d-server
```

`worms3d-directory` публикует список и управляет пулом VPS-лобби. `worms3d-server` запускает отдельный игровой сервер. Для запуска выделенного сервера с локальной веб-панелью:

```sh
./target/release/worms3d-server --mode web --port 7777 --web-bind 127.0.0.1:7780
```

Для постоянного пароля используйте `WORMS3D_ADMIN_PASSWORD` по инструкции HestiaCP.

## Управление в бою

| Клавиши | Действие |
| --- | --- |
| WASD, пробел, Backspace | Передвижение, прыжок, сальто назад |
| ПКМ + мышь, колесо | Прицеливание и масштаб камеры |
| 1 / 2 / 3 | Вид из-за плеча, тактическая орбита, панорама |
| ЛКМ / Enter | Выстрел или удержание для набора силы |
| Tab / Esc | Арсенал или меню боя |
