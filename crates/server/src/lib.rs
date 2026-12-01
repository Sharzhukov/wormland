pub mod cli;
pub mod web;

use rand::Rng;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use worms3d_shared::biomes::{BiomeKind, LiquidSetting};
use worms3d_shared::bot::BotBrain;
use worms3d_shared::cosmetics::{
    CosmeticLoadout, EyewearSkin, GraveSkin, HatSkin, OutfitSkin, WeaponSkin,
};
use worms3d_shared::protocol::*;
use worms3d_shared::sim::MatchSim;
use worms3d_shared::voxel::ArenaLayout;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ServerUiMode {
    Terminal,
    Web,
    Both,
}

impl ServerUiMode {
    pub fn from_slug(s: &str) -> Self {
        match s.trim().to_lowercase().as_str() {
            "terminal" | "cli" | "term" => Self::Terminal,
            "web" | "gui" | "http" | "site" => Self::Web,
            _ => Self::Both,
        }
    }

    pub fn has_terminal(self) -> bool {
        matches!(self, Self::Terminal | Self::Both)
    }

    pub fn has_web(self) -> bool {
        matches!(self, Self::Web | Self::Both)
    }
}

#[derive(Clone, Debug)]
pub struct ServerConfig {
    pub game_bind: String,
    pub web_bind: String,
    pub ui_mode: ServerUiMode,
    pub admin_token: Option<String>,
    pub initial_settings: MatchSettings,
    pub quiet_stdout: bool,
    pub allow_port_fallback: bool,
    pub directory_url: Option<String>,
    pub public_addr: Option<String>,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            game_bind: format!("0.0.0.0:{}", DEFAULT_GAME_PORT),
            web_bind: format!("0.0.0.0:{}", DEFAULT_WEB_PORT),
            ui_mode: ServerUiMode::Both,
            admin_token: None,
            initial_settings: MatchSettings::default(),
            quiet_stdout: false,
            allow_port_fallback: true,
            directory_url: None,
            public_addr: None,
        }
    }
}

/// Запрос администратора из терминала или веб-панели
pub struct AdminCommandReq {
    pub command: String,
    pub reply_tx: Option<mpsc::Sender<String>>,
}

/// Живой снимок состояния сервера для Веб-панели управления (`GET /api/state`)
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct WebDashboardState {
    #[serde(default)]
    pub had_human_host: bool,
    pub server_name: String,
    pub directory_url: Option<String>,
    pub game_port: u16,
    pub web_port: u16,
    pub uptime_secs: u64,
    pub phase: ServerPhase,
    pub endpoints: Vec<DetectedEndpoint>,
    pub settings: MatchSettings,
    pub players: Vec<WebPlayerRow>,
    pub banned_ips: Vec<String>,
    pub logs: Vec<String>,
    pub radar: Option<WebMatchRadar>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WebPlayerRow {
    pub id: u32,
    pub nickname: String,
    pub color_hex: String,
    pub color_name: String,
    pub team: u8,
    pub ready: bool,
    pub is_host: bool,
    pub is_bot: bool,
    pub ip: String,
    pub ping_ms: u32,
    pub kills: u32,
    pub wins: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WebMatchRadar {
    pub biome_name: String,
    pub liquid_name: String,
    pub liquid_y: f32,
    pub turn_number: u32,
    pub active_player_id: u32,
    pub phase_timer: f32,
    pub wind: [f32; 3],
    pub islands: Vec<[f32; 3]>,
    pub bridges: Vec<([f32; 3], [f32; 3])>,
    pub worms: Vec<WebRadarWorm>,
    pub crates: Vec<[f32; 3]>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WebRadarWorm {
    pub name: String,
    pub color_hex: String,
    pub pos: [f32; 3],
    pub hp: i32,
    pub alive: bool,
    pub is_active: bool,
}

pub struct ServerHandle {
    pub stop_flag: Arc<AtomicBool>,
    admin_tx: Mutex<mpsc::Sender<AdminCommandReq>>,
    pub dashboard_state: Arc<Mutex<WebDashboardState>>,
    pub game_port: u16,
    pub web_port: Option<u16>,
    join_handle: Option<JoinHandle<()>>,
}

impl ServerHandle {
    pub fn is_finished(&self) -> bool {
        self.join_handle
            .as_ref()
            .map_or(true, |handle| handle.is_finished())
    }

    pub fn clone_admin_tx(&self) -> Option<mpsc::Sender<AdminCommandReq>> {
        self.admin_tx.lock().ok().map(|g| g.clone())
    }

    pub fn execute_command(&self, cmd: impl Into<String>) -> Result<String, String> {
        let (tx, rx) = mpsc::channel();
        let sender = self
            .clone_admin_tx()
            .ok_or_else(|| "Сервер недоступен".to_string())?;
        sender
            .send(AdminCommandReq {
                command: cmd.into(),
                reply_tx: Some(tx),
            })
            .map_err(|_| "Сервер уже остановлен".to_string())?;
        rx.recv_timeout(Duration::from_secs(3))
            .map_err(|_| "Таймаут ответа ядра сервера".to_string())
    }

    pub fn shutdown(&mut self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        if let Some(jh) = self.join_handle.take() {
            let _ = jh.join();
        }
    }
}

impl Drop for ServerHandle {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::SeqCst);
    }
}

struct ConnectedClient {
    conn_id: u64,
    stream: TcpStream,
    peer_addr: SocketAddr,
    reader: FrameReader,
    player_id: Option<u32>,
    last_seen: Instant,
}

fn bind_with_fallback(addr: &str, allow_fallback: bool) -> Result<TcpListener, String> {
    match TcpListener::bind(addr) {
        Ok(l) => Ok(l),
        Err(first_err) => {
            if allow_fallback {
                if let Some((host, port_s)) = addr.rsplit_once(':') {
                    if let Ok(base_port) = port_s.parse::<u16>() {
                        if base_port > 0 {
                            for offset in 1..=20u16 {
                                let cand = format!("{}:{}", host, base_port.saturating_add(offset));
                                if let Ok(l) = TcpListener::bind(&cand) {
                                    return Ok(l);
                                }
                            }
                        }
                    }
                }
            }
            Err(format!(
                "Не удалось открыть TCP-порт {}: {}",
                addr, first_err
            ))
        }
    }
}

pub fn spawn_server(config: ServerConfig) -> Result<ServerHandle, String> {
    // Если сервер публикуется в каталоге, не меняем порт молча: это рассинхронизирует
    // адрес из объявления и реально открытый порт.
    let allow_fallback = config.allow_port_fallback && config.public_addr.is_none();
    let listener = bind_with_fallback(&config.game_bind, allow_fallback)?;
    listener
        .set_nonblocking(true)
        .map_err(|e| format!("Ошибка nonblocking режима сокета: {}", e))?;
    let game_port = listener
        .local_addr()
        .map(|a| a.port())
        .unwrap_or(DEFAULT_GAME_PORT);

    let stop_flag = Arc::new(AtomicBool::new(false));
    let (admin_tx, admin_rx) = mpsc::channel::<AdminCommandReq>();
    let dashboard_state = Arc::new(Mutex::new(WebDashboardState::default()));

    let web_port = if config.ui_mode.has_web() {
        match web::spawn_web_panel(
            &config.web_bind,
            config.allow_port_fallback,
            config.admin_token.clone(),
            stop_flag.clone(),
            admin_tx.clone(),
            dashboard_state.clone(),
        ) {
            Ok(p) => Some(p),
            Err(err) => {
                if !config.quiet_stdout {
                    eprintln!("⚠ Предупреждение веб-панели: {}", err);
                }
                None
            }
        }
    } else {
        None
    };

    let stop_clone = stop_flag.clone();
    let dash_clone = dashboard_state.clone();
    let cfg_clone = config.clone();

    let jh = thread::Builder::new()
        .name("worms3d-server-core".to_string())
        .spawn(move || {
            let mut core = ServerCore::new(
                listener,
                game_port,
                web_port.unwrap_or(0),
                cfg_clone,
                stop_clone,
                admin_rx,
                dash_clone,
            );
            core.run_loop();
        })
        .map_err(|e| format!("Ошибка запуска потока сервера: {}", e))?;

    if let (Some(directory_url), Some(public_addr)) =
        (config.directory_url.clone(), config.public_addr.clone())
    {
        let directory_state = dashboard_state.clone();
        let directory_stop = stop_flag.clone();
        thread::Builder::new()
            .name("worms3d-directory-heartbeat".to_string())
            .spawn(move || {
                while !directory_stop.load(Ordering::Relaxed) {
                    let state = directory_state.lock().ok().map(|s| s.clone());
                    if let Some(state) = state {
                        let session = PublicSession {
                            session_id: public_addr.clone(),
                            server_name: state.server_name,
                            address: public_addr.clone(),
                            phase: state.phase,
                            mode: state.settings.mode,
                            biome: state.settings.biome,
                            arena_layout: state.settings.arena_layout,
                            players_online: state.players.iter().filter(|p| !p.is_bot).count(),
                            max_players: state.settings.max_players,
                            protocol_version: PROTOCOL_VERSION,
                        };
                        let url = format!("{}/api/register", directory_url.trim_end_matches('/'));
                        let agent = ureq::AgentBuilder::new()
                            .timeout_connect(Duration::from_secs(4))
                            .timeout_read(Duration::from_secs(4))
                            .build();
                        if let Err(e) = agent.post(&url).send_json(session)
                        {
                            eprintln!("Не удалось обновить сессию в каталоге {}: {}", url, e);
                        }
                    }
                    for _ in 0..15 {
                        if directory_stop.load(Ordering::Relaxed) { break; }
                        thread::sleep(Duration::from_secs(1));
                    }
                }
            })
            .map_err(|e| format!("Ошибка запуска публикации сессии: {}", e))?;
    }

    Ok(ServerHandle {
        stop_flag,
        admin_tx: Mutex::new(admin_tx),
        dashboard_state,
        game_port,
        web_port,
        join_handle: Some(jh),
    })
}

struct ServerCore {
    listener: TcpListener,
    game_port: u16,
    web_port: u16,
    config: ServerConfig,
    stop_flag: Arc<AtomicBool>,
    admin_rx: mpsc::Receiver<AdminCommandReq>,
    dashboard_state: Arc<Mutex<WebDashboardState>>,

    started_at: Instant,
    endpoints: Vec<DetectedEndpoint>,
    next_conn_id: u64,
    next_player_id: u32,
    clients: Vec<ConnectedClient>,
    banned_ips: HashSet<String>,

    phase: ServerPhase,
    settings: MatchSettings,
    players: Vec<LobbyPlayer>,
    chat: Vec<ChatEntry>,
    logs: VecDeque<String>,

    sim: Option<MatchSim>,
    bot_brain: BotBrain,
    post_match_timer: f32,
}

impl ServerCore {
    fn new(
        listener: TcpListener,
        game_port: u16,
        web_port: u16,
        config: ServerConfig,
        stop_flag: Arc<AtomicBool>,
        admin_rx: mpsc::Receiver<AdminCommandReq>,
        dashboard_state: Arc<Mutex<WebDashboardState>>,
    ) -> Self {
        let endpoints = detect_network_endpoints();
        let mut settings = config.initial_settings.clone();
        settings.sanitize();
        let mut s = Self {
            listener,
            game_port,
            web_port,
            config,
            stop_flag,
            admin_rx,
            dashboard_state,
            started_at: Instant::now(),
            endpoints,
            next_conn_id: 1,
            next_player_id: 1,
            clients: Vec::new(),
            banned_ips: HashSet::new(),
            phase: ServerPhase::Lobby,
            settings,
            players: Vec::new(),
            chat: Vec::new(),
            logs: VecDeque::with_capacity(200),
            sim: None,
            bot_brain: BotBrain::default(),
            post_match_timer: 0.0,
        };
        s.log_event(format!(
            "Сервер «{}» запущен! Игровой порт TCP: {}",
            s.settings.server_name, s.game_port
        ));
        if s.web_port > 0 {
            s.log_event(format!(
                "Графическая Веб-панель управления активна: http://127.0.0.1:{}",
                s.web_port
            ));
        }
        s.sync_dashboard();
        s
    }

    fn log_event(&mut self, msg: impl Into<String>) {
        let m = msg.into();
        let secs = self.started_at.elapsed().as_secs();
        let line = format!("[{:02}:{:02}] {}", secs / 60, secs % 60, m);
        if !self.config.quiet_stdout {
            println!("{}", line);
        }
        if self.logs.len() >= 180 {
            self.logs.pop_front();
        }
        self.logs.push_back(line);
    }

    fn run_loop(&mut self) {
        let tick_dt = 1.0f32 / 30.0f32;
        let tick_dur = Duration::from_micros(33_333);
        let mut tick_counter = 0u64;

        while !self.stop_flag.load(Ordering::Relaxed) {
            let frame_start = Instant::now();
            tick_counter += 1;

            // 1. Новые TCP-подключения (Radmin VPN / LAN / Dedicated Internet / Localhost)
            self.accept_incoming();

            // 2. Чтение пакетов от всех подключенных клиентов
            self.poll_clients();

            // 3. Команды администратора из Терминала (CLI) и Веб-панели
            while let Ok(req) = self.admin_rx.try_recv() {
                let response = self.handle_admin_command(&req.command);
                if let Some(tx) = req.reply_tx {
                    let _ = tx.send(response);
                }
            }

            // 4. Авторитетный шаг 3D-симуляции боя + ИИ ботов
            if self.phase == ServerPhase::InMatch {
                if let Some(mut sim) = self.sim.take() {
                    self.bot_brain.step_if_bot_turn(&mut sim, tick_dt);
                    sim.step(tick_dt);

                    // Отправляем изменения 3D-рельефа мгновенно
                    if !sim.out_terrain_ops.is_empty() {
                        let ops = std::mem::take(&mut sim.out_terrain_ops);
                        self.broadcast_joined(&ServerPacket::TerrainOps(ops));
                    }

                    // Награды монетами W-Coins
                    if !sim.out_coin_grants.is_empty() {
                        let grants = std::mem::take(&mut sim.out_coin_grants);
                        for (pid, coins, reason) in grants {
                            self.send_to_player(
                                pid,
                                &ServerPacket::GrantCoins {
                                    amount: coins,
                                    reason,
                                },
                            );
                        }
                    }

                    // Мгновенные тактические подсказки по правилам оружия
                    if !sim.out_notices.is_empty() {
                        let notes = std::mem::take(&mut sim.out_notices);
                        for (pid, message, is_err) in notes {
                            let pkt = if is_err {
                                ServerPacket::ValidationError { message }
                            } else {
                                ServerPacket::ServerNotice { message }
                            };
                            self.send_to_player(pid, &pkt);
                        }
                    }

                    // Взрывы, всплывающий урон, киллфид, итог матча
                    let mut match_finished = false;
                    if !sim.out_fx.is_empty() {
                        let fx = std::mem::take(&mut sim.out_fx);
                        for ev in &fx {
                            if let MatchFxEvent::MatchEnded {
                                winner_title,
                                standings,
                                ..
                            } = ev
                            {
                                self.log_event(format!("Матч окончен: {}", winner_title));
                                for row in standings {
                                    if let Some(lp) =
                                        self.players.iter_mut().find(|p| p.id == row.player_id)
                                    {
                                        lp.kills_total += row.kills;
                                        if row.is_winner {
                                            lp.wins += 1;
                                        }
                                    }
                                }
                                match_finished = true;
                            }
                        }
                        self.broadcast_joined(&ServerPacket::FxBatch(fx));
                    }

                    // Снимок мира отправляем 20 раз в секунду (каждые 3/2 тика -> на 2 из 3 тиков)
                    if tick_counter % 2 == 0 || match_finished {
                        let snap = sim.build_world_snapshot();
                        self.broadcast_joined(&ServerPacket::WorldState(snap));
                    }

                    self.sim = Some(sim);
                    if match_finished {
                        self.phase = ServerPhase::PostMatch;
                        self.post_match_timer = 14.0;
                        self.broadcast_lobby();
                    }
                }
            } else if self.phase == ServerPhase::PostMatch {
                self.post_match_timer -= tick_dt;
                if self.post_match_timer <= 0.0 {
                    self.return_to_lobby("Автовозврат в лобби для подготовки нового боя.");
                }
            }

            // 5. Обновляем состояние для Веб-панели 4 раза в секунду
            if tick_counter % 8 == 0 {
                self.sync_dashboard();
            }

            let elapsed = frame_start.elapsed();
            if elapsed < tick_dur {
                thread::sleep(tick_dur - elapsed);
            }
        }

        self.broadcast_joined(&ServerPacket::Kicked {
            reason: "Сервер завершил работу.".to_string(),
        });
    }

    fn accept_incoming(&mut self) {
        while let Ok((stream, addr)) = self.listener.accept() {
            let ip_str = addr.ip().to_string();
            if self.banned_ips.contains(&ip_str) {
                let mut s = stream;
                let _ = send_packet(
                    &mut s,
                    &ServerPacket::JoinRejected {
                        reason: "Ваш IP заблокирован администратором сервера.".to_string(),
                    },
                );
                continue;
            }
            let _ = stream.set_nodelay(true);
            let _ = stream.set_nonblocking(true);
            let cid = self.next_conn_id;
            self.next_conn_id += 1;
            self.clients.push(ConnectedClient {
                conn_id: cid,
                stream,
                peer_addr: addr,
                reader: FrameReader::default(),
                player_id: None,
                last_seen: Instant::now(),
            });
        }
    }

    fn poll_clients(&mut self) {
        let mut disconnected_conns = Vec::new();
        let mut incoming_packets: Vec<(u64, SocketAddr, Option<u32>, ClientPacket)> = Vec::new();

        for c in &mut self.clients {
            match c.reader.poll_packets::<ClientPacket>(&mut c.stream) {
                Ok(pkts) => {
                    if !pkts.is_empty() {
                        c.last_seen = Instant::now();
                    }
                    for p in pkts {
                        incoming_packets.push((c.conn_id, c.peer_addr, c.player_id, p));
                    }
                }
                Err(_) => {
                    disconnected_conns.push(c.conn_id);
                }
            }
        }

        for (conn_id, peer_addr, maybe_pid, pkt) in incoming_packets {
            self.process_client_packet(conn_id, peer_addr, maybe_pid, pkt);
        }

        for dead_cid in disconnected_conns {
            self.remove_connection(dead_cid, None);
        }
    }

    fn process_client_packet(
        &mut self,
        conn_id: u64,
        peer_addr: SocketAddr,
        maybe_pid: Option<u32>,
        pkt: ClientPacket,
    ) {
        match pkt {
            ClientPacket::PingInfo { client_time_ms } => {
                let info = ServerPublicInfo {
                    server_name: self.settings.server_name.clone(),
                    phase: self.phase,
                    mode: self.settings.mode,
                    biome: self.settings.biome,
                    players_online: self.players.len(),
                    max_players: self.settings.max_players,
                    client_time_ms,
                };
                self.send_to_conn(conn_id, &ServerPacket::PongInfo(info));
            }
            ClientPacket::Heartbeat { client_time_ms } => {
                self.send_to_conn(conn_id, &ServerPacket::HeartbeatAck { client_time_ms });
            }
            ClientPacket::JoinLobby {
                protocol,
                nickname,
                preferred_color,
                cosmetics,
            } => {
                if protocol != PROTOCOL_VERSION {
                    self.send_to_conn(
                        conn_id,
                        &ServerPacket::JoinRejected {
                            reason: format!(
                                "Несовпадение версии протокола (клиент {}, сервер {})",
                                protocol, PROTOCOL_VERSION
                            ),
                        },
                    );
                    return;
                }
                if maybe_pid.is_some() {
                    return;
                }

                // Если все 10 мест заняты, но среди них есть бот — уступаем слот живому игроку!
                if self.players.len() >= self.settings.max_players as usize {
                    if self.phase == ServerPhase::Lobby {
                        if let Some(bot_pos) = self.players.iter().rposition(|p| p.is_bot) {
                            let removed = self.players.remove(bot_pos);
                            self.log_event(format!(
                                "Бот {} освободил слот для подключения живого игрока.",
                                removed.nickname
                            ));
                        }
                    }
                    if self.players.len() >= self.settings.max_players as usize {
                        self.send_to_conn(
                            conn_id,
                            &ServerPacket::JoinRejected {
                                reason: format!(
                                    "Сервер заполнен ({}/{} игроков)!",
                                    self.players.len(),
                                    self.settings.max_players
                                ),
                            },
                        );
                        return;
                    }
                }

                // Проверка уникальности никнейма (защита от дубликатов!)
                let clean_nick = match validate_nickname(&nickname, &self.players, None) {
                    Ok(n) => n,
                    Err(err_msg) => {
                        self.send_to_conn(conn_id, &ServerPacket::JoinRejected { reason: err_msg });
                        return;
                    }
                };

                // Проверка цвета на дубликат: если желаемый цвет занят — выдаём свободный и уведомляем!
                let (assigned_color, color_notice) =
                    match validate_color(preferred_color, &self.players, None) {
                        Ok(c) => (c, None),
                        Err(_) => {
                            let free = first_free_color(&self.players);
                            (
                                free,
                                Some(format!(
                                    "Цвет «{}» уже занят — вам автоматически назначен «{}».",
                                    preferred_color.name_ru(),
                                    free.name_ru()
                                )),
                            )
                        }
                    };

                let pid = self.next_player_id;
                self.next_player_id += 1;
                let has_human_host = self.players.iter().any(|p| p.is_host && !p.is_bot);
                let default_team = (self.players.len() as u8) % self.settings.team_count.max(2);

                let new_player = LobbyPlayer {
                    id: pid,
                    nickname: clean_nick.clone(),
                    color: assigned_color,
                    team: default_team,
                    ready: false,
                    is_host: !has_human_host,
                    is_bot: false,
                    bot_difficulty: BotDifficulty::Normal,
                    cosmetics,
                    ping_ms: 8,
                    wins: 0,
                    kills_total: 0,
                };
                self.players.push(new_player);

                if let Some(c) = self.clients.iter_mut().find(|c| c.conn_id == conn_id) {
                    c.player_id = Some(pid);
                }

                self.log_event(format!(
                    "Игрок «{}» [{}] подключился с {}",
                    clean_nick,
                    assigned_color.name_ru(),
                    peer_addr
                ));
                self.push_system_chat(format!("[+] {} присоединился к серверу!", clean_nick));

                let lobby = self.build_lobby_snapshot();
                self.send_to_conn(
                    conn_id,
                    &ServerPacket::JoinAccepted {
                        your_player_id: pid,
                        assigned_color,
                        notice: color_notice,
                        lobby,
                    },
                );
                self.broadcast_lobby();

                // Если матч уже идёт — отправляем подключившемуся игроку карту и текущее состояние боя (режим зрителя!)
                if self.phase == ServerPhase::InMatch {
                    let spectator_pkts = self.sim.as_ref().map(|sim| {
                        (
                            ServerPacket::MatchStarted(sim.build_init_payload()),
                            ServerPacket::WorldState(sim.build_world_snapshot()),
                        )
                    });
                    if let Some((init_pkt, snap_pkt)) = spectator_pkts {
                        self.send_to_conn(conn_id, &init_pkt);
                        self.send_to_conn(conn_id, &snap_pkt);
                        self.send_to_conn(
                            conn_id,
                            &ServerPacket::ServerNotice {
                                message: "Матч уже идёт — вы подключились в режиме 3D-наблюдателя до следующего раунда!".to_string(),
                            },
                        );
                    }
                }
            }
            ClientPacket::UpdateProfile {
                nickname,
                color,
                team,
                cosmetics,
            } => {
                let Some(pid) = maybe_pid else { return };
                let clean_nick = match validate_nickname(&nickname, &self.players, Some(pid)) {
                    Ok(n) => n,
                    Err(e) => {
                        self.send_to_conn(conn_id, &ServerPacket::ValidationError { message: e });
                        return;
                    }
                };
                let valid_col = match validate_color(color, &self.players, Some(pid)) {
                    Ok(c) => c,
                    Err(e) => {
                        self.send_to_conn(conn_id, &ServerPacket::ValidationError { message: e });
                        return;
                    }
                };
                if let Some(p) = self.players.iter_mut().find(|p| p.id == pid) {
                    p.nickname = clean_nick;
                    p.color = valid_col;
                    p.team = team % self.settings.team_count.clamp(2, 5);
                    p.cosmetics = cosmetics;
                }
                self.broadcast_lobby();
            }
            ClientPacket::SetReady { ready } => {
                let Some(pid) = maybe_pid else { return };
                if let Some(p) = self.players.iter_mut().find(|p| p.id == pid) {
                    p.ready = ready;
                }
                self.broadcast_lobby();
            }
            ClientPacket::SendChat { text } => {
                let Some(pid) = maybe_pid else { return };
                let clean: String = text.trim().chars().take(180).collect();
                if clean.is_empty() {
                    return;
                }
                if let Some(p) = self.players.iter().find(|p| p.id == pid).cloned() {
                    self.log_event(format!("[ЧАТ] {}: {}", p.nickname, clean));
                    let entry = ChatEntry {
                        sender: p.nickname,
                        color_rgb: p.color.rgb(),
                        text: clean,
                        is_system: false,
                    };
                    self.push_chat_entry(entry);
                }
            }
            ClientPacket::UpdateSettings { mut settings } => {
                let Some(pid) = maybe_pid else { return };
                if !self.is_player_host(pid) {
                    self.send_to_conn(
                        conn_id,
                        &ServerPacket::ValidationError {
                            message: "Только создатель лобби (Host) или администратор сервера может менять правила матча.".to_string(),
                        },
                    );
                    return;
                }
                settings.sanitize();
                self.settings = settings;
                for p in &mut self.players {
                    p.team %= self.settings.team_count;
                }
                self.broadcast_lobby();
            }
            ClientPacket::AddBot { difficulty } => {
                let Some(pid) = maybe_pid else { return };
                if !self.is_player_host(pid) {
                    return;
                }
                if let Err(e) = self.add_bot_internal(difficulty) {
                    self.send_to_conn(conn_id, &ServerPacket::ValidationError { message: e });
                }
            }
            ClientPacket::RemoveBot => {
                let Some(pid) = maybe_pid else { return };
                if !self.is_player_host(pid) {
                    return;
                }
                let _ = self.remove_bot_internal();
            }
            ClientPacket::StartMatchRequest => {
                let Some(pid) = maybe_pid else { return };
                if !self.is_player_host(pid) {
                    self.send_to_conn(
                        conn_id,
                        &ServerPacket::ValidationError {
                            message: "Запустить бой может только хост лобби или консоль сервера.".to_string(),
                        },
                    );
                    return;
                }
                if let Err(message) = self.start_readiness_check() {
                    self.send_to_conn(
                        conn_id,
                        &ServerPacket::ValidationError { message },
                    );
                    return;
                }
                if let Err(e) = self.start_match_internal() {
                    self.send_to_conn(conn_id, &ServerPacket::ValidationError { message: e });
                }
            }
            ClientPacket::ReturnToLobbyRequest => {
                let Some(pid) = maybe_pid else { return };
                if self.is_player_host(pid) {
                    self.return_to_lobby("Хост завершил матч и вернул игроков в лобби.");
                }
            }
            ClientPacket::ControlInput(inp) => {
                let Some(pid) = maybe_pid else { return };
                if let Some(sim) = &mut self.sim {
                    sim.apply_player_input(pid, inp);
                }
            }
            ClientPacket::FireWeapon {
                weapon,
                power,
                fuse_secs,
                origin,
                aim_dir,
                target_point,
                girder_yaw,
            } => {
                let Some(pid) = maybe_pid else { return };
                if let Some(sim) = &mut self.sim {
                    sim.fire_weapon(
                        pid,
                        weapon,
                        power,
                        fuse_secs,
                        origin,
                        aim_dir,
                        target_point,
                        girder_yaw,
                    );
                }
            }
        }
    }

    fn is_player_host(&self, pid: u32) -> bool {
        self.players
            .iter()
            .any(|p| p.id == pid && p.is_host)
    }

    fn remove_connection(&mut self, conn_id: u64, kick_reason: Option<String>) {
        let Some(pos) = self.clients.iter().position(|c| c.conn_id == conn_id) else {
            return;
        };
        let mut removed_conn = self.clients.remove(pos);
        if let Some(reason) = &kick_reason {
            let _ = send_packet(
                &mut removed_conn.stream,
                &ServerPacket::Kicked {
                    reason: reason.clone(),
                },
            );
        }

        if let Some(pid) = removed_conn.player_id {
            if let Some(p_idx) = self.players.iter().position(|p| p.id == pid) {
                let p = self.players.remove(p_idx);
                self.log_event(format!("Игрок «{}» покинул сервер.", p.nickname));
                self.push_system_chat(format!("[-] {} вышел с сервера.", p.nickname));

                // Передаём корону Хоста следующему живому игроку
                if p.is_host {
                    if let Some(next_human) = self.players.iter_mut().find(|pl| !pl.is_bot) {
                        next_human.is_host = true;
                        let new_host_name = next_human.nickname.clone();
                        self.push_system_chat(format!(
                            "[Хост] {} назначен новым ведущим лобби!",
                            new_host_name
                        ));
                    }
                }

                // Если игрок вышел во время боя — его червячки выбывают
                if let Some(sim) = &mut self.sim {
                    for w in &mut sim.worms {
                        if w.owner_id == pid {
                            w.alive = false;
                            w.hp = 0;
                        }
                    }
                }

                self.broadcast_lobby();
            }
        }
    }

    fn add_bot_internal(&mut self, difficulty: BotDifficulty) -> Result<String, String> {
        if self.players.len() >= self.settings.max_players as usize || self.players.len() >= 10 {
            return Err(format!(
                "Достигнут максимум слотов ({}/{})!",
                self.players.len(),
                self.settings.max_players
            ));
        }

        let bot_names = [
            "Бот-Базука",
            "Капитан Крюк",
            "Профессор Бум",
            "Генерал Торф",
            "Барон Гранат",
            "Кибер-Червь",
            "Сержант Лава",
            "Майор Вихрь",
            "Ниндзя-Шнур",
            "Лорд Динамит",
        ];
        let mut chosen_name = "Бот-Стрелок".to_string();
        for cand in bot_names {
            if validate_nickname(cand, &self.players, None).is_ok() {
                chosen_name = cand.to_string();
                break;
            }
        }
        let color = first_free_color(&self.players);
        let pid = self.next_player_id;
        self.next_player_id += 1;

        let idx = pid as usize;
        let cosmetics = CosmeticLoadout {
            hat: HatSkin::ALL[(idx + 1) % HatSkin::ALL.len()],
            eyewear: EyewearSkin::ALL[idx % EyewearSkin::ALL.len()],
            outfit: OutfitSkin::ALL[idx % OutfitSkin::ALL.len()],
            weapon_skin: WeaponSkin::ALL[idx % WeaponSkin::ALL.len()],
            grave: GraveSkin::ALL[idx % GraveSkin::ALL.len()],
        };
        let team = (self.players.len() as u8) % self.settings.team_count.max(2);

        self.players.push(LobbyPlayer {
            id: pid,
            nickname: chosen_name.clone(),
            color,
            team,
            ready: true,
            is_host: false,
            is_bot: true,
            bot_difficulty: difficulty,
            cosmetics,
            ping_ms: 1,
            wins: 0,
            kills_total: 0,
        });
        let msg = format!(
            "[Бот] Добавлен ИИ-бот «{}» [{} | {}]",
            chosen_name,
            difficulty.name_ru(),
            color.name_ru()
        );
        self.log_event(&msg);
        self.broadcast_lobby();
        Ok(msg)
    }

    fn remove_bot_internal(&mut self) -> Result<String, String> {
        if let Some(pos) = self.players.iter().rposition(|p| p.is_bot) {
            let b = self.players.remove(pos);
            let msg = format!("[Бот] Бот «{}» удалён из лобби.", b.nickname);
            self.log_event(&msg);
            self.broadcast_lobby();
            Ok(msg)
        } else {
            Err("В лобби нет ИИ-ботов.".to_string())
        }
    }

    fn start_match_internal(&mut self) -> Result<String, String> {
        // Если в лобби 1 игрок тестирует игру в одиночку — автоматически добавим 1 бота-соперника!
        if self.players.len() == 1 {
            let _ = self.add_bot_internal(BotDifficulty::Normal);
        }
        if self.players.len() < 2 {
            return Err(
                "Для начала боя требуется минимум 2 участника (игроки или боты)!".to_string(),
            );
        }

        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(20261128)
            ^ rand::thread_rng().gen::<u64>();

        let sim = MatchSim::new(self.settings.clone(), self.players.clone(), seed);
        let init_payload = sim.build_init_payload();
        let snap = sim.build_world_snapshot();
        let biome_name = sim.biome.name_ru();
        let liq_name = sim.liquid.name_ru();
        let n_players = sim.players.len();

        self.phase = ServerPhase::InMatch;
        self.bot_brain = BotBrain::default();
        self.sim = Some(sim);

        self.broadcast_lobby();
        self.broadcast_joined(&ServerPacket::MatchStarted(init_payload));
        self.broadcast_joined(&ServerPacket::WorldState(snap));

        let info = format!(
            "[Старт] Матч запущен! Участников: {} | Режим: {} | Карта: {} | Внизу: {}",
            n_players,
            self.settings.mode.name_ru(),
            biome_name,
            liq_name
        );
        self.log_event(&info);
        Ok(info)
    }

    fn start_readiness_check(&self) -> Result<(), String> {
        let not_ready: Vec<&str> = self
            .players
            .iter()
            .filter(|p| !p.is_bot && !p.ready)
            .map(|p| p.nickname.as_str())
            .collect();
        if not_ready.is_empty() {
            Ok(())
        } else {
            Err(format!(
                "Матч пока нельзя запустить: не подтвердили готовность — {}.",
                not_ready.join(", ")
            ))
        }
    }

    fn return_to_lobby(&mut self, reason: &str) {
        self.sim = None;
        self.phase = ServerPhase::Lobby;
        self.log_event(reason);
        self.push_system_chat(format!("[Лобби] {}", reason));
        self.broadcast_lobby();
    }

    fn handle_admin_command(&mut self, raw_line: &str) -> String {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            return String::new();
        }
        let mut parts = trimmed.splitn(2, char::is_whitespace);
        let cmd = parts.next().unwrap_or("").to_lowercase();
        let rest = parts.next().unwrap_or("").trim();

        match cmd.as_str() {
            "help" | "?" | "помощь" => {
                [
                    "=== КОМАНДЫ СЕРВЕРА WORMS 3D: ARCHIPELAGO WARS ===",
                    "  status / статус           — сводка состояния сервера, карты и игроков",
                    "  ips / сеть                — список всех IP (Localhost, LAN, Radmin VPN, VPS)",
                    "  players / игроки          — таблица подключённых игроков и ботов",
                    "  say <текст>               — отправить объявление [СЕРВЕР] всем игрокам",
                    "  add_bot [easy|normal|pro] — добавить ИИ-бота в слот (до 10 игроков)",
                    "  remove_bot / clear_bots   — убрать одного или всех ботов",
                    "  start / старт             — запустить 3D-матч прямо сейчас",
                    "  stop / lobby              — завершить текущий бой и вернуть всех в лобби",
                    "  next                      — принудительно передать ход следующему червячку",
                    "  mode <ffa|teams|royale|koth|artillery|mayhem> — сменить режим игры",
                    "  teams <2..5>              — задать число команд",
                    "  biome <tropical|newyear|halloween|volcano|desert|arctic|cyber|random>",
                    "  bridges <on|off>          — включить/выключить 3D-мосты между островами",
                    "  liquid <auto|water|lava|snow|sand|acid|plasma> — тип жидкости внизу",
                    "  rise <off|slow|normal|fast|apocalypse>         — подъём уровня жидкости",
                    "  rise_mode <turn|continuous>                    — пошаговый или плавный подъём",
                    "  rise_start <ход>          — с какого хода жидкость начинает расти",
                    "  worms <1..4> / hp <50..250> / turntime <15..90> / maxplayers <2..10>",
                    "  walk <off|5..40>          — лимит ходьбы за один ход в метрах!",
                    "  warmup <0..5>             — раундов разогрева до открытия супероружия",
                    "  coins <ник|all> <сумма>   — выдать монеты W-Coins игроку для магазина!",
                    "  kick <id|ник> [причина]   — кикнуть игрока",
                    "  ban <id|ник|ip> / unban <ip> / bans — управление банами по IP",
                    "  name <название>           — переименовать сервер",
                    "  quit / shutdown           — корректно остановить сервер",
                ]
                .join("\n")
            }
            "status" | "статус" => {
                let up = self.started_at.elapsed().as_secs();
                let mut out = format!(
                    "Сервер: «{}» | Статус: {} | Аптайм: {}м {}с\nИгровой TCP порт: {} | Веб-панель: {}\nИгроков в лобби/бою: {}/{} | Режим: {} | Карта: {}\nЖидкость: {} (подъём: {}, старт с хода {}, скорость {:.2})",
                    self.settings.server_name,
                    self.phase.name_ru(),
                    up / 60,
                    up % 60,
                    self.game_port,
                    if self.web_port > 0 {
                        format!("http://127.0.0.1:{}", self.web_port)
                    } else {
                        "отключена".to_string()
                    },
                    self.players.len(),
                    self.settings.max_players,
                    self.settings.mode.name_ru(),
                    if self.settings.random_biome {
                        "Случайный биом"
                    } else {
                        self.settings.biome.name_ru()
                    },
                    self.settings.liquid_setting.name_ru(),
                    if self.settings.liquid_rise_enabled { "ВКЛ" } else { "ВЫКЛ" },
                    self.settings.liquid_start_turn,
                    self.settings.liquid_rise_speed,
                );
                if let Some(sim) = &self.sim {
                    let alive_w = sim.worms.iter().filter(|w| w.alive).count();
                    out.push_str(&format!(
                        "\n[БОЙ] Ход #{} | Живых червячков: {} | Уровень жидкости: {:.2} м",
                        sim.turn_number, alive_w, sim.liquid_y
                    ));
                }
                out
            }
            "ips" | "сеть" => {
                self.endpoints = detect_network_endpoints();
                let mut lines = vec!["Доступные адреса для подключения друзей:".to_string()];
                for ep in &self.endpoints {
                    let web_hint = if self.web_port > 0 {
                        format!(" | Веб-панель: http://{}:{}", ep.ip, self.web_port)
                    } else {
                        String::new()
                    };
                    lines.push(format!(
                        "  • {:<32} -> {}:{} {}",
                        ep.label, ep.ip, self.game_port, web_hint
                    ));
                }
                lines.join("\n")
            }
            "players" | "игроки" => {
                if self.players.is_empty() {
                    return "На сервере сейчас нет игроков.".to_string();
                }
                let mut lines = vec![
                    "ID | Никнейм            | Цвет           | Ком | Тип    | Адрес".to_string(),
                    "---+--------------------+----------------+-----+--------+-------------------"
                        .to_string(),
                ];
                for p in &self.players {
                    let ip = self
                        .clients
                        .iter()
                        .find(|c| c.player_id == Some(p.id))
                        .map(|c| c.peer_addr.to_string())
                        .unwrap_or_else(|| "AI-Bot".to_string());
                    lines.push(format!(
                        "{:>2} | {:<18} | {:<14} |  {}  | {:<6} | {}",
                        p.id,
                        p.nickname,
                        p.color.name_ru(),
                        p.team + 1,
                        if p.is_bot {
                            "БОТ"
                        } else if p.is_host {
                            "ХОСТ"
                        } else {
                            "ИГРОК"
                        },
                        ip
                    ));
                }
                lines.join("\n")
            }
            "say" | "чат" => {
                if rest.is_empty() {
                    return "Использование: say <сообщение>".to_string();
                }
                self.log_event(format!("[ОБЪЯВЛЕНИЕ СЕРВЕРА] {}", rest));
                self.push_chat_entry(ChatEntry {
                    sender: "СЕРВЕР".to_string(),
                    color_rgb: [1.0, 0.82, 0.22],
                    text: rest.to_string(),
                    is_system: true,
                });
                format!("Отправлено всем игрокам: {}", rest)
            }
            "add_bot" | "bot" => {
                let diff = BotDifficulty::from_slug(rest);
                match self.add_bot_internal(diff) {
                    Ok(m) => m,
                    Err(e) => e,
                }
            }
            "remove_bot" => match self.remove_bot_internal() {
                Ok(m) => m,
                Err(e) => e,
            },
            "clear_bots" => {
                let before = self.players.len();
                self.players.retain(|p| !p.is_bot);
                let removed = before - self.players.len();
                self.broadcast_lobby();
                format!("Удалено ботов: {}", removed)
            }
            "start" | "старт" => match self.start_readiness_check() {
                Ok(()) => self.start_match_internal().unwrap_or_else(|e| e),
                Err(e) => e,
            },
            "force_start" | "форс_старт" => self.start_match_internal().unwrap_or_else(|e| e),
            "stop" | "lobby" | "стоп" => {
                self.return_to_lobby("Администратор вернул матч в лобби.");
                "Матч остановлен, все игроки возвращены в лобби.".to_string()
            }
            "next" | "след" => {
                if let Some(sim) = &mut self.sim {
                    sim.phase = TurnPhase::ProjectileSettle;
                    sim.phase_timer = 0.05;
                    "Принудительный переход к следующему ходу.".to_string()
                } else {
                    "Сейчас бой не запущен.".to_string()
                }
            }
            "mode" => {
                if let Some(m) = GameMode::from_slug(rest) {
                    self.settings.mode = m;
                    self.broadcast_lobby();
                    format!("Установлен режим игры: {}", m.name_ru())
                } else {
                    "Доступные режимы: ffa, teams, royale, koth, artillery, mayhem".to_string()
                }
            }
            "layout" | "arena" => {
                if let Some(layout) = ArenaLayout::from_slug(rest) {
                    self.settings.arena_layout = layout;
                    self.broadcast_lobby();
                    format!("Выбрана арена: {}", layout.name_ru())
                } else {
                    "Арены: archipelago, citadel, shattered, compact".to_string()
                }
            }
            "teams" => {
                if let Ok(n) = rest.parse::<u8>() {
                    self.settings.team_count = n.clamp(2, 5);
                    for p in &mut self.players {
                        p.team %= self.settings.team_count;
                    }
                    self.broadcast_lobby();
                    format!("Число команд установлено: {}", self.settings.team_count)
                } else {
                    "Укажите число команд от 2 до 5.".to_string()
                }
            }
            "biome" => {
                if rest.eq_ignore_ascii_case("random") {
                    self.settings.random_biome = true;
                    self.broadcast_lobby();
                    "Установлен случайный выбор биома карты!".to_string()
                } else if let Some(b) = BiomeKind::from_slug(rest) {
                    self.settings.random_biome = false;
                    self.settings.biome = b;
                    self.broadcast_lobby();
                    format!("Установлен биом карты: {}", b.name_ru())
                } else {
                    "Биомы: tropical, newyear, halloween, volcano, desert, arctic, cyber, random"
                        .to_string()
                }
            }
            "bridges" => {
                let on = matches!(rest.to_lowercase().as_str(), "on" | "1" | "true" | "да");
                self.settings.bridges_enabled = on;
                self.broadcast_lobby();
                format!("3D-мосты между островами: {}", if on { "ВКЛ" } else { "ВЫКЛ" })
            }
            "liquid" => {
                if let Some(ls) = LiquidSetting::from_slug(rest) {
                    self.settings.liquid_setting = ls;
                    self.broadcast_lobby();
                    format!("Жидкость под островами: {}", ls.name_ru())
                } else {
                    "Варианты жидкости: auto, water, lava, snow, sand, acid, plasma".to_string()
                }
            }
            "rise" | "rise_speed" => match rest.to_lowercase().as_str() {
                "off" | "0" => {
                    self.settings.liquid_rise_enabled = false;
                    self.broadcast_lobby();
                    "Подъём уровня жидкости отключён.".to_string()
                }
                "slow" => {
                    self.settings.liquid_rise_enabled = true;
                    self.settings.liquid_rise_speed = 0.22;
                    self.broadcast_lobby();
                    "Скорость подъёма жидкости: Медленно (0.22)".to_string()
                }
                "normal" => {
                    self.settings.liquid_rise_enabled = true;
                    self.settings.liquid_rise_speed = 0.45;
                    self.broadcast_lobby();
                    "Скорость подъёма жидкости: Стандарт (0.45)".to_string()
                }
                "fast" => {
                    self.settings.liquid_rise_enabled = true;
                    self.settings.liquid_rise_speed = 0.85;
                    self.broadcast_lobby();
                    "Скорость подъёма жидкости: Быстро (0.85)".to_string()
                }
                "apocalypse" => {
                    self.settings.liquid_rise_enabled = true;
                    self.settings.liquid_rise_speed = 1.45;
                    self.broadcast_lobby();
                    "Скорость подъёма жидкости: Апокалипсис (1.45)".to_string()
                }
                other => {
                    if let Ok(v) = other.parse::<f32>() {
                        self.settings.liquid_rise_enabled = v > 0.01;
                        self.settings.liquid_rise_speed = v.clamp(0.05, 3.0);
                        self.broadcast_lobby();
                        format!(
                            "Скорость подъёма жидкости установлена: {:.2}",
                            self.settings.liquid_rise_speed
                        )
                    } else {
                        "Использование: rise <off|slow|normal|fast|apocalypse|число>".to_string()
                    }
                }
            },
            "rise_mode" => {
                if rest.starts_with("cont") {
                    self.settings.liquid_rise_mode = LiquidRiseMode::Continuous;
                } else {
                    self.settings.liquid_rise_mode = LiquidRiseMode::PerTurn;
                }
                self.broadcast_lobby();
                format!(
                    "Режим подъёма жидкости: {}",
                    self.settings.liquid_rise_mode.name_ru()
                )
            }
            "rise_start" => {
                if let Ok(t) = rest.parse::<u32>() {
                    self.settings.liquid_start_turn = t.clamp(1, 20);
                    self.broadcast_lobby();
                    format!(
                        "Жидкость начнёт подниматься с хода #{}",
                        self.settings.liquid_start_turn
                    )
                } else {
                    "Укажите номер хода (1..20)".to_string()
                }
            }
            "worms" => {
                if let Ok(w) = rest.parse::<u8>() {
                    self.settings.worms_per_player = w.clamp(1, 4);
                    self.broadcast_lobby();
                    format!("Червячков на игрока: {}", self.settings.worms_per_player)
                } else {
                    "Укажите число от 1 до 4".to_string()
                }
            }
            "hp" => {
                if let Ok(hp) = rest.parse::<i32>() {
                    self.settings.worm_initial_hp = hp.clamp(50, 250);
                    self.broadcast_lobby();
                    format!("Начальное здоровье червячков: {} HP", self.settings.worm_initial_hp)
                } else {
                    "Укажите HP от 50 до 250".to_string()
                }
            }
            "turntime" => {
                if let Ok(sec) = rest.parse::<f32>() {
                    self.settings.turn_time_secs = sec.clamp(15.0, 90.0);
                    self.broadcast_lobby();
                    format!("Время на ход: {:.0} сек", self.settings.turn_time_secs)
                } else {
                    "Укажите секунды (15..90)".to_string()
                }
            }
            "walk" => {
                if rest.eq_ignore_ascii_case("off") || rest == "0" {
                    self.settings.walk_limit_enabled = false;
                    self.broadcast_lobby();
                    "Ограничение ходьбы отключено (свободное перемещение).".to_string()
                } else if let Ok(m) = rest.parse::<f32>() {
                    self.settings.walk_limit_enabled = true;
                    self.settings.walk_budget_meters = m.clamp(5.0, 40.0);
                    self.broadcast_lobby();
                    format!(
                        "Лимит ходьбы за ход установлен: {:.1} м",
                        self.settings.walk_budget_meters
                    )
                } else {
                    "Использование: walk <off|5..40>".to_string()
                }
            }
            "knockback" | "отдача" => {
                if let Ok(scale) = rest.parse::<f32>() {
                    self.settings.knockback_scale = scale.clamp(0.0, 1.5);
                    self.broadcast_lobby();
                    format!("Сила отдачи снарядов: {:.0}%", self.settings.knockback_scale * 100.0)
                } else {
                    "Использование: knockback <0..1.5> (0 — без отдачи, 1 — стандарт)".to_string()
                }
            }
            "warmup" => {
                if let Ok(r) = rest.parse::<u32>() {
                    self.settings.warmup_rounds = r.clamp(0, 5);
                    self.broadcast_lobby();
                    format!("Разогрев супероружия: {} раунд(ов)", self.settings.warmup_rounds)
                } else {
                    "Укажите число раундов от 0 до 5".to_string()
                }
            }
            "maxplayers" => {
                if let Ok(mp) = rest.parse::<u8>() {
                    self.settings.max_players = mp.clamp(2, 10);
                    self.broadcast_lobby();
                    format!("Максимум игроков: {}", self.settings.max_players)
                } else {
                    "Укажите максимум игроков от 2 до 10".to_string()
                }
            }
            "wind" => {
                self.settings.wind_preset = match rest.to_lowercase().as_str() {
                    "none" | "off" => WindPreset::None,
                    "light" => WindPreset::Light,
                    "hurricane" | "storm" => WindPreset::Hurricane,
                    _ => WindPreset::Standard,
                };
                self.broadcast_lobby();
                format!("Ветер: {}", self.settings.wind_preset.name_ru())
            }
            "name" => {
                if !rest.is_empty() {
                    self.settings.server_name = rest.chars().take(36).collect();
                    self.broadcast_lobby();
                    format!("Новое имя сервера: «{}»", self.settings.server_name)
                } else {
                    "Укажите название сервера.".to_string()
                }
            }
            "coins" => {
                let mut sp = rest.split_whitespace();
                let Some(target) = sp.next() else {
                    return "Использование: coins <ник|all> <сумма>".to_string();
                };
                let Some(amount_s) = sp.next() else {
                    return "Использование: coins <ник|all> <сумма>".to_string();
                };
                let Ok(amount) = amount_s.parse::<u32>() else {
                    return "Сумма монет должна быть положительным числом!".to_string();
                };
                if target.eq_ignore_ascii_case("all") {
                    let ids: Vec<u32> = self
                        .players
                        .iter()
                        .filter(|p| !p.is_bot)
                        .map(|p| p.id)
                        .collect();
                    for pid in &ids {
                        self.send_to_player(
                            *pid,
                            &ServerPacket::GrantCoins {
                                amount,
                                reason: "Подарок от администратора сервера!".to_string(),
                            },
                        );
                    }
                    let m = format!("Начислено +{} W-Coins всем игрокам ({})", amount, ids.len());
                    self.log_event(&m);
                    m
                } else if let Some(p) = self
                    .players
                    .iter()
                    .find(|p| p.nickname.eq_ignore_ascii_case(target) || p.id.to_string() == target)
                    .cloned()
                {
                    self.send_to_player(
                        p.id,
                        &ServerPacket::GrantCoins {
                            amount,
                            reason: "Подарок от администратора сервера!".to_string(),
                        },
                    );
                    let m = format!("Игроку «{}» начислено +{} W-Coins!", p.nickname, amount);
                    self.log_event(&m);
                    m
                } else {
                    format!("Игрок «{}» не найден.", target)
                }
            }
            "kick" => {
                let mut sp = rest.splitn(2, char::is_whitespace);
                let Some(target) = sp.next() else {
                    return "Использование: kick <id|ник> [причина]".to_string();
                };
                let reason = sp
                    .next()
                    .unwrap_or("Отключён администратором сервера")
                    .to_string();
                if let Some(p) = self
                    .players
                    .iter()
                    .find(|p| p.id.to_string() == target || p.nickname.eq_ignore_ascii_case(target))
                    .cloned()
                {
                    if p.is_bot {
                        self.players.retain(|pl| pl.id != p.id);
                        self.broadcast_lobby();
                        return format!("Бот «{}» удалён.", p.nickname);
                    }
                    if let Some(cid) = self
                        .clients
                        .iter()
                        .find(|c| c.player_id == Some(p.id))
                        .map(|c| c.conn_id)
                    {
                        self.remove_connection(cid, Some(reason));
                        return format!("Игрок «{}» отключён от сервера.", p.nickname);
                    }
                }
                format!("Участник «{}» не найден.", target)
            }
            "ban" => {
                if rest.is_empty() {
                    return "Использование: ban <id|ник|ip>".to_string();
                }
                if let Some(p) = self
                    .players
                    .iter()
                    .find(|p| p.id.to_string() == rest || p.nickname.eq_ignore_ascii_case(rest))
                    .cloned()
                {
                    if let Some(c) = self.clients.iter().find(|c| c.player_id == Some(p.id)) {
                        let ip = c.peer_addr.ip().to_string();
                        let cid = c.conn_id;
                        self.banned_ips.insert(ip.clone());
                        self.remove_connection(
                            cid,
                            Some("Вы заблокированы на этом сервере.".to_string()),
                        );
                        let m = format!("Игрок «{}» (IP {}) заблокирован!", p.nickname, ip);
                        self.log_event(&m);
                        return m;
                    }
                }
                self.banned_ips.insert(rest.to_string());
                format!("IP «{}» добавлен в бан-лист.", rest)
            }
            "unban" => {
                if self.banned_ips.remove(rest) {
                    format!("IP «{}» разблокирован.", rest)
                } else {
                    format!("IP «{}» не числился в бан-листе.", rest)
                }
            }
            "bans" => {
                if self.banned_ips.is_empty() {
                    "Бан-лист пуст.".to_string()
                } else {
                    format!(
                        "Заблокированные IP: {}",
                        self.banned_ips
                            .iter()
                            .cloned()
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                }
            }
            "quit" | "exit" | "shutdown" => {
                self.log_event("Получена команда остановки сервера...");
                self.stop_flag.store(true, Ordering::SeqCst);
                "Сервер останавливается...".to_string()
            }
            _ => format!(
                "Неизвестная команда «{}». Введите `help` для списка всех команд.",
                cmd
            ),
        }
    }

    fn build_lobby_snapshot(&self) -> LobbySnapshot {
        LobbySnapshot {
            phase: self.phase,
            settings: self.settings.clone(),
            players: self.players.clone(),
            chat: self.chat.clone(),
        }
    }

    fn push_system_chat(&mut self, msg: String) {
        self.push_chat_entry(ChatEntry {
            sender: "Система".to_string(),
            color_rgb: [0.65, 0.85, 1.0],
            text: msg,
            is_system: true,
        });
    }

    fn push_chat_entry(&mut self, entry: ChatEntry) {
        if self.chat.len() >= 60 {
            self.chat.remove(0);
        }
        self.chat.push(entry.clone());
        self.broadcast_joined(&ServerPacket::ChatBroadcast(entry));
    }

    fn broadcast_lobby(&mut self) {
        let snap = self.build_lobby_snapshot();
        self.broadcast_joined(&ServerPacket::LobbyUpdated(snap));
        self.sync_dashboard();
    }

    fn send_to_conn(&mut self, conn_id: u64, pkt: &ServerPacket) {
        if let Some(c) = self.clients.iter_mut().find(|c| c.conn_id == conn_id) {
            let _ = send_packet(&mut c.stream, pkt);
        }
    }

    fn send_to_player(&mut self, player_id: u32, pkt: &ServerPacket) {
        if let Some(c) = self
            .clients
            .iter_mut()
            .find(|c| c.player_id == Some(player_id))
        {
            let _ = send_packet(&mut c.stream, pkt);
        }
    }

    fn broadcast_joined(&mut self, pkt: &ServerPacket) {
        for c in &mut self.clients {
            if c.player_id.is_some() {
                let _ = send_packet(&mut c.stream, pkt);
            }
        }
    }

    fn sync_dashboard(&self) {
        let Ok(mut guard) = self.dashboard_state.lock() else {
            return;
        };
        let players = self
            .players
            .iter()
            .map(|p| {
                let ip = self
                    .clients
                    .iter()
                    .find(|c| c.player_id == Some(p.id))
                    .map(|c| c.peer_addr.to_string())
                    .unwrap_or_else(|| "AI-Bot".to_string());
                WebPlayerRow {
                    id: p.id,
                    nickname: p.nickname.clone(),
                    color_hex: p.color.hex().to_string(),
                    color_name: p.color.name_ru().to_string(),
                    team: p.team,
                    ready: p.ready,
                    is_host: p.is_host,
                    is_bot: p.is_bot,
                    ip,
                    ping_ms: p.ping_ms,
                    kills: p.kills_total,
                    wins: p.wins,
                }
            })
            .collect();

        let radar = self.sim.as_ref().map(|sim| {
            let color_lookup: HashMap<u32, String> = sim
                .players
                .iter()
                .map(|p| (p.id, p.color.hex().to_string()))
                .collect();
            WebMatchRadar {
                biome_name: sim.biome.name_ru().to_string(),
                liquid_name: sim.liquid.name_ru().to_string(),
                liquid_y: sim.liquid_y,
                turn_number: sim.turn_number,
                active_player_id: sim.active_player_id,
                phase_timer: sim.phase_timer,
                wind: sim.wind,
                islands: sim.world.islands.iter().map(|i| i.center_world).collect(),
                bridges: sim
                    .world
                    .bridges
                    .iter()
                    .map(|b| (b.from_world, b.to_world))
                    .collect(),
                worms: sim
                    .worms
                    .iter()
                    .map(|w| WebRadarWorm {
                        name: w.name.clone(),
                        color_hex: color_lookup
                            .get(&w.owner_id)
                            .cloned()
                            .unwrap_or_else(|| "#FFFFFF".to_string()),
                        pos: w.pos,
                        hp: w.hp,
                        alive: w.alive,
                        is_active: w.id == sim.active_worm_id,
                    })
                    .collect(),
                crates: sim.crates.iter().map(|c| c.pos).collect(),
            }
        });

        let had_human_host = guard.had_human_host
            || self.players.iter().any(|p| p.is_host && !p.is_bot);
        *guard = WebDashboardState {
            had_human_host,
            server_name: self.settings.server_name.clone(),
            directory_url: self.config.directory_url.clone(),
            game_port: self.game_port,
            web_port: self.web_port,
            uptime_secs: self.started_at.elapsed().as_secs(),
            phase: self.phase,
            endpoints: self.endpoints.clone(),
            settings: self.settings.clone(),
            players,
            banned_ips: self.banned_ips.iter().cloned().collect(),
            logs: self.logs.iter().cloned().collect(),
            radar,
        };
    }
}
