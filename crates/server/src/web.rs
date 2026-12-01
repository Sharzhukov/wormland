use crate::{AdminCommandReq, WebDashboardState};
use rand::RngCore;
use serde::Deserialize;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{IpAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Deserialize)]
struct WebCmdBody {
    command: String,
}

#[derive(Deserialize)]
struct LoginBody {
    password: String,
}

#[derive(Default)]
struct WebAuthState {
    sessions: HashMap<String, Instant>,
    attempts: HashMap<IpAddr, (Instant, u8)>,
}

const ADMIN_SESSION_TTL: Duration = Duration::from_secs(12 * 60 * 60);
const LOGIN_WINDOW: Duration = Duration::from_secs(5 * 60);
const MAX_LOGIN_ATTEMPTS: u8 = 8;

pub fn spawn_web_panel(
    bind_addr: &str,
    allow_fallback: bool,
    admin_token: Option<String>,
    stop_flag: Arc<AtomicBool>,
    admin_tx: mpsc::Sender<AdminCommandReq>,
    dashboard_state: Arc<Mutex<WebDashboardState>>,
) -> Result<u16, String> {
    let admin_password = std::env::var("WORMS3D_ADMIN_PASSWORD")
        .ok()
        .filter(|password| !password.trim().is_empty())
        .or_else(|| admin_token.filter(|password| !password.trim().is_empty()))
        .unwrap_or_else(|| {
            let mut bytes = [0u8; 24];
            rand::rngs::OsRng.fill_bytes(&mut bytes);
            let password = bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
            eprintln!("[Безопасность] Пароль веб-панели создан автоматически: {password}");
            password
        });
    let auth_state = Arc::new(Mutex::new(WebAuthState::default()));

    let listener = match TcpListener::bind(bind_addr) {
        Ok(l) => l,
        Err(first_err) => {
            let mut bound = None;
            if allow_fallback {
                if let Some((host, port_s)) = bind_addr.rsplit_once(':') {
                    if let Ok(base_port) = port_s.parse::<u16>() {
                        if base_port > 0 {
                            for off in 1..=20u16 {
                                let cand = format!("{}:{}", host, base_port.saturating_add(off));
                                if let Ok(l) = TcpListener::bind(&cand) {
                                    bound = Some(l);
                                    break;
                                }
                            }
                        }
                    }
                }
            }
            match bound {
                Some(l) => l,
                None => {
                    return Err(format!(
                        "Не удалось запустить HTTP Веб-панель на {}: {}",
                        bind_addr, first_err
                    ));
                }
            }
        }
    };
    listener
        .set_nonblocking(true)
        .map_err(|e| format!("Ошибка nonblocking сокета веб-панели: {}", e))?;
    let port = listener.local_addr().map(|a| a.port()).unwrap_or(7780);

    thread::Builder::new()
        .name("worms3d-web-panel".to_string())
        .spawn(move || {
            while !stop_flag.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _addr)) => {
                        let tx = admin_tx.clone();
                        let st = dashboard_state.clone();
                        let password = admin_password.clone();
                        let auth = auth_state.clone();
                        let peer_ip = _addr.ip();
                        thread::spawn(move || {
                            handle_http_connection(stream, peer_ip, password, auth, tx, st);
                        });
                    }
                    Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(25));
                    }
                    Err(_) => {
                        thread::sleep(Duration::from_millis(50));
                    }
                }
            }
        })
        .map_err(|e| format!("Ошибка создания потока веб-панели: {}", e))?;

    Ok(port)
}

fn handle_http_connection(
    mut stream: TcpStream,
    peer_ip: IpAddr,
    admin_password: String,
    auth_state: Arc<Mutex<WebAuthState>>,
    admin_tx: mpsc::Sender<AdminCommandReq>,
    dashboard_state: Arc<Mutex<WebDashboardState>>,
) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));

    let mut buf = vec![0u8; 32768];
    let Ok(n) = stream.read(&mut buf) else {
        return;
    };
    if n == 0 {
        return;
    }

    let req_str = String::from_utf8_lossy(&buf[..n]);
    let mut lines = req_str.lines();
    let first_line = lines.next().unwrap_or("");
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("GET");
    let path = parts.next().unwrap_or("/");
    let headers = req_str.split_once("\r\n\r\n").map(|(h, _)| h).unwrap_or("");

    let body = req_str.split_once("\r\n\r\n").map(|(_, b)| b).unwrap_or("");

    match (method, path) {
        ("GET", "/") | ("GET", "/index.html") => {
            write_http_response(
                &mut stream,
                "200 OK",
                "text/html; charset=utf-8",
                DASHBOARD_HTML.as_bytes(),
            );
        }
        ("POST", "/api/login") => {
            let Ok(login) = serde_json::from_str::<LoginBody>(body) else {
                return write_http_response(
                    &mut stream,
                    "400 Bad Request",
                    "application/json; charset=utf-8",
                    r#"{"ok":false,"reply":"Некорректный запрос входа"}"#.as_bytes(),
                );
            };
            let now = Instant::now();
            let mut state = auth_state.lock().unwrap_or_else(|e| e.into_inner());
            state
                .attempts
                .retain(|_, (at, _)| now.duration_since(*at) < LOGIN_WINDOW);
            if state
                .attempts
                .get(&peer_ip)
                .is_some_and(|(_, count)| *count >= MAX_LOGIN_ATTEMPTS)
            {
                return write_http_response(
                    &mut stream,
                    "429 Too Many Requests",
                    "application/json; charset=utf-8",
                    r#"{"ok":false,"reply":"Слишком много попыток. Подождите пять минут."}"#
                        .as_bytes(),
                );
            }
            if !constant_time_eq(login.password.as_bytes(), admin_password.as_bytes()) {
                let entry = state.attempts.entry(peer_ip).or_insert((now, 0));
                if now.duration_since(entry.0) >= LOGIN_WINDOW {
                    *entry = (now, 0);
                }
                entry.1 = entry.1.saturating_add(1);
                return write_http_response(
                    &mut stream,
                    "401 Unauthorized",
                    "application/json; charset=utf-8",
                    r#"{"ok":false,"reply":"Неверный пароль"}"#.as_bytes(),
                );
            }
            state.attempts.remove(&peer_ip);
            let mut bytes = [0u8; 32];
            rand::rngs::OsRng.fill_bytes(&mut bytes);
            let session: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
            state
                .sessions
                .retain(|_, created| now.duration_since(*created) < ADMIN_SESSION_TTL);
            state.sessions.insert(session.clone(), now);
            let secure = headers.lines().any(|line| {
                line.split_once(':').is_some_and(|(name, value)| {
                    name.eq_ignore_ascii_case("x-forwarded-proto")
                        && value.trim().eq_ignore_ascii_case("https")
                })
            });
            let cookie = format!(
                "Set-Cookie: wormland_admin={}; Path=/; HttpOnly; SameSite=Strict; Max-Age={}{}\r\n",
                session,
                ADMIN_SESSION_TTL.as_secs(),
                if secure { "; Secure" } else { "" }
            );
            write_http_response_with_headers(
                &mut stream,
                "200 OK",
                "application/json; charset=utf-8",
                br#"{"ok":true}"#,
                &cookie,
            );
        }
        ("POST", "/api/logout") => {
            if let Some(session) = cookie_value(headers, "wormland_admin") {
                if let Ok(mut state) = auth_state.lock() {
                    state.sessions.remove(&session);
                }
            }
            write_http_response_with_headers(
                &mut stream,
                "200 OK",
                "application/json; charset=utf-8",
                br#"{"ok":true}"#,
                "Set-Cookie: wormland_admin=; Path=/; HttpOnly; SameSite=Strict; Max-Age=0\r\n",
            );
        }
        ("GET", p) if p.starts_with("/api/state") => {
            if !is_authenticated(headers, &auth_state) {
                return unauthorized(&mut stream);
            }
            let json = if let Ok(guard) = dashboard_state.lock() {
                serde_json::to_string(&*guard).unwrap_or_else(|_| "{}".to_string())
            } else {
                "{}".to_string()
            };
            write_http_response(
                &mut stream,
                "200 OK",
                "application/json; charset=utf-8",
                json.as_bytes(),
            );
        }
        ("GET", "/api/sessions") => {
            if !is_authenticated(headers, &auth_state) {
                return unauthorized(&mut stream);
            }
            let directory_url = dashboard_state
                .lock()
                .ok()
                .and_then(|s| s.directory_url.clone());
            let Some(directory_url) = directory_url else {
                return write_http_response(
                    &mut stream,
                    "503 Service Unavailable",
                    "application/json; charset=utf-8",
                    r#"{"error":"Каталог сессий не настроен на сервере"}"#.as_bytes(),
                );
            };
            let url = format!("{}/api/sessions", directory_url.trim_end_matches('/'));
            let agent = ureq::AgentBuilder::new()
                .timeout_connect(Duration::from_secs(3))
                .timeout_read(Duration::from_secs(4))
                .build();
            let result = agent
                .get(&url)
                .call()
                .map_err(|e| e.to_string())
                .and_then(|r| r.into_string().map_err(|e| e.to_string()));
            match result {
                Ok(json) => write_http_response(
                    &mut stream,
                    "200 OK",
                    "application/json; charset=utf-8",
                    json.as_bytes(),
                ),
                Err(e) => write_http_response(
                    &mut stream,
                    "502 Bad Gateway",
                    "application/json; charset=utf-8",
                    format!(
                        "{{\"error\":{}}}",
                        serde_json::to_string(&e.to_string()).unwrap_or_default()
                    )
                    .as_bytes(),
                ),
            }
        }
        ("POST", "/api/command") => {
            if !is_authenticated(headers, &auth_state) {
                return unauthorized(&mut stream);
            }
            let Ok(parsed) = serde_json::from_str::<WebCmdBody>(body) else {
                write_http_response(
                    &mut stream,
                    "400 Bad Request",
                    "application/json; charset=utf-8",
                    r#"{"ok":false,"reply":"Некорректный JSON запроса"}"#.as_bytes(),
                );
                return;
            };
            let (tx, rx) = mpsc::channel();
            let _ = admin_tx.send(AdminCommandReq {
                command: parsed.command,
                reply_tx: Some(tx),
            });
            let reply = rx
                .recv_timeout(Duration::from_secs(3))
                .unwrap_or_else(|_| "Нет ответа от ядра сервера".to_string());
            let resp = serde_json::json!({ "ok": true, "reply": reply }).to_string();
            write_http_response(
                &mut stream,
                "200 OK",
                "application/json; charset=utf-8",
                resp.as_bytes(),
            );
        }
        _ => {
            write_http_response(
                &mut stream,
                "404 Not Found",
                "text/plain; charset=utf-8",
                b"Not Found",
            );
        }
    }
}

fn write_http_response(stream: &mut TcpStream, status: &str, content_type: &str, body: &[u8]) {
    write_http_response_with_headers(stream, status, content_type, body, "");
}

fn write_http_response_with_headers(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
    extra_headers: &str,
) {
    let header = format!(
        "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\n{}Connection: close\r\n\r\n",
        status,
        content_type,
        body.len(),
        extra_headers,
    );
    let _ = stream.write_all(header.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

fn unauthorized(stream: &mut TcpStream) {
    write_http_response(
        stream,
        "401 Unauthorized",
        "application/json; charset=utf-8",
        r#"{"ok":false,"reply":"Требуется вход администратора"}"#.as_bytes(),
    );
}

fn cookie_value(headers: &str, name: &str) -> Option<String> {
    headers.lines().find_map(|line| {
        let (header, value) = line.split_once(':')?;
        if !header.eq_ignore_ascii_case("cookie") {
            return None;
        }
        value.trim().split(';').find_map(|cookie| {
            let (key, val) = cookie.trim().split_once('=')?;
            key.eq(name).then(|| val.to_string())
        })
    })
}

fn is_authenticated(headers: &str, auth_state: &Arc<Mutex<WebAuthState>>) -> bool {
    let Some(session) = cookie_value(headers, "wormland_admin") else {
        return false;
    };
    let Ok(mut state) = auth_state.lock() else {
        return false;
    };
    let now = Instant::now();
    state
        .sessions
        .retain(|_, created| now.duration_since(*created) < ADMIN_SESSION_TTL);
    state.sessions.contains_key(&session)
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    let mut diff = a.len() ^ b.len();
    for i in 0..a.len().max(b.len()) {
        diff |= (a.get(i).copied().unwrap_or(0) ^ b.get(i).copied().unwrap_or(0)) as usize;
    }
    diff == 0
}

const DASHBOARD_HTML: &str = r##"<!DOCTYPE html>
<html lang="ru">
<head>
<meta charset="UTF-8">
<meta name="viewport" content="width=device-width, initial-scale=1.0">
<title>Worms 3D: Archipelago Wars — Панель Управления Сервером</title>
<style>
  :root {
    --bg: #0b101b;
    --card: #131c2e;
    --border: #243554;
    --accent: #38bdf8;
    --gold: #fbbf24;
    --green: #22c55e;
    --red: #ef4444;
    --text: #e2e8f0;
    --muted: #94a3b8;
  }
  * { box-sizing: border-box; margin: 0; padding: 0; }
  body {
    font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif;
    background: radial-gradient(circle at top, #172542 0%, var(--bg) 65%);
    color: var(--text);
    min-height: 100vh;
    padding: 18px;
  }
  header {
    display: flex; flex-wrap: wrap; justify-content: space-between; align-items: center;
    gap: 12px; padding: 16px 20px; background: var(--card);
    border: 1px solid var(--border); border-radius: 14px; margin-bottom: 16px;
    box-shadow: 0 10px 28px rgba(0,0,0,0.35);
  }
  .brand h1 { font-size: 20px; letter-spacing: 0.4px; color: #fff; }
  .brand p { font-size: 13px; color: var(--muted); margin-top: 3px; }
  .badges { display: flex; gap: 10px; align-items: center; flex-wrap: wrap; }
  .badge {
    padding: 6px 12px; border-radius: 999px; font-size: 12px; font-weight: 700;
    background: #1e293b; border: 1px solid var(--border);
  }
  .badge.live { background: rgba(34,197,94,0.16); color: #4ade80; border-color: #22c55e; }
  .grid {
    display: grid; grid-template-columns: 1.1fr 1fr; gap: 16px;
  }
  @media (max-width: 1024px) { .grid { grid-template-columns: 1fr; } }
  .card {
    background: var(--card); border: 1px solid var(--border); border-radius: 14px;
    padding: 16px; box-shadow: 0 8px 22px rgba(0,0,0,0.25);
  }
  .card h2 {
    font-size: 15px; text-transform: uppercase; letter-spacing: 0.7px;
    color: var(--accent); margin-bottom: 12px; display: flex; justify-content: space-between;
  }
  .ip-list { display: flex; flex-wrap: wrap; gap: 8px; margin-bottom: 10px; }
  .ip-chip {
    background: #0f172a; border: 1px solid #334155; border-radius: 8px;
    padding: 7px 11px; font-size: 12px; cursor: pointer; transition: 0.15s;
  }
  .ip-chip:hover { border-color: var(--accent); transform: translateY(-1px); }
  .ip-chip.vpn { border-color: #22c55e; background: rgba(34,197,94,0.1); }
  .controls-row { display: flex; flex-wrap: wrap; gap: 8px; margin-bottom: 10px; }
  button, select, input {
    background: #0f172a; color: var(--text); border: 1px solid #334155;
    border-radius: 8px; padding: 8px 12px; font-size: 13px;
  }
  button {
    cursor: pointer; font-weight: 600; background: #1e293b; transition: 0.15s;
  }
  button:hover { border-color: var(--accent); background: #26354d; }
  button:disabled { opacity: .45; cursor: not-allowed; filter: grayscale(.5); }
  button.primary { background: #0284c7; border-color: #38bdf8; color: #fff; }
  button.success { background: #15803d; border-color: #22c55e; color: #fff; }
  button.danger { background: #b91c1c; border-color: #ef4444; color: #fff; }
  button.gold { background: #b45309; border-color: #fbbf24; color: #fff; }
  table { width: 100%; border-collapse: collapse; font-size: 13px; }
  th, td { text-align: left; padding: 8px 6px; border-bottom: 1px solid #1e293b; }
  th { color: var(--muted); font-weight: 600; font-size: 12px; }
  .swatch {
    display: inline-block; width: 12px; height: 12px; border-radius: 50%;
    margin-right: 6px; vertical-align: middle;
  }
  canvas {
    width: 100%; max-height: 310px; background: #070c16;
    border: 1px solid #1e293b; border-radius: 10px; display: block;
  }
  .console-box {
    background: #070b13; border: 1px solid #1e293b; border-radius: 10px;
    height: 220px; overflow-y: auto; padding: 10px; font-family: ui-monospace, monospace;
    font-size: 12px; line-height: 1.5; color: #cbd5e1; margin-bottom: 10px;
    white-space: pre-wrap;
  }
  .cmd-bar { display: flex; gap: 8px; }
  .cmd-bar input { flex: 1; font-family: ui-monospace, monospace; }
  .toast {
    margin-top: 8px; font-size: 12px; color: var(--gold); min-height: 18px;
  }
</style>
</head>
<body>
<div id="loginGate" style="max-width:440px;margin:12vh auto;padding:28px;background:#131c2e;border:1px solid #243554;border-radius:16px;">
  <h2 style="margin-bottom:10px">Вход администратора</h2>
  <p style="color:#94a3b8;margin-bottom:14px">Введите пароль для управления игровым сервером.</p>
  <form onsubmit="loginAdmin(event)">
    <input id="loginPassword" type="password" autocomplete="current-password" placeholder="Пароль" required style="width:100%;margin-bottom:10px">
    <button class="primary" type="submit" style="width:100%">Войти</button>
  </form>
  <div id="loginError" class="toast" role="alert"></div>
</div>
<div id="adminApp" style="display:none">
<header>
  <div class="brand">
    <h1 id="srvName">WORMS 3D: ARCHIPELAGO WARS — СЕРВЕР</h1>
    <p>Управление выделенным / локальным / Radmin VPN сервером в реальном времени</p>
  </div>
  <div class="badges">
    <span class="badge live" id="phaseBadge">Загрузка...</span>
    <span class="badge" id="playersBadge">Игроки: 0/10</span>
    <span class="badge" id="uptimeBadge">00:00</span>
    <button onclick="logoutAdmin()">Выйти</button>
  </div>
</header>

<div class="grid">
  <div style="display:flex;flex-direction:column;gap:16px;">
    <div class="card">
      <h2><span>🌐 Адреса для подключения (клик — копировать)</span></h2>
      <div class="ip-list" id="ipList"></div>
      <div class="controls-row">
        <button id="startMatchBtn" class="success" onclick="sendCmd('start')">🚀 Запустить матч</button>
        <button class="danger" onclick="sendCmd('stop')">⏹ Вернуть в лобби</button>
        <button onclick="sendCmd('next')">⏭ След. ход</button>
        <button class="primary" onclick="sendCmd('add_bot normal')">🤖 + Бот (Тактик)</button>
        <button onclick="sendCmd('add_bot pro')">🎯 + Бот (Профи)</button>
        <button onclick="sendCmd('remove_bot')">➖ Убрать бота</button>
        <button class="gold" onclick="sendCmd('coins all 250')">🪙 Всем +250 W-Coins</button>
      </div>
    </div>

    <div class="card">
      <h2><span>⚙ Правила боя, Биом и Подъём жидкости</span></h2>
      <div class="controls-row">
        <select id="selMode" onchange="sendCmd('mode ' + this.value)">
          <option value="ffa">Режим: Каждый сам за себя</option>
          <option value="teams">Режим: Командный бой</option>
          <option value="royale">Режим: Королевский Потоп</option>
          <option value="koth">Режим: Царь Центрального Острова</option>
          <option value="artillery">Режим: Артиллерия и Снайперы</option>
          <option value="mayhem">Режим: Армагеддон (Все пушки ∞)</option>
        </select>
        <select id="selBiome" onchange="sendCmd('biome ' + this.value)">
          <option value="tropical">Карта: Тропический Архипелаг</option>
          <option value="newyear">Карта: Новогодняя Сказка 🎄</option>
          <option value="halloween">Карта: Хэллоуин: Острова Теней 🎃</option>
          <option value="volcano">Карта: Жерло Вулкана 🌋</option>
          <option value="desert">Карта: Древний Мираж 🏜</option>
          <option value="arctic">Карта: Арктический Ледник ❄</option>
          <option value="cyber">Карта: Кибер-Неон Арена ⚡</option>
          <option value="random">Карта: Случайный биом 🎲</option>
        </select>
        <select id="selLayout" onchange="sendCmd('layout ' + this.value)">
          <option value="archipelago">Арена: Архипелаг</option>
          <option value="citadel">Арена: Цитадель / Царь горы</option>
          <option value="shattered">Арена: Осколки (редкие мосты)</option>
          <option value="compact">Арена: Компактная</option>
        </select>
        <select id="selLiquid" onchange="sendCmd('liquid ' + this.value)">
          <option value="auto">Жидкость: По теме карты</option>
          <option value="water">Морская вода</option>
          <option value="lava">Вулканическая лава</option>
          <option value="snow">Ледяной снег / шуга</option>
          <option value="sand">Зыбучие пески</option>
          <option value="acid">Кислотная эктоплазма</option>
          <option value="plasma">Неоновая плазма</option>
        </select>
        <select id="selRise" onchange="sendCmd('rise ' + this.value)">
          <option value="off">Подъём жидкости: Выкл</option>
          <option value="slow">Подъём: Медленно</option>
          <option value="normal" selected>Подъём: Стандарт</option>
          <option value="fast">Подъём: Быстро</option>
          <option value="apocalypse">Подъём: Апокалипсис!</option>
        </select>
        <select onchange="sendCmd('worms ' + this.value)">
          <option value="1">1 червяк / игрок</option>
          <option value="2" selected>2 червяка / игрок</option>
          <option value="3">3 червяка / игрок</option>
          <option value="4">4 червяка / игрок</option>
        </select>
        <select onchange="sendCmd('walk ' + this.value)">
          <option value="9">Ходьба: 9 м (Строго)</option>
          <option value="14" selected>Ходьба: 14 м (Стандарт)</option>
          <option value="24">Ходьба: 24 м (Много)</option>
          <option value="off">Ходьба: Без лимита</option>
        </select>
        <select id="selKnockback" onchange="sendCmd('knockback ' + this.value)">
          <option value="0">Отдача: Выкл</option>
          <option value="0.35">Отдача: Слабая</option>
          <option value="0.55" selected>Отдача: Умеренная</option>
          <option value="1">Отдача: Стандарт</option>
          <option value="1.5">Отдача: Сильная</option>
        </select>
      </div>
      <div class="toast" id="cmdReply">Готово к приёму команд.</div>
    </div>

    <div class="card">
      <h2><span>🌍 Публичные игровые сессии</span></h2>
      <div id="publicSessions" class="ip-list">Загрузка каталога…</div>
    </div>

    <div class="card">
      <h2><span>👥 Игроки и слоты (до 10 человек)</span></h2>
      <table>
        <thead>
          <tr><th>ID</th><th>Никнейм</th><th>Цвет</th><th>Ком.</th><th>Готовность</th><th>Роль</th><th>IP</th><th>Фраги</th><th>Действия</th></tr>
        </thead>
        <tbody id="playersBody"></tbody>
      </table>
    </div>
  </div>

  <div style="display:flex;flex-direction:column;gap:16px;">
    <div class="card">
      <h2><span>🛰 Живой радар архипелага и уровня жидкости</span><span id="radarMeta" style="color:#94a3b8;font-size:12px;">В ожидании боя</span></h2>
      <canvas id="radarCanvas" width="520" height="310"></canvas>
    </div>

    <div class="card">
      <h2><span>💻 Веб-Терминал сервера и Объявления</span></h2>
      <div class="console-box" id="logBox"></div>
      <div class="cmd-bar" style="margin-bottom:8px;">
        <input id="cmdInput" placeholder="Введите команду сервера (help, status, say Привет, coins Ник 500...)" onkeydown="if(event.key==='Enter')runInputCmd()">
        <button class="primary" onclick="runInputCmd()">Выполнить</button>
      </div>
      <div class="cmd-bar">
        <input id="sayInput" placeholder="Объявление в игровой чат всем игрокам..." onkeydown="if(event.key==='Enter')runSay()">
        <button onclick="runSay()">📢 Отправить в чат</button>
      </div>
    </div>
  </div>
</div>
</div>

<script>
let lastLogCount = 0;

function showLogin(message = '') {
  document.getElementById('loginGate').style.display = 'block';
  document.getElementById('adminApp').style.display = 'none';
  document.getElementById('loginError').textContent = message;
}
function showAdmin() {
  document.getElementById('loginGate').style.display = 'none';
  document.getElementById('adminApp').style.display = 'block';
}
async function loginAdmin(event) {
  event.preventDefault();
  const error = document.getElementById('loginError');
  error.textContent = 'Проверка пароля…';
  try {
    const res = await fetch('/api/login', {
      method: 'POST', headers: {'Content-Type': 'application/json'},
      body: JSON.stringify({password: document.getElementById('loginPassword').value})
    });
    const data = await res.json();
    if (!res.ok) { error.textContent = data.reply || 'Не удалось войти'; return; }
    document.getElementById('loginPassword').value = '';
    showAdmin();
    pollState(); pollSessions();
  } catch (e) { error.textContent = 'Ошибка связи: ' + e; }
}
async function logoutAdmin() {
  await fetch('/api/logout', {method: 'POST'}).catch(() => {});
  showLogin('');
}

async function sendCmd(command) {
  try {
    const res = await fetch('/api/command', {
      method: 'POST',
      headers: {'Content-Type': 'application/json'},
      body: JSON.stringify({ command })
    });
    const data = await res.json();
    if (res.status === 401) { showLogin('Сессия завершена. Войдите снова.'); return; }
    document.getElementById('cmdReply').textContent = data.reply || 'Выполнено';
    pollState();
  } catch (e) {
    document.getElementById('cmdReply').textContent = 'Ошибка связи с сервером: ' + e;
  }
}

function runInputCmd() {
  const el = document.getElementById('cmdInput');
  if (el.value.trim()) { sendCmd(el.value.trim()); el.value = ''; }
}
function runSay() {
  const el = document.getElementById('sayInput');
  if (el.value.trim()) { sendCmd('say ' + el.value.trim()); el.value = ''; }
}
function copyAddr(addr) {
  navigator.clipboard?.writeText(addr);
  document.getElementById('cmdReply').textContent = 'Скопировано в буфер обмена: ' + addr;
}

function drawRadar(radar) {
  const c = document.getElementById('radarCanvas');
  const ctx = c.getContext('2d');
  ctx.clearRect(0, 0, c.width, c.height);
  const cx = c.width / 2, cy = c.height / 2, scale = 2.35;

  if (!radar) {
    ctx.fillStyle = '#64748b';
    ctx.font = '14px sans-serif';
    ctx.textAlign = 'center';
    ctx.fillText('Лобби активно — нажмите «Запустить матч» для генерации 3D-островов', cx, cy);
    document.getElementById('radarMeta').textContent = 'Ожидание старта';
    return;
  }

  document.getElementById('radarMeta').textContent =
    `${radar.biome_name} | Ход #${radar.turn_number} | ${radar.liquid_name}: ${radar.liquid_y.toFixed(1)} м`;

  // Сетка
  ctx.strokeStyle = 'rgba(56,189,248,0.08)';
  for (let r = 40; r <= 140; r += 45) {
    ctx.beginPath(); ctx.arc(cx, cy, r, 0, Math.PI * 2); ctx.stroke();
  }

  // Мосты
  ctx.strokeStyle = '#94a3b8';
  ctx.lineWidth = 2.2;
  for (const br of radar.bridges) {
    const a = br[0], b = br[1];
    ctx.beginPath();
    ctx.moveTo(cx + a[0] * scale, cy + a[2] * scale);
    ctx.lineTo(cx + b[0] * scale, cy + b[2] * scale);
    ctx.stroke();
  }

  // Центральный остров
  ctx.fillStyle = 'rgba(251,191,36,0.22)';
  ctx.strokeStyle = '#fbbf24';
  ctx.beginPath(); ctx.arc(cx, cy, 22, 0, Math.PI * 2); ctx.fill(); ctx.stroke();

  // Острова игроков
  for (const isl of radar.islands) {
    ctx.fillStyle = 'rgba(34,197,94,0.20)';
    ctx.strokeStyle = '#38bdf8';
    ctx.lineWidth = 1.6;
    ctx.beginPath();
    ctx.arc(cx + isl[0] * scale, cy + isl[2] * scale, 19, 0, Math.PI * 2);
    ctx.fill(); ctx.stroke();
  }

  // Ящики
  for (const cr of radar.crates) {
    ctx.fillStyle = '#fbbf24';
    ctx.fillRect(cx + cr[0] * scale - 3, cy + cr[2] * scale - 3, 6, 6);
  }

  // Червячки
  for (const w of radar.worms) {
    if (!w.alive) continue;
    const wx = cx + w.pos[0] * scale, wz = cy + w.pos[2] * scale;
    if (w.is_active) {
      ctx.strokeStyle = '#ffffff';
      ctx.lineWidth = 2;
      ctx.beginPath(); ctx.arc(wx, wz, 8, 0, Math.PI * 2); ctx.stroke();
    }
    ctx.fillStyle = w.color_hex;
    ctx.beginPath(); ctx.arc(wx, wz, 4.5, 0, Math.PI * 2); ctx.fill();
  }
}

async function pollState() {
  try {
    const res = await fetch('/api/state');
    if (res.status === 401) { showLogin(''); return; }
    const st = await res.json();
    showAdmin();
    document.getElementById('srvName').textContent = 'WORMS 3D — ' + (st.server_name || 'Сервер');
    const phaseMap = { Lobby: 'В лобби', InMatch: 'Идёт 3D-бой', PostMatch: 'Финал раунда' };
    document.getElementById('phaseBadge').textContent = phaseMap[st.phase] || st.phase;
    document.getElementById('playersBadge').textContent = `Игроки: ${(st.players||[]).length}/${st.settings?.max_players || 10}`;
    const humans = (st.players || []).filter(p => !p.is_bot);
    const startButton = document.getElementById('startMatchBtn');
    startButton.disabled = (st.players || []).length < 2 || humans.some(p => !p.ready);
    startButton.title = (st.players || []).length < 2
      ? 'Для старта нужны минимум два участника'
      : (startButton.disabled ? 'Все реальные игроки должны нажать «Готов»' : '');
    const m = Math.floor((st.uptime_secs||0)/60), s = (st.uptime_secs||0)%60;
    document.getElementById('uptimeBadge').textContent = `Аптайм ${String(m).padStart(2,'0')}:${String(s).padStart(2,'0')}`;
    if (st.settings) {
      document.getElementById('selLayout').value = (st.settings.arena_layout || 'Archipelago').toLowerCase();
      const knockback = document.getElementById('selKnockback');
      if (knockback) knockback.value = String(st.settings.knockback_scale ?? 0.55);
    }

    const ipBox = document.getElementById('ipList');
    ipBox.innerHTML = (st.endpoints || []).map(ep => {
      const addr = `${ep.ip}:${st.game_port}`;
      return `<div class="ip-chip ${ep.is_vpn ? 'vpn' : ''}" onclick="copyAddr('${addr}')"><b>${ep.label}:</b> ${addr}</div>`;
    }).join('');

    const tbody = document.getElementById('playersBody');
    tbody.innerHTML = (st.players || []).map(p => `
      <tr>
        <td>#${p.id}</td>
        <td><b>${p.nickname}</b></td>
        <td><span class="swatch" style="background:${p.color_hex}"></span>${p.color_name}</td>
        <td>К${p.team + 1}</td>
        <td>${p.is_bot ? 'Бот' : (p.ready ? 'Готов' : 'Не готов')}</td>
        <td>${p.is_bot ? '🤖 Бот' : (p.is_host ? '👑 Хост' : '🎮 Игрок')}</td>
        <td style="color:#94a3b8">${p.ip}</td>
        <td>${p.kills} / 🏆${p.wins}</td>
        <td>
          ${!p.is_bot ? `<button onclick="sendCmd('coins ${p.id} 200')" title="+200 монет">+200🪙</button>` : ''}
          <button onclick="sendCmd('kick ${p.id}')">Кик</button>
          ${!p.is_bot ? `<button class="danger" onclick="sendCmd('ban ${p.id}')">Бан</button>` : ''}
        </td>
      </tr>
    `).join('') || '<tr><td colspan="8" style="color:#64748b">Пока никто не подключился — добавьте ботов или зайдите из 3D-клиента!</td></tr>';

    const logBox = document.getElementById('logBox');
    const logs = st.logs || [];
    if (logs.length !== lastLogCount) {
      logBox.textContent = logs.join('\n');
      logBox.scrollTop = logBox.scrollHeight;
      lastLogCount = logs.length;
    }
    drawRadar(st.radar);
  } catch (_) {}
}

async function pollSessions() {
  const box = document.getElementById('publicSessions');
  try {
    const res = await fetch('/api/sessions');
    const sessions = await res.json();
    box.replaceChildren();
    if (!res.ok) throw new Error(sessions.error || 'Каталог недоступен');
    if (!sessions.length) { box.textContent = 'Активных сессий нет.'; return; }
    for (const s of sessions) {
      const row = document.createElement('div');
      row.className = 'ip-chip';
      row.textContent = `${s.server_name} — ${s.mode} — ${s.players_online}/${s.max_players} — ${s.phase} — ${s.address}`;
      row.title = 'Нажмите, чтобы скопировать адрес';
      row.onclick = () => copyAddr(s.address);
      box.appendChild(row);
    }
  } catch (e) {
    box.textContent = e.message || 'Не удалось загрузить сессии';
  }
}

setInterval(pollState, 600);
pollState();
setInterval(pollSessions, 10000);
pollSessions();
</script>
</body>
</html>
"##;
