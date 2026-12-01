use crate::audio::GameAudio;
use crate::net_client::GameNetResource;
use crate::profile::{PlayerProfile, SavedServerEntry};
use crate::scene3d::{CameraController, ClientMatchState, MainCamera3d, MatchCamMode, ScreenState};
use bevy::app::AppExit;
use bevy::prelude::*;
use bevy_egui::{egui, EguiContexts};
use egui::{
    epaint::PathShape, Align2, Color32, FontId, Pos2, Rect, RichText, Rounding, Sense, Shape,
    Stroke, Vec2 as EguiVec2,
};
use worms3d_shared::biomes::{BiomeKind, LiquidSetting};
use worms3d_shared::cosmetics::{
    EyewearSkin, GraveSkin, HatSkin, OutfitSkin, PlayerColor, WeaponSkin,
};
use worms3d_shared::protocol::*;
use worms3d_shared::voxel::ArenaLayout;
use worms3d_shared::weapons::{AmmoInventory, FireStyle, WeaponId};

const DEFAULT_DIRECTORY_URL: &str = "https://wormland.clashcloud.dev";

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum ShopTab {
    #[default]
    Hats,
    Eyewear,
    Outfits,
    WeaponSkins,
    Graves,
}

#[derive(Resource)]
pub struct UiState {
    pub style_applied: bool,
    pub toast: Option<(String, f32, bool)>, // (msg, ttl, is_error)

    // Быстрый бой (Соло с ботами)
    pub quick_bots: u8,
    pub quick_difficulty: BotDifficulty,
    pub quick_biome: BiomeKind,
    pub quick_layout: ArenaLayout,
    pub quick_mode: GameMode,

    // Настройки создания своего сервера (Host)
    pub host_port_input: String,
    pub host_enable_web: bool,
    pub host_web_port_input: String,
    pub host_directory_url_input: String,
    pub host_public_addr_input: String,
    pub host_reuse_running_server: bool,
    pub host_settings: MatchSettings,

    // Подключение к серверу (Radmin VPN / Dedicated IP:Port)
    pub join_addr_input: String,
    pub directory_url_input: String,
    pub remote_session_name: String,
    last_directory_refresh: Option<std::time::Instant>,
    show_combat_details: bool,
    pub fav_title_input: String,

    // Лобби, справка и чат
    pub lobby_nick_edit: String,
    pub chat_input: String,
    pub show_ingame_chat: bool,
    pub show_esc_menu: bool,
    pub show_rules_modal: bool,
    pub show_arsenal_drawer: bool,

    // Магазин
    pub shop_tab: ShopTab,
    pub return_to_lobby_from_shop: bool,

    pub detected_ips: Vec<DetectedEndpoint>,
}

impl Default for UiState {
    fn default() -> Self {
        Self {
            style_applied: false,
            toast: None,
            quick_bots: 5,
            quick_difficulty: BotDifficulty::Normal,
            quick_biome: BiomeKind::Tropical,
            quick_layout: ArenaLayout::Archipelago,
            quick_mode: GameMode::FreeForAll,
            host_port_input: DEFAULT_GAME_PORT.to_string(),
            host_enable_web: true,
            host_web_port_input: DEFAULT_WEB_PORT.to_string(),
            host_directory_url_input: std::env::var("WORMS3D_DIRECTORY_URL")
                .unwrap_or_else(|_| DEFAULT_DIRECTORY_URL.to_string()),
            host_public_addr_input: std::env::var("WORMS3D_PUBLIC_ADDR").unwrap_or_default(),
            host_reuse_running_server: true,
            host_settings: MatchSettings::default(),
            join_addr_input: "game.clashcloud.dev".to_string(),
            directory_url_input: std::env::var("WORMS3D_DIRECTORY_URL")
                .unwrap_or_else(|_| DEFAULT_DIRECTORY_URL.to_string()),
            last_directory_refresh: None,
            show_combat_details: true,
            remote_session_name: "Сервер игрока".to_string(),
            fav_title_input: "Сервер Друзей".to_string(),
            lobby_nick_edit: String::new(),
            chat_input: String::new(),
            show_ingame_chat: false,
            show_esc_menu: false,
            show_rules_modal: false,
            show_arsenal_drawer: true,
            shop_tab: ShopTab::Hats,
            return_to_lobby_from_shop: false,
            detected_ips: detect_network_endpoints(),
        }
    }
}

impl UiState {
    pub fn notify(&mut self, msg: impl Into<String>, is_error: bool) {
        self.toast = Some((msg.into(), 4.5, is_error));
    }
}

fn rgb_to_c32(rgb: [f32; 3]) -> Color32 {
    Color32::from_rgb(
        (rgb[0].clamp(0.0, 1.0) * 255.0) as u8,
        (rgb[1].clamp(0.0, 1.0) * 255.0) as u8,
        (rgb[2].clamp(0.0, 1.0) * 255.0) as u8,
    )
}

fn nonempty(value: &str) -> Option<String> {
    let trimmed = value.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

fn apply_commercial_theme(ctx: &egui::Context) {
    let mut vis = egui::Visuals::dark();
    vis.window_rounding = Rounding::same(12.0);
    vis.window_fill = Color32::from_rgba_unmultiplied(13, 20, 35, 242);
    vis.panel_fill = Color32::from_rgba_unmultiplied(11, 17, 30, 236);
    vis.widgets.noninteractive.bg_fill = Color32::from_rgb(20, 30, 50);
    vis.widgets.inactive.bg_fill = Color32::from_rgb(25, 38, 63);
    vis.widgets.inactive.rounding = Rounding::same(8.0);
    vis.widgets.hovered.bg_fill = Color32::from_rgb(38, 64, 106);
    vis.widgets.hovered.rounding = Rounding::same(8.0);
    vis.widgets.active.bg_fill = Color32::from_rgb(16, 134, 206);
    vis.widgets.active.rounding = Rounding::same(8.0);
    ctx.set_visuals(vis);
}

// ======================= ВЕКТОРНЫЕ ИКОНКИ EGUI PAINTER (БЕЗ ЕДИНОГО `□`!) =======================

/// Рисует объёмную золотую монету W-Coins с буквой `W`
fn paint_coin_icon(ui: &mut egui::Ui, diameter: f32) {
    let (rect, _) = ui.allocate_exact_size(EguiVec2::splat(diameter), Sense::hover());
    let p = ui.painter();
    let c = rect.center();
    let r = diameter * 0.46;
    p.circle_filled(c, r, Color32::from_rgb(245, 178, 22));
    p.circle_stroke(c, r, Stroke::new(1.5_f32, Color32::from_rgb(255, 232, 118)));
    p.circle_filled(
        Pos2::new(c.x - r * 0.25, c.y - r * 0.25),
        r * 0.22,
        Color32::from_rgba_unmultiplied(255, 255, 255, 110),
    );
    p.text(
        c,
        Align2::CENTER_CENTER,
        "W",
        FontId::proportional(diameter * 0.62),
        Color32::from_rgb(78, 42, 4),
    );
}

/// Рисует гладкий круглый индикатор цвета игрока
fn paint_color_dot(ui: &mut egui::Ui, rgb: [f32; 3], diameter: f32) {
    let (rect, _) = ui.allocate_exact_size(EguiVec2::splat(diameter), Sense::hover());
    let p = ui.painter();
    let c = rect.center();
    let r = diameter * 0.42;
    p.circle_filled(c, r, rgb_to_c32(rgb));
    p.circle_stroke(
        c,
        r,
        Stroke::new(1.2_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 190)),
    );
}

/// Рисует векторную золотую корону Хоста / Чемпиона
fn paint_crown_icon(ui: &mut egui::Ui, size: f32) {
    let (rect, _) = ui.allocate_exact_size(EguiVec2::new(size * 1.15, size), Sense::hover());
    let p = ui.painter();
    let l = rect.left() + 1.5;
    let r = rect.right() - 1.5;
    let t = rect.top() + 2.0;
    let b = rect.bottom() - 2.0;
    let mid_x = (l + r) * 0.5;
    let mid_y = (t + b) * 0.55;
    let pts = vec![
        Pos2::new(l, b),
        Pos2::new(l, t + 1.5),
        Pos2::new((l + mid_x) * 0.5, mid_y),
        Pos2::new(mid_x, t),
        Pos2::new((mid_x + r) * 0.5, mid_y),
        Pos2::new(r, t + 1.5),
        Pos2::new(r, b),
    ];
    p.add(Shape::Path(PathShape {
        points: pts,
        closed: true,
        fill: Color32::from_rgb(252, 206, 42),
        stroke: Stroke::new(1.0_f32, Color32::from_rgb(160, 105, 10)).into(),
    }));
}

/// Рисует плитку выбора цвета с настоящей векторной галочкой (выбрано) или векторным замком (занято)!
fn color_swatch_button(
    ui: &mut egui::Ui,
    color: PlayerColor,
    is_selected: bool,
    locked_by_other: Option<&str>,
    size: EguiVec2,
) -> bool {
    let sense = if locked_by_other.is_some() {
        Sense::hover()
    } else {
        Sense::click()
    };
    let (rect, mut resp) = ui.allocate_exact_size(size, sense);
    let p = ui.painter();
    let mut fill = rgb_to_c32(color.rgb());
    if locked_by_other.is_some() {
        fill = Color32::from_rgba_unmultiplied(fill.r() / 2, fill.g() / 2, fill.b() / 2, 165);
    }

    p.rect_filled(rect, Rounding::same(6.0), fill);

    let border_stroke = if is_selected {
        Stroke::new(2.4_f32, Color32::WHITE)
    } else if resp.hovered() && locked_by_other.is_none() {
        Stroke::new(1.6_f32, Color32::from_rgb(220, 238, 255))
    } else {
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(15, 23, 42, 180))
    };
    p.rect_stroke(rect, Rounding::same(6.0), border_stroke);

    let c = rect.center();
    if is_selected {
        // Контрастная подложка + белая векторная галочка
        let p1 = Pos2::new(c.x - 5.0, c.y + 0.2);
        let p2 = Pos2::new(c.x - 1.2, c.y + 4.2);
        let p3 = Pos2::new(c.x + 5.6, c.y - 3.8);
        let dark = Stroke::new(3.6_f32, Color32::from_rgba_unmultiplied(0, 0, 0, 175));
        let white = Stroke::new(2.0_f32, Color32::WHITE);
        p.line_segment([p1, p2], dark);
        p.line_segment([p2, p3], dark);
        p.line_segment([p1, p2], white);
        p.line_segment([p2, p3], white);
    } else if locked_by_other.is_some() {
        // Векторный замочек
        let body = Rect::from_center_size(Pos2::new(c.x, c.y + 2.2), EguiVec2::new(9.0, 7.0));
        p.rect_filled(body, Rounding::same(1.5), Color32::from_rgb(230, 235, 245));
        p.circle_stroke(
            Pos2::new(c.x, c.y - 2.0),
            3.0,
            Stroke::new(1.6_f32, Color32::from_rgb(230, 235, 245)),
        );
    }

    let tip = if let Some(owner) = locked_by_other {
        format!("{} — уже занят игроком {}", color.name_ru(), owner)
    } else {
        color.name_ru().to_string()
    };
    resp = resp.on_hover_text(tip);
    resp.clicked() && locked_by_other.is_none()
}

/// Круглый 3D-компас ветра относительно текущего направления камеры!
fn paint_wind_compass(ui: &mut egui::Ui, wind: [f32; 3], cam_yaw: f32) {
    let mag = (wind[0] * wind[0] + wind[2] * wind[2]).sqrt();
    let (rect, _) = ui.allocate_exact_size(EguiVec2::splat(24.0), Sense::hover());
    let p = ui.painter();
    let c = rect.center();
    let r = 10.5;
    p.circle_filled(c, r, Color32::from_rgb(16, 26, 44));
    p.circle_stroke(c, r, Stroke::new(1.2_f32, Color32::from_rgb(76, 132, 196)));

    if mag > 0.08 {
        // Переводим мировой вектор ветра в экранные координаты относительно взгляда камеры
        let world_ang = wind[0].atan2(wind[2]);
        let rel_ang = world_ang - (cam_yaw + std::f32::consts::PI);
        let dx = rel_ang.sin();
        let dy = -rel_ang.cos();
        let tail = Pos2::new(c.x - dx * 6.5, c.y - dy * 6.5);
        let tip = Pos2::new(c.x + dx * 7.5, c.y + dy * 7.5);
        let col = Color32::from_rgb(56, 212, 255);
        p.line_segment([tail, tip], Stroke::new(2.0_f32, col));
        p.circle_filled(tip, 2.4, Color32::WHITE);
    } else {
        p.circle_filled(c, 2.0, Color32::from_rgb(148, 163, 184));
    }
    ui.label(format!("Ветер {:.1} м/с", mag));
}

/// Векторная шкала остатка ходьбы за ход (Stamina)
fn paint_stamina_gauge(ui: &mut egui::Ui, left: f32, max_v: f32, enabled: bool) {
    if !enabled {
        ui.colored_label(Color32::from_rgb(110, 231, 183), "Ходьба: Без лимита");
        return;
    }
    let frac = (left / max_v.max(0.1)).clamp(0.0, 1.0);
    let fill_col = if frac <= 0.02 {
        Color32::from_rgb(239, 68, 68)
    } else if frac < 0.35 {
        Color32::from_rgb(245, 158, 11)
    } else {
        Color32::from_rgb(34, 197, 94)
    };
    let text = if frac <= 0.02 {
        "Шаги: 0.0 м (СТРЕЛЯЙТЕ!)".to_string()
    } else {
        format!("Шаги: {:.1}/{:.0} м", left, max_v)
    };
    ui.add(
        egui::ProgressBar::new(frac)
            .desired_width(142.0)
            .fill(fill_col)
            .text(
                RichText::new(text)
                    .size(11.5)
                    .strong()
                    .color(Color32::WHITE),
            ),
    );
}

// ======================= ГЛАВНАЯ СИСТЕМА UI =======================

#[allow(clippy::too_many_arguments)]
pub fn render_ui_system(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mut exit_evw: EventWriter<AppExit>,
    mut egui_ctx: EguiContexts,
    mut ui_state: ResMut<UiState>,
    mut match_state: ResMut<ClientMatchState>,
    mut cam_ctrl: ResMut<CameraController>,
    mut net: ResMut<GameNetResource>,
    mut profile: ResMut<PlayerProfile>,
    audio: Res<GameAudio>,
    cam_q: Query<(&Camera, &GlobalTransform), With<MainCamera3d>>,
) {
    let dt = time.delta_seconds();
    // На Windows primary window может попасть в ECS после первого PreUpdate.
    // В этот кадр пропускаем UI вместо падения всего клиента.
    let Some(ctx) = egui_ctx.try_ctx_mut() else {
        return;
    };
    if !ui_state.style_applied {
        apply_commercial_theme(ctx);
        ui_state.lobby_nick_edit = profile.nickname.clone();
        ui_state.style_applied = true;
    }

    if matches!(
        match_state.screen,
        ScreenState::MainMenu | ScreenState::HostSetup | ScreenState::JoinServer
    ) {
        net.tick_auto_local_discovery();
    }
    net.poll_probe_results();
    net.poll_directory_sessions();
    if match_state.screen == ScreenState::ServerBrowser {
        if ui_state.last_directory_refresh.map_or(true, |last| last.elapsed().as_secs() >= 3) {
            net.request_directory_sessions(&ui_state.directory_url_input);
            ui_state.last_directory_refresh = Some(std::time::Instant::now());
        }
    } else {
        ui_state.last_directory_refresh = None;
    }
    if let Some(result) = net.poll_remote_session() {
        match result {
            Ok(session) => match net.connect_to_server(
                &session.address,
                profile.nickname.clone(),
                profile.preferred_color,
                profile.loadout,
            ) {
                Ok(()) => {
                    ui_state.lobby_nick_edit = profile.nickname.clone();
                    match_state.screen = ScreenState::Lobby;
                }
                Err(error) => ui_state.notify(error, true),
            },
            Err(error) => ui_state.notify(error, true),
        }
    }

    if let Some(err) = net.last_error.take() {
        ui_state.notify(err, true);
    }
    if let Some(note) = net.last_notice.take() {
        ui_state.notify(note, false);
    }

    if keys.just_pressed(KeyCode::Escape) {
        if ui_state.show_rules_modal {
            ui_state.show_rules_modal = false;
        } else if match_state.screen == ScreenState::InMatch {
            ui_state.show_esc_menu = !ui_state.show_esc_menu;
        }
    }
    if keys.just_pressed(KeyCode::Tab) && match_state.screen == ScreenState::InMatch {
        ui_state.show_arsenal_drawer = !ui_state.show_arsenal_drawer;
    }

    match match_state.screen {
        ScreenState::MainMenu => {
            draw_main_menu(
                ctx,
                &mut ui_state,
                &mut match_state,
                &mut net,
                &mut profile,
                &audio,
                &mut exit_evw,
            );
        }
        ScreenState::HostSetup => {
            draw_host_setup(
                ctx,
                &mut ui_state,
                &mut match_state,
                &mut net,
                &profile,
                &audio,
            );
        }
        ScreenState::JoinServer => {
            draw_join_server(
                ctx,
                &mut ui_state,
                &mut match_state,
                &mut net,
                &mut profile,
                &audio,
            );
        }
        ScreenState::ServerBrowser => {
            draw_server_browser(
                ctx,
                &mut ui_state,
                &mut match_state,
                &mut net,
                &profile,
                &audio,
            );
        }
        ScreenState::Lobby => {
            draw_lobby(
                ctx,
                &mut ui_state,
                &mut match_state,
                &mut net,
                &mut profile,
                &audio,
            );
        }
        ScreenState::ShopWardrobe => {
            draw_shop_wardrobe(
                ctx,
                &mut ui_state,
                &mut match_state,
                &mut net,
                &mut profile,
                &audio,
            );
        }
        ScreenState::InMatch => {
            draw_in_match_hud(
                ctx,
                &mut ui_state,
                &mut match_state,
                &mut cam_ctrl,
                &mut net,
                &mut profile,
                &audio,
                &cam_q,
            );
        }
    }

    if ui_state.show_rules_modal {
        draw_rules_modal(ctx, &mut ui_state);
    }

    // Всплывающее уведомление (Toast)
    if let Some((msg, mut ttl, is_err)) = ui_state.toast.take() {
        ttl -= dt;
        if ttl > 0.0 {
            egui::Area::new(egui::Id::new("global_toast"))
                .anchor(Align2::CENTER_TOP, EguiVec2::new(0.0, 56.0))
                .order(egui::Order::Foreground)
                .show(ctx, |ui| {
                    let bg = if is_err {
                        Color32::from_rgb(148, 28, 36)
                    } else {
                        Color32::from_rgb(18, 96, 68)
                    };
                    egui::Frame::none()
                        .fill(bg)
                        .rounding(Rounding::same(10.0))
                        .stroke(Stroke::new(1.5_f32, Color32::WHITE))
                        .inner_margin(egui::Margin::symmetric(18.0, 10.0))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(&msg)
                                    .size(14.5)
                                    .strong()
                                    .color(Color32::WHITE),
                            );
                        });
                });
            ui_state.toast = Some((msg, ttl, is_err));
        }
    }
}

fn draw_top_profile_bar(ui: &mut egui::Ui, profile: &PlayerProfile) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        paint_color_dot(ui, profile.preferred_color.rgb(), 15.0);
        ui.label(RichText::new(&profile.nickname).strong().size(15.0));
        ui.separator();
        ui.label(
            RichText::new(format!("Ур. {}", profile.level(),))
                .color(Color32::from_rgb(148, 197, 255)),
        );
        paint_crown_icon(ui, 14.0);
        ui.label(RichText::new(profile.wins.to_string()).color(Color32::from_rgb(148, 197, 255)));
        ui.separator();
        paint_coin_icon(ui, 17.0);
        ui.label(
            RichText::new(format!("{} W-Coins", profile.coins))
                .strong()
                .size(15.0)
                .color(Color32::from_rgb(252, 206, 42)),
        );
    });
}

fn draw_main_menu(
    ctx: &egui::Context,
    ui_state: &mut UiState,
    match_state: &mut ClientMatchState,
    net: &mut GameNetResource,
    profile: &mut PlayerProfile,
    audio: &GameAudio,
    exit_evw: &mut EventWriter<AppExit>,
) {
    egui::TopBottomPanel::top("menu_top_bar").show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.heading(
                RichText::new("WORMS 3D: ARCHIPELAGO WARS")
                    .size(20.5)
                    .strong()
                    .color(Color32::from_rgb(56, 189, 248)),
            );
            ui.label(
                RichText::new("v1.0 Release • До 10 игроков • Radmin VPN & Dedicated Server")
                    .size(12.5)
                    .color(Color32::from_rgb(148, 163, 184)),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                draw_top_profile_bar(ui, profile);
            });
        });
    });

    egui::Window::new("ГЛАВНОЕ МЕНЮ")
        .anchor(Align2::LEFT_CENTER, EguiVec2::new(28.0, 10.0))
        .resizable(false)
        .collapsible(false)
        .max_width(476.0)
        .show(ctx, |ui| {
            ui.label(
                RichText::new("Разрушаемые 3D-острова и мосты, поднимающаяся лава/вода/снег, тактический запас ходьбы, 7 биомов, 18 пушек и 3D-гардероб!")
                    .size(12.8)
                    .color(Color32::from_rgb(190, 205, 225)),
            );
            ui.add_space(6.0);

            // Авто-обнаруженный запущенный локальный сервер `worms3d-server` (вход в 1 клик!)
            if let Some((addr, info, rtt)) = net.auto_local_server.clone() {
                egui::Frame::none()
                    .fill(Color32::from_rgba_unmultiplied(16, 82, 52, 230))
                    .stroke(Stroke::new(1.5_f32, Color32::from_rgb(52, 211, 153)))
                    .rounding(Rounding::same(9.0))
                    .inner_margin(egui::Margin::symmetric(10.0, 8.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "ОБНАРУЖЕН СЕРВЕР: «{}»",
                                        info.server_name
                                    ))
                                    .strong()
                                    .color(Color32::from_rgb(110, 231, 183)),
                                );
                                ui.label(
                                    RichText::new(format!(
                                        "{} • Игроки: {}/{} • {} • {} мс",
                                        addr,
                                        info.players_online,
                                        info.max_players,
                                        info.phase.name_ru(),
                                        rtt
                                    ))
                                    .size(11.5)
                                    .color(Color32::from_rgb(209, 250, 229)),
                                );
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("ВОЙТИ").strong().color(Color32::WHITE),
                                        )
                                        .fill(Color32::from_rgb(16, 158, 88))
                                        .min_size(EguiVec2::new(86.0, 32.0)),
                                    )
                                    .clicked()
                                {
                                    audio.trigger(|a| a.ui_click = 1.0);
                                    match net.connect_to_server(
                                        &addr,
                                        profile.nickname.clone(),
                                        profile.preferred_color,
                                        profile.loadout,
                                    ) {
                                        Ok(()) => {
                                            ui_state.lobby_nick_edit = profile.nickname.clone();
                                            match_state.screen = ScreenState::Lobby;
                                        }
                                        Err(e) => ui_state.notify(e, true),
                                    }
                                }
                            });
                        });
                    });
                ui.add_space(6.0);
            }

            // Профиль игрока (достаточная ширина поля ника без обрезки!)
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Ваш никнейм:");
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut profile.nickname)
                                .desired_width(250.0)
                                .char_limit(18),
                        )
                        .changed()
                    {
                        profile.save();
                    }
                });
                ui.add_space(3.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label("Цвет:");
                    for c in PlayerColor::ALL {
                        let selected = profile.preferred_color == c;
                        if color_swatch_button(ui, c, selected, None, EguiVec2::new(25.0, 23.0)) {
                            profile.preferred_color = c;
                            profile.save();
                            audio.trigger(|a| a.ui_click = 1.0);
                        }
                    }
                });
            });

            ui.add_space(8.0);
            ui.separator();
            ui.label(
                RichText::new("БЫСТРЫЙ БОЙ С БОТАМИ (СОЛО / ТРЕНИРОВКА)")
                    .strong()
                    .color(Color32::from_rgb(250, 204, 21)),
            );
            ui.horizontal(|ui| {
                ui.label("Ботов:");
                ui.add(egui::Slider::new(&mut ui_state.quick_bots, 1..=9));
                egui::ComboBox::from_id_source("qb_diff")
                    .width(145.0)
                    .selected_text(ui_state.quick_difficulty.name_ru())
                    .show_ui(ui, |ui| {
                        for d in [BotDifficulty::Easy, BotDifficulty::Normal, BotDifficulty::Pro] {
                            ui.selectable_value(&mut ui_state.quick_difficulty, d, d.name_ru());
                        }
                    });
            });
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_source("qb_biome")
                    .width(215.0)
                    .selected_text(ui_state.quick_biome.name_ru())
                    .show_ui(ui, |ui| {
                        for b in BiomeKind::ALL {
                            ui.selectable_value(&mut ui_state.quick_biome, b, b.name_ru());
                        }
                    });
                egui::ComboBox::from_id_source("qb_mode")
                    .width(220.0)
                    .selected_text(ui_state.quick_mode.name_ru())
                    .show_ui(ui, |ui| {
                        for m in GameMode::ALL {
                            ui.selectable_value(&mut ui_state.quick_mode, m, m.name_ru());
                        }
                    });
            });
            ui.horizontal(|ui| {
                ui.label("Тип арены:");
                egui::ComboBox::from_id_source("qb_layout")
                    .selected_text(ui_state.quick_layout.name_ru())
                    .show_ui(ui, |ui| {
                        for layout in ArenaLayout::ALL {
                            ui.selectable_value(&mut ui_state.quick_layout, layout, layout.name_ru());
                        }
                    });
            });

            if ui
                .add_sized(
                    [452.0, 40.0],
                    egui::Button::new(
                        RichText::new("НАЧАТЬ БЫСТРЫЙ 3D-БОЙ")
                            .size(15.5)
                            .strong()
                            .color(Color32::WHITE),
                    )
                    .fill(Color32::from_rgb(22, 148, 72)),
                )
                .clicked()
            {
                audio.trigger(|a| a.ui_click = 1.0);
                let mut st = MatchSettings::default();
                st.biome = ui_state.quick_biome;
                st.arena_layout = ui_state.quick_layout;
                st.mode = ui_state.quick_mode;
                st.max_players = (ui_state.quick_bots + 1).clamp(2, 10);
                match net.host_and_connect(
                    0,
                    None,
                    st,
                    profile.nickname.clone(),
                    profile.preferred_color,
                    profile.loadout,
                    None,
                    None,
                    true,
                    false,
                ) {
                    Ok(()) => {
                        if let Some(hs) = &net.hosted_server {
                            let diff_slug = match ui_state.quick_difficulty {
                                BotDifficulty::Easy => "easy",
                                BotDifficulty::Normal => "normal",
                                BotDifficulty::Pro => "pro",
                            };
                            for _ in 0..ui_state.quick_bots {
                                let _ = hs.execute_command(format!("add_bot {}", diff_slug));
                            }
                            let _ = hs.execute_command("force_start");
                        }
                        match_state.screen = ScreenState::Lobby;
                    }
                    Err(e) => ui_state.notify(e, true),
                }
            }

            ui.add_space(8.0);
            ui.separator();
            ui.label(
                RichText::new("СЕТЕВАЯ ИГРА")
                    .strong()
                    .color(Color32::from_rgb(56, 189, 248)),
            );
            if ui
                .add_sized(
                    [452.0, 44.0],
                    egui::Button::new(RichText::new("СПИСОК СЕРВЕРОВ И СЕССИЙ").size(15.0).strong())
                        .fill(Color32::from_rgb(72, 78, 145)),
                )
                .clicked()
            {
                audio.trigger(|a| a.ui_click = 1.0);
                ui_state.directory_url_input = std::env::var("WORMS3D_DIRECTORY_URL")
                    .unwrap_or_else(|_| DEFAULT_DIRECTORY_URL.to_string());
                net.request_directory_sessions(&ui_state.directory_url_input);
                match_state.screen = ScreenState::ServerBrowser;
            }

            ui.add_space(4.0);
            if ui
                .add_sized(
                    [452.0, 38.0],
                    egui::Button::new(
                        RichText::new("СОЗДАТЬ ЛОКАЛЬНЫЙ СЕРВЕР (LAN / RADMIN)")
                            .size(14.0)
                            .strong(),
                    )
                    .fill(Color32::from_rgb(16, 108, 178)),
                )
                .clicked()
            {
                audio.trigger(|a| a.ui_click = 1.0);
                ui_state.detected_ips = detect_network_endpoints();
                match_state.screen = ScreenState::HostSetup;
            }

            ui.add_space(8.0);
            ui.separator();

            if ui
                .add_sized(
                    [452.0, 38.0],
                    egui::Button::new(
                        RichText::new("Магазин и 3D-Гардероб (Скины, Шапки, Одежда, Пушки)")
                            .size(14.5)
                            .strong(),
                    )
                    .fill(Color32::from_rgb(138, 72, 16)),
                )
                .clicked()
            {
                audio.trigger(|a| a.ui_click = 1.0);
                ui_state.return_to_lobby_from_shop = false;
                match_state.screen = ScreenState::ShopWardrobe;
            }

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.checkbox(&mut profile.audio_enabled, "Звук").changed() {
                    audio.trigger(|a| a.enabled = profile.audio_enabled);
                    profile.save();
                }
                if ui
                    .add(
                        egui::Slider::new(&mut profile.master_volume, 0.0..=1.0)
                            .show_value(false),
                    )
                    .changed()
                {
                    audio.trigger(|a| a.master_vol = profile.master_volume);
                    profile.save();
                }
                if ui
                    .checkbox(&mut profile.follow_projectile_cam, "Слежение за ракетой")
                    .changed()
                {
                    profile.save();
                }
            });

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui
                    .add_sized([280.0, 32.0], egui::Button::new("Правила и Управление"))
                    .clicked()
                {
                    ui_state.show_rules_modal = true;
                }
                if ui
                    .add_sized(
                        [164.0, 32.0],
                        egui::Button::new("Выход из игры").fill(Color32::from_rgb(92, 26, 32)),
                    )
                    .clicked()
                {
                    exit_evw.send(AppExit::Success);
                }
            });
        });
}

fn draw_rules_modal(ctx: &egui::Context, ui_state: &mut UiState) {
    egui::Window::new("ПРАВИЛА ИГРЫ И УПРАВЛЕНИЕ — WORMS 3D")
        .anchor(Align2::CENTER_CENTER, EguiVec2::ZERO)
        .resizable(false)
        .collapsible(false)
        .fixed_size(EguiVec2::new(650.0, 470.0))
        .show(ctx, |ui| {
            egui::ScrollArea::vertical().max_height(400.0).show(ui, |ui| {
                ui.strong("1. Острова, Мосты и Подъём жидкости");
                ui.label("• У каждого игрока (от 2 до 10) генерируется личный 3D-остров, соединённый мостами с соседями и Центральным Островом.");
                ui.label("• Архитектура арены гарантирует свободные прострелы между любыми островами. Внизу плещется вода, лава, ледяной снег, зыбучий песок или кислота, уровень которых растёт со временем по настройкам матча!");
                ui.add_space(6.0);

                ui.strong("2. Ограничение ходьбы, Разогрев супероружия и Ранения");
                ui.label("• Запас ходьбы (по умолчанию 14 м за ход) ограничивает пеший бег и прыжки, делая мосты, Джетпак и Телепорт стратегически важными. Когда шаги кончились, вы всё ещё можете крутить прицел и стрелять!");
                ui.label("• После выстрела или укладки Динамита/Мины даётся тактический запас отхода (до 5.5 м), чтобы успеть спрятаться за укрытие.");
                ui.label("• Ранение червячка на его собственном активном ходу (падение с высоты или подрыв на чужой мине) срывает его ход!");
                ui.label("• Супероружие (Святая граната, Банановая бомба, Авиаудар, Метеориты) открывается после раундов разогрева.");
                ui.add_space(6.0);

                ui.strong("3. Клавиши управления в 3D-бою");
                ui.label("• WASD — ходьба по острову/мостам и полёт на Джетпаке");
                ui.label("• Пробел — прыжок вперёд (или тяга вверх на Джетпаке) | Backspace — высокое сальто назад");
                ui.label("• ПКМ + мышь (или Стрелки) — вращение камеры и наведение прицела вверх/вниз/влево/вправо");
                ui.label("• ЛКМ или Enter — зажать для заряда силы (Базука/Гранаты) или кликнуть для выстрела/целеуказания");
                ui.label("• 1 / 2 / 3 — переключение 3D-камер (Прицел / Орбита / Панорама) | F1..F5 — таймер гранат | R — поворот Балки | Tab — скрыть панель арсенала");
                ui.add_space(6.0);

                ui.strong("4. Игра по сети (Radmin VPN и Выделенный сервер)");
                ui.label("• Radmin VPN: войдите с друзьями в одну сеть Radmin VPN, нажмите «Создать онлайн-сервер» и отправьте друзьям адрес 26.x.x.x:7777.");
                ui.label("• Выделенный сервер: запустите `worms3d-server --mode both --port 7777 --web-port 7780` на VPS или локально — управление доступно и через терминал, и через браузер по http://IP:7780.");
            });
            ui.separator();
            if ui
                .add_sized([ui.available_width(), 34.0], egui::Button::new("Закрыть справку"))
                .clicked()
            {
                ui_state.show_rules_modal = false;
            }
        });
}

fn draw_host_setup(
    ctx: &egui::Context,
    ui_state: &mut UiState,
    match_state: &mut ClientMatchState,
    net: &mut GameNetResource,
    profile: &PlayerProfile,
    audio: &GameAudio,
) {
    egui::Window::new("СОЗДАНИЕ СЕРВЕРА (RADMIN VPN / LAN / ВЕБ-ПАНЕЛЬ)")
        .anchor(Align2::CENTER_CENTER, EguiVec2::ZERO)
        .resizable(false)
        .collapsible(false)
        .fixed_size(EguiVec2::new(670.0, 605.0))
        .show(ctx, |ui| {
            ui.label(
                RichText::new("Сервер принимает подключения сразу на всех сетевых адаптерах (0.0.0.0): друзья подключаются через Radmin VPN, локальную сеть или по прямому IP!")
                    .color(Color32::from_rgb(180, 205, 235)),
            );
            ui.add_space(6.0);

            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Название сервера:");
                    ui.add(
                        egui::TextEdit::singleline(&mut ui_state.host_settings.server_name)
                            .desired_width(360.0),
                    );
                });
                ui.horizontal(|ui| {
                    ui.label("Игровой TCP-порт:");
                    ui.add(
                        egui::TextEdit::singleline(&mut ui_state.host_port_input)
                            .desired_width(80.0),
                    );
                    ui.separator();
                    ui.checkbox(
                        &mut ui_state.host_enable_web,
                        "Включить Веб-панель по IP:PORT",
                    );
                    if ui_state.host_enable_web {
                        ui.label("Веб-порт:");
                        ui.add(
                            egui::TextEdit::singleline(&mut ui_state.host_web_port_input)
                                .desired_width(80.0),
                        );
                    }
                });
                ui.checkbox(
                    &mut ui_state.host_reuse_running_server,
                    "Если на этом порту уже запущен локальный worms3d-server — сразу войти в его лобби (без конфликта портов!)",
                );
                ui.horizontal(|ui| {
                    ui.label("Публичный каталог:");
                    ui.add(egui::TextEdit::singleline(&mut ui_state.host_directory_url_input)
                        .hint_text("https://arena.example.ru")
                        .desired_width(425.0));
                });
                ui.horizontal(|ui| {
                    ui.label("Адрес сессии:");
                    ui.add(egui::TextEdit::singleline(&mut ui_state.host_public_addr_input)
                        .hint_text("game.example.ru:7777")
                        .desired_width(425.0));
                });
                ui.horizontal(|ui| {
                    ui.label("Максимум игроков:");
                    ui.add(egui::Slider::new(
                        &mut ui_state.host_settings.max_players,
                        2..=10,
                    ));
                });
            });

            ui.add_space(6.0);
            ui.label(
                RichText::new("Обнаруженные адреса вашего ПК (отправьте друзьям в Radmin VPN / Discord):")
                    .strong(),
            );
            // При занятом запрошенном порте сервер автоматически выбирает свободный.
            // Друзьям нужно сообщать фактический порт, на котором он слушает.
            let port_num = net
                .hosted_server
                .as_ref()
                .map(|server| server.game_port)
                .unwrap_or_else(|| ui_state
                .host_port_input
                .parse::<u16>()
                .unwrap_or(DEFAULT_GAME_PORT));
            let detected_ips = ui_state.detected_ips.clone();
            let mut copied_address = None;
            egui::Frame::group(ui.style()).show(ui, |ui| {
                for ep in &detected_ips {
                    let full_addr = format!("{}:{}", ep.ip, port_num);
                    ui.horizontal(|ui| {
                        let col = if ep.is_vpn {
                            Color32::from_rgb(74, 222, 128)
                        } else {
                            Color32::from_rgb(148, 197, 255)
                        };
                        ui.colored_label(col, format!("• {}", ep.label));
                        ui.monospace(&full_addr);
                        if ui.small_button("Копировать").clicked() {
                            ui.output_mut(|o| o.copied_text = full_addr.clone());
                            copied_address = Some(full_addr.clone());
                        }
                    });
                }
            });
            if let Some(address) = copied_address {
                ui_state.notify(format!("Скопировано: {}", address), false);
            }

            ui.add_space(6.0);
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.label(
                    RichText::new("Автономный выделенный сервер на VPS / Linux / в терминале:")
                        .strong()
                        .color(Color32::from_rgb(250, 204, 21)),
                );
                ui.label("Запускает сервер с интерактивным терминалом CLI и Веб-сайтом управления по IP:PORT:");
                ui.monospace("worms3d-server --mode both --port 7777 --web-port 7780");
            });

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui
                    .add_sized([165.0, 38.0], egui::Button::new("Назад в меню"))
                    .clicked()
                {
                    match_state.screen = ScreenState::MainMenu;
                }
                if ui
                    .add_sized(
                        [475.0, 38.0],
                        egui::Button::new(
                            RichText::new("ОТКРЫТЬ СЕРВЕР И ВОЙТИ В ЛОББИ")
                                .size(15.5)
                                .strong()
                                .color(Color32::WHITE),
                        )
                        .fill(Color32::from_rgb(22, 148, 72)),
                    )
                    .clicked()
                {
                    audio.trigger(|a| a.ui_click = 1.0);
                    let gp = ui_state
                        .host_port_input
                        .trim()
                        .parse::<u16>()
                        .unwrap_or(DEFAULT_GAME_PORT);
                    let wp = if ui_state.host_enable_web {
                        Some(
                            ui_state
                                .host_web_port_input
                                .trim()
                                .parse::<u16>()
                                .unwrap_or(DEFAULT_WEB_PORT),
                        )
                    } else {
                        None
                    };
                    match net.host_and_connect(
                        gp,
                        wp,
                        ui_state.host_settings.clone(),
                        profile.nickname.clone(),
                        profile.preferred_color,
                        profile.loadout,
                        nonempty(&ui_state.host_directory_url_input),
                        nonempty(&ui_state.host_public_addr_input),
                        false,
                        ui_state.host_reuse_running_server,
                    ) {
                        Ok(()) => {
                            ui_state.lobby_nick_edit = profile.nickname.clone();
                            match_state.screen = ScreenState::Lobby;
                        }
                        Err(e) => ui_state.notify(e, true),
                    }
                }
            });
        });
}

fn draw_server_browser(
    ctx: &egui::Context,
    ui_state: &mut UiState,
    match_state: &mut ClientMatchState,
    net: &mut GameNetResource,
    profile: &PlayerProfile,
    audio: &GameAudio,
) {
    egui::Window::new("СЕТЕВАЯ ИГРА — СПИСОК СЕРВЕРОВ")
        .anchor(Align2::CENTER_CENTER, EguiVec2::ZERO)
        .resizable(true)
        .collapsible(false)
        .default_size(EguiVec2::new(760.0, 560.0))
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                if ui.button("Обновить список").clicked() {
                    audio.trigger(|a| a.ui_click = 1.0);
                    net.request_directory_sessions(&ui_state.directory_url_input);
                }
                if ui.button("Создать сервер").clicked() {
                    audio.trigger(|a| a.ui_click = 1.0);
                    ui_state.detected_ips = detect_network_endpoints();
                    match_state.screen = ScreenState::HostSetup;
                }
                if ui.button("Подключиться по имени / адресу").clicked() {
                    audio.trigger(|a| a.ui_click = 1.0);
                    match_state.screen = ScreenState::JoinServer;
                }
            });
            ui.label("Локальная сеть/Radmin — кнопка в главном меню. VPS-сессии работают через общий серверный пул.");
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Название новой VPS-сессии:");
                    ui.add(
                        egui::TextEdit::singleline(&mut ui_state.remote_session_name)
                            .desired_width(250.0)
                            .char_limit(40),
                    );
                    if ui
                        .add_enabled(
                            !net.remote_create_loading,
                            egui::Button::new(if net.remote_create_loading {
                                "Запускаю…"
                            } else {
                                "Создать на VPS"
                            }),
                        )
                        .clicked()
                    {
                        audio.trigger(|a| a.ui_click = 1.0);
                        net.request_remote_session(
                            &ui_state.directory_url_input,
                            &ui_state.remote_session_name,
                        );
                    }
                });
                ui.label("На VPS одновременно доступно ограниченное число игровых мест.");
            });
            ui.separator();
            if net.directory_loading {
                ui.spinner();
                ui.label("Загружаю список сессий…");
            } else if let Some(error) = &net.directory_error {
                ui.colored_label(Color32::LIGHT_RED, error);
            } else if net.directory_sessions.is_empty() {
                ui.label("Активных сессий нет. Нажмите «Обновить» или подключитесь по адресу вручную.");
            }
            egui::ScrollArea::vertical().max_height(390.0).show(ui, |ui| {
                for session in net.directory_sessions.clone() {
                    let compatible = session.protocol_version == PROTOCOL_VERSION;
                    egui::Frame::group(ui.style()).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.label(RichText::new(&session.server_name).strong().size(16.0));
                                ui.label(format!(
                                    "{} • {} • {} • {}/{} • {}",
                                    session.mode.name_ru(),
                                    session.biome.name_ru(),
                                    session.arena_layout.name_ru(),
                                    session.players_online,
                                    session.max_players,
                                    session.phase.name_ru(),
                                ));
                                if !compatible {
                                    ui.colored_label(
                                        Color32::LIGHT_RED,
                                        format!("Несовместимая версия протокола {}", session.protocol_version),
                                    );
                                }
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.add_enabled(compatible, egui::Button::new("Подключиться")).clicked() {
                                    audio.trigger(|a| a.ui_click = 1.0);
                                    match net.connect_to_server(
                                        &session.address,
                                        profile.nickname.clone(),
                                        profile.preferred_color,
                                        profile.loadout,
                                    ) {
                                        Ok(()) => match_state.screen = ScreenState::Lobby,
                                        Err(error) => ui_state.notify(error, true),
                                    }
                                }
                            });
                        });
                    });
                    ui.add_space(4.0);
                }
            });
            ui.separator();
            if ui.button("Назад в меню").clicked() {
                match_state.screen = ScreenState::MainMenu;
            }
        });
}

fn draw_join_server(
    ctx: &egui::Context,
    ui_state: &mut UiState,
    match_state: &mut ClientMatchState,
    net: &mut GameNetResource,
    profile: &mut PlayerProfile,
    audio: &GameAudio,
) {
    egui::Window::new("ПОДКЛЮЧЕНИЕ К СЕРВЕРУ")
        .anchor(Align2::CENTER_CENTER, EguiVec2::ZERO)
        .resizable(false)
        .collapsible(false)
        .fixed_size(EguiVec2::new(670.0, 525.0))
        .show(ctx, |ui| {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Ваш никнейм (проверяется на дубликаты):");
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut profile.nickname)
                                .desired_width(240.0)
                                .char_limit(18),
                        )
                        .changed()
                    {
                        profile.save();
                    }
                });
                ui.add_space(3.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label("Желаемый цвет:");
                    for c in PlayerColor::ALL {
                        let sel = profile.preferred_color == c;
                        if color_swatch_button(ui, c, sel, None, EguiVec2::new(25.0, 23.0)) {
                            profile.preferred_color = c;
                            profile.save();
                        }
                    }
                });
            });

            ui.add_space(8.0);
            ui.label(
                RichText::new(
                    "Имя сервера (например, game.clashcloud.dev; порт по умолчанию — 7777):",
                )
                .strong(),
            );
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut ui_state.join_addr_input)
                        .desired_width(330.0)
                        .font(FontId::monospace(15.0)),
                );
                if ui
                    .add_enabled(
                        !net.probing_in_progress,
                        egui::Button::new("Проверить пинг"),
                    )
                    .clicked()
                {
                    net.start_probe(&ui_state.join_addr_input);
                }
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("Подключиться").strong().color(Color32::WHITE),
                        )
                        .fill(Color32::from_rgb(16, 128, 196)),
                    )
                    .clicked()
                {
                    audio.trigger(|a| a.ui_click = 1.0);
                    match net.connect_to_server(
                        &ui_state.join_addr_input,
                        profile.nickname.clone(),
                        profile.preferred_color,
                        profile.loadout,
                    ) {
                        Ok(()) => {
                            ui_state.lobby_nick_edit = profile.nickname.clone();
                            match_state.screen = ScreenState::Lobby;
                        }
                        Err(e) => ui_state.notify(e, true),
                    }
                }
            });

            if let Some(pr) = &net.latest_probe {
                egui::Frame::group(ui.style()).show(ui, |ui| match &pr.outcome {
                    Ok((info, rtt)) => {
                        ui.colored_label(
                            Color32::from_rgb(74, 222, 128),
                            format!(
                                "[ОНЛАЙН] {} ({}) — Пинг: {} мс | Игроки: {}/{} | {} | {} | {}",
                                info.server_name,
                                pr.address,
                                rtt,
                                info.players_online,
                                info.max_players,
                                info.mode.name_ru(),
                                info.biome.name_ru(),
                                info.phase.name_ru()
                            ),
                        );
                    }
                    Err(e) => {
                        ui.colored_label(
                            Color32::from_rgb(248, 113, 113),
                            format!("[ОФЛАЙН] {} — {}", pr.address, e),
                        );
                    }
                });
            }

            ui.add_space(10.0);
            ui.label(
                RichText::new("Избранные серверы (Radmin VPN / Выделенные серверы):").strong(),
            );
            egui::Frame::group(ui.style()).show(ui, |ui| {
                let mut remove_idx = None;
                let mut select_addr = None;
                let mut connect_now = None;
                for (idx, srv) in profile.saved_servers.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.strong(&srv.title);
                        ui.monospace(&srv.address);
                        if ui.small_button("Выбрать").clicked() {
                            select_addr = Some(srv.address.clone());
                        }
                        if ui.small_button("Пинг").clicked() {
                            select_addr = Some(srv.address.clone());
                            net.start_probe(&srv.address);
                        }
                        if ui.small_button("Войти").clicked() {
                            connect_now = Some(srv.address.clone());
                        }
                        if ui.small_button("Удалить").clicked() {
                            remove_idx = Some(idx);
                        }
                    });
                }
                if let Some(a) = select_addr {
                    ui_state.join_addr_input = a;
                }
                if let Some(idx) = remove_idx {
                    profile.saved_servers.remove(idx);
                    profile.save();
                }
                if let Some(addr) = connect_now {
                    ui_state.join_addr_input = addr.clone();
                    match net.connect_to_server(
                        &addr,
                        profile.nickname.clone(),
                        profile.preferred_color,
                        profile.loadout,
                    ) {
                        Ok(()) => {
                            ui_state.lobby_nick_edit = profile.nickname.clone();
                            match_state.screen = ScreenState::Lobby;
                        }
                        Err(e) => ui_state.notify(e, true),
                    }
                }

                ui.separator();
                ui.horizontal(|ui| {
                    ui.label("Название:");
                    ui.add(
                        egui::TextEdit::singleline(&mut ui_state.fav_title_input)
                            .desired_width(180.0),
                    );
                    if ui.button("+ Сохранить текущий IP в избранное").clicked()
                    {
                        profile.saved_servers.push(SavedServerEntry {
                            title: ui_state.fav_title_input.clone(),
                            address: ui_state.join_addr_input.clone(),
                        });
                        profile.save();
                    }
                });
            });

            ui.add_space(12.0);
            if ui
                .add_sized([190.0, 36.0], egui::Button::new("Назад в главное меню"))
                .clicked()
            {
                match_state.screen = ScreenState::MainMenu;
            }
        });
}

fn draw_lobby(
    ctx: &egui::Context,
    ui_state: &mut UiState,
    match_state: &mut ClientMatchState,
    net: &mut GameNetResource,
    profile: &mut PlayerProfile,
    audio: &GameAudio,
) {
    let my_id = net.my_player_id();
    let is_host = net.am_i_host();
    let lobby = net.lobby.clone();
    let all_players_ready =
        lobby.players.len() >= 2 && lobby.players.iter().all(|p| p.is_bot || p.ready);

    egui::TopBottomPanel::top("lobby_header").show(ctx, |ui| {
        ui.horizontal(|ui| {
            if ui.button("Выйти из лобби").clicked() {
                net.disconnect();
                match_state.screen = ScreenState::MainMenu;
                return;
            }
            ui.separator();
            ui.heading(
                RichText::new(format!("ЛОББИ: {}", lobby.settings.server_name))
                    .color(Color32::from_rgb(56, 189, 248)),
            );
            ui.label(format!(
                "({}/{} участников)",
                lobby.players.len(),
                lobby.settings.max_players
            ));
            if let Some(conn) = &net.conn {
                ui.separator();
                ui.monospace(format!("{} ({} мс)", conn.server_addr, conn.ping_ms));
            }
            if let Some(web_url) = net.hosted_web_url() {
                ui.separator();
                ui.colored_label(
                    Color32::from_rgb(74, 222, 128),
                    format!("Веб-панель: {}", web_url),
                );
                if ui.small_button("Копировать URL").clicked() {
                    ui.output_mut(|o| o.copied_text = web_url);
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("3D-Гардероб и Магазин").clicked() {
                    ui_state.return_to_lobby_from_shop = true;
                    match_state.screen = ScreenState::ShopWardrobe;
                }
                draw_top_profile_bar(ui, profile);
            });
        });
    });

    egui::CentralPanel::default()
        .frame(egui::Frame::none().inner_margin(egui::Margin::same(12.0)))
        .show(ctx, |ui| {
            ui.columns(2, |cols| {
                // ================= ЛЕВАЯ КОЛОНКА: ПРОФИЛЬ, СПИСОК ИГРОКОВ И ЧАТ =================
                egui::Frame::window(&ctx.style()).show(&mut cols[0], |ui| {
                    ui.heading("Ваш боец, Цвет и Защита от дубликатов");
                    let my_entry = lobby.players.iter().find(|p| Some(p.id) == my_id);
                    let cur_color = my_entry
                        .map(|p| p.color)
                        .unwrap_or(profile.preferred_color);
                    let cur_team = my_entry.map(|p| p.team).unwrap_or(0);
                    let cur_ready = my_entry.map(|p| p.ready).unwrap_or(true);

                    ui.horizontal(|ui| {
                        ui.label("Ник:");
                        ui.add(
                            egui::TextEdit::singleline(&mut ui_state.lobby_nick_edit)
                                .desired_width(185.0)
                                .char_limit(18),
                        );
                        if ui.button("Применить ник").clicked() {
                            net.send(ClientPacket::UpdateProfile {
                                nickname: ui_state.lobby_nick_edit.clone(),
                                color: cur_color,
                                team: cur_team,
                                cosmetics: profile.loadout,
                            });
                            profile.nickname = ui_state.lobby_nick_edit.clone();
                            profile.save();
                        }
                        let ready_btn = egui::Button::new(if cur_ready {
                            "Готов [ОК]"
                        } else {
                            "Не готов"
                        })
                        .fill(if cur_ready {
                            Color32::from_rgb(20, 128, 68)
                        } else {
                            Color32::from_rgb(92, 62, 20)
                        });
                        if ui.add(ready_btn).clicked() {
                            net.send(ClientPacket::SetReady { ready: !cur_ready });
                        }
                    });

                    // Палитра из 12 цветов с векторной галочкой и замком для занятых цветов!
                    ui.add_space(3.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Цвет:");
                        for c in PlayerColor::ALL {
                            let owner = lobby
                                .players
                                .iter()
                                .find(|p| p.color == c && Some(p.id) != my_id)
                                .map(|p| p.nickname.as_str());
                            let is_mine = cur_color == c;
                            if color_swatch_button(
                                ui,
                                c,
                                is_mine,
                                owner,
                                EguiVec2::new(27.0, 24.0),
                            ) {
                                audio.trigger(|a| a.ui_click = 1.0);
                                profile.preferred_color = c;
                                profile.save();
                                net.send(ClientPacket::UpdateProfile {
                                    nickname: my_entry
                                        .map(|p| p.nickname.clone())
                                        .unwrap_or_else(|| profile.nickname.clone()),
                                    color: c,
                                    team: cur_team,
                                    cosmetics: profile.loadout,
                                });
                            }
                        }
                    });

                    if lobby.settings.mode == GameMode::Teams {
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Команда:");
                            for t in 0..lobby.settings.team_count {
                                let sel = cur_team == t;
                                if ui.selectable_label(sel, team_name_ru(t)).clicked() {
                                    net.send(ClientPacket::UpdateProfile {
                                        nickname: my_entry
                                            .map(|p| p.nickname.clone())
                                            .unwrap_or_else(|| profile.nickname.clone()),
                                        color: cur_color,
                                        team: t,
                                        cosmetics: profile.loadout,
                                    });
                                }
                            }
                        });
                    }

                    ui.separator();
                    ui.horizontal_wrapped(|ui| {
                        ui.strong(format!(
                            "Слоты островов ({}/{})",
                            lobby.players.len(),
                            lobby.settings.max_players
                        ));
                        if is_host {
                            if ui.small_button("+ Бот (Новичок)").clicked() {
                                net.send(ClientPacket::AddBot {
                                    difficulty: BotDifficulty::Easy,
                                });
                            }
                            if ui.small_button("+ Бот (Тактик)").clicked() {
                                net.send(ClientPacket::AddBot {
                                    difficulty: BotDifficulty::Normal,
                                });
                            }
                            if ui.small_button("+ Бот (Профи)").clicked() {
                                net.send(ClientPacket::AddBot {
                                    difficulty: BotDifficulty::Pro,
                                });
                            }
                            if ui.small_button("- Убрать бота").clicked() {
                                net.send(ClientPacket::RemoveBot);
                            }
                        }
                    });

                    egui::ScrollArea::vertical()
                        .id_source("lobby_players_scroll")
                        .max_height(195.0)
                        .show(ui, |ui| {
                            for (idx, p) in lobby.players.iter().enumerate() {
                                ui.horizontal(|ui| {
                                    ui.monospace(format!("Остров #{:<2}", idx + 1));
                                    paint_color_dot(ui, p.color.rgb(), 14.0);
                                    ui.strong(&p.nickname);
                                    if lobby.settings.mode == GameMode::Teams {
                                        ui.colored_label(
                                            rgb_to_c32(team_color_rgb(p.team)),
                                            format!("[К{}]", p.team + 1),
                                        );
                                    }
                                    ui.label(
                                        RichText::new(format!(
                                            "({} / {})",
                                            p.cosmetics.hat.name_ru(),
                                            p.cosmetics.weapon_skin.name_ru()
                                        ))
                                        .size(11.5)
                                        .color(Color32::from_rgb(156, 172, 194)),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if p.is_bot {
                                                ui.colored_label(
                                                    Color32::from_rgb(148, 197, 255),
                                                    format!("[ИИ: {}]", p.bot_difficulty.name_ru()),
                                                );
                                            } else if p.is_host {
                                                ui.colored_label(
                                                    Color32::from_rgb(252, 211, 77),
                                                    "ХОСТ",
                                                );
                                                paint_crown_icon(ui, 13.0);
                                            } else if p.ready {
                                                ui.colored_label(
                                                    Color32::from_rgb(74, 222, 128),
                                                    "Готов",
                                                );
                                            } else {
                                                ui.label("Ожидание...");
                                            }
                                        },
                                    );
                                });
                            }
                        });

                    ui.separator();
                    ui.strong("Чат лобби и системный журнал");
                    egui::ScrollArea::vertical()
                        .id_source("lobby_chat_scroll")
                        .stick_to_bottom(true)
                        .max_height(135.0)
                        .show(ui, |ui| {
                            for entry in &lobby.chat {
                                ui.horizontal_wrapped(|ui| {
                                    ui.colored_label(
                                        rgb_to_c32(entry.color_rgb),
                                        format!("{}:", entry.sender),
                                    );
                                    ui.label(&entry.text);
                                });
                            }
                        });

                    ui.horizontal(|ui| {
                        let resp = ui.add(
                            egui::TextEdit::singleline(&mut ui_state.chat_input)
                                .hint_text("Написать сообщение в лобби...")
                                .desired_width(ui.available_width() - 95.0),
                        );
                        let enter =
                            resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if ui.button("Отправить").clicked() || enter {
                            let txt = ui_state.chat_input.trim().to_string();
                            if !txt.is_empty() {
                                net.send(ClientPacket::SendChat { text: txt });
                                ui_state.chat_input.clear();
                            }
                        }
                    });
                });

                // ================= ПРАВАЯ КОЛОНКА: ПОЛНЫЕ ПРАВИЛА БОЯ, ХОДЬБЫ, БИОМА И ЖИДКОСТИ =================
                egui::Frame::window(&ctx.style()).show(&mut cols[1], |ui| {
                    ui.heading("Правила матча, Запас ходьбы, Биом и Жидкости");
                    let mut s = lobby.settings.clone();
                    let mut changed = false;

                    egui::ScrollArea::vertical()
                        .id_source("lobby_rules_scroll")
                        .max_height(ui.available_height() - 62.0)
                        .show(ui, |ui| {
                            ui.add_enabled_ui(is_host, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label("Режим игры:");
                                    egui::ComboBox::from_id_source("lob_mode")
                                        .width(245.0)
                                        .selected_text(s.mode.name_ru())
                                        .show_ui(ui, |ui| {
                                            for m in GameMode::ALL {
                                                if ui
                                                    .selectable_value(&mut s.mode, m, m.name_ru())
                                                    .changed()
                                                {
                                                    changed = true;
                                                }
                                            }
                                        });
                                    if s.mode == GameMode::Teams {
                                        ui.label("Команд:");
                                        changed |=
                                            ui.add(egui::Slider::new(&mut s.team_count, 2..=5)).changed();
                                    }
                                });
                                ui.label(
                                    RichText::new(s.mode.desc_ru())
                                        .size(11.5)
                                        .color(Color32::from_rgb(156, 176, 204)),
                                );

                                ui.separator();
                                ui.horizontal(|ui| {
                                    ui.label("Биом карты:");
                                    egui::ComboBox::from_id_source("lob_biome")
                                        .width(235.0)
                                        .selected_text(s.biome.name_ru())
                                        .show_ui(ui, |ui| {
                                            for b in BiomeKind::ALL {
                                                if ui
                                                    .selectable_value(&mut s.biome, b, b.name_ru())
                                                    .changed()
                                                {
                                                    changed = true;
                                                }
                                            }
                                        });
                                    changed |=
                                        ui.checkbox(&mut s.random_biome, "Случайный биом").changed();
                                });
                                ui.horizontal(|ui| {
                                    ui.label("Тип арены:");
                                    egui::ComboBox::from_id_source("lob_layout")
                                        .selected_text(s.arena_layout.name_ru())
                                        .show_ui(ui, |ui| {
                                            for layout in ArenaLayout::ALL {
                                                if ui
                                                    .selectable_value(
                                                        &mut s.arena_layout,
                                                        layout,
                                                        layout.name_ru(),
                                                    )
                                                    .changed()
                                                {
                                                    changed = true;
                                                }
                                            }
                                        });
                                });
                                ui.label(
                                    RichText::new(format!(
                                        "{} • Погода: {}",
                                        s.biome.subtitle_ru(),
                                        s.biome.weather().name_ru()
                                    ))
                                    .size(11.5)
                                    .color(Color32::from_rgb(148, 197, 255)),
                                );
                                changed |= ui
                                    .checkbox(
                                        &mut s.bridges_enabled,
                                        "Строить разрушаемые 3D-мосты между островами и Центром",
                                    )
                                    .changed();

                                ui.separator();
                                ui.label(
                                    RichText::new("ОГРАНИЧЕНИЕ ХОДЬБЫ И ТАКТИЧЕСКИЕ ОГРАНИЧЕНИЯ")
                                        .strong()
                                        .color(Color32::from_rgb(74, 222, 128)),
                                );
                                changed |= ui
                                    .checkbox(
                                        &mut s.walk_limit_enabled,
                                        "Ограничить дальность пешей ходьбы за один ход",
                                    )
                                    .changed();
                                if s.walk_limit_enabled {
                                    ui.horizontal(|ui| {
                                        ui.label("Запас шагов (м):");
                                        changed |= ui
                                            .add(egui::Slider::new(
                                                &mut s.walk_budget_meters,
                                                5.0..=40.0,
                                            ))
                                            .changed();
                                        if ui.small_button("9м").clicked() {
                                            s.walk_budget_meters = 9.0;
                                            changed = true;
                                        }
                                        if ui.small_button("14м").clicked() {
                                            s.walk_budget_meters = 14.0;
                                            changed = true;
                                        }
                                        if ui.small_button("24м").clicked() {
                                            s.walk_budget_meters = 24.0;
                                            changed = true;
                                        }
                                    });
                                }
                                ui.horizontal(|ui| {
                                    ui.label("Разогрев супероружия (раундов):");
                                    changed |= ui
                                        .add(egui::Slider::new(&mut s.warmup_rounds, 0..=4))
                                        .changed();
                                });
                                ui.horizontal(|ui| {
                                    ui.label("Внезапная смерть с раунда (0=выкл):");
                                    changed |= ui
                                        .add(egui::Slider::new(&mut s.sudden_death_round, 0..=25))
                                        .changed();
                                });

                                ui.separator();
                                ui.label(
                                    RichText::new("ЖИДКОСТЬ ВНИЗУ И ПОДЪЁМ УРОВНЯ СО ВРЕМЕНЕМ")
                                        .strong()
                                        .color(Color32::from_rgb(251, 146, 60)),
                                );
                                ui.horizontal(|ui| {
                                    ui.label("Внизу карты:");
                                    egui::ComboBox::from_id_source("lob_liq")
                                        .width(240.0)
                                        .selected_text(s.liquid_setting.name_ru())
                                        .show_ui(ui, |ui| {
                                            for opt in LiquidSetting::OPTIONS {
                                                if ui
                                                    .selectable_value(
                                                        &mut s.liquid_setting,
                                                        opt,
                                                        opt.name_ru(),
                                                    )
                                                    .changed()
                                                {
                                                    changed = true;
                                                }
                                            }
                                        });
                                });
                                changed |= ui
                                    .checkbox(
                                        &mut s.liquid_rise_enabled,
                                        "Поднимать уровень воды / лавы / снега / песка со временем",
                                    )
                                    .changed();
                                if s.liquid_rise_enabled {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label("Режим:");
                                        for rm in LiquidRiseMode::ALL {
                                            if ui
                                                .selectable_value(
                                                    &mut s.liquid_rise_mode,
                                                    rm,
                                                    rm.name_ru(),
                                                )
                                                .changed()
                                            {
                                                changed = true;
                                            }
                                        }
                                    });
                                    ui.horizontal(|ui| {
                                        ui.label("Старт с хода #:");
                                        changed |= ui
                                            .add(egui::Slider::new(&mut s.liquid_start_turn, 1..=15))
                                            .changed();
                                        ui.label("Скорость:");
                                        changed |= ui
                                            .add(egui::Slider::new(
                                                &mut s.liquid_rise_speed,
                                                0.10..=2.0,
                                            ))
                                            .changed();
                                    });
                                }

                                ui.separator();
                                ui.horizontal(|ui| {
                                    ui.label("Червячков/игрок:");
                                    changed |= ui
                                        .add(egui::Slider::new(&mut s.worms_per_player, 1..=4))
                                        .changed();
                                    ui.label("HP:");
                                    changed |= ui
                                        .add(
                                            egui::Slider::new(&mut s.worm_initial_hp, 50..=250)
                                                .step_by(25.0),
                                        )
                                        .changed();
                                });
                                ui.horizontal(|ui| {
                                    ui.label("Время хода (с):");
                                    changed |= ui
                                        .add(egui::Slider::new(&mut s.turn_time_secs, 15.0..=90.0))
                                        .changed();
                                    ui.label("Ветер:");
                                    egui::ComboBox::from_id_source("lob_wind")
                                        .selected_text(s.wind_preset.name_ru())
                                        .show_ui(ui, |ui| {
                                            for wp in WindPreset::ALL {
                                                if ui
                                                    .selectable_value(
                                                        &mut s.wind_preset,
                                                        wp,
                                                        wp.name_ru(),
                                                    )
                                                    .changed()
                                                {
                                                    changed = true;
                                                }
                                            }
                                        });
                                });
                                ui.horizontal_wrapped(|ui| {
                                    changed |= ui
                                        .checkbox(&mut s.fall_damage_enabled, "Урон от падения")
                                        .changed();
                                    changed |=
                                        ui.checkbox(&mut s.friendly_fire, "Огонь по своим").changed();
                                    changed |= ui
                                        .checkbox(&mut s.low_gravity, "Лунная гравитация")
                                        .changed();
                                });
                                ui.horizontal(|ui| {
                                    ui.label("Сила отдачи:");
                                    changed |= ui
                                        .add(
                                            egui::Slider::new(&mut s.knockback_scale, 0.0..=1.5)
                                                .show_value(false),
                                        )
                                        .changed();
                                    ui.label(format!("{:.0}%", s.knockback_scale * 100.0));
                                });
                                ui.label("Уменьшите значение, если взрывы слишком далеко отбрасывают бойцов.");
                            });
                        });

                    if changed && is_host {
                        net.send(ClientPacket::UpdateSettings { settings: s });
                    }

                    ui.separator();
                    if is_host {
                        ui.label(format!(
                            "Готовы: {}/{} игроков",
                            lobby.players.iter().filter(|p| p.is_bot || p.ready).count(),
                            lobby.players.len()
                        ));
                        if ui
                            .add_enabled_ui(all_players_ready, |ui| ui.add_sized(
                                [ui.available_width(), 44.0],
                                egui::Button::new(
                                    RichText::new("СГЕНЕРИРОВАТЬ ОСТРОВА И НАЧАТЬ 3D-БОЙ!")
                                        .size(16.0)
                                        .strong()
                                        .color(Color32::WHITE),
                                )
                                .fill(Color32::from_rgb(22, 156, 74)),
                            ))
                            .inner
                            .clicked()
                        {
                            audio.trigger(|a| a.ui_click = 1.0);
                            net.send(ClientPacket::StartMatchRequest);
                        }
                        if !all_players_ready {
                            ui.colored_label(
                                Color32::from_rgb(250, 204, 21),
                                "Запуск откроется, когда все игроки нажмут «Готов».",
                            );
                        }
                    } else {
                        ui.colored_label(
                            Color32::from_rgb(250, 204, 21),
                            "Ожидаем запуска матча ведущим лобби или администратором сервера...",
                        );
                    }
                });
            });
        });
}

fn draw_shop_wardrobe(
    ctx: &egui::Context,
    ui_state: &mut UiState,
    match_state: &mut ClientMatchState,
    net: &mut GameNetResource,
    profile: &mut PlayerProfile,
    audio: &GameAudio,
) {
    egui::TopBottomPanel::top("shop_top").show(ctx, |ui| {
        ui.horizontal(|ui| {
            let back_txt = if ui_state.return_to_lobby_from_shop {
                "Вернуться в лобби"
            } else {
                "В главное меню"
            };
            if ui.button(back_txt).clicked() {
                if ui_state.return_to_lobby_from_shop && net.is_connected() {
                    let my_id = net.my_player_id();
                    let cur_team = net
                        .lobby
                        .players
                        .iter()
                        .find(|p| Some(p.id) == my_id)
                        .map(|p| p.team)
                        .unwrap_or(0);
                    let cur_col = net
                        .lobby
                        .players
                        .iter()
                        .find(|p| Some(p.id) == my_id)
                        .map(|p| p.color)
                        .unwrap_or(profile.preferred_color);
                    net.send(ClientPacket::UpdateProfile {
                        nickname: profile.nickname.clone(),
                        color: cur_col,
                        team: cur_team,
                        cosmetics: profile.loadout,
                    });
                    match_state.screen = ScreenState::Lobby;
                } else {
                    match_state.screen = ScreenState::MainMenu;
                }
            }
            ui.separator();
            ui.heading(
                RichText::new("МАГАЗИН И 3D-ГАРДЕРОБ ЧЕРВЯЧКОВ")
                    .color(Color32::from_rgb(252, 206, 42)),
            );
            ui.label("Зажмите мышь слева, чтобы вращать 3D-модель бойца!");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                draw_top_profile_bar(ui, profile);
            });
        });
    });

    egui::Area::new(egui::Id::new("shop_weapon_preview_bar"))
        .anchor(Align2::LEFT_BOTTOM, EguiVec2::new(24.0, -24.0))
        .show(ctx, |ui| {
            egui::Frame::window(&ctx.style()).show(ui, |ui| {
                ui.label(RichText::new("Предпросмотр 3D-оружия со скином в руках:").strong());
                ui.horizontal(|ui| {
                    for w in [
                        WeaponId::Bazooka,
                        WeaponId::SniperRifle,
                        WeaponId::Shotgun,
                        WeaponId::BaseballBat,
                        WeaponId::HolyHandGrenade,
                    ] {
                        if ui
                            .selectable_label(match_state.selected_weapon == w, w.spec().name_ru)
                            .clicked()
                        {
                            match_state.selected_weapon = w;
                        }
                    }
                });
            });
        });

    egui::SidePanel::right("shop_catalog_panel")
        .resizable(false)
        .exact_width(545.0)
        .show(ctx, |ui| {
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut ui_state.shop_tab, ShopTab::Hats, "Шапки (12)");
                ui.selectable_value(&mut ui_state.shop_tab, ShopTab::Eyewear, "Очки и Маски (8)");
                ui.selectable_value(
                    &mut ui_state.shop_tab,
                    ShopTab::Outfits,
                    "Одежда и Броня (9)",
                );
                ui.selectable_value(
                    &mut ui_state.shop_tab,
                    ShopTab::WeaponSkins,
                    "Скины оружия (8)",
                );
                ui.selectable_value(&mut ui_state.shop_tab, ShopTab::Graves, "Надгробия (6)");
            });
            ui.separator();

            egui::ScrollArea::vertical().show(ui, |ui| match ui_state.shop_tab {
                ShopTab::Hats => {
                    for item in HatSkin::ALL {
                        let key = item.id_key();
                        let owned = profile.owns(key);
                        let equipped = profile.loadout.hat == item;
                        if draw_shop_card(
                            ui,
                            item.name_ru(),
                            item.desc_ru(),
                            item.rarity().name_ru(),
                            item.rarity().rgb(),
                            item.price(),
                            owned,
                            equipped,
                        ) {
                            if owned {
                                profile.loadout.hat = item;
                                profile.save();
                                audio.trigger(|a| a.ui_click = 1.0);
                            } else {
                                match profile.try_buy(key, item.price()) {
                                    Ok(()) => {
                                        profile.loadout.hat = item;
                                        profile.save();
                                        audio.trigger(|a| a.coin_chime = 1.0);
                                        ui_state.notify(
                                            format!("Куплено и надето: {}!", item.name_ru()),
                                            false,
                                        );
                                    }
                                    Err(e) => ui_state.notify(e, true),
                                }
                            }
                        }
                    }
                }
                ShopTab::Eyewear => {
                    for item in EyewearSkin::ALL {
                        let key = item.id_key();
                        let owned = profile.owns(key);
                        let equipped = profile.loadout.eyewear == item;
                        if draw_shop_card(
                            ui,
                            item.name_ru(),
                            item.desc_ru(),
                            item.rarity().name_ru(),
                            item.rarity().rgb(),
                            item.price(),
                            owned,
                            equipped,
                        ) {
                            if owned {
                                profile.loadout.eyewear = item;
                                profile.save();
                                audio.trigger(|a| a.ui_click = 1.0);
                            } else {
                                match profile.try_buy(key, item.price()) {
                                    Ok(()) => {
                                        profile.loadout.eyewear = item;
                                        profile.save();
                                        audio.trigger(|a| a.coin_chime = 1.0);
                                        ui_state.notify(
                                            format!("Куплено и надето: {}!", item.name_ru()),
                                            false,
                                        );
                                    }
                                    Err(e) => ui_state.notify(e, true),
                                }
                            }
                        }
                    }
                }
                ShopTab::Outfits => {
                    for item in OutfitSkin::ALL {
                        let key = item.id_key();
                        let owned = profile.owns(key);
                        let equipped = profile.loadout.outfit == item;
                        if draw_shop_card(
                            ui,
                            item.name_ru(),
                            item.desc_ru(),
                            item.rarity().name_ru(),
                            item.rarity().rgb(),
                            item.price(),
                            owned,
                            equipped,
                        ) {
                            if owned {
                                profile.loadout.outfit = item;
                                profile.save();
                                audio.trigger(|a| a.ui_click = 1.0);
                            } else {
                                match profile.try_buy(key, item.price()) {
                                    Ok(()) => {
                                        profile.loadout.outfit = item;
                                        profile.save();
                                        audio.trigger(|a| a.coin_chime = 1.0);
                                        ui_state.notify(
                                            format!("Куплено и надето: {}!", item.name_ru()),
                                            false,
                                        );
                                    }
                                    Err(e) => ui_state.notify(e, true),
                                }
                            }
                        }
                    }
                }
                ShopTab::WeaponSkins => {
                    for item in WeaponSkin::ALL {
                        let key = item.id_key();
                        let owned = profile.owns(key);
                        let equipped = profile.loadout.weapon_skin == item;
                        if draw_shop_card(
                            ui,
                            item.name_ru(),
                            item.desc_ru(),
                            item.rarity().name_ru(),
                            item.rarity().rgb(),
                            item.price(),
                            owned,
                            equipped,
                        ) {
                            if owned {
                                profile.loadout.weapon_skin = item;
                                profile.save();
                                audio.trigger(|a| a.ui_click = 1.0);
                            } else {
                                match profile.try_buy(key, item.price()) {
                                    Ok(()) => {
                                        profile.loadout.weapon_skin = item;
                                        profile.save();
                                        audio.trigger(|a| a.coin_chime = 1.0);
                                        ui_state.notify(
                                            format!("Куплен скин оружия: {}!", item.name_ru()),
                                            false,
                                        );
                                    }
                                    Err(e) => ui_state.notify(e, true),
                                }
                            }
                        }
                    }
                }
                ShopTab::Graves => {
                    for item in GraveSkin::ALL {
                        let key = item.id_key();
                        let owned = profile.owns(key);
                        let equipped = profile.loadout.grave == item;
                        if draw_shop_card(
                            ui,
                            item.name_ru(),
                            item.desc_ru(),
                            item.rarity().name_ru(),
                            item.rarity().rgb(),
                            item.price(),
                            owned,
                            equipped,
                        ) {
                            if owned {
                                profile.loadout.grave = item;
                                profile.save();
                                audio.trigger(|a| a.ui_click = 1.0);
                            } else {
                                match profile.try_buy(key, item.price()) {
                                    Ok(()) => {
                                        profile.loadout.grave = item;
                                        profile.save();
                                        audio.trigger(|a| a.coin_chime = 1.0);
                                        ui_state.notify(
                                            format!("Куплено надгробие: {}!", item.name_ru()),
                                            false,
                                        );
                                    }
                                    Err(e) => ui_state.notify(e, true),
                                }
                            }
                        }
                    }
                }
            });
        });
}

#[allow(clippy::too_many_arguments)]
fn draw_shop_card(
    ui: &mut egui::Ui,
    title: &str,
    desc: &str,
    rarity_label: &str,
    rarity_rgb: [f32; 3],
    price: u32,
    owned: bool,
    equipped: bool,
) -> bool {
    let mut clicked = false;
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.strong(title);
                    ui.colored_label(rgb_to_c32(rarity_rgb), format!("[{}]", rarity_label));
                });
                ui.label(
                    RichText::new(desc)
                        .size(12.0)
                        .color(Color32::from_rgb(165, 180, 200)),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if equipped {
                    let _ = ui.add_enabled(
                        false,
                        egui::Button::new(RichText::new("НАДЕТО").color(Color32::WHITE))
                            .min_size(EguiVec2::new(124.0, 32.0)),
                    );
                } else if owned {
                    if ui
                        .add(
                            egui::Button::new(RichText::new("Надеть").color(Color32::WHITE))
                                .fill(Color32::from_rgb(18, 118, 182))
                                .min_size(EguiVec2::new(124.0, 32.0)),
                        )
                        .clicked()
                    {
                        clicked = true;
                    }
                } else {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(format!("Купить: {} W", price))
                                    .strong()
                                    .color(Color32::from_rgb(255, 224, 92)),
                            )
                            .fill(Color32::from_rgb(122, 68, 14))
                            .min_size(EguiVec2::new(124.0, 32.0)),
                        )
                        .clicked()
                    {
                        clicked = true;
                    }
                }
            });
        });
    });
    ui.add_space(4.0);
    clicked
}

// ======================= БОЕВОЙ 3D HUD ВО ВРЕМЯ ИГРЫ =======================

#[allow(clippy::too_many_arguments)]
fn draw_in_match_hud(
    ctx: &egui::Context,
    ui_state: &mut UiState,
    match_state: &mut ClientMatchState,
    cam_ctrl: &mut CameraController,
    net: &mut GameNetResource,
    profile: &mut PlayerProfile,
    audio: &GameAudio,
    cam_q: &Query<(&Camera, &GlobalTransform), With<MainCamera3d>>,
) {
    let my_pid = net.my_player_id();
    let is_host = net.am_i_host();

    let focused_aim = cam_ctrl.mode == MatchCamMode::ThirdPersonAim
        && (match_state.charging_power || ctx.input(|i| i.pointer.secondary_down()));
    let show_combat_details = ui_state.show_combat_details && !focused_aim
        || ctx.input(|i| i.key_down(egui::Key::F3));

    // 1. 3D-проекция имён, здоровья и всплывающего урона прямо над червячками!
    if let (Ok((camera, cam_gt)), Some(snap)) = (cam_q.get_single(), &match_state.snapshot) {
        let painter = ctx.layer_painter(egui::LayerId::background());
        let mut labels: Vec<Rect> = Vec::new();
        for w in &snap.worms {
            if !show_combat_details || !w.alive {
                continue;
            }
            let head_world = Vec3::from_array(w.pos) + Vec3::new(0.0, 1.85, 0.0);
            if let Some(vp) = camera.world_to_viewport(cam_gt, head_world) {
                let p_col = match_state
                    .players
                    .iter()
                    .find(|p| p.id == w.owner_id)
                    .map(|p| rgb_to_c32(p.color.rgb()))
                    .unwrap_or(Color32::WHITE);

                let rect =
                    Rect::from_center_size(Pos2::new(vp.x, vp.y), EguiVec2::new(112.0, 30.0));
                if labels.iter().any(|other| other.intersects(rect)) {
                    continue;
                }
                labels.push(rect);
                painter.rect_filled(rect, 6.0, Color32::from_rgba_unmultiplied(8, 12, 22, 200));
                painter.text(
                    Pos2::new(vp.x, vp.y - 6.0),
                    Align2::CENTER_CENTER,
                    &w.name,
                    FontId::proportional(11.5),
                    p_col,
                );
                let bar_bg =
                    Rect::from_center_size(Pos2::new(vp.x, vp.y + 7.5), EguiVec2::new(92.0, 7.0));
                painter.rect_filled(bar_bg, 3.0, Color32::from_rgb(35, 42, 55));
                let frac = (w.hp as f32 / w.max_hp.max(1) as f32).clamp(0.0, 1.0);
                let bar_fg = Rect::from_min_size(bar_bg.min, EguiVec2::new(92.0 * frac, 7.0));
                painter.rect_filled(bar_fg, 3.0, p_col);
                painter.text(
                    Pos2::new(vp.x, vp.y + 7.5),
                    Align2::CENTER_CENTER,
                    format!("{}", w.hp),
                    FontId::monospace(9.5),
                    Color32::WHITE,
                );
            }
        }

        for ft in match_state.floating_texts.iter().filter(|_| show_combat_details) {
            if let Some(vp) = camera.world_to_viewport(cam_gt, ft.world_pos) {
                painter.text(
                    Pos2::new(vp.x, vp.y),
                    Align2::CENTER_CENTER,
                    &ft.text,
                    FontId::proportional(18.0),
                    rgb_to_c32(ft.color),
                );
            }
        }
    }

    // 2. ВЕРХНЯЯ БОЕВАЯ ПАНЕЛЬ (Таймер хода, Чей ход, Шкала шагов, 3D-компас ветра, Жидкость, Камеры)
    egui::TopBottomPanel::top("match_top_hud").show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 7.0;
            if ui.button("Меню [Esc]").clicked() {
                ui_state.show_esc_menu = !ui_state.show_esc_menu;
            }
            ui.checkbox(&mut ui_state.show_combat_details, "Метки [F3]")
                .on_hover_text("Удерживайте F3, чтобы показать метки даже при прицеливании");
            if ui.button("Чат").clicked() {
                ui_state.show_ingame_chat = !ui_state.show_ingame_chat;
            }
            if ui.button("Арсенал [Tab]").clicked() {
                ui_state.show_arsenal_drawer = !ui_state.show_arsenal_drawer;
            }
            ui.separator();

            if let Some(snap) = &match_state.snapshot {
                let active_p = match_state
                    .players
                    .iter()
                    .find(|p| p.id == snap.active_player_id);
                let active_name = active_p.map(|p| p.nickname.as_str()).unwrap_or("Игрок");
                let active_rgb = active_p.map(|p| p.color.rgb()).unwrap_or([1.0, 1.0, 1.0]);

                ui.label(
                    RichText::new(format!("Р{}•Х{}", snap.round_number, snap.turn_number)).strong(),
                );
                paint_color_dot(ui, active_rgb, 13.0);
                ui.colored_label(
                    rgb_to_c32(active_rgb),
                    RichText::new(format!(
                        "{}{}",
                        active_name,
                        if Some(snap.active_player_id) == my_pid {
                            " (ВАШ ХОД)"
                        } else {
                            ""
                        }
                    ))
                    .strong()
                    .size(14.5),
                );

                let timer_col = if snap.phase_timer < 8.0 {
                    Color32::from_rgb(248, 113, 113)
                } else {
                    Color32::from_rgb(252, 211, 77)
                };
                ui.colored_label(
                    timer_col,
                    RichText::new(format!("{:.0}с", snap.phase_timer.max(0.0)))
                        .strong()
                        .size(15.5),
                );

                ui.separator();
                paint_stamina_gauge(
                    ui,
                    snap.stamina_left,
                    snap.stamina_max,
                    match_state.settings.walk_limit_enabled,
                );

                ui.separator();
                paint_wind_compass(ui, snap.wind, cam_ctrl.yaw);

                ui.separator();
                ui.colored_label(
                    Color32::from_rgb(251, 146, 60),
                    format!(
                        "{}: {:.1}м{}",
                        match_state.liquid.name_ru(),
                        snap.liquid_y,
                        if match_state.settings.liquid_rise_enabled {
                            " (+)"
                        } else {
                            ""
                        }
                    ),
                );
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("{}", profile.coins))
                        .strong()
                        .color(Color32::from_rgb(252, 206, 42)),
                );
                paint_coin_icon(ui, 16.0);
                ui.separator();
                for cm in [
                    MatchCamMode::ArchipelagoOverview,
                    MatchCamMode::TacticalOrbit,
                    MatchCamMode::ThirdPersonAim,
                ] {
                    if ui
                        .selectable_label(cam_ctrl.mode == cm, cm.name_ru())
                        .clicked()
                    {
                        cam_ctrl.mode = cm;
                    }
                }
            });
        });
    });

    // 3. Прицельное перекрестие в режиме камеры 1 и Шкала заряда силы выстрела!
    if cam_ctrl.mode == MatchCamMode::ThirdPersonAim && !ui_state.show_esc_menu {
        let p = ctx.layer_painter(egui::LayerId::background());
        let sc = ctx.screen_rect().center();
        let ch_col = Color32::from_rgba_unmultiplied(255, 240, 120, 190);
        p.line_segment(
            [Pos2::new(sc.x - 10.0, sc.y), Pos2::new(sc.x - 3.0, sc.y)],
            Stroke::new(1.6_f32, ch_col),
        );
        p.line_segment(
            [Pos2::new(sc.x + 3.0, sc.y), Pos2::new(sc.x + 10.0, sc.y)],
            Stroke::new(1.6_f32, ch_col),
        );
        p.line_segment(
            [Pos2::new(sc.x, sc.y - 10.0), Pos2::new(sc.x, sc.y - 3.0)],
            Stroke::new(1.6_f32, ch_col),
        );
        p.line_segment(
            [Pos2::new(sc.x, sc.y + 3.0), Pos2::new(sc.x, sc.y + 10.0)],
            Stroke::new(1.6_f32, ch_col),
        );
    }

    if match_state.charging_power {
        egui::Area::new(egui::Id::new("power_charge_hud"))
            .anchor(Align2::CENTER_CENTER, EguiVec2::new(0.0, 145.0))
            .show(ctx, |ui| {
                egui::Frame::window(&ctx.style()).show(ui, |ui| {
                    ui.label(
                        RichText::new(format!(
                            "СИЛА ВЫСТРЕЛА: {:.0}%",
                            match_state.current_power * 100.0
                        ))
                        .strong()
                        .color(Color32::from_rgb(252, 211, 77)),
                    );
                    ui.add(
                        egui::ProgressBar::new(match_state.current_power)
                            .desired_width(240.0)
                            .fill(Color32::from_rgb(239, 68, 68)),
                    );
                });
            });
    }

    // 4. Лента событий (Kill Feed) справа вверху
    if !match_state.kill_feed.is_empty() {
        egui::Area::new(egui::Id::new("kill_feed_area"))
            .anchor(Align2::RIGHT_TOP, EguiVec2::new(-16.0, 46.0))
            .show(ctx, |ui| {
                egui::Frame::window(&ctx.style()).show(ui, |ui| {
                    for (txt, col, _) in match_state.kill_feed.iter().rev().take(5) {
                        ui.colored_label(rgb_to_c32(*col), txt);
                    }
                });
            });
    }

    // 5. Окно внутриигрового чата
    if ui_state.show_ingame_chat {
        egui::Window::new("Боевой чат")
            .anchor(Align2::LEFT_TOP, EguiVec2::new(14.0, 46.0))
            .fixed_size(EguiVec2::new(340.0, 210.0))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .stick_to_bottom(true)
                    .max_height(150.0)
                    .show(ui, |ui| {
                        for entry in &net.lobby.chat {
                            ui.horizontal_wrapped(|ui| {
                                ui.colored_label(
                                    rgb_to_c32(entry.color_rgb),
                                    format!("{}:", entry.sender),
                                );
                                ui.label(&entry.text);
                            });
                        }
                    });
                ui.horizontal(|ui| {
                    let r = ui.text_edit_singleline(&mut ui_state.chat_input);
                    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if ui.button("Отправить").clicked() || enter {
                        let t = ui_state.chat_input.trim().to_string();
                        if !t.is_empty() {
                            net.send(ClientPacket::SendChat { text: t });
                            ui_state.chat_input.clear();
                        }
                    }
                });
            });
    }

    // 6. НИЖНЯЯ БОЕВАЯ ДОК-ПАНЕЛЬ ВСЕХ 18 ВИДОВ ОРУЖИЯ
    let my_counts: [u8; 18] = match_state
        .snapshot
        .as_ref()
        .and_then(|s| {
            my_pid.and_then(|id| {
                s.inventories
                    .iter()
                    .find(|(pid, _)| *pid == id)
                    .map(|(_, c)| *c)
            })
        })
        .unwrap_or([AmmoInventory::INFINITE; 18]);

    let cur_round = match_state
        .snapshot
        .as_ref()
        .map(|s| s.round_number)
        .unwrap_or(1);

    if ui_state.show_arsenal_drawer {
        egui::TopBottomPanel::bottom("arsenal_bottom_dock").show(ctx, |ui| {
            let cur_spec = match_state.selected_weapon.spec();
            ui.horizontal(|ui| {
                ui.strong(format!("Оружие: {}", cur_spec.name_ru));
                ui.label(
                    RichText::new(cur_spec.desc_ru)
                        .size(12.0)
                        .color(Color32::from_rgb(165, 185, 210)),
                );

                if cur_spec.has_fuse {
                    ui.separator();
                    ui.label("Таймер [F1..F5]:");
                    for f in 1..=5u8 {
                        if ui
                            .selectable_label(match_state.selected_fuse == f, format!("{}с", f))
                            .clicked()
                        {
                            match_state.selected_fuse = f;
                        }
                    }
                }
                if match_state.selected_weapon == WeaponId::SteelGirder {
                    ui.separator();
                    if ui.small_button("Повернуть балку [R]").clicked() {
                        match_state.girder_yaw_offset += std::f32::consts::FRAC_PI_4;
                    }
                }
                if let Some(snap) = &match_state.snapshot {
                    if let Some(aw) = snap.worms.iter().find(|w| w.id == snap.active_worm_id) {
                        if aw.jetpack_active {
                            ui.separator();
                            ui.colored_label(
                                Color32::from_rgb(56, 189, 248),
                                format!(
                                    "Топливо джетпака: {:.0}% (Пробел — взлёт!)",
                                    aw.jetpack_fuel
                                ),
                            );
                        }
                    }
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let hint = match cur_spec.style {
                        FireStyle::ChargePower => {
                            "Зажмите ЛКМ/Enter для силы | ПКМ — прицел | WASD/Пробел — ход"
                        }
                        FireStyle::TargetPoint => "Наведите курсор на остров/мост и нажмите ЛКМ!",
                        _ => "ЛКМ/Enter — применить | ПКМ — прицел/обзор",
                    };
                    ui.label(
                        RichText::new(hint)
                            .size(11.5)
                            .color(Color32::from_rgb(250, 204, 21)),
                    );
                });
            });

            ui.horizontal_wrapped(|ui| {
                for w in WeaponId::ALL {
                    let cnt = my_counts[w.index()];
                    let spec = w.spec();
                    let warmup_locked = w.is_superweapon()
                        && match_state.settings.mode != GameMode::Mayhem
                        && cur_round <= match_state.settings.warmup_rounds;

                    let btn_txt = if warmup_locked {
                        format!(
                            "{} [Р{}+]",
                            spec.short_ru,
                            match_state.settings.warmup_rounds + 1
                        )
                    } else if cnt == AmmoInventory::INFINITE {
                        spec.short_ru.to_string()
                    } else {
                        format!("{} [{}]", spec.short_ru, cnt)
                    };

                    let is_sel = match_state.selected_weapon == w;
                    let available = cnt > 0 && !warmup_locked;
                    let fill = if is_sel {
                        Color32::from_rgb(16, 134, 208)
                    } else if available {
                        Color32::from_rgb(28, 42, 68)
                    } else {
                        Color32::from_rgb(22, 24, 30)
                    };
                    let hover_txt = if warmup_locked {
                        format!(
                            "{} (Разогрев: откроется в раунде #{})\n{}",
                            spec.name_ru,
                            match_state.settings.warmup_rounds + 1,
                            spec.desc_ru
                        )
                    } else {
                        format!("{}\n{}", spec.name_ru, spec.desc_ru)
                    };
                    if ui
                        .add_enabled(available, egui::Button::new(btn_txt).fill(fill))
                        .on_hover_text(hover_txt)
                        .clicked()
                    {
                        audio.trigger(|a| a.ui_click = 1.0);
                        match_state.selected_weapon = w;
                    }
                }
            });
        });
    }

    // 7. Модальное окно победы и наград W-Coins!
    if let Some((title, win_col, standings)) = match_state.match_end_modal.clone() {
        egui::Window::new("ИТОГИ БИТВЫ ОСТРОВОВ")
            .anchor(Align2::CENTER_CENTER, EguiVec2::ZERO)
            .collapsible(false)
            .resizable(false)
            .fixed_size(EguiVec2::new(580.0, 390.0))
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    ui.horizontal(|ui| {
                        paint_crown_icon(ui, 18.0);
                        ui.heading(RichText::new(&title).size(21.0).color(rgb_to_c32(win_col)));
                    });
                });
                ui.add_space(10.0);
                egui::Grid::new("podium_grid")
                    .striped(true)
                    .min_col_width(86.0)
                    .show(ui, |ui| {
                        ui.strong("Место");
                        ui.strong("Игрок");
                        ui.strong("Фраги");
                        ui.strong("Урон");
                        ui.strong("Награда");
                        ui.end_row();
                        for (idx, row) in standings.iter().enumerate() {
                            ui.label(if row.is_winner {
                                "1-е Победитель".to_string()
                            } else {
                                format!("#{}", idx + 1)
                            });
                            ui.horizontal(|ui| {
                                paint_color_dot(ui, row.color.rgb(), 12.0);
                                ui.colored_label(rgb_to_c32(row.color.rgb()), &row.nickname);
                            });
                            ui.label(format!("{}", row.kills));
                            ui.label(format!("{}", row.damage_dealt));
                            ui.horizontal(|ui| {
                                paint_coin_icon(ui, 14.0);
                                ui.colored_label(
                                    Color32::from_rgb(252, 206, 42),
                                    format!("+{}", row.coins_earned),
                                );
                            });
                            ui.end_row();
                        }
                    });
                ui.add_space(16.0);
                ui.horizontal(|ui| {
                    if is_host
                        && ui
                            .add_sized(
                                [270.0, 38.0],
                                egui::Button::new("Вернуть всех игроков в лобби")
                                    .fill(Color32::from_rgb(18, 128, 196)),
                            )
                            .clicked()
                    {
                        net.send(ClientPacket::ReturnToLobbyRequest);
                    }
                    if ui
                        .add_sized([250.0, 38.0], egui::Button::new("Выйти в главное меню"))
                        .clicked()
                    {
                        match_state.match_end_modal = None;
                        net.disconnect();
                        match_state.screen = ScreenState::MainMenu;
                    }
                });
            });
    }

    // 8. Меню паузы / выхода Esc
    if ui_state.show_esc_menu {
        egui::Window::new("МЕНЮ БОЯ")
            .anchor(Align2::CENTER_CENTER, EguiVec2::ZERO)
            .collapsible(false)
            .resizable(false)
            .max_width(320.0)
            .show(ctx, |ui| {
                ui.checkbox(&mut profile.audio_enabled, "Включить звук");
                ui.add(egui::Slider::new(&mut profile.master_volume, 0.0..=1.0).text("Громкость"));
                ui.checkbox(
                    &mut profile.follow_projectile_cam,
                    "Слежение камеры за ракетами",
                );
                audio.trigger(|a| {
                    a.enabled = profile.audio_enabled;
                    a.master_vol = profile.master_volume;
                });
                if ui.button("Справка: Правила и Управление").clicked() {
                    ui_state.show_rules_modal = true;
                }
                ui.separator();
                if is_host && ui.button("Завершить бой и вернуть в лобби").clicked()
                {
                    ui_state.show_esc_menu = false;
                    net.send(ClientPacket::ReturnToLobbyRequest);
                }
                if ui.button("Отключиться в Главное меню").clicked() {
                    ui_state.show_esc_menu = false;
                    net.disconnect();
                    match_state.screen = ScreenState::MainMenu;
                }
                if ui.button("Продолжить бой").clicked() {
                    ui_state.show_esc_menu = false;
                }
            });
    }
}
