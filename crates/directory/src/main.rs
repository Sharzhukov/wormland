use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use worms3d_shared::protocol::PublicSession;

const MAX_REQUEST_BYTES: usize = 64 * 1024;
const MAX_SESSIONS: usize = 256;
const MAX_CONNECTIONS: usize = 64;
const SESSION_TTL: Duration = Duration::from_secs(90);

#[derive(Default)]
struct Registry {
    sessions: Mutex<HashMap<String, (PublicSession, Instant)>>,
    active_connections: AtomicUsize,
}

fn main() {
    let bind = std::env::args()
        .skip(1)
        .collect::<Vec<_>>()
        .windows(2)
        .find(|pair| pair[0] == "--bind")
        .map(|pair| pair[1].clone())
        .unwrap_or_else(|| "127.0.0.1:7790".to_string());
    let listener = TcpListener::bind(&bind).unwrap_or_else(|e| {
        eprintln!("Не удалось открыть каталог сессий {}: {}", bind, e);
        std::process::exit(1);
    });
    listener.set_nonblocking(true).expect("nonblocking listener");
    let registry = Arc::new(Registry::default());
    println!("Каталог Worms 3D слушает {}", bind);

    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                if registry.active_connections.fetch_add(1, Ordering::Relaxed) >= MAX_CONNECTIONS {
                    registry.active_connections.fetch_sub(1, Ordering::Relaxed);
                    drop(stream);
                    continue;
                }
                let registry = Arc::clone(&registry);
                thread::spawn(move || {
                    handle(stream, Arc::clone(&registry));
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

fn handle(mut stream: TcpStream, registry: Arc<Registry>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(4)));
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
            return response(&mut stream, "413 Payload Too Large", "text/plain", b"too large");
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
    let mut first = header.lines().next().unwrap_or("").split_whitespace();
    let method = first.next().unwrap_or("");
    let path = first.next().unwrap_or("");
    let body = &request[header_end + 4..];

    match (method, path) {
        ("GET", "/health") => response(&mut stream, "200 OK", "text/plain", b"ok"),
        ("GET", "/api/sessions") => {
            let mut sessions = registry.sessions.lock().unwrap();
            sessions.retain(|_, (_, seen)| seen.elapsed() < SESSION_TTL);
            let mut list: Vec<PublicSession> = sessions.values().map(|(s, _)| s.clone()).collect();
            list.sort_by(|a, b| a.server_name.to_lowercase().cmp(&b.server_name.to_lowercase()));
            match serde_json::to_vec(&list) {
                Ok(json) => response(&mut stream, "200 OK", "application/json", &json),
                Err(_) => response(&mut stream, "500 Internal Server Error", "text/plain", b"serialization error"),
            }
        }
        ("POST", "/api/register") => {
            let content_len = body_len.unwrap_or(0);
            if content_len == 0 || body.len() < content_len {
                return response(&mut stream, "400 Bad Request", "text/plain", b"missing body");
            }
            let session: PublicSession = match serde_json::from_slice(&body[..content_len]) {
                Ok(s) => s,
                Err(_) => return response(&mut stream, "400 Bad Request", "text/plain", b"invalid json"),
            };
            if session.session_id.is_empty()
                || session.session_id.len() > 256
                || session.server_name.trim().is_empty()
                || session.server_name.len() > 96
                || session.address.len() > 256
                || !session.address.contains(':')
                || session.max_players < 2
                || session.max_players > 10
                || session.players_online > session.max_players as usize
            {
                return response(&mut stream, "400 Bad Request", "text/plain", b"invalid session fields");
            }
            let mut sessions = registry.sessions.lock().unwrap();
            sessions.retain(|_, (_, seen)| seen.elapsed() < SESSION_TTL);
            if !sessions.contains_key(&session.session_id) && sessions.len() >= MAX_SESSIONS {
                return response(&mut stream, "429 Too Many Requests", "text/plain", b"session limit reached");
            }
            sessions.insert(session.session_id.clone(), (session, Instant::now()));
            response(&mut stream, "204 No Content", "text/plain", b"");
        }
        ("OPTIONS", _) => response(&mut stream, "204 No Content", "text/plain", b""),
        _ => response(&mut stream, "404 Not Found", "text/plain", b"not found"),
    }
}

fn response(stream: &mut TcpStream, status: &str, content_type: &str, body: &[u8]) {
    let header = format!(
        "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nAccess-Control-Allow-Headers: Content-Type\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        status,
        content_type,
        body.len()
    );
    let _ = stream.write_all(header.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}
