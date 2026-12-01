use bevy::prelude::*;
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::{mpsc, Mutex};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use worms3d_server::{spawn_server, ServerConfig, ServerHandle, ServerUiMode};
use worms3d_shared::cosmetics::{CosmeticLoadout, PlayerColor};
use worms3d_shared::protocol::*;

pub struct ActiveClientConn {
    pub server_addr: String,
    pub stream: TcpStream,
    pub reader: FrameReader,
    pub my_player_id: Option<u32>,
    pub ping_ms: u32,
    pub last_heartbeat_sent: Instant,
}

#[derive(Clone, Debug)]
pub struct ProbeResult {
    pub address: String,
    pub is_auto_local: bool,
    pub outcome: Result<(ServerPublicInfo, u32), String>,
}

#[derive(Resource, Default)]
pub struct GameNetResource {
    pub hosted_server: Option<ServerHandle>,
    pub conn: Option<ActiveClientConn>,
    pub lobby: LobbySnapshot,
    pub last_error: Option<String>,
    pub last_notice: Option<String>,

    probe_channel: Option<Mutex<(mpsc::Sender<ProbeResult>, mpsc::Receiver<ProbeResult>)>>,
    pub latest_probe: Option<ProbeResult>,
    pub probing_in_progress: bool,
    pub directory_sessions: Vec<PublicSession>,
    pub directory_error: Option<String>,
    pub directory_loading: bool,
    directory_result: Option<Arc<StdMutex<Option<Result<Vec<PublicSession>, String>>>>>,
    pub remote_create_loading: bool,
    remote_create_result: Option<Arc<StdMutex<Option<Result<PublicSession, String>>>>>,

    pub auto_local_server: Option<(String, ServerPublicInfo, u32)>,
    last_auto_probe: Option<Instant>,
}

impl GameNetResource {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            probe_channel: Some(Mutex::new((tx, rx))),
            directory_sessions: Vec::new(),
            directory_error: None,
            directory_loading: false,
            directory_result: Some(Arc::new(StdMutex::new(None))),
            remote_create_loading: false,
            remote_create_result: Some(Arc::new(StdMutex::new(None))),
            ..Default::default()
        }
    }

    pub fn request_directory_sessions(&mut self, directory_url: &str) {
        if self.directory_loading {
            return;
        }
        let Some(shared) = self.directory_result.as_ref().cloned() else {
            return;
        };
        let url = format!(
            "{}/api/sessions",
            directory_url.trim().trim_end_matches('/')
        );
        self.directory_loading = true;
        self.directory_error = None;
        std::thread::spawn(move || {
            let agent = ureq::AgentBuilder::new()
                .timeout_connect(Duration::from_secs(4))
                .timeout_read(Duration::from_secs(6))
                .build();
            let result = agent
                .get(&url)
                .call()
                .map_err(|e| format!("Не удалось загрузить список сессий: {}", e))
                .and_then(|r| {
                    r.into_json::<Vec<PublicSession>>()
                        .map_err(|e| e.to_string())
                });
            if let Ok(mut slot) = shared.lock() {
                *slot = Some(result);
            }
        });
    }

    pub fn poll_directory_sessions(&mut self) {
        let result = self
            .directory_result
            .as_ref()
            .and_then(|r| r.lock().ok()?.take());
        if let Some(result) = result {
            self.directory_loading = false;
            match result {
                Ok(mut sessions) => {
                    sessions.retain(|session| session.players_online > 0);
                    self.directory_sessions = sessions;
                    self.directory_error = None;
                }
                Err(error) => self.directory_error = Some(error),
            }
        }
    }

    pub fn request_remote_session(&mut self, directory_url: &str, server_name: &str) {
        if self.remote_create_loading {
            return;
        }
        let Some(shared) = self.remote_create_result.as_ref().cloned() else {
            return;
        };
        let url = format!("{}/api/create", directory_url.trim().trim_end_matches('/'));
        let name = server_name.trim().chars().take(40).collect::<String>();
        self.remote_create_loading = true;
        std::thread::spawn(move || {
            let agent = ureq::AgentBuilder::new()
                .timeout_connect(Duration::from_secs(5))
                .timeout_read(Duration::from_secs(10))
                .build();
            let result = match agent
                .post(&url)
                .send_json(serde_json::json!({"server_name": name}))
            {
                Ok(response) => response
                    .into_json::<PublicSession>()
                    .map_err(|e| e.to_string()),
                Err(ureq::Error::Status(_, response)) => {
                    let message = response.into_string().unwrap_or_default();
                    let parsed = serde_json::from_str::<serde_json::Value>(&message)
                        .ok()
                        .and_then(|value| value.get("error")?.as_str().map(str::to_owned));
                    Err(parsed.unwrap_or_else(|| "Не удалось создать VPS-сессию".to_string()))
                }
                Err(error) => Err(format!("Не удалось связаться с каталогом: {}", error)),
            };
            if let Ok(mut slot) = shared.lock() {
                *slot = Some(result);
            }
        });
    }

    pub fn poll_remote_session(&mut self) -> Option<Result<PublicSession, String>> {
        let result = self
            .remote_create_result
            .as_ref()
            .and_then(|slot| slot.lock().ok()?.take());
        if result.is_some() {
            self.remote_create_loading = false;
        }
        result
    }

    pub fn now_ms() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    }

    pub fn is_connected(&self) -> bool {
        self.conn.is_some()
    }

    pub fn my_player_id(&self) -> Option<u32> {
        self.conn.as_ref().and_then(|c| c.my_player_id)
    }

    pub fn am_i_host(&self) -> bool {
        let Some(my_id) = self.my_player_id() else {
            return false;
        };
        self.lobby
            .players
            .iter()
            .any(|p| p.id == my_id && p.is_host)
    }

    pub fn hosted_web_url(&self) -> Option<String> {
        self.hosted_server
            .as_ref()
            .and_then(|h| h.web_port)
            .map(|wp| format!("http://127.0.0.1:{}", wp))
    }

    /// Запускает встроенный сервер ИЛИ умно подключается к уже запущенному локальному `worms3d-server`,
    /// исключая конфликт `Address already in use (os error 48)`!
    #[allow(clippy::too_many_arguments)]
    pub fn host_and_connect(
        &mut self,
        game_port: u16,
        web_port: Option<u16>,
        settings: MatchSettings,
        nickname: String,
        color: PlayerColor,
        cosmetics: CosmeticLoadout,
        directory_url: Option<String>,
        public_addr: Option<String>,
        ephemeral_local_only: bool,
        reuse_existing_local: bool,
    ) -> Result<(), String> {
        self.disconnect();

        if !ephemeral_local_only && reuse_existing_local && game_port > 0 {
            let local_check = format!("127.0.0.1:{}", game_port);
            if let Ok((info, _rtt)) = probe_with_timeout(&local_check, 220) {
                self.connect_to_server(&local_check, nickname, color, cosmetics)?;
                self.last_notice = Some(format!(
                    "Обнаружен ваш активный сервер «{}» на {} — выполнено подключение в его лобби!",
                    info.server_name, local_check
                ));
                return Ok(());
            }
        }

        let game_bind = if ephemeral_local_only {
            "127.0.0.1:0".to_string()
        } else {
            format!("0.0.0.0:{}", game_port)
        };
        let (ui_mode, web_bind) = if let Some(wp) = web_port {
            (ServerUiMode::Web, format!("0.0.0.0:{}", wp))
        } else {
            (ServerUiMode::Terminal, "127.0.0.1:0".to_string())
        };

        let cfg = ServerConfig {
            game_bind,
            web_bind,
            ui_mode,
            admin_token: None,
            initial_settings: settings,
            quiet_stdout: false,
            allow_port_fallback: true,
            directory_url,
            public_addr,
        };

        let handle = spawn_server(cfg)?;
        let actual_port = handle.game_port;
        let connect_addr = format!("127.0.0.1:{}", actual_port);
        if !ephemeral_local_only && game_port > 0 && actual_port != game_port {
            self.last_notice = Some(format!(
                "Порт {} был занят — сервер автоматически открыт на свободном порту {}!",
                game_port, actual_port
            ));
        }
        self.hosted_server = Some(handle);

        self.connect_to_server(&connect_addr, nickname, color, cosmetics)
    }

    /// Подключается к любому серверу по `IP:PORT` (Localhost, Radmin VPN `26.x.x.x:7777`, Выделенный VPS)
    pub fn connect_to_server(
        &mut self,
        raw_addr: &str,
        nickname: String,
        preferred_color: PlayerColor,
        cosmetics: CosmeticLoadout,
    ) -> Result<(), String> {
        self.conn = None;
        self.last_error = None;

        let addr_with_port = normalize_addr(raw_addr);
        let sock_addr: SocketAddr = addr_with_port
            .to_socket_addrs()
            .map_err(|e| format!("Некорректный адрес «{}»: {}", addr_with_port, e))?
            .next()
            .ok_or_else(|| format!("Не удалось разрешить адрес «{}»", addr_with_port))?;

        let mut stream = TcpStream::connect_timeout(&sock_addr, Duration::from_millis(2200))
            .map_err(|e| {
                format!(
                    "Не удалось подключиться к {} ({}). Проверьте DNS-имя, доступность TCP-порта 7777 и firewall VPS (включая Security Group провайдера).",
                    addr_with_port, e
                )
            })?;

        let _ = stream.set_nodelay(true);
        send_packet(
            &mut stream,
            &ClientPacket::JoinLobby {
                protocol: PROTOCOL_VERSION,
                nickname,
                preferred_color,
                cosmetics,
            },
        )
        .map_err(|e| format!("Ошибка отправки пакета входа: {}", e))?;

        let _ = stream.set_nonblocking(true);

        self.conn = Some(ActiveClientConn {
            server_addr: addr_with_port,
            stream,
            reader: FrameReader::default(),
            my_player_id: None,
            ping_ms: 5,
            last_heartbeat_sent: Instant::now(),
        });
        Ok(())
    }

    pub fn send(&mut self, pkt: ClientPacket) {
        if let Some(c) = &mut self.conn {
            if send_packet(&mut c.stream, &pkt).is_err() {
                self.last_error = Some("Соединение с сервером потеряно.".to_string());
                self.conn = None;
            }
        }
    }

    pub fn disconnect(&mut self) {
        self.conn = None;
        if let Some(mut hs) = self.hosted_server.take() {
            hs.shutdown();
        }
        self.lobby = LobbySnapshot::default();
    }

    /// Асинхронно пингует выбранный сервер без зависания интерфейса
    pub fn start_probe(&mut self, raw_addr: &str) {
        let tx = self
            .probe_channel
            .as_ref()
            .and_then(|m| m.lock().ok().map(|g| g.0.clone()));
        let Some(tx) = tx else {
            return;
        };
        let addr_str = normalize_addr(raw_addr);
        self.probing_in_progress = true;
        std::thread::spawn(move || {
            let outcome = probe_with_timeout(&addr_str, 1600);
            let _ = tx.send(ProbeResult {
                address: addr_str,
                is_auto_local: false,
                outcome,
            });
        });
    }

    /// Тихое фоновое обнаружение локально запущенного `worms3d-server` на `127.0.0.1:7777`
    pub fn tick_auto_local_discovery(&mut self) {
        let due = self
            .last_auto_probe
            .map(|t| t.elapsed() >= Duration::from_millis(3200))
            .unwrap_or(true);
        if !due {
            return;
        }
        self.last_auto_probe = Some(Instant::now());
        let tx = self
            .probe_channel
            .as_ref()
            .and_then(|m| m.lock().ok().map(|g| g.0.clone()));
        let Some(tx) = tx else {
            return;
        };
        let addr_str = format!("127.0.0.1:{}", DEFAULT_GAME_PORT);
        std::thread::spawn(move || {
            let outcome = probe_with_timeout(&addr_str, 240);
            let _ = tx.send(ProbeResult {
                address: addr_str,
                is_auto_local: true,
                outcome,
            });
        });
    }

    pub fn poll_probe_results(&mut self) {
        let mut received = Vec::new();
        if let Some(m) = &self.probe_channel {
            if let Ok(guard) = m.lock() {
                while let Ok(res) = guard.1.try_recv() {
                    received.push(res);
                }
            }
        }
        for res in received {
            if res.is_auto_local {
                match res.outcome {
                    Ok((info, rtt)) => {
                        self.auto_local_server = Some((res.address, info, rtt));
                    }
                    Err(_) => {
                        self.auto_local_server = None;
                    }
                }
            } else {
                self.latest_probe = Some(res);
                self.probing_in_progress = false;
            }
        }
    }
}

pub fn normalize_addr(raw: &str) -> String {
    let trimmed = raw
        .trim()
        .trim_start_matches("http://")
        .trim_start_matches("https://")
        .trim_end_matches('/');
    if trimmed.contains(':') {
        trimmed.to_string()
    } else {
        format!("{}:{}", trimmed, DEFAULT_GAME_PORT)
    }
}

fn probe_with_timeout(addr_str: &str, timeout_ms: u64) -> Result<(ServerPublicInfo, u32), String> {
    let sock_addr = addr_str
        .to_socket_addrs()
        .map_err(|e| format!("Неверный адрес: {}", e))?
        .next()
        .ok_or_else(|| "Хост не найден".to_string())?;

    let dur = Duration::from_millis(timeout_ms);
    let t0 = Instant::now();
    let mut stream = TcpStream::connect_timeout(&sock_addr, dur)
        .map_err(|e| format!("Сервер недоступен ({})", e))?;
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(dur));

    let now_ms = GameNetResource::now_ms();
    send_packet(
        &mut stream,
        &ClientPacket::PingInfo {
            client_time_ms: now_ms,
        },
    )
    .map_err(|e| format!("Ошибка запроса: {}", e))?;

    let _ = stream.set_nonblocking(true);
    let mut reader = FrameReader::default();
    let deadline = Instant::now() + dur;
    while Instant::now() < deadline {
        match reader.poll_packets::<ServerPacket>(&mut stream) {
            Ok(pkts) => {
                for p in pkts {
                    if let ServerPacket::PongInfo(info) = p {
                        let rtt = t0.elapsed().as_millis().max(1) as u32;
                        return Ok((info, rtt));
                    }
                }
            }
            Err(e) => return Err(format!("Ошибка чтения: {}", e)),
        }
        std::thread::sleep(Duration::from_millis(8));
    }
    Err("Превышено время ожидания ответа от сервера".to_string())
}
