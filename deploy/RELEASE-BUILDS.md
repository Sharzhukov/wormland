# Сборки Worms 3D для Windows, macOS и Linux

Для публикации стабильнее собирать игру непосредственно на каждой целевой ОС. Так компилятор использует её системный линкер и библиотеки. Выполняйте команды из корня проекта.

## Windows 10/11 (рекомендуемый MSVC)

Установите Rust через rustup и Visual Studio Build Tools с нагрузкой **Desktop development with C++**. Затем в PowerShell:

```powershell
rustup target add x86_64-pc-windows-msvc
cargo build --release --workspace --target x86_64-pc-windows-msvc
```

Файлы клиента и игрового сервера: `target\x86_64-pc-windows-msvc\release\worms3d.exe` и `worms3d-server.exe`. Не выбирайте GNU target, если не установлен MinGW-w64: Rust для `x86_64-pc-windows-gnu` вызывает `dlltool.exe`, который должен быть в `PATH`. Для обычной сборки Windows MSVC проще.

## macOS Apple Silicon

В терминале установите Xcode Command Line Tools (`xcode-select --install`), затем:

```sh
rustup target add aarch64-apple-darwin
cargo build --release --workspace --target aarch64-apple-darwin
```

Выходные файлы лежат в `target/aarch64-apple-darwin/release/`.

## macOS Intel

```sh
rustup target add x86_64-apple-darwin
cargo build --release --workspace --target x86_64-apple-darwin
```

Выходные файлы лежат в `target/x86_64-apple-darwin/release/`.

## Linux x86_64

На Linux установите Rust и системные библиотеки, необходимые Bevy/winit и audio backend (в Ubuntu/Debian обычно нужны `build-essential`, `pkg-config`, `libasound2-dev`, `libudev-dev`, `libx11-dev`, `libxi-dev`, `libxcursor-dev`, `libxrandr-dev`, `libxinerama-dev`, `libwayland-dev`, `libxkbcommon-dev`). Затем:

```sh
rustup target add x86_64-unknown-linux-gnu
cargo build --release --workspace --target x86_64-unknown-linux-gnu
```

Выходные файлы лежат в `target/x86_64-unknown-linux-gnu/release/`.

## Что передавать игрокам

- Клиент: `worms3d` / `worms3d.exe`.
- Игровой сервер: `worms3d-server` / `worms3d-server.exe`.
- Каталог сессий на Linux VPS: `worms3d-directory`.

Каждая ОС требует отдельного бинарника. После сборки запускайте клиент на целевой ОС один раз и проверьте запуск через меню до публикации архива.
