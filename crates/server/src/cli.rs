use crate::{AdminCommandReq, ServerHandle};
use std::io::{self, BufRead, Write};
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::time::Duration;
use worms3d_shared::protocol::detect_network_endpoints;

pub fn print_startup_banner(handle: &ServerHandle, ui_mode_label: &str) {
    // Даём потоку инициализации напечатать стартовые строки до вывода цельной таблицы
    std::thread::sleep(Duration::from_millis(25));
    let endpoints = detect_network_endpoints();
    let mut out = String::with_capacity(1024);
    out.push_str("╔══════════════════════════════════════════════════════════════════════════╗\n");
    out.push_str("║        WORMS 3D: ARCHIPELAGO WARS — DEDICATED & RADMIN VPN SERVER        ║\n");
    out.push_str("╠══════════════════════════════════════════════════════════════════════════╣\n");
    out.push_str(&format!(
        "║  Режим управления : {:<52} ║\n",
        ui_mode_label
    ));
    out.push_str(&format!(
        "║  Игровой порт TCP : 0.0.0.0:{:<44} ║\n",
        handle.game_port
    ));
    if let Some(wp) = handle.web_port {
        out.push_str(&format!(
            "║  Веб-панель (GUI) : http://127.0.0.1:{:<35} ║\n",
            wp
        ));
    }
    out.push_str("╠══════════════════════════════════════════════════════════════════════════╣\n");
    out.push_str("║  Адреса для подключения друзей (Radmin VPN / LAN / Выделенный сервер):   ║\n");
    for ep in endpoints {
        let addr_str = format!("{}:{}", ep.ip, handle.game_port);
        out.push_str(&format!("║   • {:<30} -> {:<34} ║\n", ep.label, addr_str));
    }
    out.push_str("╚══════════════════════════════════════════════════════════════════════════╝\n");
    print!("{}", out);
    let _ = io::stdout().flush();
}

/// Запускает интерактивный терминал сервера (работает как локально, так и по SSH на выделенном сервере).
/// Если stdin закрыт (например `nohup` / `systemd`), поток чтения завершается тихо, а сервер продолжает работать!
pub fn run_interactive_cli_blocking(handle: &ServerHandle) {
    println!("Введите `help` (или `помощь`) для списка команд терминала, `quit` — для остановки.\n");

    let stop_flag = handle.stop_flag.clone();
    let Some(admin_tx) = handle.clone_admin_tx() else {
        return;
    };

    let stdin_thread = std::thread::Builder::new()
        .name("worms3d-cli-stdin".to_string())
        .spawn(move || {
            let stdin = io::stdin();
            let mut reader = stdin.lock();
            let mut line = String::new();
            loop {
                if stop_flag.load(Ordering::Relaxed) {
                    break;
                }
                line.clear();
                match reader.read_line(&mut line) {
                    Ok(0) => {
                        // EOF (например запуск в фоне systemd/nohup без открытого терминала) — оставляем сервер работать!
                        break;
                    }
                    Ok(_) => {
                        let cmd = line.trim().to_string();
                        if cmd.is_empty() {
                            continue;
                        }
                        let (tx, rx) = mpsc::channel();
                        if admin_tx
                            .send(AdminCommandReq {
                                command: cmd,
                                reply_tx: Some(tx),
                            })
                            .is_err()
                        {
                            break;
                        }
                        if let Ok(reply) = rx.recv_timeout(Duration::from_secs(3)) {
                            if !reply.is_empty() {
                                println!("\n{}\n", reply);
                                let _ = io::stdout().flush();
                            }
                        }
                    }
                    Err(_) => break,
                }
            }
        });

    while !handle.stop_flag.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(150));
    }
    drop(stdin_thread);
}
