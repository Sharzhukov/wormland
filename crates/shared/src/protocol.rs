use crate::biomes::{BiomeKind, HazardLiquid, LiquidSetting};
use crate::cosmetics::{CosmeticLoadout, PlayerColor};
use crate::voxel::{ArenaLayout, BridgeMeta, IslandMeta, TerrainOp};
use crate::weapons::WeaponId;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::io::{self, Read, Write};
use std::net::{TcpStream, UdpSocket};
use std::process::Command;

pub const DEFAULT_GAME_PORT: u16 = 7777;
pub const DEFAULT_WEB_PORT: u16 = 7780;
pub const PROTOCOL_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum GameMode {
    #[default]
    FreeForAll,
    Teams,
    BattleRoyale,
    KingOfTheHill,
    ArtilleryPro,
    Mayhem,
}

impl GameMode {
    pub const ALL: [GameMode; 6] = [
        GameMode::FreeForAll,
        GameMode::Teams,
        GameMode::BattleRoyale,
        GameMode::KingOfTheHill,
        GameMode::ArtilleryPro,
        GameMode::Mayhem,
    ];

    pub fn name_ru(self) -> &'static str {
        match self {
            Self::FreeForAll => "Каждый сам за себя",
            Self::Teams => "Командный бой",
            Self::BattleRoyale => "Королевский Потоп",
            Self::KingOfTheHill => "Царь Центрального Острова",
            Self::ArtilleryPro => "Артиллерия и Снайперы",
            Self::Mayhem => "Армагеддон (Все пушки ∞)",
        }
    }

    pub fn desc_ru(self) -> &'static str {
        match self {
            Self::FreeForAll => "До 10 игроков, у каждого свой остров и мосты. Побеждает последний выживший!",
            Self::Teams => "Сражение отрядами (2–5 команд). Командная тактика, общие фланги и прикрытие!",
            Self::BattleRoyale => "Ускоренный подъём воды/лавы, короткие ходы и частый сброс сундуков с оружием и монетами!",
            Self::KingOfTheHill => "Удерживайте Центральный Остров-Алтарь для набора победных очков или устраните соперников!",
            Self::ArtilleryPro => "Ураганный ветер и дальнобойные орудия для прицельных дуэлей через всю арену!",
            Self::Mayhem => "Полный доступ ко всему супероружию без лимита патронов — тотальное разрушение островов!",
        }
    }

    pub fn from_slug(s: &str) -> Option<Self> {
        match s.trim().to_lowercase().as_str() {
            "ffa" | "freeforall" | "1" => Some(Self::FreeForAll),
            "teams" | "team" | "tdm" | "2" => Some(Self::Teams),
            "royale" | "br" | "flood" | "3" => Some(Self::BattleRoyale),
            "koth" | "king" | "hill" | "4" => Some(Self::KingOfTheHill),
            "artillery" | "sniper" | "pro" | "5" => Some(Self::ArtilleryPro),
            "mayhem" | "chaos" | "armageddon" | "6" => Some(Self::Mayhem),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum LiquidRiseMode {
    #[default]
    PerTurn,
    Continuous,
}

impl LiquidRiseMode {
    pub const ALL: [LiquidRiseMode; 2] = [LiquidRiseMode::PerTurn, LiquidRiseMode::Continuous];

    pub fn name_ru(self) -> &'static str {
        match self {
            Self::PerTurn => "Пошагово (после каждого хода)",
            Self::Continuous => "Плавно в реальном времени",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum WindPreset {
    None,
    Light,
    #[default]
    Standard,
    Hurricane,
}

impl WindPreset {
    pub const ALL: [WindPreset; 4] = [
        WindPreset::None,
        WindPreset::Light,
        WindPreset::Standard,
        WindPreset::Hurricane,
    ];

    pub fn name_ru(self) -> &'static str {
        match self {
            Self::None => "Штиль (без ветра)",
            Self::Light => "Лёгкий бриз",
            Self::Standard => "Стандартный ветер",
            Self::Hurricane => "Штормовой ураган",
        }
    }

    pub fn max_accel(self) -> f32 {
        match self {
            Self::None => 0.0,
            Self::Light => 2.2,
            Self::Standard => 5.2,
            Self::Hurricane => 9.8,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum BotDifficulty {
    Easy,
    #[default]
    Normal,
    Pro,
}

impl BotDifficulty {
    pub fn name_ru(self) -> &'static str {
        match self {
            Self::Easy => "Новичок",
            Self::Normal => "Тактик",
            Self::Pro => "Кибер-Снайпер",
        }
    }

    pub fn from_slug(s: &str) -> Self {
        match s.trim().to_lowercase().as_str() {
            "easy" | "1" => Self::Easy,
            "pro" | "hard" | "3" => Self::Pro,
            _ => Self::Normal,
        }
    }
}

/// Полные настройки матча и генерации карты (задаются при создании игры в лобби / терминале / веб-панели)
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MatchSettings {
    pub server_name: String,
    pub mode: GameMode,
    pub team_count: u8,
    pub max_players: u8,
    pub worms_per_player: u8,
    pub worm_initial_hp: i32,
    pub turn_time_secs: f32,
    pub retreat_time_secs: f32,
    pub biome: BiomeKind,
    #[serde(default)]
    pub arena_layout: ArenaLayout,
    pub random_biome: bool,
    pub bridges_enabled: bool,
    pub liquid_setting: LiquidSetting,
    pub liquid_rise_enabled: bool,
    pub liquid_rise_mode: LiquidRiseMode,
    pub liquid_start_turn: u32,
    /// Метры за ход (для PerTurn) или метры в минуту (для Continuous)
    pub liquid_rise_speed: f32,
    pub wind_preset: WindPreset,
    pub crate_drop_chance_pct: u8,
    pub fall_damage_enabled: bool,
    pub friendly_fire: bool,
    pub low_gravity: bool,
    pub koth_target_score: u32,
    #[serde(default = "default_knockback_scale")]
    pub knockback_scale: f32,
    #[serde(default = "default_true")]
    pub walk_limit_enabled: bool,
    #[serde(default = "default_walk_budget")]
    pub walk_budget_meters: f32,
    #[serde(default = "default_warmup_rounds")]
    pub warmup_rounds: u32,
    #[serde(default = "default_sudden_death_round")]
    pub sudden_death_round: u32,
}

impl MatchSettings {
    /// Apply the same trusted bounds to client, CLI, web and saved settings.
    pub fn sanitize(&mut self) {
        let fallback_name = Self::default().server_name;
        let name: String = self.server_name.chars().filter(|c| !c.is_control()).take(48).collect();
        self.server_name = if name.trim().is_empty() { fallback_name } else { name.trim().to_string() };
        self.team_count = self.team_count.clamp(2, 5);
        self.max_players = self.max_players.clamp(2, 10);
        self.worms_per_player = self.worms_per_player.clamp(1, 4);
        self.worm_initial_hp = self.worm_initial_hp.clamp(50, 250);
        self.turn_time_secs = finite_clamp(self.turn_time_secs, 40.0, 15.0, 90.0);
        self.retreat_time_secs = finite_clamp(self.retreat_time_secs, 4.0, 2.0, 8.0);
        self.liquid_start_turn = self.liquid_start_turn.clamp(1, 20);
        self.liquid_rise_speed = finite_clamp(self.liquid_rise_speed, 0.42, 0.05, 3.0);
        self.crate_drop_chance_pct = self.crate_drop_chance_pct.min(100);
        self.koth_target_score = self.koth_target_score.clamp(1, 25);
        self.knockback_scale = finite_clamp(self.knockback_scale, default_knockback_scale(), 0.0, 1.5);
        self.walk_budget_meters = finite_clamp(self.walk_budget_meters, default_walk_budget(), 5.0, 40.0);
        self.warmup_rounds = self.warmup_rounds.min(5);
        self.sudden_death_round = self.sudden_death_round.min(30);
    }
}

fn finite_clamp(value: f32, fallback: f32, min: f32, max: f32) -> f32 {
    if value.is_finite() { value.clamp(min, max) } else { fallback }
}

fn default_true() -> bool {
    true
}
fn default_walk_budget() -> f32 {
    14.0
}
fn default_warmup_rounds() -> u32 {
    1
}
fn default_sudden_death_round() -> u32 {
    12
}
fn default_knockback_scale() -> f32 {
    0.55
}

impl Default for MatchSettings {
    fn default() -> Self {
        Self {
            server_name: "Worms 3D: Острова Друзей".to_string(),
            mode: GameMode::FreeForAll,
            team_count: 2,
            max_players: 10,
            worms_per_player: 2,
            worm_initial_hp: 100,
            turn_time_secs: 40.0,
            retreat_time_secs: 4.0,
            biome: BiomeKind::Tropical,
            arena_layout: ArenaLayout::Archipelago,
            random_biome: false,
            bridges_enabled: true,
            liquid_setting: LiquidSetting::ByBiome,
            liquid_rise_enabled: true,
            liquid_rise_mode: LiquidRiseMode::PerTurn,
            liquid_start_turn: 3,
            liquid_rise_speed: 0.42,
            wind_preset: WindPreset::Standard,
            crate_drop_chance_pct: 60,
            fall_damage_enabled: true,
            friendly_fire: false,
            low_gravity: false,
            koth_target_score: 5,
            knockback_scale: default_knockback_scale(),
            walk_limit_enabled: true,
            walk_budget_meters: 14.0,
            warmup_rounds: 1,
            sudden_death_round: 12,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LobbyPlayer {
    pub id: u32,
    pub nickname: String,
    pub color: PlayerColor,
    pub team: u8, // 0..4 для режима команд
    pub ready: bool,
    pub is_host: bool,
    pub is_bot: bool,
    pub bot_difficulty: BotDifficulty,
    pub cosmetics: CosmeticLoadout,
    pub ping_ms: u32,
    pub wins: u32,
    pub kills_total: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChatEntry {
    pub sender: String,
    pub color_rgb: [f32; 3],
    pub text: String,
    pub is_system: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ServerPhase {
    #[default]
    Lobby,
    InMatch,
    PostMatch,
}

impl ServerPhase {
    pub fn name_ru(self) -> &'static str {
        match self {
            Self::Lobby => "Ожидание в лобби",
            Self::InMatch => "Идёт битва 3D",
            Self::PostMatch => "Итоги сражения",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct LobbySnapshot {
    pub phase: ServerPhase,
    pub settings: MatchSettings,
    pub players: Vec<LobbyPlayer>,
    pub chat: Vec<ChatEntry>,
}

/// Строгая проверка никнейма и защита от дубликатов (регистронезависимо!)
pub fn validate_nickname(
    raw: &str,
    players: &[LobbyPlayer],
    ignore_id: Option<u32>,
) -> Result<String, String> {
    let trimmed: String = raw
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .collect();
    let char_count = trimmed.chars().count();
    if char_count < 2 {
        return Err("Никнейм должен содержать минимум 2 символа!".to_string());
    }
    if char_count > 18 {
        return Err("Никнейм не должен превышать 18 символов!".to_string());
    }
    let lower = trimmed.to_lowercase();
    if lower == "server" || lower == "сервер" || lower == "admin" {
        return Err("Этот никнейм зарезервирован системой сервера.".to_string());
    }
    for p in players {
        if Some(p.id) == ignore_id {
            continue;
        }
        if p.nickname.to_lowercase() == lower {
            return Err(format!(
                "Никнейм «{}» уже занят другим игроком! Выберите уникальное имя.",
                trimmed
            ));
        }
    }
    Ok(trimmed)
}

/// Строгая проверка цвета игрока на дубликаты
pub fn validate_color(
    color: PlayerColor,
    players: &[LobbyPlayer],
    ignore_id: Option<u32>,
) -> Result<PlayerColor, String> {
    for p in players {
        if Some(p.id) == ignore_id {
            continue;
        }
        if p.color == color {
            return Err(format!(
                "Цвет «{}» уже выбран игроком {}!",
                color.name_ru(),
                p.nickname
            ));
        }
    }
    Ok(color)
}

pub fn first_free_color(players: &[LobbyPlayer]) -> PlayerColor {
    for c in PlayerColor::ALL {
        if players.iter().all(|p| p.color != c) {
            return c;
        }
    }
    PlayerColor::Crimson
}

pub fn team_name_ru(team: u8) -> &'static str {
    match team {
        0 => "Альфа (Красные)",
        1 => "Браво (Синие)",
        2 => "Чарли (Зелёные)",
        3 => "Дельта (Золотые)",
        _ => "Омега (Фиолетовые)",
    }
}

pub fn team_color_rgb(team: u8) -> [f32; 3] {
    match team {
        0 => [0.95, 0.25, 0.28],
        1 => [0.22, 0.58, 0.98],
        2 => [0.20, 0.85, 0.44],
        3 => [0.98, 0.78, 0.18],
        _ => [0.70, 0.34, 0.96],
    }
}

// ======================= СНИМКИ СОСТОЯНИЯ БОЯ =======================

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WormState {
    pub id: u32,
    pub owner_id: u32,
    pub name: String,
    pub pos: [f32; 3],
    pub vel: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub hp: i32,
    pub max_hp: i32,
    pub alive: bool,
    pub grounded: bool,
    pub jetpack_active: bool,
    pub jetpack_fuel: f32,
    pub equipped_weapon: WeaponId,
    pub grave_pos: Option<[f32; 3]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProjectileKind {
    Rocket,
    HomingRocket,
    Grenade,
    ClusterMain,
    ClusterShard,
    HolyGrenade,
    BananaMain,
    BananaShard,
    ShotgunPellet,
    SniperBullet,
    DynamiteStick,
    ProximityMine { armed: bool },
    AirMissile,
    Meteor,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProjectileState {
    pub id: u32,
    pub owner_player_id: u32,
    pub weapon: WeaponId,
    pub kind: ProjectileKind,
    pub pos: [f32; 3],
    pub vel: [f32; 3],
    pub target_point: Option<[f32; 3]>,
    pub timer: f32,
    pub age: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CrateKind {
    Weapon(WeaponId, u8),
    Medkit(i32),
    Coins(u32),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SupplyCrate {
    pub id: u32,
    pub kind: CrateKind,
    pub pos: [f32; 3],
    pub vel_y: f32,
    pub parachuting: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TurnPhase {
    Active,
    Retreat,
    ProjectileSettle,
    Finished,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MatchInitPayload {
    pub seed: u64,
    pub resolved_biome: BiomeKind,
    pub resolved_liquid: HazardLiquid,
    pub settings: MatchSettings,
    pub players: Vec<LobbyPlayer>,
    pub islands: Vec<IslandMeta>,
    pub bridges: Vec<BridgeMeta>,
    pub hub_center: [f32; 3],
    pub terrain_history: Vec<TerrainOp>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WorldSnapshot {
    pub tick: u64,
    pub phase: TurnPhase,
    pub turn_number: u32,
    pub round_number: u32,
    pub active_player_id: u32,
    pub active_worm_id: u32,
    pub phase_timer: f32,
    pub shots_remaining: u8,
    pub stamina_left: f32,
    pub stamina_max: f32,
    pub sudden_death_active: bool,
    pub wind: [f32; 3],
    pub liquid_y: f32,
    pub worms: Vec<WormState>,
    pub projectiles: Vec<ProjectileState>,
    pub crates: Vec<SupplyCrate>,
    /// Боезапас каждого игрока `(player_id, counts)`
    pub inventories: Vec<(u32, [u8; 18])>,
    /// Очки режима Царь Горы `(player_id, score)`
    pub koth_scores: Vec<(u32, u32)>,
    /// Позиция самолёта при авиаударе `(pos, yaw)`
    pub bomber_visual: Option<([f32; 3], f32)>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum MatchFxEvent {
    Explosion {
        pos: [f32; 3],
        radius: f32,
        is_holy: bool,
        is_cluster: bool,
    },
    WeaponFired {
        pos: [f32; 3],
        weapon: WeaponId,
    },
    DamagePopup {
        pos: [f32; 3],
        amount: i32,
        color_rgb: [f32; 3],
    },
    HealPopup {
        pos: [f32; 3],
        amount: i32,
    },
    LiquidSplash {
        pos: [f32; 3],
        liquid: HazardLiquid,
    },
    LiquidRisen {
        new_y: f32,
        liquid: HazardLiquid,
    },
    CrateCollected {
        pos: [f32; 3],
        player_id: u32,
        text: String,
    },
    KillFeed {
        text: String,
        color_rgb: [f32; 3],
    },
    TurnStarted {
        player_id: u32,
        worm_id: u32,
        player_name: String,
    },
    MatchEnded {
        winner_title: String,
        winner_color: [f32; 3],
        standings: Vec<StandingRow>,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StandingRow {
    pub player_id: u32,
    pub nickname: String,
    pub color: PlayerColor,
    pub team: u8,
    pub kills: u32,
    pub damage_dealt: i32,
    pub coins_earned: u32,
    pub is_winner: bool,
}

// ======================= СЕТЬ: ПАКЕТЫ КЛИЕНТ <-> СЕРВЕР =======================

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct WormControlInput {
    pub move_x: f32, // вправо / влево в мировых осях XZ
    pub move_z: f32, // вперед / назад в мировых осях XZ
    pub yaw: f32,
    pub pitch: f32,
    pub jump: bool,
    pub backflip: bool,
    pub jetpack_thrust: bool,
    pub selected_weapon: WeaponId,
    pub fuse_secs: u8,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum ClientPacket {
    /// Быстрая проверка сервера и пинга до входа
    PingInfo { client_time_ms: u64 },
    /// Вход в лобби с проверкой ника и цвета на дубликаты
    JoinLobby {
        protocol: u32,
        nickname: String,
        preferred_color: PlayerColor,
        cosmetics: CosmeticLoadout,
    },
    Heartbeat { client_time_ms: u64 },
    UpdateProfile {
        nickname: String,
        color: PlayerColor,
        team: u8,
        cosmetics: CosmeticLoadout,
    },
    SetReady { ready: bool },
    SendChat { text: String },
    UpdateSettings { settings: MatchSettings },
    AddBot { difficulty: BotDifficulty },
    RemoveBot,
    StartMatchRequest,
    ReturnToLobbyRequest,
    /// Управление активным червячком во время своего хода
    ControlInput(WormControlInput),
    /// Выстрел / применение оружия
    FireWeapon {
        weapon: WeaponId,
        power: f32, // 0.0 ..= 1.0
        fuse_secs: u8,
        origin: [f32; 3],
        aim_dir: [f32; 3],
        target_point: Option<[f32; 3]>,
        girder_yaw: f32,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ServerPublicInfo {
    pub server_name: String,
    pub phase: ServerPhase,
    pub mode: GameMode,
    pub biome: BiomeKind,
    pub players_online: usize,
    pub max_players: u8,
    pub client_time_ms: u64,
}

/// Публичная карточка одной запущенной игровой сессии в каталоге серверов.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PublicSession {
    pub session_id: String,
    pub server_name: String,
    pub address: String,
    pub phase: ServerPhase,
    pub mode: GameMode,
    pub biome: BiomeKind,
    pub arena_layout: ArenaLayout,
    pub players_online: usize,
    pub max_players: u8,
    pub protocol_version: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum ServerPacket {
    PongInfo(ServerPublicInfo),
    HeartbeatAck { client_time_ms: u64 },
    JoinAccepted {
        your_player_id: u32,
        assigned_color: PlayerColor,
        notice: Option<String>,
        lobby: LobbySnapshot,
    },
    JoinRejected { reason: String },
    ValidationError { message: String },
    ServerNotice { message: String },
    LobbyUpdated(LobbySnapshot),
    ChatBroadcast(ChatEntry),
    MatchStarted(MatchInitPayload),
    TerrainOps(Vec<TerrainOp>),
    WorldState(WorldSnapshot),
    FxBatch(Vec<MatchFxEvent>),
    GrantCoins {
        amount: u32,
        reason: String,
    },
    Kicked { reason: String },
}

// ======================= ПРОТОКОЛ ЧТЕНИЯ/ЗАПИСИ TCP =======================

pub fn send_packet<T: Serialize>(stream: &mut TcpStream, packet: &T) -> io::Result<()> {
    let bytes = serde_json::to_vec(packet)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
    let len = bytes.len() as u32;
    stream.write_all(&len.to_be_bytes())?;
    stream.write_all(&bytes)?;
    stream.flush()
}

/// Неблокирующее побайтовое накопление TCP-кадров (исключает зависания при частичном чтении!)
#[derive(Default)]
pub struct FrameReader {
    buf: Vec<u8>,
}

impl FrameReader {
    pub fn poll_packets<T: DeserializeOwned>(
        &mut self,
        stream: &mut TcpStream,
    ) -> Result<Vec<T>, io::Error> {
        let mut temp = [0u8; 16384];
        loop {
            match stream.read(&mut temp) {
                Ok(0) => {
                    return Err(io::Error::new(
                        io::ErrorKind::ConnectionReset,
                        "Соединение закрыто удалённой стороной",
                    ));
                }
                Ok(n) => {
                    self.buf.extend_from_slice(&temp[..n]);
                }
                Err(ref e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(ref e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }

        let mut out = Vec::new();
        while self.buf.len() >= 4 {
            let frame_len = u32::from_be_bytes([
                self.buf[0],
                self.buf[1],
                self.buf[2],
                self.buf[3],
            ]) as usize;
            if frame_len > 8 * 1024 * 1024 {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Превышен допустимый размер сетевого пакета",
                ));
            }
            if self.buf.len() < 4 + frame_len {
                break;
            }
            let payload = &self.buf[4..4 + frame_len];
            let decoded: T = serde_json::from_slice(payload)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
            out.push(decoded);
            self.buf.drain(..4 + frame_len);
        }

        Ok(out)
    }
}

// ======================= АВТООПРЕДЕЛЕНИЕ IP (RADMIN VPN / LAN / VPS) =======================

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DetectedEndpoint {
    pub label: String,
    pub ip: String,
    pub is_vpn: bool,
}

pub fn classify_ipv4(ip: &str) -> (&'static str, bool) {
    let parts: Vec<u8> = ip.split('.').filter_map(|p| p.parse::<u8>().ok()).collect();
    if parts.len() != 4 {
        return ("IPv4 адрес", false);
    }
    match (parts[0], parts[1]) {
        (127, _) => ("Локально (этот ПК)", false),
        (26, _) => ("Radmin VPN (для друзей!)", true),
        (25, _) => ("Hamachi VPN", true),
        (100, 64..=127) => ("Tailscale / ZeroTier VPN", true),
        (192, 168) | (10, _) => ("Локальная сеть (LAN / Wi-Fi)", false),
        (172, 16..=31) => ("Локальная подсеть (LAN / VPN)", false),
        (169, 254) => ("Link-Local", false),
        _ => ("Выделенный сервер / Публичный IP", false),
    }
}

/// Собирает все доступные IPv4-адреса машины (Localhost, LAN, Radmin VPN 26.x.x.x, Tailscale, Public IP VPS)
pub fn detect_network_endpoints() -> Vec<DetectedEndpoint> {
    let mut ips: Vec<String> = vec!["127.0.0.1".to_string()];

    // 1. Быстрое определение основного маршрутизируемого IP без отправки трафика
    if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
        if sock.connect("8.8.8.8:80").is_ok() {
            if let Ok(addr) = sock.local_addr() {
                let ip = addr.ip().to_string();
                if !ips.contains(&ip) && !ip.starts_with("169.254.") {
                    ips.push(ip);
                }
            }
        }
    }

    // 2. Чтение сетевых адаптеров ОС (чтобы поймать виртуальный адаптер Radmin VPN 26.x.x.x!)
    let cmd_outputs = [
        Command::new("/sbin/ifconfig").output(),
        Command::new("ifconfig").output(),
        Command::new("ip").args(["-4", "addr"]).output(),
        Command::new("ipconfig").output(),
    ];
    for res in cmd_outputs.into_iter().flatten() {
        if res.status.success() {
            let text = String::from_utf8_lossy(&res.stdout);
            for token in text.split(|c: char| c.is_whitespace() || c == ':' || c == '/') {
                let candidate = token.trim();
                let octets: Vec<u8> = candidate
                    .split('.')
                    .filter_map(|p| p.parse::<u8>().ok())
                    .collect();
                if octets.len() == 4
                    && candidate.chars().all(|c| c.is_ascii_digit() || c == '.')
                    && octets[0] != 0
                    && octets[0] != 255
                    && octets[3] != 255
                    && !(octets[0] == 169 && octets[1] == 254)
                    && !ips.iter().any(|existing| existing == candidate)
                {
                    ips.push(candidate.to_string());
                }
            }
            break;
        }
    }

    // Сортируем так, чтобы Radmin VPN / VPN шли первыми для удобства друзей!
    let mut endpoints: Vec<DetectedEndpoint> = ips
        .into_iter()
        .map(|ip| {
            let (label, is_vpn) = classify_ipv4(&ip);
            DetectedEndpoint {
                label: label.to_string(),
                ip,
                is_vpn,
            }
        })
        .collect();
    endpoints.sort_by_key(|e| if e.is_vpn { 0 } else if e.ip == "127.0.0.1" { 2 } else { 1 });
    endpoints
}
