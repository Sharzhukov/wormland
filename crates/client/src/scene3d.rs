use crate::audio::GameAudio;
use crate::mesh_gen::{build_chunk_mesh, build_wavy_liquid_mesh};
use crate::net_client::GameNetResource;
use crate::profile::PlayerProfile;
use bevy::core_pipeline::bloom::BloomSettings;
use bevy::input::mouse::{MouseMotion, MouseWheel};
use bevy::pbr::{FogFalloff, FogSettings};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use bevy_egui::EguiContexts;
use std::collections::HashMap;
use worms3d_shared::biomes::{BiomeKind, HazardLiquid, WeatherKind};
use worms3d_shared::cosmetics::{
    CosmeticLoadout, EyewearSkin, GraveSkin, HatSkin, OutfitSkin, PlayerColor, WeaponSkin,
};
use worms3d_shared::protocol::*;
use worms3d_shared::sim::predict_trajectory;
use worms3d_shared::voxel::{VoxelWorld, CHUNKS_X, CHUNKS_Y, CHUNKS_Z};
use worms3d_shared::weapons::{FireStyle, WeaponId};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ScreenState {
    #[default]
    MainMenu,
    HostSetup,
    JoinServer,
    ServerBrowser,
    Lobby,
    ShopWardrobe,
    InMatch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum MatchCamMode {
    #[default]
    ThirdPersonAim,
    TacticalOrbit,
    ArchipelagoOverview,
}

impl MatchCamMode {
    pub fn name_ru(self) -> &'static str {
        match self {
            Self::ThirdPersonAim => "1: Из-за плеча (Прицел)",
            Self::TacticalOrbit => "2: Тактическая орбита",
            Self::ArchipelagoOverview => "3: Панорама островов",
        }
    }
}

#[derive(Resource)]
pub struct ClientMatchState {
    pub screen: ScreenState,
    pub world: VoxelWorld,
    pub biome: BiomeKind,
    pub liquid: HazardLiquid,
    pub settings: MatchSettings,
    pub players: Vec<LobbyPlayer>,
    pub snapshot: Option<WorldSnapshot>,

    // Локальное управление прицелом и выстрелом во время своего хода
    pub local_yaw: f32,
    pub local_pitch: f32,
    pub selected_weapon: WeaponId,
    pub selected_fuse: u8,
    pub charging_power: bool,
    pub current_power: f32,
    pub girder_yaw_offset: f32,
    pub aimed_target_point: Option<[f32; 3]>,
    pub last_synced_turn: u32,

    // Попапы урона, киллфид и итоги боя
    pub floating_texts: Vec<FloatingPopup>,
    pub kill_feed: Vec<(String, [f32; 3], f32)>,
    pub match_end_modal: Option<(String, [f32; 3], Vec<StandingRow>)>,
}

#[derive(Clone)]
pub struct FloatingPopup {
    pub world_pos: Vec3,
    pub text: String,
    pub color: [f32; 3],
    pub ttl: f32,
}

impl Default for ClientMatchState {
    fn default() -> Self {
        let world = VoxelWorld::generate(6, BiomeKind::Tropical, 2026, true);
        Self {
            screen: ScreenState::MainMenu,
            world,
            biome: BiomeKind::Tropical,
            liquid: HazardLiquid::Water,
            settings: MatchSettings::default(),
            players: Vec::new(),
            snapshot: None,
            local_yaw: 0.0,
            local_pitch: 0.22,
            selected_weapon: WeaponId::Bazooka,
            selected_fuse: 3,
            charging_power: false,
            current_power: 0.0,
            girder_yaw_offset: 0.0,
            aimed_target_point: None,
            last_synced_turn: 0,
            floating_texts: Vec::new(),
            kill_feed: Vec::new(),
            match_end_modal: None,
        }
    }
}

#[derive(Resource)]
pub struct CameraController {
    pub mode: MatchCamMode,
    pub focus: Vec3,
    pub target_focus: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    pub menu_orbit_angle: f32,
    pub shop_turntable_yaw: f32,
}

impl Default for CameraController {
    fn default() -> Self {
        Self {
            mode: MatchCamMode::TacticalOrbit,
            focus: Vec3::new(0.0, 14.0, 0.0),
            target_focus: Vec3::new(0.0, 14.0, 0.0),
            yaw: 0.4,
            pitch: 0.36,
            distance: 24.0,
            menu_orbit_angle: 0.0,
            shop_turntable_yaw: 0.35,
        }
    }
}

// ======================= ECS КОМПОНЕНТЫ 3D СЦЕНЫ =======================

#[derive(Component)]
pub struct MainCamera3d;

#[derive(Component)]
pub struct SunDirectionalLight;

#[derive(Component)]
pub struct VoxelChunkEntity;

#[derive(Component)]
pub struct LiquidSurfaceEntity;

#[derive(Component)]
pub struct IslandPropEntity;

#[derive(Component)]
pub struct DynamicMatchEntity;

#[derive(Component)]
pub struct ExplosionFxEntity {
    pub timer: f32,
    pub max_time: f32,
    pub max_scale: f32,
}

#[derive(Component)]
pub struct DebrisParticle {
    pub vel: Vec3,
    pub ttl: f32,
}

#[derive(Component)]
pub struct WeatherParticle {
    pub seed_offset: Vec3,
    pub speed: f32,
}

#[derive(Component)]
pub struct TrajectoryDot {
    pub idx: usize,
}

#[derive(Component)]
pub struct AimTargetBeacon;

#[derive(Component)]
pub struct ActiveWormBeacon;

#[derive(Component)]
pub struct ShopStageEntity;

#[derive(Component)]
pub struct ShopWormRoot;

#[derive(Resource, Default)]
pub struct ChunkEntityMap {
    pub map: HashMap<[usize; 3], Entity>,
    pub shared_voxel_mat: Handle<StandardMaterial>,
    pub liquid_mesh_handle: Handle<Mesh>,
    pub liquid_mat_handle: Handle<StandardMaterial>,
    pub liquid_anim_accum: f32,
    pub shop_preview_signature: Option<(PlayerColor, CosmeticLoadout, WeaponId)>,
}

// ======================= СТАРТОВАЯ НАСТРОЙКА 3D МИРА =======================

pub fn setup_3d_scene(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    match_state: Res<ClientMatchState>,
    mut chunk_map: ResMut<ChunkEntityMap>,
) {
    let (sky, fog, fog_s, fog_e, sun_rgb, sun_lux, amb_rgb, amb_b) =
        match_state.biome.atmosphere();

    commands.insert_resource(AmbientLight {
        color: Color::srgb(amb_rgb[0], amb_rgb[1], amb_rgb[2]),
        brightness: amb_b,
    });

    // Главная 3D-камера с HDR, Bloom и атмосферным туманом биома
    commands.spawn((
        Camera3dBundle {
            camera: Camera {
                hdr: true,
                clear_color: ClearColorConfig::Custom(Color::srgb(sky[0], sky[1], sky[2])),
                ..default()
            },
            projection: Projection::Perspective(PerspectiveProjection {
                fov: 55.0_f32.to_radians(),
                near: 0.12,
                far: 380.0,
                ..default()
            }),
            transform: Transform::from_xyz(0.0, 32.0, 56.0).looking_at(Vec3::new(0.0, 12.0, 0.0), Vec3::Y),
            ..default()
        },
        BloomSettings::NATURAL,
        FogSettings {
            color: Color::srgb(fog[0], fog[1], fog[2]),
            falloff: FogFalloff::Linear {
                start: fog_s,
                end: fog_e,
            },
            ..default()
        },
        MainCamera3d,
    ));

    // Главное солнце / кровавая луна / северное сияние с тенями
    commands.spawn((
        DirectionalLightBundle {
            directional_light: DirectionalLight {
                color: Color::srgb(sun_rgb[0], sun_rgb[1], sun_rgb[2]),
                illuminance: sun_lux,
                shadows_enabled: true,
                ..default()
            },
            transform: Transform::from_xyz(48.0, 76.0, 38.0).looking_at(Vec3::ZERO, Vec3::Y),
            ..default()
        },
        SunDirectionalLight,
    ));

    // Общий PBR-материал вокселей (умножает вершинные цвета AO на освещение)
    let vox_mat = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        perceptual_roughness: 0.84,
        metallic: 0.04,
        ..default()
    });
    chunk_map.shared_voxel_mat = vox_mat;

    // 3D-поверхность воды / лавы / снега / песка под островами
    let (liq_base, liq_crest, liq_em, liq_alpha) = match_state.liquid.visual_style();
    let liq_mesh = meshes.add(build_wavy_liquid_mesh(280.0, 56, 0.0, liq_base, liq_crest));
    let liq_mat = materials.add(StandardMaterial {
        base_color: Color::srgba(1.0, 1.0, 1.0, liq_alpha),
        emissive: LinearRgba::rgb(liq_em[0], liq_em[1], liq_em[2]),
        perceptual_roughness: 0.22,
        metallic: 0.15,
        alpha_mode: if liq_alpha < 0.96 {
            AlphaMode::Blend
        } else {
            AlphaMode::Opaque
        },
        ..default()
    });
    chunk_map.liquid_mesh_handle = liq_mesh.clone();
    chunk_map.liquid_mat_handle = liq_mat.clone();

    commands.spawn((
        PbrBundle {
            mesh: liq_mesh,
            material: liq_mat,
            transform: Transform::from_xyz(0.0, match_state.world.base_liquid_y, 0.0),
            ..default()
        },
        LiquidSurfaceEntity,
    ));

    // Погодные 3D-частицы атмосферы (снежинки, пепел, споры Хэллоуина, неон, песок)
    let weather_mesh = meshes.add(Cuboid::new(0.22, 0.22, 0.22));
    let weather_mat = materials.add(StandardMaterial {
        base_color: Color::srgba(0.95, 0.98, 1.0, 0.88),
        emissive: LinearRgba::rgb(0.45, 0.55, 0.70),
        unlit: true,
        alpha_mode: AlphaMode::Blend,
        ..default()
    });
    for i in 0..140 {
        let fi = i as f32;
        let sx = ((fi * 17.31).sin()) * 68.0;
        let sy = 8.0 + ((fi * 9.17).cos().abs()) * 36.0;
        let sz = ((fi * 23.77).cos()) * 68.0;
        commands.spawn((
            PbrBundle {
                mesh: weather_mesh.clone(),
                material: weather_mat.clone(),
                transform: Transform::from_xyz(sx, sy, sz),
                ..default()
            },
            WeatherParticle {
                seed_offset: Vec3::new(sx, sy, sz),
                speed: 2.2 + (fi % 5.0) * 0.65,
            },
        ));
    }

    // 28 точек 3D-дуги баллистического прицела
    let dot_mesh = meshes.add(Sphere::new(0.16));
    let dot_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(1.0, 0.92, 0.25),
        emissive: LinearRgba::rgb(1.8, 1.4, 0.2),
        unlit: true,
        ..default()
    });
    for idx in 0..28 {
        commands.spawn((
            PbrBundle {
                mesh: dot_mesh.clone(),
                material: dot_mat.clone(),
                visibility: Visibility::Hidden,
                ..default()
            },
            TrajectoryDot { idx },
        ));
    }

    // 3D-маркер целеуказания для Авиаудара / ПТУР / Телепорта / Стальной Балки
    let beacon_mesh = meshes.add(Cylinder::new(1.35, 0.16));
    let beacon_mat = materials.add(StandardMaterial {
        base_color: Color::srgba(0.15, 0.95, 1.0, 0.65),
        emissive: LinearRgba::rgb(0.2, 1.6, 2.0),
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        ..default()
    });
    commands.spawn((
        PbrBundle {
            mesh: beacon_mesh,
            material: beacon_mat,
            visibility: Visibility::Hidden,
            ..default()
        },
        AimTargetBeacon,
    ));

    // Стрелка-индикатор над активным червячком
    let arrow_mesh = meshes.add(Cone {
        radius: 0.28,
        height: 0.55,
    });
    let arrow_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(1.0, 0.88, 0.16),
        emissive: LinearRgba::rgb(1.6, 1.2, 0.1),
        unlit: true,
        ..default()
    });
    commands.spawn((
        PbrBundle {
            mesh: arrow_mesh,
            material: arrow_mat,
            visibility: Visibility::Hidden,
            ..default()
        },
        ActiveWormBeacon,
    ));

    // 3D-подиум для Гардероба и Магазина скинов (расположен в стороне на X = 260, чтобы не мешать арене!)
    spawn_shop_pedestal(&mut commands, &mut meshes, &mut materials);

    // Строим начальный демонстрационный архипелаг для главного меню
    rebuild_entire_voxel_world(
        &mut commands,
        &mut meshes,
        &mut materials,
        &match_state.world,
        &match_state.players,
        &mut chunk_map,
        &[],
    );
}

fn spawn_shop_pedestal(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    let stage_center = Vec3::new(260.0, 20.0, 0.0);
    commands.spawn((
        PbrBundle {
            mesh: meshes.add(Cylinder::new(2.3, 0.45)),
            material: materials.add(StandardMaterial {
                base_color: Color::srgb(0.14, 0.18, 0.28),
                metallic: 0.75,
                perceptual_roughness: 0.25,
                ..default()
            }),
            transform: Transform::from_translation(stage_center - Vec3::new(0.0, 0.24, 0.0)),
            ..default()
        },
        ShopStageEntity,
    ));
    commands.spawn((
        PbrBundle {
            mesh: meshes.add(Torus::new(2.15, 2.32)),
            material: materials.add(StandardMaterial {
                base_color: Color::srgb(0.20, 0.88, 1.0),
                emissive: LinearRgba::rgb(0.35, 1.5, 2.2),
                ..default()
            }),
            transform: Transform::from_translation(stage_center + Vec3::new(0.0, 0.01, 0.0)),
            ..default()
        },
        ShopStageEntity,
    ));
    commands.spawn((
        PointLightBundle {
            point_light: PointLight {
                color: Color::srgb(1.0, 0.96, 0.90),
                intensity: 180_000.0,
                range: 24.0,
                shadows_enabled: false,
                ..default()
            },
            transform: Transform::from_translation(stage_center + Vec3::new(2.4, 3.6, 3.2)),
            ..default()
        },
        ShopStageEntity,
    ));
}

/// Полностью пересобирает все чанки 3D-воксельной карты + флаги игроков на островах
pub fn rebuild_entire_voxel_world(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    world: &VoxelWorld,
    players: &[LobbyPlayer],
    chunk_map: &mut ChunkEntityMap,
    old_props: &[Entity],
) {
    for (_, ent) in chunk_map.map.drain() {
        commands.entity(ent).despawn_recursive();
    }
    for &e in old_props {
        commands.entity(e).despawn_recursive();
    }

    for cy in 0..CHUNKS_Y {
        for cz in 0..CHUNKS_Z {
            for cx in 0..CHUNKS_X {
                if let Some(mesh) = build_chunk_mesh(world, cx, cy, cz) {
                    let h = meshes.add(mesh);
                    let ent = commands
                        .spawn((
                            PbrBundle {
                                mesh: h,
                                material: chunk_map.shared_voxel_mat.clone(),
                                ..default()
                            },
                            VoxelChunkEntity,
                        ))
                        .id();
                    chunk_map.map.insert([cx, cy, cz], ent);
                }
            }
        }
    }

    // 3D-флаги на каждом острове в цвет его владельца!
    let pole_mesh = meshes.add(Cylinder::new(0.07, 3.2));
    let pole_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.75, 0.78, 0.84),
        metallic: 0.8,
        perceptual_roughness: 0.3,
        ..default()
    });
    let banner_mesh = meshes.add(Cuboid::new(1.35, 0.78, 0.08));

    for (idx, isl) in world.islands.iter().enumerate() {
        let col_rgb = players
            .get(idx)
            .map(|p| p.color.rgb())
            .unwrap_or_else(|| PlayerColor::ALL[idx % PlayerColor::ALL.len()].rgb());
        let banner_mat = materials.add(StandardMaterial {
            base_color: Color::srgb(col_rgb[0], col_rgb[1], col_rgb[2]),
            emissive: LinearRgba::rgb(col_rgb[0] * 0.25, col_rgb[1] * 0.25, col_rgb[2] * 0.25),
            perceptual_roughness: 0.55,
            ..default()
        });
        let base = Vec3::from_array(isl.flag_world);
        commands.spawn((
            PbrBundle {
                mesh: pole_mesh.clone(),
                material: pole_mat.clone(),
                transform: Transform::from_translation(base + Vec3::new(0.0, 1.6, 0.0)),
                ..default()
            },
            IslandPropEntity,
        ));
        commands.spawn((
            PbrBundle {
                mesh: banner_mesh.clone(),
                material: banner_mat,
                transform: Transform::from_translation(base + Vec3::new(0.68, 2.75, 0.0)),
                ..default()
            },
            IslandPropEntity,
        ));
    }
}

/// Перестраивает только затронутые взрывом/балкой чанки за доли миллисекунды!
pub fn rebuild_dirty_chunks(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    world: &VoxelWorld,
    dirty: &[[usize; 3]],
    chunk_map: &mut ChunkEntityMap,
) {
    for &coords in dirty {
        if let Some(old_ent) = chunk_map.map.remove(&coords) {
            commands.entity(old_ent).despawn_recursive();
        }
        if let Some(mesh) = build_chunk_mesh(world, coords[0], coords[1], coords[2]) {
            let h = meshes.add(mesh);
            let ent = commands
                .spawn((
                    PbrBundle {
                        mesh: h,
                        material: chunk_map.shared_voxel_mat.clone(),
                        ..default()
                    },
                    VoxelChunkEntity,
                ))
                .id();
            chunk_map.map.insert(coords, ent);
        }
    }
}

/// Применяет атмосферу, туман, свет и цвет жидкости при смене биома или старте боя
pub fn apply_biome_and_liquid_theme(
    biome: BiomeKind,
    liquid: HazardLiquid,
    mut ambient: ResMut<AmbientLight>,
    mut cam_q: Query<(&mut Camera, &mut FogSettings), With<MainCamera3d>>,
    mut sun_q: Query<&mut DirectionalLight, With<SunDirectionalLight>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    chunk_map: Res<ChunkEntityMap>,
) {
    let (sky, fog, fog_s, fog_e, sun_rgb, sun_lux, amb_rgb, amb_b) = biome.atmosphere();
    ambient.color = Color::srgb(amb_rgb[0], amb_rgb[1], amb_rgb[2]);
    ambient.brightness = amb_b;

    for (mut cam, mut fog_set) in &mut cam_q {
        cam.clear_color = ClearColorConfig::Custom(Color::srgb(sky[0], sky[1], sky[2]));
        fog_set.color = Color::srgb(fog[0], fog[1], fog[2]);
        fog_set.falloff = FogFalloff::Linear {
            start: fog_s,
            end: fog_e,
        };
    }
    for mut sun in &mut sun_q {
        sun.color = Color::srgb(sun_rgb[0], sun_rgb[1], sun_rgb[2]);
        sun.illuminance = sun_lux;
    }

    let (_base, _crest, liq_em, liq_alpha) = liquid.visual_style();
    if let Some(mat) = materials.get_mut(&chunk_map.liquid_mat_handle) {
        mat.base_color = Color::srgba(1.0, 1.0, 1.0, liq_alpha);
        mat.emissive = LinearRgba::rgb(liq_em[0], liq_em[1], liq_em[2]);
        mat.alpha_mode = if liq_alpha < 0.96 {
            AlphaMode::Blend
        } else {
            AlphaMode::Opaque
        };
    }
}

// ======================= 3D КОНСТРУКТОР ЧЕРВЯЧКОВ, ОДЕЖДЫ И ОРУЖИЯ =======================

#[allow(clippy::too_many_arguments)]
pub fn spawn_articulated_3d_worm(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    pos: Vec3,
    yaw: f32,
    pitch: f32,
    color: PlayerColor,
    loadout: CosmeticLoadout,
    weapon: WeaponId,
    jetpack_active: bool,
    walk_phase: f32,
) -> Entity {
    let rgb = color.rgb();
    let body_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(rgb[0], rgb[1], rgb[2]),
        perceptual_roughness: 0.52,
        metallic: 0.05,
        ..default()
    });
    let belly_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(
            (rgb[0] * 0.55 + 0.45).min(1.0),
            (rgb[1] * 0.55 + 0.42).min(1.0),
            (rgb[2] * 0.55 + 0.40).min(1.0),
        ),
        perceptual_roughness: 0.6,
        ..default()
    });
    let white_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.98, 0.98, 1.0),
        perceptual_roughness: 0.25,
        ..default()
    });
    let dark_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.08, 0.09, 0.12),
        perceptual_roughness: 0.3,
        ..default()
    });

    let bob = (walk_phase.sin().abs()) * 0.06;

    let root = commands
        .spawn(SpatialBundle {
            transform: Transform::from_translation(pos + Vec3::new(0.0, bob, 0.0))
                .with_rotation(Quat::from_rotation_y(yaw)),
            ..default()
        })
        .id();

    commands.entity(root).with_children(|parent| {
        // 1. Хвостик и сегментированное тело червячка
        parent.spawn(PbrBundle {
            mesh: meshes.add(Sphere::new(0.23)),
            material: body_mat.clone(),
            transform: Transform::from_xyz(0.0, 0.22, -0.32),
            ..default()
        });
        parent.spawn(PbrBundle {
            mesh: meshes.add(Sphere::new(0.30)),
            material: body_mat.clone(),
            transform: Transform::from_xyz(0.0, 0.30, -0.10),
            ..default()
        });
        parent.spawn(PbrBundle {
            mesh: meshes.add(Capsule3d::new(0.27, 0.34)),
            material: body_mat.clone(),
            transform: Transform::from_xyz(0.0, 0.56, 0.02),
            ..default()
        });
        parent.spawn(PbrBundle {
            mesh: meshes.add(Sphere::new(0.22)),
            material: belly_mat,
            transform: Transform::from_xyz(0.0, 0.50, 0.14).with_scale(Vec3::new(0.85, 1.15, 0.55)),
            ..default()
        });

        // 2. Выразительная голова и мордочка
        parent.spawn(PbrBundle {
            mesh: meshes.add(Sphere::new(0.29)),
            material: body_mat.clone(),
            transform: Transform::from_xyz(0.0, 0.92, 0.06),
            ..default()
        });
        parent.spawn(PbrBundle {
            mesh: meshes.add(Sphere::new(0.17)),
            material: body_mat.clone(),
            transform: Transform::from_xyz(0.0, 0.87, 0.27).with_scale(Vec3::new(1.1, 0.82, 1.0)),
            ..default()
        });

        // 3. Большие 3D-глаза Worms + зрачки + брови!
        for side in [-1.0f32, 1.0f32] {
            parent.spawn(PbrBundle {
                mesh: meshes.add(Sphere::new(0.095)),
                material: white_mat.clone(),
                transform: Transform::from_xyz(side * 0.11, 0.99, 0.28)
                    .with_scale(Vec3::new(0.88, 1.25, 0.72)),
                ..default()
            });
            parent.spawn(PbrBundle {
                mesh: meshes.add(Sphere::new(0.045)),
                material: dark_mat.clone(),
                transform: Transform::from_xyz(side * 0.105, 0.99, 0.35),
                ..default()
            });
            parent.spawn(PbrBundle {
                mesh: meshes.add(Cuboid::new(0.11, 0.03, 0.04)),
                material: dark_mat.clone(),
                transform: Transform::from_xyz(side * 0.11, 1.11, 0.30)
                    .with_rotation(Quat::from_rotation_z(-side * 0.22)),
                ..default()
            });
        }

        // 4. ГОЛОВНЫЕ УБОРЫ (HatSkin)
        spawn_hat_3d(parent, meshes, materials, loadout.hat);

        // 5. ОЧКИ И МАСКИ (EyewearSkin)
        spawn_eyewear_3d(parent, meshes, materials, loadout.eyewear);

        // 6. ОДЕЖДА, БРОНЯ И ПЛАЩИ (OutfitSkin)
        spawn_outfit_3d(parent, meshes, materials, loadout.outfit);

        // 7. ДЖЕТПАК (если активирован или выбран)
        if jetpack_active || weapon == WeaponId::Jetpack {
            let jet_mat = materials.add(StandardMaterial {
                base_color: Color::srgb(0.75, 0.80, 0.88),
                metallic: 0.85,
                perceptual_roughness: 0.25,
                ..default()
            });
            for sx in [-0.15f32, 0.15f32] {
                parent.spawn(PbrBundle {
                    mesh: meshes.add(Cylinder::new(0.085, 0.42)),
                    material: jet_mat.clone(),
                    transform: Transform::from_xyz(sx, 0.62, -0.24),
                    ..default()
                });
                if jetpack_active {
                    parent.spawn(PbrBundle {
                        mesh: meshes.add(Cone {
                            radius: 0.09,
                            height: 0.36,
                        }),
                        material: materials.add(StandardMaterial {
                            base_color: Color::srgb(1.0, 0.55, 0.1),
                            emissive: LinearRgba::rgb(2.6, 1.1, 0.15),
                            unlit: true,
                            ..default()
                        }),
                        transform: Transform::from_xyz(sx, 0.26, -0.24)
                            .with_rotation(Quat::from_rotation_x(std::f32::consts::PI)),
                        ..default()
                    });
                }
            }
        }

        // 8. 3D-ОРУЖИЕ В РУКАХ СО СКИНОМ (наклоняется по вертикальному углу прицела `pitch`!)
        spawn_weapon_3d(parent, meshes, materials, weapon, loadout.weapon_skin, pitch, body_mat);
    });

    root
}

fn spawn_hat_3d(
    parent: &mut ChildBuilder,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    hat: HatSkin,
) {
    match hat {
        HatSkin::None => {}
        HatSkin::ArmyHelmet => {
            parent.spawn(PbrBundle {
                mesh: meshes.add(Sphere::new(0.325)),
                material: materials.add(StandardMaterial {
                    base_color: Color::srgb(0.24, 0.36, 0.20),
                    perceptual_roughness: 0.65,
                    ..default()
                }),
                transform: Transform::from_xyz(0.0, 1.05, 0.04)
                    .with_scale(Vec3::new(1.04, 0.68, 1.08)),
                ..default()
            });
        }
        HatSkin::TopHat => {
            let black = materials.add(StandardMaterial {
                base_color: Color::srgb(0.10, 0.10, 0.13),
                perceptual_roughness: 0.35,
                ..default()
            });
            parent.spawn(PbrBundle {
                mesh: meshes.add(Cylinder::new(0.36, 0.05)),
                material: black.clone(),
                transform: Transform::from_xyz(0.0, 1.16, 0.05),
                ..default()
            });
            parent.spawn(PbrBundle {
                mesh: meshes.add(Cylinder::new(0.23, 0.36)),
                material: black,
                transform: Transform::from_xyz(0.0, 1.36, 0.05),
                ..default()
            });
            parent.spawn(PbrBundle {
                mesh: meshes.add(Cylinder::new(0.236, 0.06)),
                material: materials.add(StandardMaterial {
                    base_color: Color::srgb(0.88, 0.15, 0.20),
                    ..default()
                }),
                transform: Transform::from_xyz(0.0, 1.22, 0.05),
                ..default()
            });
        }
        HatSkin::SantaHat => {
            let white = materials.add(StandardMaterial {
                base_color: Color::srgb(0.97, 0.98, 1.0),
                perceptual_roughness: 0.85,
                ..default()
            });
            parent.spawn(PbrBundle {
                mesh: meshes.add(Torus::new(0.22, 0.30)),
                material: white.clone(),
                transform: Transform::from_xyz(0.0, 1.15, 0.05),
                ..default()
            });
            parent.spawn(PbrBundle {
                mesh: meshes.add(Cone {
                    radius: 0.27,
                    height: 0.46,
                }),
                material: materials.add(StandardMaterial {
                    base_color: Color::srgb(0.90, 0.12, 0.16),
                    perceptual_roughness: 0.65,
                    ..default()
                }),
                transform: Transform::from_xyz(0.0, 1.38, 0.02)
                    .with_rotation(Quat::from_rotation_x(-0.22)),
                ..default()
            });
            parent.spawn(PbrBundle {
                mesh: meshes.add(Sphere::new(0.085)),
                material: white,
                transform: Transform::from_xyz(0.0, 1.59, -0.06),
                ..default()
            });
        }
        HatSkin::PumpkinHead => {
            parent.spawn(PbrBundle {
                mesh: meshes.add(Sphere::new(0.35)),
                material: materials.add(StandardMaterial {
                    base_color: Color::srgb(0.96, 0.44, 0.06),
                    emissive: LinearRgba::rgb(0.45, 0.15, 0.01),
                    perceptual_roughness: 0.55,
                    ..default()
                }),
                transform: Transform::from_xyz(0.0, 0.96, 0.08)
                    .with_scale(Vec3::new(1.08, 0.92, 1.05)),
                ..default()
            });
            parent.spawn(PbrBundle {
                mesh: meshes.add(Cylinder::new(0.05, 0.16)),
                material: materials.add(StandardMaterial {
                    base_color: Color::srgb(0.20, 0.45, 0.14),
                    ..default()
                }),
                transform: Transform::from_xyz(0.0, 1.32, 0.08),
                ..default()
            });
        }
        HatSkin::WitchHat => {
            let purple = materials.add(StandardMaterial {
                base_color: Color::srgb(0.22, 0.10, 0.34),
                perceptual_roughness: 0.55,
                ..default()
            });
            parent.spawn(PbrBundle {
                mesh: meshes.add(Cylinder::new(0.42, 0.04)),
                material: purple.clone(),
                transform: Transform::from_xyz(0.0, 1.15, 0.05),
                ..default()
            });
            parent.spawn(PbrBundle {
                mesh: meshes.add(Cone {
                    radius: 0.24,
                    height: 0.52,
                }),
                material: purple,
                transform: Transform::from_xyz(0.0, 1.41, 0.05),
                ..default()
            });
        }
        HatSkin::VikingHorns => {
            parent.spawn(PbrBundle {
                mesh: meshes.add(Sphere::new(0.32)),
                material: materials.add(StandardMaterial {
                    base_color: Color::srgb(0.55, 0.58, 0.64),
                    metallic: 0.85,
                    perceptual_roughness: 0.32,
                    ..default()
                }),
                transform: Transform::from_xyz(0.0, 1.07, 0.05)
                    .with_scale(Vec3::new(1.0, 0.65, 1.0)),
                ..default()
            });
            let horn_mat = materials.add(StandardMaterial {
                base_color: Color::srgb(0.94, 0.90, 0.78),
                ..default()
            });
            for sx in [-1.0f32, 1.0f32] {
                parent.spawn(PbrBundle {
                    mesh: meshes.add(Cone {
                        radius: 0.075,
                        height: 0.32,
                    }),
                    material: horn_mat.clone(),
                    transform: Transform::from_xyz(sx * 0.34, 1.22, 0.05)
                        .with_rotation(Quat::from_rotation_z(-sx * 0.68)),
                    ..default()
                });
            }
        }
        HatSkin::CowboyHat => {
            let leather = materials.add(StandardMaterial {
                base_color: Color::srgb(0.52, 0.30, 0.14),
                perceptual_roughness: 0.7,
                ..default()
            });
            parent.spawn(PbrBundle {
                mesh: meshes.add(Cylinder::new(0.42, 0.04)),
                material: leather.clone(),
                transform: Transform::from_xyz(0.0, 1.15, 0.05)
                    .with_scale(Vec3::new(1.08, 1.0, 0.92)),
                ..default()
            });
            parent.spawn(PbrBundle {
                mesh: meshes.add(Cylinder::new(0.24, 0.22)),
                material: leather,
                transform: Transform::from_xyz(0.0, 1.26, 0.05),
                ..default()
            });
        }
        HatSkin::NinjaBand => {
            parent.spawn(PbrBundle {
                mesh: meshes.add(Cylinder::new(0.30, 0.09)),
                material: materials.add(StandardMaterial {
                    base_color: Color::srgb(0.12, 0.14, 0.20),
                    ..default()
                }),
                transform: Transform::from_xyz(0.0, 1.08, 0.06),
                ..default()
            });
            parent.spawn(PbrBundle {
                mesh: meshes.add(Cuboid::new(0.18, 0.07, 0.03)),
                material: materials.add(StandardMaterial {
                    base_color: Color::srgb(0.82, 0.86, 0.92),
                    metallic: 0.9,
                    perceptual_roughness: 0.2,
                    ..default()
                }),
                transform: Transform::from_xyz(0.0, 1.08, 0.35),
                ..default()
            });
        }
        HatSkin::CyberVisor => {
            parent.spawn(PbrBundle {
                mesh: meshes.add(Sphere::new(0.33)),
                material: materials.add(StandardMaterial {
                    base_color: Color::srgb(0.10, 0.14, 0.22),
                    metallic: 0.9,
                    perceptual_roughness: 0.18,
                    ..default()
                }),
                transform: Transform::from_xyz(0.0, 1.06, 0.05)
                    .with_scale(Vec3::new(1.02, 0.72, 1.06)),
                ..default()
            });
            parent.spawn(PbrBundle {
                mesh: meshes.add(Cuboid::new(0.07, 0.18, 0.48)),
                material: materials.add(StandardMaterial {
                    base_color: Color::srgb(0.1, 0.95, 1.0),
                    emissive: LinearRgba::rgb(0.2, 1.8, 2.4),
                    ..default()
                }),
                transform: Transform::from_xyz(0.0, 1.26, 0.04),
                ..default()
            });
        }
        HatSkin::AngelHalo => {
            parent.spawn(PbrBundle {
                mesh: meshes.add(Torus::new(0.20, 0.25)),
                material: materials.add(StandardMaterial {
                    base_color: Color::srgb(1.0, 0.88, 0.25),
                    emissive: LinearRgba::rgb(2.2, 1.65, 0.25),
                    ..default()
                }),
                transform: Transform::from_xyz(0.0, 1.38, 0.05),
                ..default()
            });
        }
        HatSkin::RoyalCrown => {
            let gold = materials.add(StandardMaterial {
                base_color: Color::srgb(1.0, 0.82, 0.18),
                emissive: LinearRgba::rgb(0.35, 0.24, 0.02),
                metallic: 0.95,
                perceptual_roughness: 0.15,
                ..default()
            });
            parent.spawn(PbrBundle {
                mesh: meshes.add(Cylinder::new(0.24, 0.16)),
                material: gold.clone(),
                transform: Transform::from_xyz(0.0, 1.23, 0.05),
                ..default()
            });
            for k in 0..5 {
                let a = (k as f32) * std::f32::consts::TAU / 5.0;
                parent.spawn(PbrBundle {
                    mesh: meshes.add(Cone {
                        radius: 0.055,
                        height: 0.14,
                    }),
                    material: gold.clone(),
                    transform: Transform::from_xyz(a.cos() * 0.19, 1.36, 0.05 + a.sin() * 0.19),
                    ..default()
                });
            }
        }
    }
}

fn spawn_eyewear_3d(
    parent: &mut ChildBuilder,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    eye: EyewearSkin,
) {
    match eye {
        EyewearSkin::None => {}
        EyewearSkin::CoolShades => {
            parent.spawn(PbrBundle {
                mesh: meshes.add(Cuboid::new(0.38, 0.11, 0.06)),
                material: materials.add(StandardMaterial {
                    base_color: Color::srgb(0.05, 0.06, 0.08),
                    metallic: 0.7,
                    perceptual_roughness: 0.12,
                    ..default()
                }),
                transform: Transform::from_xyz(0.0, 1.00, 0.36),
                ..default()
            });
        }
        EyewearSkin::PiratePatch => {
            parent.spawn(PbrBundle {
                mesh: meshes.add(Sphere::new(0.09)),
                material: materials.add(StandardMaterial {
                    base_color: Color::srgb(0.08, 0.08, 0.09),
                    ..default()
                }),
                transform: Transform::from_xyz(0.11, 1.00, 0.33)
                    .with_scale(Vec3::new(1.0, 1.0, 0.45)),
                ..default()
            });
        }
        EyewearSkin::Monocle => {
            parent.spawn(PbrBundle {
                mesh: meshes.add(Torus::new(0.075, 0.095)),
                material: materials.add(StandardMaterial {
                    base_color: Color::srgb(1.0, 0.82, 0.20),
                    metallic: 0.95,
                    perceptual_roughness: 0.16,
                    ..default()
                }),
                transform: Transform::from_xyz(0.11, 1.00, 0.37)
                    .with_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
                ..default()
            });
        }
        EyewearSkin::WelderGoggles => {
            for sx in [-0.11f32, 0.11f32] {
                parent.spawn(PbrBundle {
                    mesh: meshes.add(Cylinder::new(0.085, 0.08)),
                    material: materials.add(StandardMaterial {
                        base_color: Color::srgb(0.85, 0.55, 0.15),
                        emissive: LinearRgba::rgb(0.4, 0.2, 0.02),
                        metallic: 0.8,
                        ..default()
                    }),
                    transform: Transform::from_xyz(sx, 1.00, 0.35)
                        .with_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
                    ..default()
                });
            }
        }
        EyewearSkin::SkiGoggles => {
            parent.spawn(PbrBundle {
                mesh: meshes.add(Cuboid::new(0.40, 0.14, 0.08)),
                material: materials.add(StandardMaterial {
                    base_color: Color::srgb(0.18, 0.78, 1.0),
                    emissive: LinearRgba::rgb(0.1, 0.35, 0.65),
                    metallic: 0.9,
                    perceptual_roughness: 0.10,
                    ..default()
                }),
                transform: Transform::from_xyz(0.0, 1.00, 0.35),
                ..default()
            });
        }
        EyewearSkin::SpookyMask => {
            parent.spawn(PbrBundle {
                mesh: meshes.add(Sphere::new(0.24)),
                material: materials.add(StandardMaterial {
                    base_color: Color::srgb(0.92, 0.96, 0.90),
                    emissive: LinearRgba::rgb(0.12, 0.45, 0.18),
                    ..default()
                }),
                transform: Transform::from_xyz(0.0, 0.95, 0.24)
                    .with_scale(Vec3::new(1.05, 1.12, 0.55)),
                ..default()
            });
        }
        EyewearSkin::NeonScouter => {
            parent.spawn(PbrBundle {
                mesh: meshes.add(Cuboid::new(0.20, 0.12, 0.05)),
                material: materials.add(StandardMaterial {
                    base_color: Color::srgba(0.10, 1.0, 0.65, 0.75),
                    emissive: LinearRgba::rgb(0.15, 2.0, 1.1),
                    alpha_mode: AlphaMode::Blend,
                    unlit: true,
                    ..default()
                }),
                transform: Transform::from_xyz(0.12, 1.00, 0.38),
                ..default()
            });
        }
    }
}

fn spawn_outfit_3d(
    parent: &mut ChildBuilder,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    outfit: OutfitSkin,
) {
    match outfit {
        OutfitSkin::Classic => {}
        OutfitSkin::RedBowtie => {
            let red = materials.add(StandardMaterial {
                base_color: Color::srgb(0.92, 0.14, 0.20),
                ..default()
            });
            parent.spawn(PbrBundle {
                mesh: meshes.add(Cuboid::new(0.26, 0.10, 0.06)),
                material: red,
                transform: Transform::from_xyz(0.0, 0.74, 0.26),
                ..default()
            });
        }
        OutfitSkin::TacticalVest => {
            parent.spawn(PbrBundle {
                mesh: meshes.add(Cylinder::new(0.305, 0.32)),
                material: materials.add(StandardMaterial {
                    base_color: Color::srgb(0.20, 0.24, 0.20),
                    perceptual_roughness: 0.8,
                    ..default()
                }),
                transform: Transform::from_xyz(0.0, 0.58, 0.02),
                ..default()
            });
        }
        OutfitSkin::WinterScarf => {
            parent.spawn(PbrBundle {
                mesh: meshes.add(Torus::new(0.19, 0.28)),
                material: materials.add(StandardMaterial {
                    base_color: Color::srgb(0.90, 0.16, 0.20),
                    ..default()
                }),
                transform: Transform::from_xyz(0.0, 0.76, 0.06),
                ..default()
            });
            parent.spawn(PbrBundle {
                mesh: meshes.add(Cuboid::new(0.11, 0.32, 0.05)),
                material: materials.add(StandardMaterial {
                    base_color: Color::srgb(0.95, 0.96, 0.98),
                    ..default()
                }),
                transform: Transform::from_xyz(0.14, 0.60, 0.26),
                ..default()
            });
        }
        OutfitSkin::SkeletonSuit => {
            let bone = materials.add(StandardMaterial {
                base_color: Color::srgb(0.95, 0.96, 0.92),
                emissive: LinearRgba::rgb(0.18, 0.22, 0.16),
                ..default()
            });
            for ry in [0.46f32, 0.58, 0.70] {
                parent.spawn(PbrBundle {
                    mesh: meshes.add(Torus::new(0.24, 0.28)),
                    material: bone.clone(),
                    transform: Transform::from_xyz(0.0, ry, 0.03),
                    ..default()
                });
            }
        }
        OutfitSkin::HeroCape => {
            parent.spawn(PbrBundle {
                mesh: meshes.add(Cuboid::new(0.48, 0.62, 0.04)),
                material: materials.add(StandardMaterial {
                    base_color: Color::srgb(0.88, 0.14, 0.18),
                    perceptual_roughness: 0.6,
                    ..default()
                }),
                transform: Transform::from_xyz(0.0, 0.52, -0.26)
                    .with_rotation(Quat::from_rotation_x(0.28)),
                ..default()
            });
        }
        OutfitSkin::RoyalMantle => {
            parent.spawn(PbrBundle {
                mesh: meshes.add(Cuboid::new(0.54, 0.66, 0.05)),
                material: materials.add(StandardMaterial {
                    base_color: Color::srgb(0.56, 0.12, 0.76),
                    ..default()
                }),
                transform: Transform::from_xyz(0.0, 0.52, -0.26)
                    .with_rotation(Quat::from_rotation_x(0.28)),
                ..default()
            });
            parent.spawn(PbrBundle {
                mesh: meshes.add(Torus::new(0.22, 0.31)),
                material: materials.add(StandardMaterial {
                    base_color: Color::srgb(0.98, 0.96, 0.92),
                    ..default()
                }),
                transform: Transform::from_xyz(0.0, 0.77, 0.05),
                ..default()
            });
        }
        OutfitSkin::CyberExo => {
            parent.spawn(PbrBundle {
                mesh: meshes.add(Cylinder::new(0.31, 0.34)),
                material: materials.add(StandardMaterial {
                    base_color: Color::srgb(0.10, 0.14, 0.22),
                    emissive: LinearRgba::rgb(0.08, 0.95, 1.35),
                    metallic: 0.9,
                    perceptual_roughness: 0.2,
                    ..default()
                }),
                transform: Transform::from_xyz(0.0, 0.58, 0.02),
                ..default()
            });
        }
        OutfitSkin::GoldenArmor => {
            let gold = materials.add(StandardMaterial {
                base_color: Color::srgb(1.0, 0.82, 0.22),
                emissive: LinearRgba::rgb(0.28, 0.20, 0.03),
                metallic: 0.96,
                perceptual_roughness: 0.14,
                ..default()
            });
            parent.spawn(PbrBundle {
                mesh: meshes.add(Cylinder::new(0.315, 0.34)),
                material: gold.clone(),
                transform: Transform::from_xyz(0.0, 0.58, 0.02),
                ..default()
            });
            for sx in [-0.30f32, 0.30f32] {
                parent.spawn(PbrBundle {
                    mesh: meshes.add(Sphere::new(0.13)),
                    material: gold.clone(),
                    transform: Transform::from_xyz(sx, 0.74, 0.04),
                    ..default()
                });
            }
        }
    }
}

fn spawn_weapon_3d(
    parent: &mut ChildBuilder,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    weapon: WeaponId,
    w_skin: WeaponSkin,
    pitch: f32,
    hand_mat: Handle<StandardMaterial>,
) {
    if weapon == WeaponId::SkipTurn {
        return;
    }

    let (base_c, acc_c, em_c, metallic, rough) = w_skin.material_params();
    let main_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(base_c[0], base_c[1], base_c[2]),
        emissive: LinearRgba::rgb(em_c[0], em_c[1], em_c[2]),
        metallic,
        perceptual_roughness: rough,
        ..default()
    });
    let acc_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(acc_c[0], acc_c[1], acc_c[2]),
        emissive: LinearRgba::rgb(em_c[0] * 0.6, em_c[1] * 0.6, em_c[2] * 0.6),
        metallic: (metallic + 0.15).min(1.0),
        perceptual_roughness: rough * 0.8,
        ..default()
    });

    parent
        .spawn(SpatialBundle {
            transform: Transform::from_xyz(0.28, 0.68, 0.14)
                .with_rotation(Quat::from_rotation_x(-pitch)),
            ..default()
        })
        .with_children(|wp| {
            // 3D-лапка червячка, держащая оружие
            wp.spawn(PbrBundle {
                mesh: meshes.add(Sphere::new(0.09)),
                material: hand_mat,
                transform: Transform::from_xyz(-0.04, -0.04, 0.08),
                ..default()
            });

            match weapon {
                WeaponId::Bazooka | WeaponId::HomingMissile => {
                    wp.spawn(PbrBundle {
                        mesh: meshes.add(Cylinder::new(0.11, 0.92)),
                        material: main_mat,
                        transform: Transform::from_xyz(0.05, 0.06, 0.12)
                            .with_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
                        ..default()
                    });
                    for z in [-0.31, 0.30] {
                        wp.spawn(PbrBundle {
                            mesh: meshes.add(Cylinder::new(0.125, 0.065)),
                            material: acc_mat.clone(),
                            transform: Transform::from_xyz(0.05, 0.06, z)
                                .with_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
                            ..default()
                        });
                    }
                    wp.spawn(PbrBundle {
                        mesh: meshes.add(Cuboid::new(0.11, 0.16, 0.20)),
                        material: acc_mat.clone(),
                        transform: Transform::from_xyz(0.05, -0.07, 0.19),
                        ..default()
                    });
                    wp.spawn(PbrBundle {
                        mesh: meshes.add(Torus::new(0.10, 0.14)),
                        material: acc_mat,
                        transform: Transform::from_xyz(0.05, 0.06, 0.56)
                            .with_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
                        ..default()
                    });
                }
                WeaponId::Shotgun | WeaponId::SniperRifle => {
                    let barrel_len = if weapon == WeaponId::SniperRifle { 1.15 } else { 0.78 };
                    wp.spawn(PbrBundle {
                        mesh: meshes.add(Cuboid::new(0.08, 0.12, barrel_len)),
                        material: main_mat,
                        transform: Transform::from_xyz(0.04, 0.0, barrel_len * 0.35),
                        ..default()
                    });
                    for (size, position) in [
                        (Vec3::new(0.14, 0.16, 0.24), Vec3::new(0.04, -0.025, 0.12)),
                        (Vec3::new(0.12, 0.17, 0.18), Vec3::new(0.04, -0.035, -0.12)),
                    ] {
                        wp.spawn(PbrBundle {
                            mesh: meshes.add(Cuboid::new(size.x, size.y, size.z)),
                            material: acc_mat.clone(),
                            transform: Transform::from_translation(position),
                            ..default()
                        });
                    }
                    if weapon == WeaponId::SniperRifle {
                        wp.spawn(PbrBundle {
                            mesh: meshes.add(Cylinder::new(0.035, 0.32)),
                            material: acc_mat,
                            transform: Transform::from_xyz(0.04, 0.11, 0.25)
                                .with_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
                            ..default()
                        });
                    }
                }
                WeaponId::BaseballBat => {
                    wp.spawn(PbrBundle {
                        mesh: meshes.add(Cylinder::new(0.055, 0.85)),
                        material: main_mat,
                        transform: Transform::from_xyz(0.06, 0.28, 0.22)
                            .with_rotation(Quat::from_rotation_x(0.45)),
                        ..default()
                    });
                }
                WeaponId::HolyHandGrenade => {
                    wp.spawn(PbrBundle {
                        mesh: meshes.add(Sphere::new(0.16)),
                        material: materials.add(StandardMaterial {
                            base_color: Color::srgb(1.0, 0.84, 0.18),
                            emissive: LinearRgba::rgb(0.6, 0.45, 0.05),
                            metallic: 0.95,
                            perceptual_roughness: 0.15,
                            ..default()
                        }),
                        transform: Transform::from_xyz(0.04, 0.04, 0.26),
                        ..default()
                    });
                }
                WeaponId::FragGrenade | WeaponId::ClusterBomb | WeaponId::BananaBomb => {
                    wp.spawn(PbrBundle {
                        mesh: meshes.add(Sphere::new(0.14)),
                        material: main_mat,
                        transform: Transform::from_xyz(0.04, 0.02, 0.26),
                        ..default()
                    });
                }
                WeaponId::Dynamite => {
                    wp.spawn(PbrBundle {
                        mesh: meshes.add(Cylinder::new(0.07, 0.36)),
                        material: materials.add(StandardMaterial {
                            base_color: Color::srgb(0.92, 0.14, 0.14),
                            ..default()
                        }),
                        transform: Transform::from_xyz(0.04, 0.06, 0.24),
                        ..default()
                    });
                }
                _ => {
                    // Радиопульт авиаудара / телепорта / строй-инструмента
                    wp.spawn(PbrBundle {
                        mesh: meshes.add(Cuboid::new(0.16, 0.22, 0.10)),
                        material: acc_mat,
                        transform: Transform::from_xyz(0.04, 0.04, 0.24),
                        ..default()
                    });
                }
            }
        });
}

pub fn spawn_gravestone_3d(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    pos: Vec3,
    skin: GraveSkin,
    marker_is_shop: bool,
) {
    let ent = match skin {
        GraveSkin::StoneCross => commands
            .spawn(PbrBundle {
                mesh: meshes.add(Cuboid::new(0.55, 0.82, 0.18)),
                material: materials.add(StandardMaterial {
                    base_color: Color::srgb(0.55, 0.58, 0.62),
                    ..default()
                }),
                transform: Transform::from_translation(pos + Vec3::new(0.0, 0.41, 0.0)),
                ..default()
            })
            .id(),
        GraveSkin::WoodRip => commands
            .spawn(PbrBundle {
                mesh: meshes.add(Cuboid::new(0.52, 0.74, 0.12)),
                material: materials.add(StandardMaterial {
                    base_color: Color::srgb(0.54, 0.34, 0.18),
                    ..default()
                }),
                transform: Transform::from_translation(pos + Vec3::new(0.0, 0.37, 0.0)),
                ..default()
            })
            .id(),
        GraveSkin::JackLantern => commands
            .spawn(PbrBundle {
                mesh: meshes.add(Sphere::new(0.36)),
                material: materials.add(StandardMaterial {
                    base_color: Color::srgb(0.98, 0.46, 0.06),
                    emissive: LinearRgba::rgb(0.9, 0.35, 0.02),
                    ..default()
                }),
                transform: Transform::from_translation(pos + Vec3::new(0.0, 0.34, 0.0)),
                ..default()
            })
            .id(),
        GraveSkin::Snowman => commands
            .spawn(PbrBundle {
                mesh: meshes.add(Sphere::new(0.36)),
                material: materials.add(StandardMaterial {
                    base_color: Color::srgb(0.95, 0.98, 1.0),
                    ..default()
                }),
                transform: Transform::from_translation(pos + Vec3::new(0.0, 0.34, 0.0)),
                ..default()
            })
            .id(),
        GraveSkin::SwordInStone => commands
            .spawn(PbrBundle {
                mesh: meshes.add(Cuboid::new(0.14, 1.15, 0.06)),
                material: materials.add(StandardMaterial {
                    base_color: Color::srgb(0.82, 0.88, 0.96),
                    metallic: 0.92,
                    perceptual_roughness: 0.18,
                    ..default()
                }),
                transform: Transform::from_translation(pos + Vec3::new(0.0, 0.58, 0.0)),
                ..default()
            })
            .id(),
        GraveSkin::GoldenTrophy => commands
            .spawn(PbrBundle {
                mesh: meshes.add(Cylinder::new(0.28, 0.72)),
                material: materials.add(StandardMaterial {
                    base_color: Color::srgb(1.0, 0.82, 0.18),
                    emissive: LinearRgba::rgb(0.45, 0.32, 0.04),
                    metallic: 0.96,
                    perceptual_roughness: 0.12,
                    ..default()
                }),
                transform: Transform::from_translation(pos + Vec3::new(0.0, 0.36, 0.0)),
                ..default()
            })
            .id(),
    };

    if marker_is_shop {
        commands.entity(ent).insert(ShopWormRoot);
    } else {
        commands.entity(ent).insert(DynamicMatchEntity);
    }
}

// ======================= СИСТЕМЫ ОБНОВЛЕНИЯ КАДРА 3D СЦЕНЫ =======================

#[allow(clippy::too_many_arguments)]
pub fn sync_dynamic_3d_entities_system(
    mut commands: Commands,
    time: Res<Time>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    match_state: Res<ClientMatchState>,
    profile: Res<PlayerProfile>,
    mut cam_ctrl: ResMut<CameraController>,
    mut chunk_map: ResMut<ChunkEntityMap>,
    dyn_q: Query<Entity, With<DynamicMatchEntity>>,
    shop_worm_q: Query<Entity, With<ShopWormRoot>>,
    mut liq_q: Query<&mut Transform, (With<LiquidSurfaceEntity>, Without<ActiveWormBeacon>)>,
    mut beacon_q: Query<(&mut Transform, &mut Visibility), With<ActiveWormBeacon>>,
    mut shop_rot_q: Query<&mut Transform, (With<ShopWormRoot>, Without<LiquidSurfaceEntity>, Without<ActiveWormBeacon>)>,
) {
    let t = time.elapsed_seconds();
    let dt = time.delta_seconds();

    // 1. Анимация поверхности моря/лавы/снега и плавный подъём уровня жидкости!
    let target_liq_y = match_state
        .snapshot
        .as_ref()
        .map(|s| s.liquid_y)
        .unwrap_or(match_state.world.base_liquid_y);

    for mut ltr in &mut liq_q {
        ltr.translation.y += (target_liq_y - ltr.translation.y) * (8.0 * dt).min(1.0);
    }

    chunk_map.liquid_anim_accum += dt;
    if chunk_map.liquid_anim_accum >= 0.06 {
        chunk_map.liquid_anim_accum = 0.0;
        let (base_c, crest_c, _, _) = match_state.liquid.visual_style();
        if let Some(m) = meshes.get_mut(&chunk_map.liquid_mesh_handle) {
            *m = build_wavy_liquid_mesh(280.0, 48, t, base_c, crest_c);
        }
    }

    // 2. Обновляем 3D-превью червячка на подиуме Магазина / Гардероба
    if match_state.screen == ScreenState::ShopWardrobe {
        let sig = (
            profile.preferred_color,
            profile.loadout,
            match_state.selected_weapon,
        );
        if chunk_map.shop_preview_signature != Some(sig) {
            for e in &shop_worm_q {
                commands.entity(e).despawn_recursive();
            }
            let w_ent = spawn_articulated_3d_worm(
                &mut commands,
                &mut meshes,
                &mut materials,
                Vec3::new(260.0, 20.02, 0.0),
                cam_ctrl.shop_turntable_yaw,
                0.12,
                profile.preferred_color,
                profile.loadout,
                match_state.selected_weapon,
                false,
                0.0,
            );
            commands.entity(w_ent).insert(ShopWormRoot);
            spawn_gravestone_3d(
                &mut commands,
                &mut meshes,
                &mut materials,
                Vec3::new(261.25, 20.02, -0.45),
                profile.loadout.grave,
                true,
            );
            chunk_map.shop_preview_signature = Some(sig);
        } else {
            cam_ctrl.shop_turntable_yaw += dt * 0.55;
            for mut tr in &mut shop_rot_q {
                if (tr.translation.x - 260.0).abs() < 0.3 {
                    tr.rotation = Quat::from_rotation_y(cam_ctrl.shop_turntable_yaw);
                }
            }
        }
    }

    // 3. Перерисовываем динамические сущности активного 3D-боя (червячки, надгробия, ящики, ракеты, самолёт)
    for e in &dyn_q {
        commands.entity(e).despawn_recursive();
    }

    let Some(snap) = &match_state.snapshot else {
        for (_, mut vis) in &mut beacon_q {
            *vis = Visibility::Hidden;
        }
        return;
    };

    let player_lookup: HashMap<u32, &LobbyPlayer> =
        match_state.players.iter().map(|p| (p.id, p)).collect();

    let mut active_worm_pos_opt = None;

    for w in &snap.worms {
        let p_meta = player_lookup.get(&w.owner_id).copied();
        let col = p_meta.map(|p| p.color).unwrap_or(PlayerColor::Crimson);
        let loadout = p_meta.map(|p| p.cosmetics).unwrap_or_default();

        if w.alive {
            let speed_xz = (w.vel[0] * w.vel[0] + w.vel[2] * w.vel[2]).sqrt();
            let walk_phase = if speed_xz > 0.4 { t * 14.0 } else { 0.0 };
            let is_local_active = w.id == snap.active_worm_id && snap.phase == TurnPhase::Active;
            let draw_yaw = if is_local_active {
                match_state.local_yaw
            } else {
                w.yaw
            };
            let draw_pitch = if is_local_active {
                match_state.local_pitch
            } else {
                w.pitch
            };
            let draw_wep = if is_local_active {
                match_state.selected_weapon
            } else {
                w.equipped_weapon
            };

            let ent = spawn_articulated_3d_worm(
                &mut commands,
                &mut meshes,
                &mut materials,
                Vec3::from_array(w.pos),
                draw_yaw,
                draw_pitch,
                col,
                loadout,
                draw_wep,
                w.jetpack_active,
                walk_phase,
            );
            commands.entity(ent).insert(DynamicMatchEntity);

            if w.id == snap.active_worm_id {
                active_worm_pos_opt = Some(Vec3::from_array(w.pos));
            }
        } else if let Some(gp) = w.grave_pos {
            spawn_gravestone_3d(
                &mut commands,
                &mut meshes,
                &mut materials,
                Vec3::from_array(gp),
                loadout.grave,
                false,
            );
        }
    }

    // Прыгающий маркер над активным червячком + 3D-кольцо запаса ходьбы у его ног!
    for (mut btr, mut bvis) in &mut beacon_q {
        if let Some(awp) = active_worm_pos_opt.filter(|_| cam_ctrl.mode != MatchCamMode::ThirdPersonAim) {
            *bvis = Visibility::Visible;
            btr.translation = awp + Vec3::new(0.0, 2.25 + (t * 4.5).sin() * 0.18, 0.0);
            btr.rotation = Quat::from_rotation_x(std::f32::consts::PI) * Quat::from_rotation_y(t * 2.2);
        } else {
            *bvis = Visibility::Hidden;
        }
    }
    if let Some(awp) = active_worm_pos_opt {
        if matches!(snap.phase, TurnPhase::Active | TurnPhase::Retreat) {
            let frac = (snap.stamina_left / snap.stamina_max.max(0.1)).clamp(0.0, 1.0);
            let (ring_c, ring_em) = if frac <= 0.02 {
                ([0.95, 0.18, 0.22], [1.8, 0.2, 0.2])
            } else if frac < 0.35 {
                ([1.0, 0.72, 0.16], [1.6, 0.95, 0.15])
            } else {
                ([0.16, 0.94, 0.58], [0.25, 1.55, 0.85])
            };
            commands.spawn((
                PbrBundle {
                    mesh: meshes.add(Torus::new(0.46, 0.54)),
                    material: materials.add(StandardMaterial {
                        base_color: Color::srgba(ring_c[0], ring_c[1], ring_c[2], 0.85),
                        emissive: LinearRgba::rgb(ring_em[0], ring_em[1], ring_em[2]),
                        alpha_mode: AlphaMode::Blend,
                        unlit: true,
                        ..default()
                    }),
                    transform: Transform::from_translation(awp + Vec3::new(0.0, 0.06, 0.0)),
                    ..default()
                },
                DynamicMatchEntity,
            ));
        }
    }

    // Ящики снабжения, аптечки и сундуки с монетами (+ 3D-парашюты!)
    let crate_mesh = meshes.add(Cuboid::new(0.86, 0.86, 0.86));
    let chute_mesh = meshes.add(Sphere::new(0.75));
    let crate_mark_mesh = meshes.add(Cuboid::new(0.58, 0.18, 0.055));
    let crate_mark_tall_mesh = meshes.add(Cuboid::new(0.18, 0.58, 0.055));
    let crate_coin_mesh = meshes.add(Cylinder::new(0.21, 0.08));
    for cr in &snap.crates {
        let (base_c, em_c) = match cr.kind {
            CrateKind::Weapon(_, _) => ([0.62, 0.42, 0.20], [0.15, 0.08, 0.02]),
            CrateKind::Medkit(_) => ([0.95, 0.96, 0.98], [0.85, 0.12, 0.16]),
            CrateKind::Coins(_) => ([1.00, 0.82, 0.18], [0.75, 0.55, 0.06]),
        };
        let cpos = Vec3::from_array(cr.pos);
        commands.spawn((
            PbrBundle {
                mesh: crate_mesh.clone(),
                material: materials.add(StandardMaterial {
                    base_color: Color::srgb(base_c[0], base_c[1], base_c[2]),
                    emissive: LinearRgba::rgb(em_c[0], em_c[1], em_c[2]),
                    metallic: if matches!(cr.kind, CrateKind::Coins(_)) {
                        0.9
                    } else {
                        0.2
                    },
                    ..default()
                }),
                transform: Transform::from_translation(cpos + Vec3::new(0.0, 0.43, 0.0)),
                ..default()
            },
            DynamicMatchEntity,
        ));
        // Крупная метка на лицевой стороне различает тип груза даже без текстур.
        match cr.kind {
            CrateKind::Medkit(_) => {
                let cross_mat = materials.add(StandardMaterial {
                    base_color: Color::srgb(0.92, 0.08, 0.12),
                    emissive: LinearRgba::rgb(0.35, 0.01, 0.01),
                    ..default()
                });
                for (mesh, pos) in [
                    (crate_mark_mesh.clone(), cpos + Vec3::new(0.0, 0.43, 0.445)),
                    (crate_mark_tall_mesh.clone(), cpos + Vec3::new(0.0, 0.43, 0.445)),
                ] {
                    commands.spawn((
                        PbrBundle { mesh, material: cross_mat.clone(), transform: Transform::from_translation(pos), ..default() },
                        DynamicMatchEntity,
                    ));
                }
            }
            CrateKind::Coins(_) => {
                let coin_mat = materials.add(StandardMaterial {
                    base_color: Color::srgb(1.0, 0.78, 0.08),
                    metallic: 0.8,
                    emissive: LinearRgba::rgb(0.7, 0.36, 0.02),
                    ..default()
                });
                commands.spawn((
                    PbrBundle {
                        mesh: crate_coin_mesh.clone(),
                        material: coin_mat,
                        transform: Transform::from_translation(cpos + Vec3::new(0.0, 0.43, 0.45))
                            .with_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
                        ..default()
                    },
                    DynamicMatchEntity,
                ));
            }
            CrateKind::Weapon(_, _) => {
                let strap_mat = materials.add(StandardMaterial {
                    base_color: Color::srgb(0.88, 0.72, 0.42),
                    metallic: 0.35,
                    ..default()
                });
                for angle in [-0.65, 0.65] {
                    commands.spawn((
                        PbrBundle {
                            mesh: crate_mark_mesh.clone(),
                            material: strap_mat.clone(),
                            transform: Transform::from_translation(cpos + Vec3::new(0.0, 0.43, 0.45))
                                .with_rotation(Quat::from_rotation_z(angle)),
                            ..default()
                        },
                        DynamicMatchEntity,
                    ));
                }
            }
        }
        if cr.parachuting {
            commands.spawn((
                PbrBundle {
                    mesh: chute_mesh.clone(),
                    material: materials.add(StandardMaterial {
                        base_color: Color::srgb(0.96, 0.96, 0.98),
                        ..default()
                    }),
                    transform: Transform::from_translation(cpos + Vec3::new(0.0, 1.55, 0.0))
                        .with_scale(Vec3::new(1.15, 0.52, 1.15)),
                    ..default()
                },
                DynamicMatchEntity,
            ));
            // Подвесные стропы делают сброс читаемым с земли и отличают его от парящего куба.
            let cord_mat = materials.add(StandardMaterial {
                base_color: Color::srgb(0.92, 0.94, 0.98),
                unlit: true,
                ..default()
            });
            let cord_mesh = meshes.add(Cylinder::new(0.018, 1.0));
            for (dx, dz) in [(-0.34, -0.34), (0.34, -0.34), (-0.34, 0.34), (0.34, 0.34)] {
                let lower = cpos + Vec3::new(dx, 0.88, dz);
                let upper = cpos + Vec3::new(dx * 1.65, 1.85, dz * 1.65);
                let delta = upper - lower;
                commands.spawn((
                    PbrBundle {
                        mesh: cord_mesh.clone(),
                        material: cord_mat.clone(),
                        transform: Transform::from_translation((lower + upper) * 0.5)
                            .with_rotation(Quat::from_rotation_arc(Vec3::Y, delta.normalize()))
                            .with_scale(Vec3::new(1.0, delta.length(), 1.0)),
                        ..default()
                    },
                    DynamicMatchEntity,
                ));
            }
        }
    }

    // Летящие 3D-снаряды
    for pr in &snap.projectiles {
        let ppos = Vec3::from_array(pr.pos);
        let pvel = Vec3::from_array(pr.vel);
        let (rad, col, em) = match pr.kind {
            ProjectileKind::HolyGrenade => (0.34, [1.0, 0.86, 0.22], [1.8, 1.4, 0.2]),
            ProjectileKind::BananaMain | ProjectileKind::BananaShard => {
                (0.28, [1.0, 0.92, 0.12], [0.7, 0.6, 0.05])
            }
            ProjectileKind::Meteor => (0.62, [1.0, 0.36, 0.06], [2.8, 0.9, 0.1]),
            ProjectileKind::DynamiteStick => (0.24, [0.95, 0.14, 0.14], [1.2, 0.2, 0.1]),
            ProjectileKind::ProximityMine { armed } => {
                let blink = if armed && ((t * 6.0).sin() > 0.0) {
                    2.2
                } else {
                    0.2
                };
                (0.26, [0.22, 0.28, 0.24], [blink, 0.1, 0.1])
            }
            _ => (0.24, [0.95, 0.48, 0.14], [1.6, 0.65, 0.12]),
        };
        let mut tr = Transform::from_translation(ppos);
        let dir = pvel.normalize_or_zero();
        if dir.length_squared() > 0.5 {
            let up = if dir.y.abs() > 0.96 { Vec3::Z } else { Vec3::Y };
            tr.look_to(dir, up);
        }
        commands.spawn((
            PbrBundle {
                mesh: meshes.add(Sphere::new(rad)),
                material: materials.add(StandardMaterial {
                    base_color: Color::srgb(col[0], col[1], col[2]),
                    emissive: LinearRgba::rgb(em[0], em[1], em[2]),
                    ..default()
                }),
                transform: tr,
                ..default()
            },
            DynamicMatchEntity,
        ));
    }

    // 3D-штурмовик авиаудара в небе!
    if let Some((bpos, byaw)) = snap.bomber_visual {
        let bp = Vec3::from_array(bpos);
        let jet_mat = materials.add(StandardMaterial {
            base_color: Color::srgb(0.28, 0.34, 0.42),
            metallic: 0.8,
            perceptual_roughness: 0.3,
            ..default()
        });
        commands
            .spawn((
                SpatialBundle {
                    transform: Transform::from_translation(bp)
                        .with_rotation(Quat::from_rotation_y(byaw)),
                    ..default()
                },
                DynamicMatchEntity,
            ))
            .with_children(|jet| {
                jet.spawn(PbrBundle {
                    mesh: meshes.add(Cuboid::new(1.2, 0.9, 5.8)),
                    material: jet_mat.clone(),
                    ..default()
                });
                jet.spawn(PbrBundle {
                    mesh: meshes.add(Cuboid::new(6.8, 0.22, 1.6)),
                    material: jet_mat,
                    ..default()
                });
            });
    }
}

/// Обрабатывает ввод мыши/клавиатуры во время боя, управляет 3D-камерой, дугой прицела и выстрелами!
#[allow(clippy::too_many_arguments)]
pub fn handle_input_and_camera_system(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse_btn: Res<ButtonInput<MouseButton>>,
    mut motion_evr: EventReader<MouseMotion>,
    mut wheel_evr: EventReader<MouseWheel>,
    window_q: Query<&Window, With<PrimaryWindow>>,
    mut egui_ctx: EguiContexts,
    mut match_state: ResMut<ClientMatchState>,
    mut cam_ctrl: ResMut<CameraController>,
    mut net: ResMut<GameNetResource>,
    profile: Res<PlayerProfile>,
    audio: Res<GameAudio>,
    mut cam_q: Query<(&mut Transform, &Camera, &GlobalTransform), With<MainCamera3d>>,
    mut dots_q: Query<
        (&TrajectoryDot, &mut Transform, &mut Visibility),
        (Without<MainCamera3d>, Without<AimTargetBeacon>),
    >,
    mut target_beacon_q: Query<
        (&mut Transform, &mut Visibility),
        (With<AimTargetBeacon>, Without<MainCamera3d>, Without<TrajectoryDot>),
    >,
) {
    let dt = time.delta_seconds();
    // При создании окна на Windows egui-контекст может появиться на кадр позже.
    // В этот кадр считаем, что UI не захватывает ввод, и не роняем игровой цикл.
    let (ui_captures_mouse, ui_captures_kb) = if let Some(ctx) = egui_ctx.try_ctx_mut() {
        (
            ctx.wants_pointer_input() || ctx.is_pointer_over_area(),
            ctx.wants_keyboard_input(),
        )
    } else {
        (false, false)
    };

    let mut mouse_delta = Vec2::ZERO;
    for ev in motion_evr.read() {
        mouse_delta += ev.delta;
    }
    let mut scroll_y = 0.0f32;
    for ev in wheel_evr.read() {
        scroll_y += ev.y;
    }

    // Режим 1: Главное меню / Лобби — кинематографический облёт вокруг 3D-архипелага
    if match_state.screen != ScreenState::InMatch && match_state.screen != ScreenState::ShopWardrobe
    {
        cam_ctrl.menu_orbit_angle += dt * 0.14;
        let r = 64.0;
        let eye = Vec3::new(
            cam_ctrl.menu_orbit_angle.cos() * r,
            29.0,
            cam_ctrl.menu_orbit_angle.sin() * r,
        );
        if let Ok((mut ctr, _, _)) = cam_q.get_single_mut() {
            *ctr = Transform::from_translation(eye).looking_at(Vec3::new(0.0, 11.0, 0.0), Vec3::Y);
        }
        for (_, _, mut v) in &mut dots_q {
            *v = Visibility::Hidden;
        }
        for (_, mut v) in &mut target_beacon_q {
            *v = Visibility::Hidden;
        }
        return;
    }

    // Режим 2: Магазин и Гардероб — крупный план 3D-червячка на подиуме (можно крутить мышкой!)
    if match_state.screen == ScreenState::ShopWardrobe {
        if !ui_captures_mouse && (mouse_btn.pressed(MouseButton::Left) || mouse_btn.pressed(MouseButton::Right)) {
            cam_ctrl.shop_turntable_yaw += mouse_delta.x * 0.012;
        }
        if let Ok((mut ctr, _, _)) = cam_q.get_single_mut() {
            let stage = Vec3::new(260.0, 20.85, 0.0);
            *ctr = Transform::from_translation(stage + Vec3::new(0.55, 0.68, 3.85))
                .looking_at(stage + Vec3::new(-0.35, 0.05, 0.0), Vec3::Y);
        }
        return;
    }

    // Режим 3: АКТИВНЫЙ 3D-БОЙ!
    if !ui_captures_kb {
        if keys.just_pressed(KeyCode::Digit1) {
            cam_ctrl.mode = MatchCamMode::ThirdPersonAim;
        } else if keys.just_pressed(KeyCode::Digit2) {
            cam_ctrl.mode = MatchCamMode::TacticalOrbit;
        } else if keys.just_pressed(KeyCode::Digit3) {
            cam_ctrl.mode = MatchCamMode::ArchipelagoOverview;
        }
        if keys.just_pressed(KeyCode::KeyR) {
            match_state.girder_yaw_offset += std::f32::consts::FRAC_PI_4;
        }
        // Таймер гранаты клавишами F1..F5
        for (k_idx, kc) in [
            KeyCode::F1,
            KeyCode::F2,
            KeyCode::F3,
            KeyCode::F4,
            KeyCode::F5,
        ]
        .into_iter()
        .enumerate()
        {
            if keys.just_pressed(kc) {
                match_state.selected_fuse = (k_idx + 1) as u8;
            }
        }
    }

    let my_pid = net.my_player_id();
    let is_my_turn = match_state
        .snapshot
        .as_ref()
        .map(|s| {
            Some(s.active_player_id) == my_pid
                && matches!(s.phase, TurnPhase::Active | TurnPhase::Retreat)
        })
        .unwrap_or(false);
    let can_fire_now = match_state
        .snapshot
        .as_ref()
        .map(|s| Some(s.active_player_id) == my_pid && s.phase == TurnPhase::Active)
        .unwrap_or(false);

    // При начале нового нашего хода подхватываем начальный угол червячка и сфокусируем камеру
    let new_turn_info = match_state.snapshot.as_ref().and_then(|snap| {
        if snap.turn_number != match_state.last_synced_turn {
            let aw_angles = snap
                .worms
                .iter()
                .find(|w| w.id == snap.active_worm_id)
                .map(|aw| (aw.yaw, aw.pitch));
            Some((snap.turn_number, snap.active_player_id, aw_angles))
        } else {
            None
        }
    });
    if let Some((turn_num, active_pid, aw_angles)) = new_turn_info {
        match_state.last_synced_turn = turn_num;
        match_state.charging_power = false;
        match_state.current_power = 0.0;
        if let Some((aw_yaw, aw_pitch)) = aw_angles {
            if Some(active_pid) == my_pid {
                match_state.local_yaw = aw_yaw;
                match_state.local_pitch = aw_pitch;
                cam_ctrl.yaw = aw_yaw + std::f32::consts::PI;
                cam_ctrl.mode = MatchCamMode::ThirdPersonAim;
            }
            audio.trigger(|a| a.turn_horn = 1.0);
        }
    }

    // Вращение камеры и прицела ПКМ (или стрелками клавиатуры!)
    if !ui_captures_mouse && mouse_btn.pressed(MouseButton::Right) {
        let sens = profile.mouse_sensitivity;
        cam_ctrl.yaw -= mouse_delta.x * sens;
        cam_ctrl.pitch = (cam_ctrl.pitch + mouse_delta.y * sens).clamp(-0.35, 1.35);
        if is_my_turn && cam_ctrl.mode == MatchCamMode::ThirdPersonAim {
            match_state.local_yaw = cam_ctrl.yaw + std::f32::consts::PI;
            match_state.local_pitch = (-cam_ctrl.pitch + 0.38).clamp(-1.1, 1.38);
        }
    }
    if !ui_captures_kb && is_my_turn {
        if keys.pressed(KeyCode::ArrowLeft) {
            match_state.local_yaw += 1.65 * dt;
            if cam_ctrl.mode == MatchCamMode::ThirdPersonAim {
                cam_ctrl.yaw = match_state.local_yaw - std::f32::consts::PI;
            }
        }
        if keys.pressed(KeyCode::ArrowRight) {
            match_state.local_yaw -= 1.65 * dt;
            if cam_ctrl.mode == MatchCamMode::ThirdPersonAim {
                cam_ctrl.yaw = match_state.local_yaw - std::f32::consts::PI;
            }
        }
        if keys.pressed(KeyCode::ArrowUp) {
            match_state.local_pitch = (match_state.local_pitch + 1.35 * dt).min(1.38);
        }
        if keys.pressed(KeyCode::ArrowDown) {
            match_state.local_pitch = (match_state.local_pitch - 1.35 * dt).max(-1.1);
        }
    }

    if !ui_captures_mouse && scroll_y.abs() > 0.001 {
        cam_ctrl.distance = (cam_ctrl.distance - scroll_y * 2.2).clamp(5.5, 95.0);
    }

    // Вычисляем фокус камеры (активный червячок ИЛИ летящий снаряд для зрелищности!)
    if let Some(snap) = &match_state.snapshot {
        let proj_follow = if profile.follow_projectile_cam && snap.phase == TurnPhase::ProjectileSettle
        {
            snap.projectiles
                .iter()
                .find(|p| !matches!(p.kind, ProjectileKind::ProximityMine { armed: true }))
                .map(|p| Vec3::from_array(p.pos))
        } else {
            None
        };

        if let Some(ppos) = proj_follow {
            cam_ctrl.target_focus = ppos;
        } else if cam_ctrl.mode == MatchCamMode::ArchipelagoOverview {
            // В панорамном режиме WASD двигает обзор по арене, если не наш ход
            if !is_my_turn && !ui_captures_kb {
                let mut pan = Vec3::ZERO;
                if keys.pressed(KeyCode::KeyW) {
                    pan.z -= 1.0;
                }
                if keys.pressed(KeyCode::KeyS) {
                    pan.z += 1.0;
                }
                if keys.pressed(KeyCode::KeyA) {
                    pan.x -= 1.0;
                }
                if keys.pressed(KeyCode::KeyD) {
                    pan.x += 1.0;
                }
                cam_ctrl.target_focus += pan * 28.0 * dt;
            } else {
                cam_ctrl.target_focus = Vec3::new(0.0, 12.0, 0.0);
            }
        } else if let Some(aw) = snap.worms.iter().find(|w| w.id == snap.active_worm_id && w.alive) {
            cam_ctrl.target_focus = Vec3::from_array(aw.pos) + Vec3::new(0.0, 0.9, 0.0);
        }
    }

    cam_ctrl.focus = cam_ctrl
        .focus
        .lerp(cam_ctrl.target_focus, (10.0 * dt).min(1.0));

    let cam_dist = match cam_ctrl.mode {
        MatchCamMode::ThirdPersonAim => cam_ctrl.distance.clamp(5.2, 14.0),
        MatchCamMode::TacticalOrbit => cam_ctrl.distance.clamp(12.0, 52.0),
        MatchCamMode::ArchipelagoOverview => 76.0,
    };
    let eff_pitch = if cam_ctrl.mode == MatchCamMode::ArchipelagoOverview {
        1.05
    } else {
        cam_ctrl.pitch.clamp(-0.2, 1.32)
    };

    let cam_offset = Vec3::new(
        cam_ctrl.yaw.sin() * eff_pitch.cos() * cam_dist,
        eff_pitch.sin() * cam_dist + 1.4,
        cam_ctrl.yaw.cos() * eff_pitch.cos() * cam_dist,
    );

    let mut ray_from_cursor: Option<(Vec3, Vec3)> = None;
    if let Ok((mut ctr, camera, cam_gt)) = cam_q.get_single_mut() {
        let look_target = if cam_ctrl.mode == MatchCamMode::ThirdPersonAim && is_my_turn {
            let aim_fwd = Vec3::new(
                match_state.local_yaw.sin() * match_state.local_pitch.cos(),
                match_state.local_pitch.sin(),
                match_state.local_yaw.cos() * match_state.local_pitch.cos(),
            );
            cam_ctrl.focus + aim_fwd * 8.0
        } else {
            cam_ctrl.focus
        };
        let shoulder = if cam_ctrl.mode == MatchCamMode::ThirdPersonAim && is_my_turn {
            Vec3::new(-match_state.local_yaw.cos(), 0.0, match_state.local_yaw.sin()) * 1.45
                + Vec3::Y * 0.65
        } else {
            Vec3::ZERO
        };
        let eye_pos = cam_ctrl.focus + cam_offset + shoulder;
        let diff = look_target - eye_pos;
        if diff.length_squared() > 0.01 {
            let dir = diff.normalize();
            let up = if dir.y.abs() > 0.96 { Vec3::Z } else { Vec3::Y };
            let mut next_tr = Transform::from_translation(eye_pos);
            next_tr.look_to(dir, up);
            *ctr = next_tr;
        }

        if let Ok(win) = window_q.get_single() {
            if let Some(cursor_pos) = win.cursor_position() {
                if let Some(ray) = camera.viewport_to_world(cam_gt, cursor_pos) {
                    ray_from_cursor = Some((ray.origin, *ray.direction));
                }
            }
        }
    }

    // Отправка движения активного червячка (WASD + Пробел прыжок + Backspace сальто назад)
    if is_my_turn && !ui_captures_kb {
        let fwd = Vec2::new(match_state.local_yaw.sin(), match_state.local_yaw.cos());
        let right = Vec2::new(-match_state.local_yaw.cos(), match_state.local_yaw.sin());
        let mut mv = Vec2::ZERO;
        if keys.pressed(KeyCode::KeyW) {
            mv += fwd;
        }
        if keys.pressed(KeyCode::KeyS) {
            mv -= fwd;
        }
        if keys.pressed(KeyCode::KeyD) {
            mv += right;
        }
        if keys.pressed(KeyCode::KeyA) {
            mv -= right;
        }
        if mv.length_squared() > 0.01 {
            mv = mv.normalize();
        }

        let jump = keys.just_pressed(KeyCode::Space);
        let backflip = keys.just_pressed(KeyCode::Backspace);
        let jet_thrust = keys.pressed(KeyCode::Space);

        let jet_on = match_state
            .snapshot
            .as_ref()
            .and_then(|s| s.worms.iter().find(|w| w.id == s.active_worm_id))
            .map(|w| w.jetpack_active)
            .unwrap_or(false);
        audio.trigger(|a| a.jetpack_active = jet_on && jet_thrust);

        net.send(ClientPacket::ControlInput(WormControlInput {
            move_x: mv.x,
            move_z: mv.y,
            yaw: match_state.local_yaw,
            pitch: match_state.local_pitch,
            jump: jump && !jet_on,
            backflip,
            jetpack_thrust: jet_thrust,
            selected_weapon: match_state.selected_weapon,
            fuse_secs: match_state.selected_fuse,
        }));
    } else {
        audio.trigger(|a| a.jetpack_active = false);
    }

    // Обновляем 3D-дугу прицеливания, точку целеуказания и обработку ВЫСТРЕЛА (ЛКМ / Enter)!
    let active_worm_origin = match_state.snapshot.as_ref().and_then(|s| {
        s.worms
            .iter()
            .find(|w| w.id == s.active_worm_id && w.alive)
            .map(|w| [w.pos[0], w.pos[1] + 0.82, w.pos[2]])
    });

    let aim_dir = [
        match_state.local_yaw.sin() * match_state.local_pitch.cos(),
        match_state.local_pitch.sin(),
        match_state.local_yaw.cos() * match_state.local_pitch.cos(),
    ];
    let wep_spec = match_state.selected_weapon.spec();

    // Вычисляем 3D-точку на острове/мосту под курсором мыши для TargetPoint оружия!
    match_state.aimed_target_point = None;
    if can_fire_now && wep_spec.style == FireStyle::TargetPoint {
        if let Some((ro, rd)) = ray_from_cursor {
            if let Some((hit_p, _, _)) =
                match_state
                    .world
                    .raycast(ro.to_array(), rd.to_array(), 260.0)
            {
                match_state.aimed_target_point = Some(hit_p);
            }
        }
    }

    for (mut btr, mut bvis) in &mut target_beacon_q {
        if let Some(tp) = match_state.aimed_target_point {
            *bvis = Visibility::Visible;
            btr.translation = Vec3::from_array(tp) + Vec3::new(0.0, 0.12, 0.0);
            btr.rotation =
                Quat::from_rotation_y(match_state.local_yaw + match_state.girder_yaw_offset);
        } else {
            *bvis = Visibility::Hidden;
        }
    }

    // Отрисовка 3D-дуги баллистического прицела
    if can_fire_now
        && matches!(wep_spec.style, FireStyle::ChargePower | FireStyle::InstantAim)
        && active_worm_origin.is_some()
    {
        let orig = active_worm_origin.unwrap();
        let preview_power = if match_state.charging_power {
            match_state.current_power
        } else {
            0.68
        };
        let wind = match_state
            .snapshot
            .as_ref()
            .map(|s| s.wind)
            .unwrap_or([0.0; 3]);
        let pts = predict_trajectory(
            [
                orig[0] + aim_dir[0] * 0.7,
                orig[1] + aim_dir[1] * 0.4,
                orig[2] + aim_dir[2] * 0.7,
            ],
            aim_dir,
            match_state.selected_weapon,
            preview_power,
            wind,
            match_state.settings.low_gravity,
            28,
            0.045,
        );
        for (dot, mut dtr, mut dvis) in &mut dots_q {
            if let Some(&p) = pts.get(dot.idx) {
                *dvis = Visibility::Visible;
                dtr.translation = Vec3::from_array(p);
            } else {
                *dvis = Visibility::Hidden;
            }
        }
    } else {
        for (_, _, mut dvis) in &mut dots_q {
            *dvis = Visibility::Hidden;
        }
    }

    // ВЫСТРЕЛ ОРУЖИЕМ (ЛКМ на 3D-сцене ИЛИ клавиша Enter!)
    if can_fire_now && !ui_captures_mouse {
        let fire_hold = mouse_btn.pressed(MouseButton::Left)
            || (!ui_captures_kb && keys.pressed(KeyCode::Enter));
        let fire_just_clicked = mouse_btn.just_pressed(MouseButton::Left)
            || (!ui_captures_kb && keys.just_pressed(KeyCode::Enter));
        let fire_released = mouse_btn.just_released(MouseButton::Left)
            || (!ui_captures_kb && keys.just_released(KeyCode::Enter));

        match wep_spec.style {
            FireStyle::ChargePower => {
                if fire_just_clicked {
                    match_state.charging_power = true;
                    match_state.current_power = 0.10;
                } else if match_state.charging_power && fire_hold {
                    match_state.current_power = (match_state.current_power + dt * 0.78).min(1.0);
                    if match_state.current_power >= 1.0 {
                        // Авто-выстрел на 100% заряде!
                        let orig = active_worm_origin.unwrap_or([0.0, 16.0, 0.0]);
                        net.send(ClientPacket::FireWeapon {
                            weapon: match_state.selected_weapon,
                            power: 1.0,
                            fuse_secs: match_state.selected_fuse,
                            origin: orig,
                            aim_dir,
                            target_point: None,
                            girder_yaw: match_state.local_yaw + match_state.girder_yaw_offset,
                        });
                        match_state.charging_power = false;
                        match_state.current_power = 0.0;
                    }
                } else if match_state.charging_power && fire_released {
                    let pow = match_state.current_power.max(0.12);
                    let orig = active_worm_origin.unwrap_or([0.0, 16.0, 0.0]);
                    net.send(ClientPacket::FireWeapon {
                        weapon: match_state.selected_weapon,
                        power: pow,
                        fuse_secs: match_state.selected_fuse,
                        origin: orig,
                        aim_dir,
                        target_point: None,
                        girder_yaw: match_state.local_yaw + match_state.girder_yaw_offset,
                    });
                    match_state.charging_power = false;
                    match_state.current_power = 0.0;
                }
            }
            FireStyle::InstantAim | FireStyle::DropAtFeet => {
                if fire_just_clicked {
                    let orig = active_worm_origin.unwrap_or([0.0, 16.0, 0.0]);
                    net.send(ClientPacket::FireWeapon {
                        weapon: match_state.selected_weapon,
                        power: 1.0,
                        fuse_secs: match_state.selected_fuse,
                        origin: orig,
                        aim_dir,
                        target_point: None,
                        girder_yaw: match_state.local_yaw + match_state.girder_yaw_offset,
                    });
                }
            }
            FireStyle::TargetPoint => {
                if fire_just_clicked {
                    if let Some(tp) = match_state.aimed_target_point {
                        // Разворачиваем червячка к выбранной точке!
                        if let Some(orig) = active_worm_origin {
                            match_state.local_yaw = (tp[0] - orig[0]).atan2(tp[2] - orig[2]);
                        }
                        let orig = active_worm_origin.unwrap_or([0.0, 16.0, 0.0]);
                        net.send(ClientPacket::FireWeapon {
                            weapon: match_state.selected_weapon,
                            power: 1.0,
                            fuse_secs: match_state.selected_fuse,
                            origin: orig,
                            aim_dir,
                            target_point: Some(tp),
                            girder_yaw: match_state.local_yaw + match_state.girder_yaw_offset,
                        });
                    }
                }
            }
        }
    }
}

/// Анимация 3D-взрывов, разлетающихся воксельных осколков и атмосферных погодных частиц биома
pub fn animate_fx_and_weather_system(
    mut commands: Commands,
    time: Res<Time>,
    mut match_state: ResMut<ClientMatchState>,
    mut exp_q: Query<(Entity, &mut ExplosionFxEntity, &mut Transform)>,
    mut deb_q: Query<(Entity, &mut DebrisParticle, &mut Transform), Without<ExplosionFxEntity>>,
    mut weather_q: Query<
        (&WeatherParticle, &mut Transform),
        (Without<ExplosionFxEntity>, Without<DebrisParticle>),
    >,
) {
    let dt = time.delta_seconds();
    let t = time.elapsed_seconds();

    // Вспышки взрывов
    for (ent, mut ex, mut tr) in &mut exp_q {
        ex.timer += dt;
        let frac = (ex.timer / ex.max_time).clamp(0.0, 1.0);
        if frac >= 1.0 {
            commands.entity(ent).despawn_recursive();
        } else {
            let s = ex.max_scale * (0.25 + 0.85 * (frac * std::f32::consts::PI).sin());
            tr.scale = Vec3::splat(s.max(0.05));
        }
    }

    // Разлетающиеся 3D-кубики породы и брызги
    for (ent, mut deb, mut tr) in &mut deb_q {
        deb.ttl -= dt;
        if deb.ttl <= 0.0 {
            commands.entity(ent).despawn_recursive();
        } else {
            deb.vel.y -= 18.5 * dt;
            tr.translation += deb.vel * dt;
            tr.rotate_local_x(4.5 * dt);
            tr.rotate_local_z(3.2 * dt);
        }
    }

    // Атмосферная 3D-погода каждого биома
    let weather = match_state.biome.weather();
    for (wp, mut tr) in &mut weather_q {
        match weather {
            WeatherKind::Snowfall | WeatherKind::Blizzard => {
                let drift = if weather == WeatherKind::Blizzard { 8.5 } else { 2.0 };
                let y = 42.0 - ((t * wp.speed + wp.seed_offset.y) % 40.0);
                let x = wp.seed_offset.x + (t * 0.9 + wp.seed_offset.z).sin() * drift;
                tr.translation = Vec3::new(x, y, wp.seed_offset.z);
                tr.scale = Vec3::splat(0.95);
            }
            WeatherKind::SpookySpores | WeatherKind::VolcanicAsh => {
                // Восходящие искры и парящие мистические споры!
                let y = 5.0 + ((t * wp.speed * 0.7 + wp.seed_offset.y) % 36.0);
                let x = wp.seed_offset.x + (t * 1.4 + wp.seed_offset.x).sin() * 2.5;
                tr.translation = Vec3::new(x, y, wp.seed_offset.z);
                tr.scale = Vec3::splat(0.85);
            }
            WeatherKind::Sandstorm => {
                let x = ((wp.seed_offset.x + t * wp.speed * 6.0 + 70.0) % 140.0) - 70.0;
                tr.translation = Vec3::new(x, wp.seed_offset.y * 0.75, wp.seed_offset.z);
                tr.scale = Vec3::new(2.2, 0.5, 0.5);
            }
            WeatherKind::NeonRain => {
                let y = 44.0 - ((t * wp.speed * 5.0 + wp.seed_offset.y) % 42.0);
                tr.translation = Vec3::new(wp.seed_offset.x, y, wp.seed_offset.z);
                tr.scale = Vec3::new(0.28, 3.2, 0.28);
            }
            WeatherKind::SeaBreeze => {
                let y = wp.seed_offset.y + (t * 0.8 + wp.seed_offset.x).sin() * 1.4;
                tr.translation = Vec3::new(wp.seed_offset.x, y, wp.seed_offset.z);
                tr.scale = Vec3::splat(0.55);
            }
        }
    }

    // Таймеры всплывающих цифр урона и киллфида
    for ft in &mut match_state.floating_texts {
        ft.ttl -= dt;
        ft.world_pos.y += 1.6 * dt;
    }
    match_state.floating_texts.retain(|f| f.ttl > 0.0);

    for kf in &mut match_state.kill_feed {
        kf.2 -= dt;
    }
    match_state.kill_feed.retain(|k| k.2 > 0.0);
}

pub fn spawn_3d_explosion_burst(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    pos: Vec3,
    radius: f32,
    is_holy: bool,
) {
    let col = if is_holy {
        ([1.0, 0.94, 0.45], [3.5, 2.8, 0.6])
    } else {
        ([1.0, 0.48, 0.10], [2.8, 1.1, 0.12])
    };
    commands.spawn((
        PbrBundle {
            mesh: meshes.add(Sphere::new(1.0)),
            material: materials.add(StandardMaterial {
                base_color: Color::srgba(col.0[0], col.0[1], col.0[2], 0.86),
                emissive: LinearRgba::rgb(col.1[0], col.1[1], col.1[2]),
                alpha_mode: AlphaMode::Blend,
                unlit: true,
                ..default()
            }),
            transform: Transform::from_translation(pos).with_scale(Vec3::splat(0.3)),
            ..default()
        },
        ExplosionFxEntity {
            timer: 0.0,
            max_time: if is_holy { 0.72 } else { 0.46 },
            max_scale: radius * 1.05,
        },
    ));

    let deb_mesh = meshes.add(Cuboid::new(0.28, 0.28, 0.28));
    let deb_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.32, 0.28, 0.25),
        emissive: LinearRgba::rgb(0.5, 0.18, 0.04),
        ..default()
    });
    for i in 0..12 {
        let a = (i as f32) * std::f32::consts::TAU / 12.0;
        let spd = 6.0 + (i % 4) as f32 * 2.8;
        commands.spawn((
            PbrBundle {
                mesh: deb_mesh.clone(),
                material: deb_mat.clone(),
                transform: Transform::from_translation(pos + Vec3::new(0.0, 0.3, 0.0)),
                ..default()
            },
            DebrisParticle {
                vel: Vec3::new(a.cos() * spd, 8.5 + (i % 3) as f32 * 3.0, a.sin() * spd),
                ttl: 0.95,
            },
        ));
    }
}
