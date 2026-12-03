use std::io::{ErrorKind, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};
use worms3d_server::{spawn_server, ServerConfig, ServerUiMode};
use worms3d_shared::cosmetics::{CosmeticLoadout, PlayerColor};
use worms3d_shared::protocol::{
    send_packet, ClientPacket, FrameReader, MatchSettings, ServerPacket, ServerPhase,
    PROTOCOL_VERSION,
};

fn read_until_packet<F: Fn(&ServerPacket) -> bool>(
    stream: &mut TcpStream,
    reader: &mut FrameReader,
    pred: F,
) -> Option<ServerPacket> {
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        if let Ok(pkts) = reader.poll_packets::<ServerPacket>(stream) {
            for p in pkts {
                if pred(&p) {
                    return Some(p);
                }
            }
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    None
}

fn web_request(port: u16, request: &str) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    stream.write_all(request.as_bytes()).unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    response
}

#[test]
fn ten_players_duplicate_guard_web_panel_and_match_sync_work_e2e() {
    const TEST_PASSWORD: &str = "local-test-password";
    let cfg = ServerConfig {
        game_bind: "127.0.0.1:0".to_string(),
        web_bind: "127.0.0.1:0".to_string(),
        ui_mode: ServerUiMode::Both,
        admin_token: Some(TEST_PASSWORD.to_string()),
        initial_settings: MatchSettings::default(),
        quiet_stdout: true,
        allow_port_fallback: true,
        directory_url: None,
        public_addr: None,
    };

    let mut srv = spawn_server(cfg).expect("Сервер должен запуститься");
    let game_addr = format!("127.0.0.1:{}", srv.game_port);
    let web_port = srv.web_port.expect("Веб-панель должна получить порт");

    // Проверяем, разрешён ли исходящий loopback connect в текущем окружении (обычный ПК vs строгий CI-песочница)
    match TcpStream::connect(&game_addr) {
        Err(e) if e.kind() == ErrorKind::PermissionDenied => {
            // Тестируем ядро сервера на 10 участников, CLI-команды, биомы, жидкости и состояние Веб-дашборда напрямую!
            for _ in 0..10 {
                let msg = srv.execute_command("add_bot pro").unwrap();
                assert!(msg.contains("Добавлен ИИ-бот"));
            }
            // 11-й участник не должен превысить лимит 10 слотов!
            let over = srv.execute_command("add_bot normal").unwrap();
            assert!(over.contains("максимум"));

            let _ = srv.execute_command("biome newyear").unwrap();
            let _ = srv.execute_command("liquid lava").unwrap();
            let _ = srv.execute_command("rise fast").unwrap();
            let start_msg = srv.execute_command("start").unwrap();
            assert!(start_msg.contains("Участников: 10"));

            std::thread::sleep(Duration::from_millis(350));
            let dash = srv.dashboard_state.lock().unwrap().clone();
            assert_eq!(dash.phase, ServerPhase::InMatch);
            assert_eq!(dash.players.len(), 10);
            let radar = dash.radar.expect("Радар 10 островов должен быть активен");
            assert_eq!(radar.islands.len(), 10);
            assert_eq!(radar.bridges.len(), 20);
            assert_eq!(radar.worms.len(), 20); // 10 игроков * 2 червячка по умолчанию!
        }
        Ok(mut s1) => {
            // Полный сетевой прогон по TCP + HTTP API!
            s1.set_nodelay(true).unwrap();
            send_packet(
                &mut s1,
                &ClientPacket::JoinLobby {
                    protocol: PROTOCOL_VERSION,
                    nickname: "AlphaLeader".to_string(),
                    preferred_color: PlayerColor::Crimson,
                    cosmetics: CosmeticLoadout::default(),
                },
            )
            .unwrap();
            s1.set_nonblocking(true).unwrap();
            let mut r1 = FrameReader::default();
            let acc1 = read_until_packet(&mut s1, &mut r1, |p| {
                matches!(p, ServerPacket::JoinAccepted { .. })
            })
            .expect("Клиент 1 должен войти");
            if let ServerPacket::JoinAccepted { assigned_color, .. } = acc1 {
                assert_eq!(assigned_color, PlayerColor::Crimson);
            }

            // Попытка входа с дубликатом ника в другом регистре отклоняется!
            let mut s_dup = TcpStream::connect(&game_addr).unwrap();
            send_packet(
                &mut s_dup,
                &ClientPacket::JoinLobby {
                    protocol: PROTOCOL_VERSION,
                    nickname: "alphaleader".to_string(),
                    preferred_color: PlayerColor::Azure,
                    cosmetics: CosmeticLoadout::default(),
                },
            )
            .unwrap();
            s_dup.set_nonblocking(true).unwrap();
            let mut r_dup = FrameReader::default();
            let rej = read_until_packet(&mut s_dup, &mut r_dup, |p| {
                matches!(p, ServerPacket::JoinRejected { .. })
            })
            .expect("Дубликат ника должен получить JoinRejected");
            assert!(matches!(rej, ServerPacket::JoinRejected { .. }));

            // Клиент №2 просит занятый цвет Crimson -> получает свободный цвет без дубликата!
            let mut s2 = TcpStream::connect(&game_addr).unwrap();
            send_packet(
                &mut s2,
                &ClientPacket::JoinLobby {
                    protocol: PROTOCOL_VERSION,
                    nickname: "BravoSniper".to_string(),
                    preferred_color: PlayerColor::Crimson,
                    cosmetics: CosmeticLoadout::default(),
                },
            )
            .unwrap();
            s2.set_nonblocking(true).unwrap();
            let mut r2 = FrameReader::default();
            let acc2 = read_until_packet(&mut s2, &mut r2, |p| {
                matches!(p, ServerPacket::JoinAccepted { .. })
            })
            .expect("Клиент 2 должен войти");
            if let ServerPacket::JoinAccepted {
                assigned_color,
                notice,
                ..
            } = acc2
            {
                assert_ne!(assigned_color, PlayerColor::Crimson);
                assert!(notice.is_some());
            }

            for _ in 0..8 {
                let _ = srv.execute_command("add_bot pro").unwrap();
            }

            // The browser signs in before reading state or sending commands.
            let login_body = serde_json::json!({ "password": TEST_PASSWORD }).to_string();
            let login = web_request(
                web_port,
                &format!(
                    "POST /api/login HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                    login_body.len(),
                    login_body
                ),
            );
            assert!(login.starts_with("HTTP/1.1 200 OK\r\n"));
            let cookie = login
                .lines()
                .find_map(|line| line.strip_prefix("Set-Cookie: "))
                .and_then(|value| value.split(';').next())
                .filter(|value| value.starts_with("wormland_admin="))
                .expect("Admin sign-in should set a session cookie");

            let state = web_request(
                web_port,
                &format!("GET /api/state HTTP/1.1\r\nHost: localhost\r\nCookie: {cookie}\r\n\r\n"),
            );
            assert!(state.starts_with("HTTP/1.1 200 OK\r\n"));
            assert!(state.contains("AlphaLeader"));

            for stream in [&mut s1, &mut s2] {
                send_packet(stream, &ClientPacket::SetReady { ready: true }).unwrap();
            }
            read_until_packet(&mut s1, &mut r1, |packet| match packet {
                ServerPacket::LobbyUpdated(lobby) => lobby
                    .players
                    .iter()
                    .filter(|player| !player.is_bot && player.ready)
                    .count() == 2,
                _ => false,
            })
            .expect("Both network players should be marked ready");

            let _ = srv.execute_command("biome newyear").unwrap();
            let body = r#"{"command":"start"}"#;
            let response = web_request(
                web_port,
                &format!(
                    "POST /api/command HTTP/1.1\r\nHost: localhost\r\nCookie: {cookie}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                    body.len(),
                    body
                ),
            );
            assert!(response.starts_with("HTTP/1.1 200 OK\r\n"));
            assert!(response.contains("\"ok\":true"));
            assert!(response.contains("Участников: 10"));

            let m1 = read_until_packet(&mut s1, &mut r1, |p| {
                matches!(p, ServerPacket::MatchStarted(_))
            })
            .expect("Клиент 1 должен получить MatchStarted");
            if let ServerPacket::MatchStarted(init) = m1 {
                assert_eq!(init.players.len(), 10);
                assert_eq!(init.islands.len(), 10);
                assert_eq!(init.bridges.len(), 20);
            }
        }
        Err(other) => panic!("Неожиданная ошибка сокета: {}", other),
    }

    srv.shutdown();
}
