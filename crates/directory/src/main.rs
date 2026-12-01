use serde::Deserialize;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{IpAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use worms3d_server::{spawn_server, ServerConfig, ServerHandle, ServerUiMode};
use worms3d_shared::protocol::{MatchSettings, PublicSession, ServerPhase, PROTOCOL_VERSION};

const MAX_REQUEST_BYTES: usize = 64 * 1024;
const MAX_SESSIONS: usize = 256;
const MAX_CONNECTIONS: usize = 64;
const SESSION_TTL: Duration = Duration::from_secs(90);
const CREATE_WINDOW: Duration = Duration::from_secs(60);
const MAX_CREATES_PER_WINDOW: u8 = 2;
const EMPTY_SESSION_TTL: Duration = Duration::from_secs(10 * 60);
const MAX_SESSION_AGE: Duration = Duration::from_secs(4 * 60 * 60);

#[derive(Default)]
struct Registry {
    sessions: Mutex<HashMap<String, (PublicSession, Instant)>>,
    managed: Mutex<HashMap<String, ManagedSession>>,
    create_attempts: Mutex<HashMap<IpAddr, (Instant, u8)>>,
    active_connections: AtomicUsize,
}

struct ManagedSession {
    handle: ServerHandle,
    port: u16,
    started_at: Instant,
    last_nonempty: Instant,
}

#[derive(Deserialize)]
struct CreateSessionRequest {
    server_name: String,
}

#[derive(serde::Serialize)]
struct ApiError {
    error: String,
}

struct HostingConfig {
    game_host: String,
    port_start: u16,
    port_end: u16,
    max_remote_sessions: usize,
    directory_url: String,
}

fn main() {
    let bind = arg_value("--bind").unwrap_or_else(|| "127.0.0.1:7790".to_string());
    let hosting = HostingConfig {
        game_host: std::env::var("WORMS3D_GAME_HOST")
            .unwrap_or_else(|_| "game.clashcloud.dev".to_string()),
        port_start: env_u16("WORMS3D_PORT_START", 7800),
        port_end: env_u16("WORMS3D_PORT_END", 7809),
        max_remote_sessions: env_usize("WORMS3D_MAX_REMOTE_SESSIONS", 2).clamp(1, 10),
        directory_url: format!("http://{}", bind),
    };
    let listener = TcpListener::bind(&bind).unwrap_or_else(|e| {
        eprintln!("Не удалось открыть каталог сессий {}: {}", bind, e);
        std::process::exit(1);
    });
    listener
        .set_nonblocking(true)
        .expect("nonblocking listener");
    let registry = Arc::new(Registry::default());
    let cleaner_registry = Arc::clone(&registry);
    let cleaner_hosting = HostingConfig {
        game_host: hosting.game_host.clone(),
        port_start: hosting.port_start,
        port_end: hosting.port_end,
        max_remote_sessions: hosting.max_remote_sessions,
        directory_url: hosting.directory_url.clone(),
    };
    thread::Builder::new()
        .name("worms3d-session-cleaner".into())
        .spawn(move || loop {
            thread::sleep(Duration::from_secs(20));
            cleanup_sessions(&cleaner_registry, &cleaner_hosting);
        })
        .expect("session cleaner thread");

    println!(
        "Каталог слушает {}; игровые порты {}-{}, одновременно до {} VPS-сессий",
        bind, hosting.port_start, hosting.port_end, hosting.max_remote_sessions
    );

    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                if registry.active_connections.fetch_add(1, Ordering::Relaxed) >= MAX_CONNECTIONS {
                    registry.active_connections.fetch_sub(1, Ordering::Relaxed);
                    drop(stream);
                    continue;
                }
                let registry = Arc::clone(&registry);
                let hosting = HostingConfig {
                    game_host: hosting.game_host.clone(),
                    port_start: hosting.port_start,
                    port_end: hosting.port_end,
                    max_remote_sessions: hosting.max_remote_sessions,
                    directory_url: hosting.directory_url.clone(),
                };
                thread::spawn(move || {
                    handle(stream, Arc::clone(&registry), hosting);
                    registry.active_connections.fetch_sub(1, Ordering::Relaxed);
                });
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(20));
            }
            Err(e) => eprintln!("Ошибка входящего соединения каталога: {}", e),
        }
    }
}

fn handle(mut stream: TcpStream, registry: Arc<Registry>, hosting: HostingConfig) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(4)));
    let socket_peer_ip = stream
        .peer_addr()
        .map(|addr| addr.ip())
        .unwrap_or(IpAddr::from([0, 0, 0, 0]));
    let mut request = Vec::new();
    let mut chunk = [0u8; 4096];
    let mut body_len = None;
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => request.extend_from_slice(&chunk[..n]),
            Err(_) => return,
        }
        if request.len() > MAX_REQUEST_BYTES {
            return response(
                &mut stream,
                "413 Payload Too Large",
                "text/plain",
                b"too large",
            );
        }
        if let Some(header_end) = request.windows(4).position(|w| w == b"\r\n\r\n") {
            let header = String::from_utf8_lossy(&request[..header_end]);
            body_len = header.lines().find_map(|line| {
                let (name, value) = line.split_once(':')?;
                name.eq_ignore_ascii_case("content-length")
                    .then(|| value.trim().parse::<usize>().ok())
                    .flatten()
            });
            let expected = header_end + 4 + body_len.unwrap_or(0);
            if request.len() >= expected {
                break;
            }
        }
    }

    let Some(header_end) = request.windows(4).position(|w| w == b"\r\n\r\n") else {
        return response(&mut stream, "400 Bad Request", "text/plain", b"bad request");
    };
    let header = String::from_utf8_lossy(&request[..header_end]);
    let peer_ip = forwarded_peer_ip(&header, socket_peer_ip);
    let mut first = header.lines().next().unwrap_or("").split_whitespace();
    let method = first.next().unwrap_or("");
    let path = first.next().unwrap_or("");
    let body = &request[header_end + 4..];

    match (method, path) {
        ("GET", "/health") => response(&mut stream, "200 OK", "text/plain", b"ok"),
        ("GET", "/") | ("GET", "/index.html") => response(
            &mut stream,
            "200 OK",
            "text/html; charset=utf-8",
            DIRECTORY_HTML.as_bytes(),
        ),
        ("GET", "/api/sessions") => {
            let mut sessions = registry.sessions.lock().unwrap();
            sessions.retain(|_, (_, seen)| seen.elapsed() < SESSION_TTL);
            let mut list: Vec<PublicSession> = sessions.values().map(|(s, _)| s.clone()).collect();
            list.sort_by(|a, b| {
                a.server_name
                    .to_lowercase()
                    .cmp(&b.server_name.to_lowercase())
            });
            match serde_json::to_vec(&list) {
                Ok(json) => response(&mut stream, "200 OK", "application/json", &json),
                Err(_) => response(
                    &mut stream,
                    "500 Internal Server Error",
                    "text/plain",
                    b"serialization error",
                ),
            }
        }
        ("POST", "/api/create") => {
            if !allow_create(&registry, peer_ip) {
                return json_error(
                    &mut stream,
                    "429 Too Many Requests",
                    "Слишком часто. Подождите минуту и попробуйте снова.",
                );
            }
            let content_len = body_len.unwrap_or(0);
            if content_len == 0 || body.len() < content_len {
                return json_error(
                    &mut stream,
                    "400 Bad Request",
                    "Не указано название сервера.",
                );
            }
            let req: CreateSessionRequest = match serde_json::from_slice(&body[..content_len]) {
                Ok(req) => req,
                Err(_) => {
                    return json_error(&mut stream, "400 Bad Request", "Некорректный запрос.")
                }
            };
            match create_session(&registry, &hosting, req.server_name) {
                Ok(session) => match serde_json::to_vec(&session) {
                    Ok(json) => response(&mut stream, "201 Created", "application/json", &json),
                    Err(_) => json_error(
                        &mut stream,
                        "500 Internal Server Error",
                        "Не удалось подготовить ответ сервера.",
                    ),
                },
                Err(message) => json_error(&mut stream, "429 Too Many Requests", &message),
            }
        }
        ("POST", "/api/register") => {
            let content_len = body_len.unwrap_or(0);
            if content_len == 0 || body.len() < content_len {
                return response(
                    &mut stream,
                    "400 Bad Request",
                    "text/plain",
                    b"missing body",
                );
            }
            let session: PublicSession = match serde_json::from_slice(&body[..content_len]) {
                Ok(s) => s,
                Err(_) => {
                    return response(
                        &mut stream,
                        "400 Bad Request",
                        "text/plain",
                        b"invalid json",
                    )
                }
            };
            if !valid_session(&session) {
                return response(
                    &mut stream,
                    "400 Bad Request",
                    "text/plain",
                    b"invalid session fields",
                );
            }
            let mut sessions = registry.sessions.lock().unwrap();
            sessions.retain(|_, (_, seen)| seen.elapsed() < SESSION_TTL);
            if !sessions.contains_key(&session.session_id) && sessions.len() >= MAX_SESSIONS {
                return response(
                    &mut stream,
                    "429 Too Many Requests",
                    "text/plain",
                    b"session limit reached",
                );
            }
            sessions.insert(session.session_id.clone(), (session, Instant::now()));
            response(&mut stream, "204 No Content", "text/plain", b"");
        }
        ("OPTIONS", _) => response(&mut stream, "204 No Content", "text/plain", b""),
        _ => response(&mut stream, "404 Not Found", "text/plain", b"not found"),
    }
}

fn create_session(
    registry: &Arc<Registry>,
    hosting: &HostingConfig,
    raw_name: String,
) -> Result<PublicSession, String> {
    let name = raw_name
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(40)
        .collect::<String>();
    if name.is_empty() {
        return Err("Введите название сервера (до 40 символов).".into());
    }

    let mut managed = registry.managed.lock().unwrap();
    managed.retain(|_, slot| !slot.handle.is_finished());
    if managed.len() >= hosting.max_remote_sessions {
        return Err("Все места для серверов заняты. Попробуйте позже.".into());
    }
    let used_ports: Vec<u16> = managed.values().map(|slot| slot.port).collect();
    for port in hosting.port_start..=hosting.port_end {
        if used_ports.contains(&port) {
            continue;
        }
        let address = format!("{}:{}", hosting.game_host, port);
        let mut settings = MatchSettings::default();
        settings.server_name = name.clone();
        let config = ServerConfig {
            game_bind: format!("0.0.0.0:{}", port),
            web_bind: "127.0.0.1:0".into(),
            ui_mode: ServerUiMode::Terminal,
            initial_settings: settings.clone(),
            quiet_stdout: true,
            allow_port_fallback: false,
            directory_url: Some(hosting.directory_url.clone()),
            public_addr: Some(address.clone()),
            ..ServerConfig::default()
        };
        let handle = match spawn_server(config) {
            Ok(handle) => handle,
            Err(err) => {
                eprintln!("Не удалось запустить сессию на {}: {}", address, err);
                continue;
            }
        };
        let now = Instant::now();
        let session = PublicSession {
            session_id: address.clone(),
            server_name: name,
            address,
            phase: ServerPhase::Lobby,
            mode: settings.mode,
            biome: settings.biome,
            arena_layout: settings.arena_layout,
            players_online: 0,
            max_players: settings.max_players,
            protocol_version: PROTOCOL_VERSION,
        };
        registry
            .sessions
            .lock()
            .unwrap()
            .insert(session.session_id.clone(), (session.clone(), now));
        managed.insert(
            session.session_id.clone(),
            ManagedSession {
                handle,
                port,
                started_at: now,
                last_nonempty: now,
            },
        );
        return Ok(session);
    }
    Err("Свободные игровые порты закончились. Попробуйте позже.".into())
}

fn cleanup_sessions(registry: &Arc<Registry>, hosting: &HostingConfig) {
    let now = Instant::now();
    let mut managed = registry.managed.lock().unwrap();
    let expired: Vec<String> = managed
        .iter_mut()
        .filter_map(|(id, slot)| {
            let player_count = slot
                .handle
                .dashboard_state
                .lock()
                .map(|state| state.players.iter().filter(|p| !p.is_bot).count())
                .unwrap_or(0);
            if player_count > 0 {
                slot.last_nonempty = now;
            }
            (slot.handle.is_finished()
                || now.duration_since(slot.started_at) >= MAX_SESSION_AGE
                || (player_count == 0
                    && now.duration_since(slot.last_nonempty) >= EMPTY_SESSION_TTL))
                .then(|| id.clone())
        })
        .collect();
    for id in expired {
        if let Some(mut slot) = managed.remove(&id) {
            eprintln!("Завершается пустая или просроченная сессия {}", id);
            slot.handle.shutdown();
            registry.sessions.lock().unwrap().remove(&id);
        }
    }
    let mut sessions = registry.sessions.lock().unwrap();
    sessions.retain(|_, (_, seen)| seen.elapsed() < SESSION_TTL);
    if managed.len() < hosting.max_remote_sessions && hosting.port_start <= hosting.port_end {
        // Cleanup also refreshes managed sessions from each server's live dashboard snapshot.
        for (id, slot) in managed.iter() {
            if let Ok(state) = slot.handle.dashboard_state.lock() {
                if state.server_name.is_empty() {
                    continue;
                }
                if let Some((session, seen)) = sessions.get_mut(id) {
                    session.server_name = state.server_name.clone();
                    session.phase = state.phase;
                    session.mode = state.settings.mode;
                    session.biome = state.settings.biome;
                    session.arena_layout = state.settings.arena_layout;
                    session.players_online = state.players.len();
                    session.max_players = state.settings.max_players;
                    *seen = now;
                }
            }
        }
    }
}

fn allow_create(registry: &Registry, ip: IpAddr) -> bool {
    let now = Instant::now();
    let mut attempts = registry.create_attempts.lock().unwrap();
    attempts.retain(|_, (started, _)| now.duration_since(*started) < CREATE_WINDOW);
    let entry = attempts.entry(ip).or_insert((now, 0));
    if now.duration_since(entry.0) >= CREATE_WINDOW {
        *entry = (now, 0);
    }
    if entry.1 >= MAX_CREATES_PER_WINDOW {
        return false;
    }
    entry.1 += 1;
    true
}

fn forwarded_peer_ip(headers: &str, socket_peer_ip: IpAddr) -> IpAddr {
    headers
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("x-real-ip")
                .then(|| value.trim().parse::<IpAddr>().ok())
                .flatten()
        })
        .unwrap_or(socket_peer_ip)
}

fn valid_session(session: &PublicSession) -> bool {
    !session.session_id.is_empty()
        && session.session_id.len() <= 256
        && !session.server_name.trim().is_empty()
        && session.server_name.len() <= 96
        && session.address.len() <= 256
        && session.address.contains(':')
        && session.max_players >= 2
        && session.max_players <= 10
        && session.players_online <= session.max_players as usize
}

fn env_u16(name: &str, default: u16) -> u16 {
    std::env::var(name)
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(default)
}

fn env_usize(name: &str, default: usize) -> usize {
    std::env::var(name)
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(default)
}

fn arg_value(key: &str) -> Option<String> {
    std::env::args()
        .skip(1)
        .collect::<Vec<_>>()
        .windows(2)
        .find(|pair| pair[0] == key)
        .map(|pair| pair[1].clone())
}

fn json_error(stream: &mut TcpStream, status: &str, message: &str) {
    let body = serde_json::to_vec(&ApiError {
        error: message.to_string(),
    })
    .unwrap_or_else(|_| b"{\"error\":\"internal error\"}".to_vec());
    response(stream, status, "application/json; charset=utf-8", &body);
}

fn response(stream: &mut TcpStream, status: &str, content_type: &str, body: &[u8]) {
    let header = format!(
        "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        status,
        content_type,
        body.len()
    );
    let _ = stream.write_all(header.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

const DIRECTORY_HTML: &str = r##"<!doctype html>
<html lang="ru"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>Wormland — игровые серверы</title>
<style>
body{margin:0;padding:32px;background:#0b101b;color:#e2e8f0;font:16px system-ui,sans-serif}main{max-width:900px;margin:auto}h1{color:#38bdf8}.card{background:#131c2e;border:1px solid #243554;border-radius:12px;padding:16px;margin:12px 0}.muted{color:#94a3b8}#list{margin-top:22px}
</style><main><h1>Wormland — игровые серверы</h1><p class="muted">Публичные сессии Worms 3D. Игровой клиент подключается к выбранному серверу.</p><div id="list">Загружаю список…</div></main>
<script>
async function refresh(){const box=document.getElementById('list');try{const r=await fetch('/api/sessions',{cache:'no-store'});if(!r.ok)throw Error('Каталог временно недоступен');const rows=await r.json();box.replaceChildren();if(!rows.length){box.textContent='Сейчас активных серверов нет.';return}for(const s of rows){const card=document.createElement('section');card.className='card';const title=document.createElement('b');title.textContent=s.server_name;const info=document.createElement('div');info.className='muted';info.textContent=`${s.mode} · ${s.biome} · ${s.arena_layout} · ${s.players_online}/${s.max_players} · ${s.phase}`;card.append(title,info);box.append(card)}}catch(e){box.textContent=e.message}}refresh();setInterval(refresh,15000);
</script></html>"##;
