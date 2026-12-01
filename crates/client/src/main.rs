#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]

mod audio;
mod mesh_gen;
mod net_client;
mod profile;
mod scene3d;
mod ui;

use audio::GameAudio;
use bevy::pbr::FogSettings;
use bevy::prelude::*;
use bevy::window::WindowResolution;
use bevy_egui::EguiPlugin;
use net_client::GameNetResource;
use profile::PlayerProfile;
use scene3d::{
    animate_fx_and_weather_system, apply_biome_and_liquid_theme, handle_input_and_camera_system,
    rebuild_dirty_chunks, rebuild_entire_voxel_world, setup_3d_scene, spawn_3d_explosion_burst,
    sync_dynamic_3d_entities_system, CameraController, ChunkEntityMap, ClientMatchState,
    FloatingPopup, IslandPropEntity, MainCamera3d, ScreenState, SunDirectionalLight,
};
use std::collections::HashSet;
use std::time::Duration;
use ui::{render_ui_system, UiState};
use worms3d_shared::protocol::{
    ClientPacket, MatchFxEvent, ServerPacket, ServerPhase,
};
use worms3d_shared::voxel::VoxelWorld;
use worms3d_shared::weapons::WeaponId;

fn main() {
    let profile = PlayerProfile::load_or_default();
    let audio = GameAudio::start();
    audio.trigger(|a| {
        a.enabled = profile.audio_enabled;
        a.master_vol = profile.master_volume;
    });

    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Wormland — Битва островов".to_string(),
                resolution: WindowResolution::new(1500.0, 900.0),
                present_mode: bevy::window::PresentMode::AutoVsync,
                ..default()
            }),
            ..default()
        }))
        .add_plugins(EguiPlugin)
        .insert_resource(profile)
        .insert_resource(audio)
        .insert_resource(GameNetResource::new())
        .init_resource::<ClientMatchState>()
        .init_resource::<CameraController>()
        .init_resource::<ChunkEntityMap>()
        .init_resource::<UiState>()
        .add_systems(Startup, setup_3d_scene)
        .add_systems(
            Update,
            (
                poll_network_packets_system,
                render_ui_system,
                handle_input_and_camera_system,
                sync_dynamic_3d_entities_system,
                animate_fx_and_weather_system,
            )
                .chain(),
        )
        .run();
}

#[allow(clippy::too_many_arguments)]
fn poll_network_packets_system(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut net: ResMut<GameNetResource>,
    mut match_state: ResMut<ClientMatchState>,
    mut profile: ResMut<PlayerProfile>,
    mut ui_state: ResMut<UiState>,
    audio: Res<GameAudio>,
    mut chunk_map: ResMut<ChunkEntityMap>,
    prop_q: Query<Entity, With<IslandPropEntity>>,
    ambient: ResMut<AmbientLight>,
    cam_q: Query<(&mut Camera, &mut FogSettings), With<MainCamera3d>>,
    sun_q: Query<&mut DirectionalLight, With<SunDirectionalLight>>,
) {
    // Пинг-пакет каждые 2 секунды
    if let Some(c) = &mut net.conn {
        if c.last_heartbeat_sent.elapsed() >= Duration::from_secs(2) {
            c.last_heartbeat_sent = std::time::Instant::now();
            let now_ms = GameNetResource::now_ms();
            let _ = worms3d_shared::protocol::send_packet(
                &mut c.stream,
                &ClientPacket::Heartbeat {
                    client_time_ms: now_ms,
                },
            );
        }
    }

    let mut incoming: Vec<ServerPacket> = Vec::new();
    let mut drop_err: Option<String> = None;

    if let Some(c) = &mut net.conn {
        match c.reader.poll_packets::<ServerPacket>(&mut c.stream) {
            Ok(pkts) => incoming = pkts,
            Err(e) => {
                drop_err = Some(format!("Отключено от сервера: {}", e));
            }
        }
    }

    if let Some(err) = drop_err {
        net.disconnect();
        ui_state.notify(err, true);
        if match_state.screen == ScreenState::Lobby || match_state.screen == ScreenState::InMatch {
            match_state.screen = ScreenState::MainMenu;
        }
        return;
    }

    let mut theme_to_apply = None;

    for pkt in incoming {
        match pkt {
            ServerPacket::PongInfo(_) => {}
            ServerPacket::HeartbeatAck { client_time_ms } => {
                let now = GameNetResource::now_ms();
                if let Some(c) = &mut net.conn {
                    c.ping_ms = now.saturating_sub(client_time_ms).max(1) as u32;
                }
            }
            ServerPacket::JoinAccepted {
                your_player_id,
                assigned_color,
                notice,
                lobby,
            } => {
                if let Some(c) = &mut net.conn {
                    c.my_player_id = Some(your_player_id);
                }
                profile.preferred_color = assigned_color;
                profile.save();
                net.lobby = lobby;
                if let Some(n) = notice {
                    ui_state.notify(n, false);
                } else {
                    ui_state.notify("Успешный вход в лобби!", false);
                }
                if match_state.screen != ScreenState::InMatch {
                    match_state.screen = ScreenState::Lobby;
                }
            }
            ServerPacket::JoinRejected { reason } => {
                net.disconnect();
                ui_state.notify(format!("Отказ входа: {}", reason), true);
                match_state.screen = ScreenState::JoinServer;
            }
            ServerPacket::ValidationError { message } => {
                ui_state.notify(message, true);
            }
            ServerPacket::ServerNotice { message } => {
                ui_state.notify(message, false);
            }
            ServerPacket::LobbyUpdated(lobby) => {
                let became_lobby = lobby.phase == ServerPhase::Lobby
                    && match_state.screen == ScreenState::InMatch;
                net.lobby = lobby;
                if became_lobby {
                    match_state.snapshot = None;
                    match_state.match_end_modal = None;
                    match_state.screen = ScreenState::Lobby;
                }
            }
            ServerPacket::ChatBroadcast(entry) => {
                if net.lobby.chat.len() >= 60 {
                    net.lobby.chat.remove(0);
                }
                net.lobby.chat.push(entry);
            }
            ServerPacket::MatchStarted(init) => {
                let mut world = VoxelWorld::generate(
                    init.players.len().max(2),
                    init.resolved_biome,
                    init.seed,
                    init.settings.bridges_enabled,
                );
                for op in &init.terrain_history {
                    world.apply_op(op);
                }

                let old_props: Vec<Entity> = prop_q.iter().collect();
                rebuild_entire_voxel_world(
                    &mut commands,
                    &mut meshes,
                    &mut materials,
                    &world,
                    &init.players,
                    &mut chunk_map,
                    &old_props,
                );

                match_state.world = world;
                match_state.biome = init.resolved_biome;
                match_state.liquid = init.resolved_liquid;
                match_state.settings = init.settings;
                match_state.players = init.players;
                match_state.selected_weapon = WeaponId::Bazooka;
                match_state.last_synced_turn = 0;
                match_state.match_end_modal = None;
                match_state.kill_feed.clear();
                match_state.floating_texts.clear();
                match_state.screen = ScreenState::InMatch;

                profile.matches_played += 1;
                profile.xp += 40;
                profile.save();

                theme_to_apply = Some((init.resolved_biome, init.resolved_liquid));
            }
            ServerPacket::TerrainOps(ops) => {
                let mut dirty_set: HashSet<[usize; 3]> = HashSet::new();
                for op in &ops {
                    for ch in match_state.world.apply_op(op) {
                        dirty_set.insert(ch);
                    }
                }
                let dirty_vec: Vec<[usize; 3]> = dirty_set.into_iter().collect();
                rebuild_dirty_chunks(
                    &mut commands,
                    &mut meshes,
                    &match_state.world,
                    &dirty_vec,
                    &mut chunk_map,
                );
            }
            ServerPacket::WorldState(snap) => {
                match_state.snapshot = Some(snap);
            }
            ServerPacket::FxBatch(events) => {
                for ev in events {
                    match ev {
                        MatchFxEvent::Explosion {
                            pos,
                            radius,
                            is_holy,
                            is_cluster,
                        } => {
                            spawn_3d_explosion_burst(
                                &mut commands,
                                &mut meshes,
                                &mut materials,
                                Vec3::from_array(pos),
                                radius,
                                is_holy,
                            );
                            audio.trigger(|a| {
                                a.explosion_boom = if is_holy {
                                    1.4
                                } else if is_cluster {
                                    0.75
                                } else {
                                    1.05
                                };
                                if is_holy {
                                    a.holy_choir = 1.0;
                                }
                            });
                        }
                        MatchFxEvent::WeaponFired { weapon, .. } => {
                            audio.trigger(|a| match weapon {
                                WeaponId::Shotgun => a.shotgun_blast = 1.0,
                                WeaponId::SniperRifle => a.sniper_crack = 1.0,
                                WeaponId::BaseballBat => a.bat_crack = 1.0,
                                WeaponId::HolyHandGrenade => {
                                    a.rocket_whoosh = 0.8;
                                    a.holy_choir = 0.85;
                                }
                                _ => a.rocket_whoosh = 1.0,
                            });
                        }
                        MatchFxEvent::DamagePopup {
                            pos,
                            amount,
                            color_rgb,
                        } => {
                            match_state.floating_texts.push(FloatingPopup {
                                world_pos: Vec3::from_array(pos) + Vec3::new(0.0, 1.5, 0.0),
                                text: format!("-{}", amount),
                                color: color_rgb,
                                ttl: 1.6,
                            });
                        }
                        MatchFxEvent::HealPopup { pos, amount } => {
                            match_state.floating_texts.push(FloatingPopup {
                                world_pos: Vec3::from_array(pos) + Vec3::new(0.0, 1.5, 0.0),
                                text: format!("+{} HP", amount),
                                color: [0.22, 0.96, 0.45],
                                ttl: 1.8,
                            });
                        }
                        MatchFxEvent::LiquidSplash { pos, .. } => {
                            audio.trigger(|a| a.liquid_splash = 1.0);
                            spawn_3d_explosion_burst(
                                &mut commands,
                                &mut meshes,
                                &mut materials,
                                Vec3::from_array(pos),
                                2.2,
                                false,
                            );
                        }
                        MatchFxEvent::LiquidRisen { new_y, liquid } => {
                            audio.trigger(|a| a.rising_siren = 1.0);
                            match_state.kill_feed.push((
                                format!("[Прилив] Уровень ({}) вырос до {:.1} м!", liquid.name_ru(), new_y),
                                [1.0, 0.58, 0.16],
                                6.0,
                            ));
                        }
                        MatchFxEvent::CrateCollected { pos, text, .. } => {
                            audio.trigger(|a| a.coin_chime = 1.0);
                            match_state.floating_texts.push(FloatingPopup {
                                world_pos: Vec3::from_array(pos) + Vec3::new(0.0, 1.2, 0.0),
                                text,
                                color: [1.0, 0.86, 0.22],
                                ttl: 2.0,
                            });
                        }
                        MatchFxEvent::KillFeed { text, color_rgb } => {
                            match_state.kill_feed.push((text, color_rgb, 8.0));
                        }
                        MatchFxEvent::TurnStarted { .. } => {}
                        MatchFxEvent::MatchEnded {
                            winner_title,
                            winner_color,
                            standings,
                        } => {
                            if let Some(my_id) = net.my_player_id() {
                                if standings
                                    .iter()
                                    .any(|r| r.player_id == my_id && r.is_winner)
                                {
                                    profile.wins += 1;
                                    profile.xp += 120;
                                    profile.save();
                                }
                            }
                            match_state.match_end_modal =
                                Some((winner_title, winner_color, standings));
                        }
                    }
                }
            }
            ServerPacket::GrantCoins { amount, reason } => {
                profile.coins = profile.coins.saturating_add(amount);
                profile.xp = profile.xp.saturating_add(amount / 3);
                profile.save();
                audio.trigger(|a| a.coin_chime = 1.0);
                ui_state.notify(format!("+{} W-Coins ({})", amount, reason), false);
            }
            ServerPacket::Kicked { reason } => {
                net.disconnect();
                ui_state.notify(format!("Отключено: {}", reason), true);
                match_state.screen = ScreenState::MainMenu;
            }
        }
    }

    if let Some((b, l)) = theme_to_apply {
        apply_biome_and_liquid_theme(b, l, ambient, cam_q, sun_q, materials, chunk_map.into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mesh_gen::{build_chunk_mesh, build_wavy_liquid_mesh};
    use scene3d::{spawn_articulated_3d_worm, spawn_gravestone_3d};
    use worms3d_shared::biomes::BiomeKind;
    use worms3d_shared::cosmetics::{
        CosmeticLoadout, EyewearSkin, GraveSkin, HatSkin, OutfitSkin, PlayerColor, WeaponSkin,
    };
    use worms3d_shared::voxel::{CHUNKS_X, CHUNKS_Y, CHUNKS_Z};

    #[test]
    fn all_biomes_chunks_liquid_and_3d_cosmetics_build_without_overflow_or_panic() {
        for biome in BiomeKind::ALL {
            let world = VoxelWorld::generate(10, biome, 20261128, true);
            let mut built_count = 0usize;
            for cy in 0..CHUNKS_Y {
                for cz in 0..CHUNKS_Z {
                    for cx in 0..CHUNKS_X {
                        if let Some(_m) = build_chunk_mesh(&world, cx, cy, cz) {
                            built_count += 1;
                        }
                    }
                }
            }
            assert!(built_count > 20, "Карта биома {:?} должна генерировать 3D-меши чанков", biome);
        }

        let _liq = build_wavy_liquid_mesh(280.0, 56, 1.25, [0.1, 0.5, 0.9], [0.5, 0.9, 1.0]);

        // Проверяем построение всех 3D-шапок, очков, одежды, скинов оружия и надгробий в Bevy ECS World
        let mut ecs = World::new();
        ecs.init_resource::<Assets<Mesh>>();
        ecs.init_resource::<Assets<StandardMaterial>>();

        let mut app = App::new();
        app.init_resource::<Assets<Mesh>>();
        app.init_resource::<Assets<StandardMaterial>>();
        app.add_systems(
            Startup,
            |mut commands: Commands,
             mut meshes: ResMut<Assets<Mesh>>,
             mut materials: ResMut<Assets<StandardMaterial>>| {
                for (i, &hat) in HatSkin::ALL.iter().enumerate() {
                    let loadout = CosmeticLoadout {
                        hat,
                        eyewear: EyewearSkin::ALL[i % EyewearSkin::ALL.len()],
                        outfit: OutfitSkin::ALL[i % OutfitSkin::ALL.len()],
                        weapon_skin: WeaponSkin::ALL[i % WeaponSkin::ALL.len()],
                        grave: GraveSkin::ALL[i % GraveSkin::ALL.len()],
                    };
                    let wep = WeaponId::ALL[i % WeaponId::ALL.len()];
                    spawn_articulated_3d_worm(
                        &mut commands,
                        &mut meshes,
                        &mut materials,
                        Vec3::new(i as f32 * 2.0, 10.0, 0.0),
                        0.4,
                        0.2,
                        PlayerColor::ALL[i % PlayerColor::ALL.len()],
                        loadout,
                        wep,
                        i % 2 == 0,
                        1.0,
                    );
                }
                for &g in &GraveSkin::ALL {
                    spawn_gravestone_3d(
                        &mut commands,
                        &mut meshes,
                        &mut materials,
                        Vec3::ZERO,
                        g,
                        false,
                    );
                }
            },
        );
        app.update();
    }
}
