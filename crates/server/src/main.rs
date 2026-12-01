use std::sync::atomic::Ordering;
use std::time::Duration;
use worms3d_server::{cli, spawn_server, ServerConfig, ServerUiMode};
use worms3d_shared::protocol::{DEFAULT_GAME_PORT, DEFAULT_WEB_PORT};

fn print_usage() {
    println!(
        "WORMS 3D: ARCHIPELAGO WARS — Выделенный / Локальный / Radmin VPN Сервер

Использование:
  cargo run -p worms3d-server -- [ОПЦИИ]

Опции:
  --bind <IP:PORT>       Адрес игрового TCP-сервера (по умолчанию 0.0.0.0:{game_port})
  --port <PORT>          Короткая запись игрового порта (эквивалент 0.0.0.0:<PORT>)
  --web-bind <IP:PORT>   Адрес графической Веб-панели (по умолчанию 0.0.0.0:{web_port})
  --web-port <PORT>      Короткая запись порта Веб-панели (например 7780 -> http://127.0.0.1:7780)
  --mode <РЕЖИМ>         Режим управления сервером:
                           both     — И терминал CLI, И графический сайт по IP:PORT (по умолчанию)
                           terminal — Только терминальный режим (SSH / консоль)
                           web      — Только графический сайт управления по IP:PORT
  --name <НАЗВАНИЕ>      Имя сервера в лобби и браузере серверов
  --max-players <2..10>  Максимум игроков на карте (по умолчанию 10)
  --token <СЕКРЕТ>       Пароль администратора (предпочтительно задать WORMS3D_ADMIN_PASSWORD)
  --directory-url <URL>  URL публичного каталога сессий, например https://arena.example.ru
  --public-addr <HOST:PORT> Публичный адрес этой сессии, например game.example.ru:7777
  --smoke-test           Автотест запуска сервера, команд CLI и остановки
  --help                 Показать эту справку",
        game_port = DEFAULT_GAME_PORT,
        web_port = DEFAULT_WEB_PORT,
    );
}

fn main() {
    let mut cfg = ServerConfig::default();
    let mut smoke_test = false;

    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--help" | "-h" => {
                print_usage();
                return;
            }
            "--smoke-test" => {
                smoke_test = true;
                cfg.game_bind = "127.0.0.1:0".to_string();
                cfg.web_bind = "127.0.0.1:0".to_string();
            }
            "--bind" if i + 1 < args.len() => {
                i += 1;
                cfg.game_bind = args[i].clone();
            }
            "--port" if i + 1 < args.len() => {
                i += 1;
                cfg.game_bind = format!("0.0.0.0:{}", args[i]);
            }
            "--web-bind" if i + 1 < args.len() => {
                i += 1;
                cfg.web_bind = args[i].clone();
            }
            "--web-port" if i + 1 < args.len() => {
                i += 1;
                cfg.web_bind = format!("0.0.0.0:{}", args[i]);
            }
            "--mode" if i + 1 < args.len() => {
                i += 1;
                cfg.ui_mode = ServerUiMode::from_slug(&args[i]);
            }
            "--name" if i + 1 < args.len() => {
                i += 1;
                cfg.initial_settings.server_name = args[i].clone();
            }
            "--max-players" if i + 1 < args.len() => {
                i += 1;
                if let Ok(mp) = args[i].parse::<u8>() {
                    cfg.initial_settings.max_players = mp.clamp(2, 10);
                }
            }
            "--token" if i + 1 < args.len() => {
                i += 1;
                cfg.admin_token = Some(args[i].clone());
            }
            "--directory-url" if i + 1 < args.len() => {
                i += 1;
                cfg.directory_url = Some(args[i].trim_end_matches('/').to_string());
            }
            "--public-addr" if i + 1 < args.len() => {
                i += 1;
                cfg.public_addr = Some(args[i].clone());
            }
            _ => {}
        }
        i += 1;
    }

    let mode_label = match cfg.ui_mode {
        ServerUiMode::Terminal => "Терминальный CLI (локально / SSH)",
        ServerUiMode::Web => "Графическая Веб-панель по IP:PORT",
        ServerUiMode::Both => "Гибридный: Терминал CLI + Веб-сайт (IP:PORT)",
    };

    let mut handle = match spawn_server(cfg.clone()) {
        Ok(h) => h,
        Err(err) => {
            eprintln!("Критическая ошибка запуска сервера: {}", err);
            std::process::exit(1);
        }
    };

    cli::print_startup_banner(&handle, mode_label);

    if smoke_test {
        let r1 = handle.execute_command("add_bot normal").unwrap_or_default();
        let r2 = handle.execute_command("add_bot pro").unwrap_or_default();
        let r3 = handle
            .execute_command("biome halloween")
            .unwrap_or_default();
        let r4 = handle.execute_command("start").unwrap_or_default();
        std::thread::sleep(Duration::from_millis(250));
        let r5 = handle.execute_command("status").unwrap_or_default();
        println!("SMOKE TEST OK:\n{}\n{}\n{}\n{}\n{}", r1, r2, r3, r4, r5);
        handle.shutdown();
        return;
    }

    if cfg.ui_mode.has_terminal() {
        cli::run_interactive_cli_blocking(&handle);
    } else {
        println!("Сервер работает в режиме Веб-панели. Нажмите Ctrl+C для завершения.");
        while !handle.stop_flag.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(250));
        }
    }

    handle.shutdown();
}
