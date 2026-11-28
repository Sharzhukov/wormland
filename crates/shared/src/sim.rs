use crate::biomes::{BiomeKind, HazardLiquid};
use crate::protocol::*;
use crate::voxel::{TerrainOp, VoxelWorld, VOXEL_SIZE};
use crate::weapons::{AmmoInventory, WeaponId};
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use std::collections::HashMap;

pub const WORM_RADIUS: f32 = 0.34;
pub const WORM_HEIGHT: f32 = 1.15;
pub const BASE_GRAVITY: f32 = 19.6;

/// Вычисляет 3D-точки баллистической дуги прицеливания с точным учётом гравитации и ветра
pub fn predict_trajectory(
    origin: [f32; 3],
    aim_dir: [f32; 3],
    weapon: WeaponId,
    power: f32,
    wind: [f32; 3],
    low_gravity: bool,
    steps: usize,
    dt: f32,
) -> Vec<[f32; 3]> {
    let spec = weapon.spec();
    let p = power.clamp(0.05, 1.0);
    let speed = spec.speed_min + (spec.speed_max - spec.speed_min) * p;
    let dlen = (aim_dir[0] * aim_dir[0] + aim_dir[1] * aim_dir[1] + aim_dir[2] * aim_dir[2])
        .sqrt()
        .max(1e-4);
    let mut vel = [
        aim_dir[0] / dlen * speed,
        aim_dir[1] / dlen * speed,
        aim_dir[2] / dlen * speed,
    ];
    let mut pos = origin;
    let grav = if low_gravity {
        BASE_GRAVITY * 0.52
    } else {
        BASE_GRAVITY
    } * spec.gravity_scale;

    let mut pts = Vec::with_capacity(steps);
    for _ in 0..steps {
        pts.push(pos);
        vel[0] += wind[0] * spec.wind_factor * dt;
        vel[1] -= grav * dt;
        vel[2] += wind[2] * spec.wind_factor * dt;
        pos[0] += vel[0] * dt;
        pos[1] += vel[1] * dt;
        pos[2] += vel[2] * dt;
    }
    pts
}

#[derive(Clone)]
struct PendingStrikeDrop {
    delay: f32,
    owner_id: u32,
    weapon: WeaponId,
    kind: ProjectileKind,
    pos: [f32; 3],
    vel: [f32; 3],
}

pub struct MatchSim {
    pub settings: MatchSettings,
    pub seed: u64,
    pub biome: BiomeKind,
    pub liquid: HazardLiquid,
    pub world: VoxelWorld,
    pub terrain_history: Vec<TerrainOp>,
    pub players: Vec<LobbyPlayer>,
    pub worms: Vec<WormState>,
    pub projectiles: Vec<ProjectileState>,
    pub crates: Vec<SupplyCrate>,
    pub inventories: HashMap<u32, AmmoInventory>,
    pub koth_scores: HashMap<u32, u32>,
    pub kills: HashMap<u32, u32>,
    pub damage_dealt: HashMap<u32, i32>,
    pub bonus_coins: HashMap<u32, u32>,

    pub tick: u64,
    pub phase: TurnPhase,
    pub turn_number: u32,
    pub round_number: u32,
    pub player_order_cursor: usize,
    pub player_worm_cursors: HashMap<u32, usize>,
    pub active_player_id: u32,
    pub active_worm_id: u32,
    pub phase_timer: f32,
    pub shots_remaining: u8,
    pub stamina_left: f32,
    pub stamina_max: f32,
    pub sudden_death_active: bool,
    pub wind: [f32; 3],
    pub liquid_y: f32,

    pub last_input: WormControlInput,
    pub bomber_visual: Option<([f32; 3], f32, f32)>, // (pos, yaw, remaining_time)
    pending_drops: Vec<PendingStrikeDrop>,

    next_proj_id: u32,
    next_crate_id: u32,
    rng: StdRng,

    pub out_terrain_ops: Vec<TerrainOp>,
    pub out_fx: Vec<MatchFxEvent>,
    pub out_coin_grants: Vec<(u32, u32, String)>,
    pub out_notices: Vec<(u32, String, bool)>, // (player_id, msg, is_error)
}

impl MatchSim {
    pub fn new(mut settings: MatchSettings, players: Vec<LobbyPlayer>, seed: u64) -> Self {
        let mut rng = StdRng::seed_from_u64(seed);

        // Единые границы для сетевого лобби, CLI, веб-панели и сохранённых настроек.
        settings.sanitize();

        // Применяем пресеты специальных режимов
        if settings.mode == GameMode::BattleRoyale {
            settings.liquid_rise_enabled = true;
            settings.liquid_start_turn = 1;
            settings.liquid_rise_speed = settings.liquid_rise_speed.max(0.75);
            settings.crate_drop_chance_pct = settings.crate_drop_chance_pct.max(85);
            settings.turn_time_secs = settings.turn_time_secs.min(28.0);
        } else if settings.mode == GameMode::ArtilleryPro {
            settings.wind_preset = WindPreset::Hurricane;
        }

        let biome = if settings.random_biome {
            BiomeKind::ALL[rng.gen_range(0..BiomeKind::ALL.len())]
        } else {
            settings.biome
        };
        let liquid = settings.liquid_setting.resolve(biome);

        // Сортируем игроков так, чтобы в командном режиме союзники получали соседние острова!
        let mut ordered_players = players;
        if settings.mode == GameMode::Teams {
            ordered_players.sort_by_key(|p| (p.team, p.id));
        }

        let world = VoxelWorld::generate_with_layout(
            ordered_players.len().max(2),
            biome,
            seed,
            settings.bridges_enabled,
            settings.arena_layout,
        );
        let base_liquid_y = world.base_liquid_y;

        // Создаём червячков каждого игрока на его личном острове
        let mut worms = Vec::new();
        let mut next_worm_id = 1u32;
        let worms_per = settings.worms_per_player.clamp(1, 4) as usize;
        let worm_titles = ["Капитан", "Штурмовик", "Подрывник", "Снайпер"];

        for (slot_idx, p) in ordered_players.iter().enumerate() {
            let island = &world.islands[slot_idx.min(world.islands.len() - 1)];
            for w_idx in 0..worms_per {
                let sp = island.spawn_points[w_idx % island.spawn_points.len()];
                // Поворачиваем червячка лицом к центру арены (ко всем остальным островам!)
                let yaw = (-sp[0]).atan2(-sp[2]);
                let name = if worms_per == 1 {
                    p.nickname.clone()
                } else {
                    format!("{} - {}", p.nickname, worm_titles[w_idx % 4])
                };
                worms.push(WormState {
                    id: next_worm_id,
                    owner_id: p.id,
                    name,
                    pos: sp,
                    vel: [0.0, 0.0, 0.0],
                    yaw,
                    pitch: 0.18,
                    hp: settings.worm_initial_hp.clamp(50, 250),
                    max_hp: settings.worm_initial_hp.clamp(50, 250),
                    alive: true,
                    grounded: true,
                    jetpack_active: false,
                    jetpack_fuel: 100.0,
                    equipped_weapon: WeaponId::Bazooka,
                    grave_pos: None,
                });
                next_worm_id += 1;
            }
        }

        let mut inventories = HashMap::new();
        let mut koth_scores = HashMap::new();
        let mut kills = HashMap::new();
        let mut damage_dealt = HashMap::new();
        let mut bonus_coins = HashMap::new();
        let mut player_worm_cursors = HashMap::new();

        let is_mayhem = settings.mode == GameMode::Mayhem;
        let is_artillery = settings.mode == GameMode::ArtilleryPro;
        for p in &ordered_players {
            inventories.insert(p.id, AmmoInventory::new_standard(is_mayhem, is_artillery));
            koth_scores.insert(p.id, 0);
            kills.insert(p.id, 0);
            damage_dealt.insert(p.id, 0);
            bonus_coins.insert(p.id, 0);
            player_worm_cursors.insert(p.id, 0);
        }

        let mut sim = Self {
            settings,
            seed,
            biome,
            liquid,
            world,
            terrain_history: Vec::new(),
            players: ordered_players,
            worms,
            projectiles: Vec::new(),
            crates: Vec::new(),
            inventories,
            koth_scores,
            kills,
            damage_dealt,
            bonus_coins,
            tick: 0,
            phase: TurnPhase::Active,
            turn_number: 0,
            round_number: 1,
            player_order_cursor: 0,
            player_worm_cursors,
            active_player_id: 0,
            active_worm_id: 0,
            phase_timer: 40.0,
            shots_remaining: 1,
            stamina_left: 14.0,
            stamina_max: 14.0,
            sudden_death_active: false,
            wind: [0.0, 0.0, 0.0],
            liquid_y: base_liquid_y,
            last_input: WormControlInput::default(),
            bomber_visual: None,
            pending_drops: Vec::new(),
            next_proj_id: 1,
            next_crate_id: 1,
            rng,
            out_terrain_ops: Vec::new(),
            out_fx: Vec::new(),
            out_coin_grants: Vec::new(),
            out_notices: Vec::new(),
        };

        // Стартовый бонусный сундук на Центральном Острове!
        sim.spawn_crate_at_hub();
        sim.begin_next_turn(true);
        sim
    }

    pub fn build_init_payload(&self) -> MatchInitPayload {
        MatchInitPayload {
            seed: self.seed,
            resolved_biome: self.biome,
            resolved_liquid: self.liquid,
            settings: self.settings.clone(),
            players: self.players.clone(),
            islands: self.world.islands.clone(),
            bridges: self.world.bridges.clone(),
            hub_center: self.world.hub_center_world,
            terrain_history: self.terrain_history.clone(),
        }
    }

    pub fn build_world_snapshot(&self) -> WorldSnapshot {
        let inventories = self
            .players
            .iter()
            .map(|p| {
                let counts = self
                    .inventories
                    .get(&p.id)
                    .map(|inv| inv.counts)
                    .unwrap_or([0; 18]);
                (p.id, counts)
            })
            .collect();
        let koth_scores = self
            .players
            .iter()
            .map(|p| (p.id, *self.koth_scores.get(&p.id).unwrap_or(&0)))
            .collect();

        WorldSnapshot {
            tick: self.tick,
            phase: self.phase,
            turn_number: self.turn_number,
            round_number: self.round_number,
            active_player_id: self.active_player_id,
            active_worm_id: self.active_worm_id,
            phase_timer: self.phase_timer,
            shots_remaining: self.shots_remaining,
            stamina_left: self.stamina_left,
            stamina_max: self.stamina_max,
            sudden_death_active: self.sudden_death_active,
            wind: self.wind,
            liquid_y: self.liquid_y,
            worms: self.worms.clone(),
            projectiles: self.projectiles.clone(),
            crates: self.crates.clone(),
            inventories,
            koth_scores,
            bomber_visual: self.bomber_visual.map(|(p, y, _)| (p, y)),
        }
    }

    pub fn apply_player_input(&mut self, player_id: u32, input: WormControlInput) {
        if player_id != self.active_player_id {
            return;
        }
        if self.phase != TurnPhase::Active && self.phase != TurnPhase::Retreat {
            return;
        }
        let can_spend_jump = !self.settings.walk_limit_enabled || self.stamina_left >= 1.1;
        if let Some(w) = self.worms.iter_mut().find(|w| w.id == self.active_worm_id && w.alive) {
            w.yaw = input.yaw;
            w.pitch = input.pitch.clamp(-1.35, 1.42);
            if self.phase == TurnPhase::Active {
                w.equipped_weapon = input.selected_weapon;
            }
            if input.jump && w.grounded && can_spend_jump {
                let fwd_x = w.yaw.sin();
                let fwd_z = w.yaw.cos();
                w.vel[0] += fwd_x * 4.8;
                w.vel[1] = 8.4;
                w.vel[2] += fwd_z * 4.8;
                w.grounded = false;
                if self.settings.walk_limit_enabled {
                    self.stamina_left = (self.stamina_left - 2.0).max(0.0);
                }
            } else if input.backflip && w.grounded && can_spend_jump {
                let fwd_x = w.yaw.sin();
                let fwd_z = w.yaw.cos();
                w.vel[0] -= fwd_x * 2.8;
                w.vel[1] = 11.2;
                w.vel[2] -= fwd_z * 2.8;
                w.grounded = false;
                if self.settings.walk_limit_enabled {
                    self.stamina_left = (self.stamina_left - 2.6).max(0.0);
                }
            }
        }
        self.last_input = input;
    }

    pub fn fire_weapon(
        &mut self,
        player_id: u32,
        weapon: WeaponId,
        power: f32,
        fuse_secs: u8,
        origin_hint: [f32; 3],
        aim_dir: [f32; 3],
        target_point: Option<[f32; 3]>,
        girder_yaw: f32,
    ) {
        if self.phase != TurnPhase::Active || player_id != self.active_player_id {
            return;
        }
        let Some(worm_idx) = self
            .worms
            .iter()
            .position(|w| w.id == self.active_worm_id && w.alive)
        else {
            return;
        };

        let worm_pos = self.worms[worm_idx].pos;
        let dlen = (aim_dir[0] * aim_dir[0] + aim_dir[1] * aim_dir[1] + aim_dir[2] * aim_dir[2])
            .sqrt()
            .max(1e-4);
        let dir = [aim_dir[0] / dlen, aim_dir[1] / dlen, aim_dir[2] / dlen];

        // 1. Проверка разогрева супероружия в первых раундах (до списания патрона!)
        if weapon.is_superweapon()
            && self.settings.mode != GameMode::Mayhem
            && self.round_number <= self.settings.warmup_rounds
        {
            self.out_notices.push((
                player_id,
                format!(
                    "Оружие «{}» откроется с раунда #{} (сейчас раунд #{})!",
                    weapon.spec().name_ru,
                    self.settings.warmup_rounds + 1,
                    self.round_number
                ),
                true,
            ));
            return;
        }

        // 2. Предварительная проверка корректности точки Телепорта и Стальной Балки (чтобы не тратить заряд впустую!)
        if weapon == WeaponId::Teleport {
            let Some(tp) = target_point else {
                self.out_notices.push((
                    player_id,
                    "Наведите курсор на сушу острова или моста для телепортации!".to_string(),
                    true,
                ));
                return;
            };
            let safe_y = self
                .world
                .top_surface_world_y(tp[0], tp[2])
                .unwrap_or(tp[1] + 0.6);
            if safe_y <= self.liquid_y + 0.15 || tp[0].abs() > 64.0 || tp[2].abs() > 64.0 {
                self.out_notices.push((
                    player_id,
                    "Нельзя телепортироваться в опасную жидкость или за край карты!".to_string(),
                    true,
                ));
                return;
            }
        } else if weapon == WeaponId::SteelGirder {
            let build_pt = target_point.unwrap_or([
                worm_pos[0] + dir[0] * 4.5,
                worm_pos[1] + dir[1] * 2.5,
                worm_pos[2] + dir[2] * 4.5,
            ]);
            let dist_sq = (build_pt[0] - worm_pos[0]).powi(2)
                + (build_pt[1] - worm_pos[1]).powi(2)
                + (build_pt[2] - worm_pos[2]).powi(2);
            if dist_sq > 16.5 * 16.5 {
                self.out_notices.push((
                    player_id,
                    "Слишком далеко! Стальную балку можно строить не далее 16 м от бойца.".to_string(),
                    true,
                ));
                return;
            }
            let overlaps_worm = self.worms.iter().any(|w| {
                w.alive && {
                    let dx = w.pos[0] - build_pt[0];
                    let dy = (w.pos[1] + 0.55) - build_pt[1];
                    let dz = w.pos[2] - build_pt[2];
                    dx * dx + dy * dy + dz * dz < 1.45 * 1.45
                }
            });
            if overlaps_worm {
                self.out_notices.push((
                    player_id,
                    "Нельзя замуровывать живого червячка внутри стальной балки!".to_string(),
                    true,
                ));
                return;
            }
        }

        // 3. Проверяем и списываем патрон
        let has_ammo = self
            .inventories
            .get_mut(&player_id)
            .map(|inv| inv.consume(weapon))
            .unwrap_or(false);
        if !has_ammo {
            return;
        }

        let muzzle = {
            let _ = origin_hint;
            [
                worm_pos[0] + dir[0] * 0.72,
                worm_pos[1] + 0.78 + dir[1] * 0.42,
                worm_pos[2] + dir[2] * 0.72,
            ]
        };

        let spec = weapon.spec();
        let fuse = fuse_secs.clamp(1, 5) as f32;
        let p = power.clamp(0.08, 1.0);
        let speed = spec.speed_min + (spec.speed_max - spec.speed_min) * p;

        self.worms[worm_idx].equipped_weapon = weapon;
        self.out_fx.push(MatchFxEvent::WeaponFired {
            pos: muzzle,
            weapon,
        });

        match weapon {
            WeaponId::SkipTurn => {
                self.phase = TurnPhase::ProjectileSettle;
                self.phase_timer = 0.35;
                return;
            }
            WeaponId::Jetpack => {
                self.worms[worm_idx].jetpack_active = true;
                self.worms[worm_idx].jetpack_fuel = 100.0;
                // Джетпак не завершает ход — даёт перелететь на чужой остров и атаковать!
                return;
            }
            WeaponId::Teleport => {
                if let Some(tp) = target_point {
                    let safe_y = self
                        .world
                        .top_surface_world_y(tp[0], tp[2])
                        .unwrap_or(tp[1] + 0.6);
                    self.worms[worm_idx].pos = [tp[0], safe_y + 0.12, tp[2]];
                    self.worms[worm_idx].vel = [0.0, 0.0, 0.0];
                    self.worms[worm_idx].jetpack_active = false;
                }
                self.consume_shot_and_transition(weapon, 1.2);
                return;
            }
            WeaponId::SteelGirder => {
                let build_pt = target_point.unwrap_or([
                    worm_pos[0] + dir[0] * 4.5,
                    worm_pos[1] + dir[1] * 2.5,
                    worm_pos[2] + dir[2] * 4.5,
                ]);
                let op = TerrainOp::BuildGirder {
                    center: build_pt,
                    yaw: girder_yaw,
                    half_len_vox: 5,
                    half_wid_vox: 2,
                };
                self.apply_terrain_op(op);
                self.consume_shot_and_transition(weapon, 2.0);
                return;
            }
            WeaponId::PneumaticDrill => {
                let op = TerrainOp::CarveTunnel {
                    start: [worm_pos[0], worm_pos[1] + 0.5, worm_pos[2]],
                    dir,
                    length_world: 4.5,
                    radius_vox: spec.carve_radius_vox,
                };
                self.apply_terrain_op(op);
                // Наносит урон врагам прямо по курсу бурения
                let hit_center = [
                    worm_pos[0] + dir[0] * 1.8,
                    worm_pos[1] + 0.5 + dir[1] * 1.8,
                    worm_pos[2] + dir[2] * 1.8,
                ];
                self.apply_blast_damage(
                    player_id,
                    hit_center,
                    spec.blast_radius_world,
                    spec.max_damage,
                    spec.knockback,
                    Some(self.active_worm_id),
                );
                self.consume_shot_and_transition(weapon, 2.5);
                return;
            }
            WeaponId::BaseballBat => {
                let swing_center = [
                    worm_pos[0] + dir[0] * 1.4,
                    worm_pos[1] + 0.6,
                    worm_pos[2] + dir[2] * 1.4,
                ];
                let launch_dir = [dir[0], (dir[1] + 0.55).clamp(0.25, 0.85), dir[2]];
                self.apply_bat_strike(player_id, swing_center, launch_dir, spec.max_damage, spec.knockback);
                self.consume_shot_and_transition(weapon, 2.0);
                return;
            }
            WeaponId::Dynamite => {
                self.spawn_projectile(
                    player_id,
                    weapon,
                    ProjectileKind::DynamiteStick,
                    [worm_pos[0] + dir[0] * 0.5, worm_pos[1] + 0.4, worm_pos[2] + dir[2] * 0.5],
                    [dir[0] * 1.2, 2.0, dir[2] * 1.2],
                    None,
                    5.0,
                );
                // Щедрое время и запас шагов отхода, чтобы убежать от своего динамита!
                self.consume_shot_and_transition(weapon, self.settings.retreat_time_secs.max(4.8));
                return;
            }
            WeaponId::ProximityMine => {
                self.spawn_projectile(
                    player_id,
                    weapon,
                    ProjectileKind::ProximityMine { armed: false },
                    [worm_pos[0] + dir[0] * 0.6, worm_pos[1] + 0.4, worm_pos[2] + dir[2] * 0.6],
                    [dir[0] * 2.0, 2.5, dir[2] * 2.0],
                    None,
                    2.2, // время постановки на боевой взвод
                );
                self.consume_shot_and_transition(weapon, self.settings.retreat_time_secs.max(3.5));
                return;
            }
            WeaponId::Airstrike => {
                let tp = target_point.unwrap_or([
                    worm_pos[0] + dir[0] * 22.0,
                    worm_pos[1],
                    worm_pos[2] + dir[2] * 22.0,
                ]);
                let approach_yaw = self.worms[worm_idx].yaw;
                let fx = approach_yaw.sin();
                let fz = approach_yaw.cos();
                self.bomber_visual = Some(([tp[0] - fx * 55.0, 38.0, tp[2] - fz * 55.0], approach_yaw, 2.8));
                for k in -2..=2 {
                    let offset = (k as f32) * 3.1;
                    self.pending_drops.push(PendingStrikeDrop {
                        delay: 0.45 + ((k + 2) as f32) * 0.18,
                        owner_id: player_id,
                        weapon,
                        kind: ProjectileKind::AirMissile,
                        pos: [tp[0] + fx * offset - fx * 8.0, 36.5, tp[2] + fz * offset - fz * 8.0],
                        vel: [fx * 11.0, -24.0, fz * 11.0],
                    });
                }
                self.consume_shot_and_transition(weapon, self.settings.retreat_time_secs);
                return;
            }
            WeaponId::MeteorStorm => {
                let tp = target_point.unwrap_or([0.0, 14.0, 0.0]);
                for k in 0..6 {
                    let ang = (k as f32) * 1.047 + self.rng.gen_range(-0.2..0.2);
                    let rad = if k == 0 { 0.5 } else { self.rng.gen_range(3.5..11.0) };
                    let mx = tp[0] + ang.cos() * rad;
                    let mz = tp[2] + ang.sin() * rad;
                    self.pending_drops.push(PendingStrikeDrop {
                        delay: 0.25 + (k as f32) * 0.26,
                        owner_id: player_id,
                        weapon,
                        kind: ProjectileKind::Meteor,
                        pos: [mx - 6.0, 42.0, mz - 4.0],
                        vel: [7.5, -28.0, 5.0],
                    });
                }
                self.consume_shot_and_transition(weapon, self.settings.retreat_time_secs);
                return;
            }
            WeaponId::HomingMissile => {
                let tp = target_point.unwrap_or([
                    worm_pos[0] + dir[0] * 26.0,
                    worm_pos[1] + dir[1] * 10.0,
                    worm_pos[2] + dir[2] * 26.0,
                ]);
                // Стартует свечой вверх-вперёд, затем захватывает цель!
                self.spawn_projectile(
                    player_id,
                    weapon,
                    ProjectileKind::HomingRocket,
                    muzzle,
                    [dir[0] * 14.0, 18.0, dir[2] * 14.0],
                    Some(tp),
                    10.0,
                );
                self.consume_shot_and_transition(weapon, self.settings.retreat_time_secs);
                return;
            }
            _ => {}
        }

        // Стандартные баллистические и стрелковые снаряды
        let kind = match weapon {
            WeaponId::Bazooka => ProjectileKind::Rocket,
            WeaponId::FragGrenade => ProjectileKind::Grenade,
            WeaponId::ClusterBomb => ProjectileKind::ClusterMain,
            WeaponId::HolyHandGrenade => ProjectileKind::HolyGrenade,
            WeaponId::BananaBomb => ProjectileKind::BananaMain,
            WeaponId::Shotgun => ProjectileKind::ShotgunPellet,
            WeaponId::SniperRifle => ProjectileKind::SniperBullet,
            _ => ProjectileKind::Rocket,
        };
        let timer = if spec.has_fuse { fuse } else { 12.0 };
        self.spawn_projectile(
            player_id,
            weapon,
            kind,
            muzzle,
            [dir[0] * speed, dir[1] * speed, dir[2] * speed],
            None,
            timer,
        );

        // У двустволки 2 выстрела за ход!
        if weapon == WeaponId::Shotgun && self.shots_remaining > 1 {
            self.shots_remaining -= 1;
            // Возвращаем 1 виртуальный патрон уже списанный на первый ствол, т.к. у дробовика ∞
        } else {
            self.consume_shot_and_transition(weapon, self.settings.retreat_time_secs);
        }
    }

    fn consume_shot_and_transition(&mut self, _weapon: WeaponId, retreat_secs: f32) {
        self.shots_remaining = 0;
        if let Some(w) = self.worms.iter_mut().find(|w| w.id == self.active_worm_id) {
            w.jetpack_active = false;
        }
        // Гарантируем небольшой тактический запас шагов для отхода за укрытие после выстрела!
        if self.settings.walk_limit_enabled {
            self.stamina_left = self.stamina_left.max(5.5);
        }
        self.phase = TurnPhase::Retreat;
        self.phase_timer = retreat_secs;
    }

    fn spawn_projectile(
        &mut self,
        owner_player_id: u32,
        weapon: WeaponId,
        kind: ProjectileKind,
        pos: [f32; 3],
        vel: [f32; 3],
        target_point: Option<[f32; 3]>,
        timer: f32,
    ) {
        let id = self.next_proj_id;
        self.next_proj_id += 1;
        self.projectiles.push(ProjectileState {
            id,
            owner_player_id,
            weapon,
            kind,
            pos,
            vel,
            target_point,
            timer,
            age: 0.0,
        });
    }

    fn apply_terrain_op(&mut self, op: TerrainOp) {
        self.world.apply_op(&op);
        self.terrain_history.push(op.clone());
        self.out_terrain_ops.push(op);
    }

    /// Один авторитетный шаг симуляции (например `dt = 1.0 / 30.0`)
    pub fn step(&mut self, dt: f32) {
        if self.phase == TurnPhase::Finished {
            return;
        }
        self.tick += 1;

        // 1. Плавный подъём жидкости в режиме Continuous
        if self.settings.liquid_rise_enabled
            && self.settings.liquid_rise_mode == LiquidRiseMode::Continuous
            && self.turn_number >= self.settings.liquid_start_turn
        {
            let per_sec = self.settings.liquid_rise_speed / 60.0;
            self.liquid_y = (self.liquid_y + per_sec * dt).min(30.0 * VOXEL_SIZE);
        }

        // 2. Самолёт авиаудара и отложенный сброс ракет/метеоритов
        if let Some((mut bpos, byaw, mut rem)) = self.bomber_visual {
            bpos[0] += byaw.sin() * 44.0 * dt;
            bpos[2] += byaw.cos() * 44.0 * dt;
            rem -= dt;
            if rem <= 0.0 {
                self.bomber_visual = None;
            } else {
                self.bomber_visual = Some((bpos, byaw, rem));
            }
        }
        let mut ready_drops = Vec::new();
        for d in &mut self.pending_drops {
            d.delay -= dt;
            if d.delay <= 0.0 {
                ready_drops.push(d.clone());
            }
        }
        self.pending_drops.retain(|d| d.delay > 0.0);
        for d in ready_drops {
            self.spawn_projectile(d.owner_id, d.weapon, d.kind, d.pos, d.vel, None, 10.0);
        }

        // 3. Физика червячков (ходьба с авто-подъёмом на мосты, джетпак, гравитация, урон от падения, утопление)
        self.step_worms(dt);

        // 4. Физика ящиков снабжения и их подбор
        self.step_crates(dt);

        // 5. Физика снарядов, отскоков, кассетных осколков, мин и взрывов
        self.step_projectiles(dt);

        // 6. Переходы фаз хода и проверка победы
        if self.check_victory() {
            return;
        }

        self.phase_timer -= dt;
        match self.phase {
            TurnPhase::Active => {
                let active_alive = self
                    .worms
                    .iter()
                    .any(|w| w.id == self.active_worm_id && w.alive);
                if !active_alive || self.phase_timer <= 0.0 {
                    self.last_input = WormControlInput::default();
                    if let Some(w) = self.worms.iter_mut().find(|w| w.id == self.active_worm_id) {
                        w.jetpack_active = false;
                    }
                    self.phase = TurnPhase::ProjectileSettle;
                    self.phase_timer = 5.5;
                }
            }
            TurnPhase::Retreat => {
                let active_alive = self
                    .worms
                    .iter()
                    .any(|w| w.id == self.active_worm_id && w.alive);
                if !active_alive || self.phase_timer <= 0.0 {
                    self.last_input = WormControlInput::default();
                    self.phase = TurnPhase::ProjectileSettle;
                    self.phase_timer = 7.5;
                }
            }
            TurnPhase::ProjectileSettle => {
                let dynamic_projectiles = self.projectiles.iter().any(|p| {
                    !matches!(p.kind, ProjectileKind::ProximityMine { armed: true })
                }) || !self.pending_drops.is_empty();
                let moving_worms = self.worms.iter().any(|w| {
                    w.alive
                        && (!w.grounded
                            || (w.vel[0] * w.vel[0] + w.vel[1] * w.vel[1] + w.vel[2] * w.vel[2])
                                > 0.25)
                });
                if (!dynamic_projectiles && !moving_worms) || self.phase_timer <= 0.0 {
                    self.end_turn_and_advance();
                }
            }
            TurnPhase::Finished => {}
        }
    }

    fn step_worms(&mut self, dt: f32) {
        let grav = if self.settings.low_gravity {
            BASE_GRAVITY * 0.52
        } else {
            BASE_GRAVITY
        };

        let active_can_walk = matches!(self.phase, TurnPhase::Active | TurnPhase::Retreat);
        let active_wid = self.active_worm_id;
        let input = self.last_input.clone();

        for i in 0..self.worms.len() {
            if !self.worms[i].alive {
                continue;
            }

            let is_active = self.worms[i].id == active_wid && active_can_walk;
            let has_walk_stamina = !self.settings.walk_limit_enabled || self.stamina_left > 0.02;
            let mut intentional_walk = false;

            if is_active {
                let raw_len =
                    (input.move_x * input.move_x + input.move_z * input.move_z).sqrt();
                let (mut mx, mut mz) = if raw_len > 1.0 {
                    (input.move_x / raw_len, input.move_z / raw_len)
                } else {
                    (input.move_x, input.move_z)
                };

                // Любое управляемое горизонтальное перемещение тратит запас ходьбы,
                // включая управление в воздухе и горизонтальное движение джетпака.
                if self.settings.walk_limit_enabled && !has_walk_stamina {
                    mx = 0.0;
                    mz = 0.0;
                    self.worms[i].vel[0] = 0.0;
                    self.worms[i].vel[2] = 0.0;
                } else if raw_len > 0.05 {
                    intentional_walk = true;
                }

                if self.worms[i].jetpack_active && self.worms[i].jetpack_fuel > 0.0 {
                    let air_speed = 8.4;
                    self.worms[i].vel[0] =
                        self.worms[i].vel[0] * 0.85 + mx * air_speed * 0.15;
                    self.worms[i].vel[2] =
                        self.worms[i].vel[2] * 0.85 + mz * air_speed * 0.15;
                    if input.jetpack_thrust || input.jump {
                        self.worms[i].vel[1] = (self.worms[i].vel[1] + 34.0 * dt).min(9.5);
                        self.worms[i].jetpack_fuel =
                            (self.worms[i].jetpack_fuel - 26.0 * dt).max(0.0);
                    }
                    if raw_len > 0.05 {
                        self.worms[i].jetpack_fuel =
                            (self.worms[i].jetpack_fuel - 8.0 * dt).max(0.0);
                    }
                    if self.worms[i].jetpack_fuel <= 0.0 {
                        self.worms[i].jetpack_active = false;
                    }
                } else {
                    if self.worms[i].grounded {
                        let walk_speed = 5.4;
                        self.worms[i].vel[0] = mx * walk_speed;
                        self.worms[i].vel[2] = mz * walk_speed;
                    } else {
                        // Лёгкий контроль в прыжке
                        self.worms[i].vel[0] += mx * 6.5 * dt;
                        self.worms[i].vel[2] += mz * 6.5 * dt;
                    }
                }
            } else if self.worms[i].grounded {
                // Трение покоя на земле
                let damp = (1.0 - 10.0 * dt).max(0.0);
                self.worms[i].vel[0] *= damp;
                self.worms[i].vel[2] *= damp;
            }

            // Гравитация
            self.worms[i].vel[1] -= grav * dt;

            // Перемещение по XZ с авто-шагом вверх (по ступенькам мостов и террас островов!)
            let old_pos_xz = [self.worms[i].pos[0], self.worms[i].pos[2]];
            let mut dx = self.worms[i].vel[0] * dt;
            let mut dz = self.worms[i].vel[2] * dt;
            // Ограничиваем последнюю долю шага остатком бюджета: на высокой
            // частоте кадров перемещение не должно перескакивать через лимит.
            if is_active && intentional_walk && self.settings.walk_limit_enabled {
                let requested = (dx * dx + dz * dz).sqrt();
                if requested > self.stamina_left && requested > 1.0e-6 {
                    let scale = self.stamina_left / requested;
                    dx *= scale;
                    dz *= scale;
                }
            }
            if dx.abs() > 1e-5 || dz.abs() > 1e-5 {
                let cur = self.worms[i].pos;
                let cand = [cur[0] + dx, cur[1], cur[2] + dz];
                if !self.world.worm_collides(cand, WORM_RADIUS, WORM_HEIGHT) {
                    self.worms[i].pos = cand;
                } else if self.worms[i].grounded
                    && !self.world.worm_collides(
                        [cur[0] + dx, cur[1] + VOXEL_SIZE + 0.10, cur[2] + dz],
                        WORM_RADIUS,
                        WORM_HEIGHT,
                    )
                {
                    // Плавный подъём на арочный мост или уступ высотой 1 воксель!
                    self.worms[i].pos = [cur[0] + dx, cur[1] + VOXEL_SIZE + 0.06, cur[2] + dz];
                } else {
                    // Пробуем скольжение отдельно по X и по Z
                    if !self
                        .world
                        .worm_collides([cur[0] + dx, cur[1], cur[2]], WORM_RADIUS, WORM_HEIGHT)
                    {
                        self.worms[i].pos[0] += dx;
                        self.worms[i].vel[2] *= -0.2;
                    } else if !self
                        .world
                        .worm_collides([cur[0], cur[1], cur[2] + dz], WORM_RADIUS, WORM_HEIGHT)
                    {
                        self.worms[i].pos[2] += dz;
                        self.worms[i].vel[0] *= -0.2;
                    } else {
                        self.worms[i].vel[0] *= -0.2;
                        self.worms[i].vel[2] *= -0.2;
                    }
                }
            }

            // Списываем пройденные пешком метры из запаса ходьбы за ход
            if intentional_walk && self.settings.walk_limit_enabled {
                let moved = ((self.worms[i].pos[0] - old_pos_xz[0]).powi(2)
                    + (self.worms[i].pos[2] - old_pos_xz[1]).powi(2))
                .sqrt();
                self.stamina_left = (self.stamina_left - moved).max(0.0);
            }

            // Перемещение по Y и расчёт урона от падения
            let impact_vy = self.worms[i].vel[1];
            let dy = impact_vy * dt;
            let cur = self.worms[i].pos;
            let cand_y = [cur[0], cur[1] + dy, cur[2]];
            if !self.world.worm_collides(cand_y, WORM_RADIUS, WORM_HEIGHT) {
                self.worms[i].pos[1] += dy;
                self.worms[i].grounded = false;
            } else {
                if impact_vy < 0.0 {
                    // Приземление: подтягиваем точно к верхней грани вокселя
                    let v_y = (cur[1] / VOXEL_SIZE).floor() * VOXEL_SIZE;
                    if !self.world.worm_collides([cur[0], v_y, cur[2]], WORM_RADIUS, WORM_HEIGHT) {
                        self.worms[i].pos[1] = v_y;
                    }
                    self.worms[i].grounded = true;
                    if self.settings.fall_damage_enabled
                        && !self.worms[i].jetpack_active
                        && impact_vy < -15.5
                    {
                        let fall_dmg = ((-impact_vy - 15.5) * 2.4).round() as i32;
                        if fall_dmg > 0 {
                            let wid = self.worms[i].id;
                            self.damage_worm(wid, fall_dmg, None, "разбился при падении!");
                        }
                    }
                }
                self.worms[i].vel[1] = 0.0;
            }

            // Проверка погружения в поднимающуюся воду / лаву / снег / зыбучий песок или вылета за край мира!
            let out_of_arena = self.worms[i].pos[0].abs() > 115.0
                || self.worms[i].pos[2].abs() > 115.0
                || self.worms[i].pos[1] < -8.0;
            if self.worms[i].alive && (self.worms[i].pos[1] + 0.35 <= self.liquid_y || out_of_arena) {
                let splash_pos = self.worms[i].pos;
                let owner_color = self.player_color_rgb(self.worms[i].owner_id);
                let w_name = self.worms[i].name.clone();
                self.worms[i].hp = 0;
                self.worms[i].alive = false;
                self.worms[i].jetpack_active = false;
                self.out_fx.push(MatchFxEvent::LiquidSplash {
                    pos: splash_pos,
                    liquid: self.liquid,
                });
                self.out_fx.push(MatchFxEvent::KillFeed {
                    text: format!("{} {}", w_name, self.liquid.death_verb_ru()),
                    color_rgb: owner_color,
                });
            }
        }
    }

    fn step_crates(&mut self, dt: f32) {
        let mut collected_indices = Vec::new();
        for (idx, c) in self.crates.iter_mut().enumerate() {
            if c.pos[1] <= self.liquid_y {
                collected_indices.push(idx);
                continue;
            }
            let next_y = c.pos[1] + c.vel_y * dt;
            if self.world.world_point_solid([c.pos[0], next_y - 0.32, c.pos[2]]) {
                c.vel_y = 0.0;
                c.parachuting = false;
            } else {
                c.vel_y = if c.parachuting { -3.4 } else { (c.vel_y - 16.0 * dt).max(-18.0) };
                c.pos[1] += c.vel_y * dt;
            }

            // Проверяем подбор живым червячком
            if let Some(w_idx) = self.worms.iter().position(|w| {
                w.alive && {
                    let dx = w.pos[0] - c.pos[0];
                    let dy = (w.pos[1] + 0.5) - c.pos[1];
                    let dz = w.pos[2] - c.pos[2];
                    dx * dx + dy * dy + dz * dz < 1.85 * 1.85
                }
            }) {
                let pid = self.worms[w_idx].owner_id;
                let label = match c.kind {
                    CrateKind::Weapon(wep, count) => {
                        if let Some(inv) = self.inventories.get_mut(&pid) {
                            inv.add(wep, count);
                        }
                        format!("+{} {}", count, wep.spec().name_ru)
                    }
                    CrateKind::Medkit(heal) => {
                        let w = &mut self.worms[w_idx];
                        w.hp = (w.hp + heal).min(w.max_hp + 50);
                        self.out_fx.push(MatchFxEvent::HealPopup {
                            pos: w.pos,
                            amount: heal,
                        });
                        format!("+{} HP Аптечка!", heal)
                    }
                    CrateKind::Coins(coins) => {
                        *self.bonus_coins.entry(pid).or_insert(0) += coins;
                        self.out_coin_grants.push((
                            pid,
                            coins,
                            "Сундук сокровищ на арене!".to_string(),
                        ));
                        format!("+{} W-Coins!", coins)
                    }
                };
                self.out_fx.push(MatchFxEvent::CrateCollected {
                    pos: c.pos,
                    player_id: pid,
                    text: label,
                });
                collected_indices.push(idx);
            }
        }
        for idx in collected_indices.into_iter().rev() {
            self.crates.swap_remove(idx);
        }
    }

    fn step_projectiles(&mut self, dt: f32) {
        let grav_base = if self.settings.low_gravity {
            BASE_GRAVITY * 0.52
        } else {
            BASE_GRAVITY
        };

        let mut explosions: Vec<(u32, WeaponId, ProjectileKind, [f32; 3])> = Vec::new();
        let mut spawned_shards: Vec<ProjectileState> = Vec::new();
        let mut keep = Vec::with_capacity(self.projectiles.len());

        for mut p in self.projectiles.drain(..) {
            p.age += dt;
            p.timer -= dt;

            // Падение в жидкость
            if p.pos[1] <= self.liquid_y {
                self.out_fx.push(MatchFxEvent::LiquidSplash {
                    pos: p.pos,
                    liquid: self.liquid,
                });
                continue;
            }
            // Вылет далеко за пределы арены
            if p.pos[0].abs() > 110.0 || p.pos[2].abs() > 110.0 || p.pos[1] < -5.0 {
                continue;
            }

            let spec = p.weapon.spec();

            // Особая логика самонаводящейся ракеты после 0.35с полёта
            if p.kind == ProjectileKind::HomingRocket && p.age > 0.35 {
                if let Some(tp) = p.target_point {
                    let dx = tp[0] - p.pos[0];
                    let dy = tp[1] - p.pos[1];
                    let dz = tp[2] - p.pos[2];
                    let dl = (dx * dx + dy * dy + dz * dz).sqrt().max(0.1);
                    let desired = [dx / dl * 30.0, dy / dl * 30.0, dz / dl * 30.0];
                    let turn = (5.5 * dt).min(1.0);
                    p.vel[0] += (desired[0] - p.vel[0]) * turn;
                    p.vel[1] += (desired[1] - p.vel[1]) * turn;
                    p.vel[2] += (desired[2] - p.vel[2]) * turn;
                }
            } else {
                p.vel[0] += self.wind[0] * spec.wind_factor * dt;
                p.vel[1] -= grav_base * spec.gravity_scale * dt;
                p.vel[2] += self.wind[2] * spec.wind_factor * dt;
            }

            // Постановка мины на боевой взвод и детектор движения червячков
            if let ProjectileKind::ProximityMine { armed } = &mut p.kind {
                if !*armed && p.timer <= 0.0 {
                    *armed = true;
                    p.timer = 9999.0;
                }
                if *armed {
                    let triggered = self.worms.iter().any(|w| {
                        w.alive && {
                            let dx = w.pos[0] - p.pos[0];
                            let dy = (w.pos[1] + 0.5) - p.pos[1];
                            let dz = w.pos[2] - p.pos[2];
                            dx * dx + dy * dy + dz * dz < 2.8 * 2.8
                        }
                    });
                    if triggered {
                        explosions.push((p.owner_player_id, p.weapon, p.kind, p.pos));
                        continue;
                    }
                }
            }

            // Подшаги для высокоскоростных пуль и ракет
            let speed =
                (p.vel[0] * p.vel[0] + p.vel[1] * p.vel[1] + p.vel[2] * p.vel[2]).sqrt();
            let substeps = ((speed * dt) / (VOXEL_SIZE * 0.4)).ceil().clamp(1.0, 10.0) as usize;
            let sub_dt = dt / (substeps as f32);
            let mut exploded_on_impact = false;

            for _ in 0..substeps {
                let next = [
                    p.pos[0] + p.vel[0] * sub_dt,
                    p.pos[1] + p.vel[1] * sub_dt,
                    p.pos[2] + p.vel[2] * sub_dt,
                ];

                // Прямое попадание в тело вражеского червячка (после 0.12с от выстрела)
                let hit_worm = if p.age > 0.12
                    && !matches!(
                        p.kind,
                        ProjectileKind::DynamiteStick | ProjectileKind::ProximityMine { .. }
                    ) {
                    self.worms.iter().any(|w| {
                        w.alive
                            && !(p.age < 0.35 && w.owner_id == p.owner_player_id)
                            && (w.pos[0] - next[0]).powi(2)
                                + (w.pos[1] + 0.58 - next[1]).powi(2)
                                + (w.pos[2] - next[2]).powi(2)
                                < 0.55 * 0.55
                    })
                } else {
                    false
                };

                let bounces = matches!(
                    p.kind,
                    ProjectileKind::Grenade
                        | ProjectileKind::ClusterMain
                        | ProjectileKind::HolyGrenade
                        | ProjectileKind::BananaMain
                        | ProjectileKind::DynamiteStick
                        | ProjectileKind::ProximityMine { .. }
                );

                if hit_worm && !bounces {
                    p.pos = next;
                    exploded_on_impact = true;
                    break;
                }

                if self.world.world_point_solid(next) {
                    if bounces {
                        let elasticity = match p.kind {
                            ProjectileKind::BananaMain => 0.78,
                            ProjectileKind::DynamiteStick | ProjectileKind::ProximityMine { .. } => 0.15,
                            ProjectileKind::HolyGrenade => 0.42,
                            _ => 0.56,
                        };
                        // Определяем ось столкновения для реалистичного 3D-отскока гранат
                        if self.world.world_point_solid([p.pos[0], next[1], p.pos[2]]) {
                            p.vel[1] = -p.vel[1] * elasticity;
                            p.vel[0] *= 0.82;
                            p.vel[2] *= 0.82;
                        } else if self.world.world_point_solid([next[0], p.pos[1], p.pos[2]]) {
                            p.vel[0] = -p.vel[0] * elasticity;
                        } else if self.world.world_point_solid([p.pos[0], p.pos[1], next[2]]) {
                            p.vel[2] = -p.vel[2] * elasticity;
                        } else {
                            p.vel[0] = -p.vel[0] * elasticity;
                            p.vel[1] = -p.vel[1] * elasticity;
                            p.vel[2] = -p.vel[2] * elasticity;
                        }
                    } else {
                        p.pos = next;
                        exploded_on_impact = true;
                        break;
                    }
                } else {
                    p.pos = next;
                }
            }

            if exploded_on_impact
                || (p.timer <= 0.0
                    && !matches!(p.kind, ProjectileKind::ProximityMine { .. }))
            {
                explosions.push((p.owner_player_id, p.weapon, p.kind, p.pos));

                // Кассетная и Банановая бомбы разбрасывают веер взрывных суб-снарядов!
                if p.kind == ProjectileKind::ClusterMain || p.kind == ProjectileKind::BananaMain {
                    let count = if p.kind == ProjectileKind::ClusterMain { 6 } else { 5 };
                    let shard_kind = if p.kind == ProjectileKind::ClusterMain {
                        ProjectileKind::ClusterShard
                    } else {
                        ProjectileKind::BananaShard
                    };
                    for k in 0..count {
                        let ang = (k as f32) * std::f32::consts::TAU / (count as f32)
                            + self.rng.gen_range(-0.25..0.25);
                        let hspd = if p.kind == ProjectileKind::BananaMain {
                            8.5
                        } else {
                            6.2
                        };
                        let id = self.next_proj_id;
                        self.next_proj_id += 1;
                        spawned_shards.push(ProjectileState {
                            id,
                            owner_player_id: p.owner_player_id,
                            weapon: p.weapon,
                            kind: shard_kind,
                            pos: [p.pos[0], p.pos[1] + 0.45, p.pos[2]],
                            vel: [ang.cos() * hspd, 9.5 + self.rng.gen_range(0.0..3.5), ang.sin() * hspd],
                            target_point: None,
                            timer: 2.5,
                            age: 0.0,
                        });
                    }
                }
            } else {
                keep.push(p);
            }
        }

        keep.extend(spawned_shards);
        self.projectiles = keep;

        for (owner_id, weapon, kind, pos) in explosions {
            let spec = weapon.spec();
            let scale = match kind {
                ProjectileKind::ClusterShard => 0.78,
                ProjectileKind::BananaShard => 0.90,
                _ => 1.0,
            };
            let carve_r = spec.carve_radius_vox * scale;
            if carve_r > 0.1 {
                let heavy = matches!(
                    weapon,
                    WeaponId::HolyHandGrenade | WeaponId::Dynamite | WeaponId::MeteorStorm | WeaponId::BananaBomb
                );
                self.apply_terrain_op(TerrainOp::CarveSphere {
                    center: pos,
                    radius_vox: carve_r,
                    scorch_rim: true,
                    heavy_pierce: heavy,
                });
            }
            let blast_r = spec.blast_radius_world * scale;
            // Цепная детонация соседних мин и разрушение ящиков в радиусе взрыва!
            for other_p in &mut self.projectiles {
                if let ProjectileKind::ProximityMine { armed } = &mut other_p.kind {
                    let d2 = (other_p.pos[0] - pos[0]).powi(2)
                        + (other_p.pos[1] - pos[1]).powi(2)
                        + (other_p.pos[2] - pos[2]).powi(2);
                    if d2 <= blast_r * blast_r {
                        *armed = false;
                        other_p.timer = 0.06; // мгновенная цепная реакция на следующем тике!
                    }
                }
            }
            self.crates.retain(|c| {
                let d2 = (c.pos[0] - pos[0]).powi(2)
                    + (c.pos[1] - pos[1]).powi(2)
                    + (c.pos[2] - pos[2]).powi(2);
                d2 > (blast_r * 0.72).powi(2)
            });

            self.apply_blast_damage(
                owner_id,
                pos,
                blast_r,
                spec.max_damage * scale,
                spec.knockback * scale,
                None,
            );
            self.out_fx.push(MatchFxEvent::Explosion {
                pos,
                radius: spec.blast_radius_world * scale,
                is_holy: weapon == WeaponId::HolyHandGrenade,
                is_cluster: matches!(kind, ProjectileKind::ClusterShard | ProjectileKind::BananaShard),
            });
        }
    }

    fn apply_blast_damage(
        &mut self,
        attacker_player_id: u32,
        center: [f32; 3],
        radius: f32,
        max_dmg: f32,
        knockback: f32,
        ignore_worm: Option<u32>,
    ) {
        if radius <= 0.05 {
            return;
        }
        let knockback = knockback * self.settings.knockback_scale;
        let attacker_team = self.player_team(attacker_player_id);
        let team_map: HashMap<u32, u8> = self.players.iter().map(|p| (p.id, p.team)).collect();
        let mut hits = Vec::new();

        for w in &mut self.worms {
            if !w.alive || Some(w.id) == ignore_worm {
                continue;
            }
            let w_center = [w.pos[0], w.pos[1] + 0.55, w.pos[2]];
            let dx = w_center[0] - center[0];
            let dy = w_center[1] - center[1];
            let dz = w_center[2] - center[2];
            let dist = (dx * dx + dy * dy + dz * dz).sqrt();
            if dist > radius {
                continue;
            }
            let falloff = (1.0 - dist / radius).clamp(0.0, 1.0);
            let impulse = knockback * (0.35 + 0.65 * falloff);
            let inv_d = if dist > 0.08 { 1.0 / dist } else { 0.0 };
            w.vel[0] += dx * inv_d * impulse;
            w.vel[1] += (dy * inv_d * 0.5 + 0.65) * impulse;
            w.vel[2] += dz * inv_d * impulse;
            w.grounded = false;

            let w_team = team_map.get(&w.owner_id).copied().unwrap_or(0);
            let same_team = self.settings.mode == GameMode::Teams
                && w.owner_id != attacker_player_id
                && w_team == attacker_team;
            if same_team && !self.settings.friendly_fire {
                continue;
            }

            let dmg = (max_dmg * (0.20 + 0.80 * falloff)).round() as i32;
            if dmg > 0 {
                hits.push((w.id, dmg));
            }
        }

        for (wid, dmg) in hits {
            self.damage_worm(wid, dmg, Some(attacker_player_id), "повержен взрывом!");
        }
    }

    fn apply_bat_strike(
        &mut self,
        attacker_player_id: u32,
        center: [f32; 3],
        launch_dir: [f32; 3],
        dmg: f32,
        knockback: f32,
    ) {
        let knockback = knockback * self.settings.knockback_scale;
        let mut hits = Vec::new();
        for w in &mut self.worms {
            if !w.alive || w.id == self.active_worm_id {
                continue;
            }
            let dx = w.pos[0] - center[0];
            let dy = (w.pos[1] + 0.55) - center[1];
            let dz = w.pos[2] - center[2];
            if dx * dx + dy * dy + dz * dz <= 2.6 * 2.6 {
                w.vel[0] = launch_dir[0] * knockback;
                w.vel[1] = launch_dir[1] * knockback * 0.62 + 7.0;
                w.vel[2] = launch_dir[2] * knockback;
                w.grounded = false;
                hits.push(w.id);
            }
        }
        for wid in hits {
            self.damage_worm(
                wid,
                dmg.round() as i32,
                Some(attacker_player_id),
                "улетел в ХОУМ-РАН от биты!",
            );
        }
    }

    fn damage_worm(
        &mut self,
        worm_id: u32,
        amount: i32,
        attacker_player_id: Option<u32>,
        death_reason: &str,
    ) {
        let Some(idx) = self.worms.iter().position(|w| w.id == worm_id && w.alive) else {
            return;
        };
        let victim_owner = self.worms[idx].owner_id;
        let pos = self.worms[idx].pos;
        let name = self.worms[idx].name.clone();
        let color = self.player_color_rgb(victim_owner);

        self.worms[idx].hp = (self.worms[idx].hp - amount).max(0);
        self.out_fx.push(MatchFxEvent::DamagePopup {
            pos,
            amount,
            color_rgb: color,
        });

        if let Some(att) = attacker_player_id {
            if att != victim_owner {
                *self.damage_dealt.entry(att).or_insert(0) += amount;
            }
        }

        // Классическое правило Worms: получение ранения во время своего активного хода срывает ход!
        if worm_id == self.active_worm_id && self.phase == TurnPhase::Active && amount > 0 {
            self.shots_remaining = 0;
            self.last_input = WormControlInput::default();
            self.worms[idx].jetpack_active = false;
            self.phase = TurnPhase::ProjectileSettle;
            self.phase_timer = 3.5;
            if self.worms[idx].hp > 0 {
                self.out_fx.push(MatchFxEvent::KillFeed {
                    text: format!("Ранение сорвало ход бойца {}!", name),
                    color_rgb: color,
                });
            }
        }

        if self.worms[idx].hp == 0 {
            self.worms[idx].alive = false;
            self.worms[idx].jetpack_active = false;
            self.worms[idx].grave_pos = Some(pos);
            let msg = if let Some(att) = attacker_player_id {
                if att != victim_owner {
                    *self.kills.entry(att).or_insert(0) += 1;
                    self.out_coin_grants
                        .push((att, 35, format!("Фраг: {}", name)));
                    let att_name = self.player_nick(att);
                    format!("{} >> {} ({})", att_name, name, death_reason)
                } else {
                    format!("{} подорвал сам себя!", name)
                }
            } else {
                format!("{} {}", name, death_reason)
            };
            self.out_fx.push(MatchFxEvent::KillFeed {
                text: msg,
                color_rgb: color,
            });
        }
    }

    fn end_turn_and_advance(&mut self) {
        // 1. Пошаговый подъём жидкости (если включён режим PerTurn)
        if self.settings.liquid_rise_enabled
            && self.settings.liquid_rise_mode == LiquidRiseMode::PerTurn
            && self.turn_number >= self.settings.liquid_start_turn
        {
            self.liquid_y =
                (self.liquid_y + self.settings.liquid_rise_speed).min(30.0 * VOXEL_SIZE);
            self.out_fx.push(MatchFxEvent::LiquidRisen {
                new_y: self.liquid_y,
                liquid: self.liquid,
            });

            // Проверяем червячков, оказавшихся ниже нового уровня жидкости
            for i in 0..self.worms.len() {
                if self.worms[i].alive && self.worms[i].pos[1] + 0.35 <= self.liquid_y {
                    let sp = self.worms[i].pos;
                    let nm = self.worms[i].name.clone();
                    let col = self.player_color_rgb(self.worms[i].owner_id);
                    self.worms[i].hp = 0;
                    self.worms[i].alive = false;
                    self.out_fx.push(MatchFxEvent::LiquidSplash {
                        pos: sp,
                        liquid: self.liquid,
                    });
                    self.out_fx.push(MatchFxEvent::KillFeed {
                        text: format!("Прилив настиг {} — {}", nm, self.liquid.death_verb_ru()),
                        color_rgb: col,
                    });
                }
            }
        }

        // 2. Очки режима Царь Центрального Острова (King of the Hill)
        if self.settings.mode == GameMode::KingOfTheHill {
            let hub = self.world.hub_center_world;
            let hill_radius = if self.settings.arena_layout == crate::voxel::ArenaLayout::Citadel {
                14.5
            } else {
                9.5
            };
            if let Some(best) = self
                .worms
                .iter()
                .filter(|w| {
                    w.alive && {
                        let dx = w.pos[0] - hub[0];
                        let dz = w.pos[2] - hub[2];
                        dx * dx + dz * dz <= hill_radius * hill_radius
                    }
                })
                .min_by(|a, b| {
                    let da = (a.pos[0] - hub[0]).powi(2) + (a.pos[2] - hub[2]).powi(2);
                    let db = (b.pos[0] - hub[0]).powi(2) + (b.pos[2] - hub[2]).powi(2);
                    da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
                })
            {
                let best_owner = best.owner_id;
                let new_score = {
                    let sc = self.koth_scores.entry(best_owner).or_insert(0);
                    *sc += 1;
                    *sc
                };
                let nick = self.player_nick(best_owner);
                let col = self.player_color_rgb(best_owner);
                self.out_fx.push(MatchFxEvent::KillFeed {
                    text: format!(
                        "[Царь Горы] {} удерживает Центральный Остров! ({}/{})",
                        nick, new_score, self.settings.koth_target_score
                    ),
                    color_rgb: col,
                });
            }
        }

        if self.check_victory() {
            return;
        }

        // 3. Сброс ящиков снабжения и сундуков с монетами
        if self.crates.len() < 6
            && self.rng.gen_range(0..100) < self.settings.crate_drop_chance_pct
        {
            self.spawn_random_crate();
        }

        self.begin_next_turn(false);
    }

    fn begin_next_turn(&mut self, first: bool) {
        let n_players = self.players.len();
        if n_players == 0 {
            return;
        }

        let start_idx = if first {
            0
        } else {
            (self.player_order_cursor + 1) % n_players
        };

        let mut chosen = None;
        for offset in 0..n_players {
            let p_idx = (start_idx + offset) % n_players;
            let pid = self.players[p_idx].id;
            let alive_worms: Vec<u32> = self
                .worms
                .iter()
                .filter(|w| w.owner_id == pid && w.alive)
                .map(|w| w.id)
                .collect();
            if !alive_worms.is_empty() {
                let cur = self.player_worm_cursors.entry(pid).or_insert(0);
                let wid = alive_worms[*cur % alive_worms.len()];
                *cur = cur.wrapping_add(1);
                chosen = Some((p_idx, pid, wid));
                break;
            }
        }

        let Some((p_idx, pid, wid)) = chosen else {
            self.check_victory();
            return;
        };

        if !first && p_idx <= self.player_order_cursor {
            self.round_number += 1;
            // Проверка наступления Внезапной Смерти (Sudden Death)!
            if self.settings.sudden_death_round > 0
                && !self.sudden_death_active
                && self.round_number >= self.settings.sudden_death_round
            {
                self.sudden_death_active = true;
                self.settings.liquid_rise_enabled = true;
                self.settings.liquid_start_turn = 1;
                self.settings.liquid_rise_speed = (self.settings.liquid_rise_speed * 1.8).max(0.95);
                for w in &mut self.worms {
                    if w.alive {
                        w.hp = w.hp.min(25).max(1);
                    }
                }
                self.out_fx.push(MatchFxEvent::KillFeed {
                    text: "ВНЕЗАПНАЯ СМЕРТЬ! Уровень жидкости стремительно растёт, HP снижено!"
                        .to_string(),
                    color_rgb: [1.0, 0.32, 0.22],
                });
            }
        }

        self.turn_number += 1;
        self.player_order_cursor = p_idx;
        self.active_player_id = pid;
        self.active_worm_id = wid;
        self.phase = TurnPhase::Active;
        self.phase_timer = self.settings.turn_time_secs;
        self.shots_remaining = 1;
        self.stamina_max = if self.settings.walk_limit_enabled {
            self.settings.walk_budget_meters.clamp(5.0, 40.0)
        } else {
            999.0
        };
        self.stamina_left = self.stamina_max;
        self.last_input = WormControlInput::default();

        // Генерируем новый 3D-вектор ветра для этого хода
        let max_w = self.settings.wind_preset.max_accel();
        if max_w > 0.01 {
            let ang = self.rng.gen_range(0.0..std::f32::consts::TAU);
            let mag = self.rng.gen_range(0.15..1.0) * max_w;
            self.wind = [ang.cos() * mag, 0.0, ang.sin() * mag];
        } else {
            self.wind = [0.0, 0.0, 0.0];
        }

        let p_name = self.player_nick(pid);
        self.out_fx.push(MatchFxEvent::TurnStarted {
            player_id: pid,
            worm_id: wid,
            player_name: p_name,
        });
    }

    fn spawn_crate_at_hub(&mut self) {
        let hub = self.world.hub_center_world;
        let id = self.next_crate_id;
        self.next_crate_id += 1;
        self.crates.push(SupplyCrate {
            id,
            kind: CrateKind::Coins(75),
            pos: [hub[0], hub[1] + 12.0, hub[2]],
            vel_y: -3.2,
            parachuting: true,
        });
    }

    fn spawn_random_crate(&mut self) {
        let roll = self.rng.gen_range(0..100);
        let kind = if roll < 45 {
            let rare_pool = [
                (WeaponId::HolyHandGrenade, 1),
                (WeaponId::BananaBomb, 1),
                (WeaponId::Airstrike, 1),
                (WeaponId::MeteorStorm, 1),
                (WeaponId::HomingMissile, 2),
                (WeaponId::ClusterBomb, 2),
                (WeaponId::SniperRifle, 2),
                (WeaponId::Jetpack, 2),
                (WeaponId::SteelGirder, 2),
            ];
            let (w, c) = rare_pool[self.rng.gen_range(0..rare_pool.len())];
            CrateKind::Weapon(w, c)
        } else if roll < 75 {
            CrateKind::Medkit(40)
        } else {
            CrateKind::Coins(60)
        };

        // 40% шанс упасть на Центральный Остров (стимулирует бои в центре!), 60% — на случайный остров игрока
        let target_xz = if self.rng.gen_bool(0.40) || self.world.islands.is_empty() {
            let hub = self.world.hub_center_world;
            [
                hub[0] + self.rng.gen_range(-3.5..3.5),
                hub[2] + self.rng.gen_range(-3.5..3.5),
            ]
        } else {
            let isl = &self.world.islands[self.rng.gen_range(0..self.world.islands.len())];
            [
                isl.center_world[0] + self.rng.gen_range(-3.2..3.2),
                isl.center_world[2] + self.rng.gen_range(-3.2..3.2),
            ]
        };

        let id = self.next_crate_id;
        self.next_crate_id += 1;
        self.crates.push(SupplyCrate {
            id,
            kind,
            pos: [target_xz[0], 34.0, target_xz[1]],
            vel_y: -3.4,
            parachuting: true,
        });
    }

    fn check_victory(&mut self) -> bool {
        if self.phase == TurnPhase::Finished {
            return true;
        }

        // Победа по очкам Царя Горы
        if self.settings.mode == GameMode::KingOfTheHill {
            if let Some((&winner_pid, _)) = self
                .koth_scores
                .iter()
                .find(|(_, &sc)| sc >= self.settings.koth_target_score)
            {
                let nick = self.player_nick(winner_pid);
                let col = self.player_color_rgb(winner_pid);
                self.finish_match(
                    format!("Победа! {} захватил трон Центрального Острова!", nick),
                    col,
                    |p| p.id == winner_pid,
                );
                return true;
            }
        }

        let alive_owners: Vec<u32> = {
            let mut v = Vec::new();
            for w in &self.worms {
                if w.alive && !v.contains(&w.owner_id) {
                    v.push(w.owner_id);
                }
            }
            v
        };

        if self.settings.mode == GameMode::Teams {
            let mut alive_teams = Vec::new();
            for &pid in &alive_owners {
                let t = self.player_team(pid);
                if !alive_teams.contains(&t) {
                    alive_teams.push(t);
                }
            }
            if alive_teams.len() <= 1 && self.players.len() >= 2 {
                if let Some(&win_team) = alive_teams.first() {
                    self.finish_match(
                        format!("Победа команды «{}»!", team_name_ru(win_team)),
                        team_color_rgb(win_team),
                        |p| p.team == win_team,
                    );
                } else {
                    self.finish_match(
                        "Взаимное уничтожение — Ничья!".to_string(),
                        [0.9, 0.9, 0.95],
                        |_| false,
                    );
                }
                return true;
            }
        } else if alive_owners.len() <= 1 && self.players.len() >= 2 {
            if let Some(&win_pid) = alive_owners.first() {
                let nick = self.player_nick(win_pid);
                let col = self.player_color_rgb(win_pid);
                self.finish_match(
                    format!("Победитель архипелага: {}!", nick),
                    col,
                    |p| p.id == win_pid,
                );
            } else {
                self.finish_match(
                    "Все острова пали — Ничья!".to_string(),
                    [0.9, 0.9, 0.95],
                    |_| false,
                );
            }
            return true;
        }

        false
    }

    fn finish_match<F: Fn(&LobbyPlayer) -> bool>(
        &mut self,
        winner_title: String,
        winner_color: [f32; 3],
        is_winner_fn: F,
    ) {
        self.phase = TurnPhase::Finished;
        let art_mult = if self.settings.mode == GameMode::ArtilleryPro {
            1.35
        } else {
            1.0
        };

        let mut standings = Vec::new();
        for p in &self.players {
            let win = is_winner_fn(p);
            let k = *self.kills.get(&p.id).unwrap_or(&0);
            let dmg = *self.damage_dealt.get(&p.id).unwrap_or(&0);
            let chest_bonus = *self.bonus_coins.get(&p.id).unwrap_or(&0);
            let base_reward = if win { 180 } else { 65 };
            let match_coins =
                (((base_reward + k * 35 + (dmg.max(0) as u32) / 4) as f32) * art_mult).round()
                    as u32;
            if !p.is_bot && match_coins > 0 {
                self.out_coin_grants.push((
                    p.id,
                    match_coins,
                    if win {
                        "Победа в матче!".to_string()
                    } else {
                        "Награда за бой!".to_string()
                    },
                ));
            }
            standings.push(StandingRow {
                player_id: p.id,
                nickname: p.nickname.clone(),
                color: p.color,
                team: p.team,
                kills: k,
                damage_dealt: dmg,
                coins_earned: match_coins + chest_bonus,
                is_winner: win,
            });
        }

        standings.sort_by_key(|r| {
            (
                std::cmp::Reverse(r.is_winner),
                std::cmp::Reverse(r.kills),
                std::cmp::Reverse(r.damage_dealt),
            )
        });

        self.out_fx.push(MatchFxEvent::MatchEnded {
            winner_title,
            winner_color,
            standings,
        });
    }

    fn player_nick(&self, pid: u32) -> String {
        self.players
            .iter()
            .find(|p| p.id == pid)
            .map(|p| p.nickname.clone())
            .unwrap_or_else(|| format!("Игрок #{}", pid))
    }

    fn player_team(&self, pid: u32) -> u8 {
        self.players
            .iter()
            .find(|p| p.id == pid)
            .map(|p| p.team)
            .unwrap_or(0)
    }

    fn player_color_rgb(&self, pid: u32) -> [f32; 3] {
        self.players
            .iter()
            .find(|p| p.id == pid)
            .map(|p| p.color.rgb())
            .unwrap_or([0.9, 0.9, 0.9])
    }
}
