use crate::biomes::BiomeKind;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub const GRID_X: usize = 160;
pub const GRID_Y: usize = 64;
pub const GRID_Z: usize = 160;
pub const CHUNK_SIZE: usize = 16;
pub const CHUNKS_X: usize = GRID_X / CHUNK_SIZE; // 10
pub const CHUNKS_Y: usize = GRID_Y / CHUNK_SIZE; // 4
pub const CHUNKS_Z: usize = GRID_Z / CHUNK_SIZE; // 10
pub const VOXEL_SIZE: f32 = 0.75;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ArenaLayout {
    #[default]
    Archipelago,
    Citadel,
    Shattered,
    Compact,
}

impl ArenaLayout {
    pub const ALL: [Self; 4] = [Self::Archipelago, Self::Citadel, Self::Shattered, Self::Compact];

    pub fn name_ru(self) -> &'static str {
        match self {
            Self::Archipelago => "Архипелаг",
            Self::Citadel => "Цитадель (Царь горы)",
            Self::Shattered => "Осколки (редкие мосты)",
            Self::Compact => "Компактная арена",
        }
    }

    pub fn from_slug(slug: &str) -> Option<Self> {
        match slug.trim().to_ascii_lowercase().as_str() {
            "archipelago" | "classic" | "архипелаг" => Some(Self::Archipelago),
            "citadel" | "hill" | "koth" | "цитадель" => Some(Self::Citadel),
            "shattered" | "fragments" | "осколки" => Some(Self::Shattered),
            "compact" | "compact_arena" | "компактная" => Some(Self::Compact),
            _ => None,
        }
    }
}

pub const MAT_AIR: u8 = 0;
pub const MAT_BEDROCK: u8 = 1;
pub const MAT_TOPSOIL: u8 = 2;
pub const MAT_SUBSOIL: u8 = 3;
pub const MAT_ROCK: u8 = 4;
pub const MAT_BRIDGE_DECK: u8 = 5;
pub const MAT_BRIDGE_RAIL: u8 = 6;
pub const MAT_PROP_TRUNK: u8 = 7;
pub const MAT_PROP_FOLIAGE: u8 = 8;
pub const MAT_PROP_ACCENT: u8 = 9;
pub const MAT_STEEL_GIRDER: u8 = 10;
pub const MAT_SCORCHED: u8 = 11;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IslandMeta {
    pub slot_index: usize,
    pub center_world: [f32; 3],
    pub flag_world: [f32; 3],
    pub radius_world: f32,
    pub spawn_points: Vec<[f32; 3]>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BridgeMeta {
    pub from_world: [f32; 3],
    pub to_world: [f32; 3],
    pub is_radial: bool,
}

/// Детерминированные операции изменения 3D-рельефа (передаются по сети за считанные байты!)
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum TerrainOp {
    CarveSphere {
        center: [f32; 3],
        radius_vox: f32,
        scorch_rim: bool,
        heavy_pierce: bool,
    },
    CarveTunnel {
        start: [f32; 3],
        dir: [f32; 3],
        length_world: f32,
        radius_vox: f32,
    },
    BuildGirder {
        center: [f32; 3],
        yaw: f32,
        half_len_vox: i32,
        half_wid_vox: i32,
    },
}

#[derive(Clone)]
pub struct VoxelWorld {
    pub data: Vec<u8>,
    pub biome: BiomeKind,
    pub seed: u64,
    pub islands: Vec<IslandMeta>,
    pub bridges: Vec<BridgeMeta>,
    pub hub_center_world: [f32; 3],
    pub base_liquid_y: f32,
}

impl VoxelWorld {
    #[inline]
    pub fn idx(vx: usize, vy: usize, vz: usize) -> usize {
        (vy * GRID_Z + vz) * GRID_X + vx
    }

    #[inline]
    pub fn get(&self, vx: i32, vy: i32, vz: i32) -> u8 {
        if vx < 0
            || vy < 0
            || vz < 0
            || vx >= GRID_X as i32
            || vy >= GRID_Y as i32
            || vz >= GRID_Z as i32
        {
            return MAT_AIR;
        }
        self.data[Self::idx(vx as usize, vy as usize, vz as usize)]
    }

    #[inline]
    pub fn set(&mut self, vx: i32, vy: i32, vz: i32, mat: u8) {
        if vx >= 0
            && vy >= 0
            && vz >= 0
            && vx < GRID_X as i32
            && vy < GRID_Y as i32
            && vz < GRID_Z as i32
        {
            let i = Self::idx(vx as usize, vy as usize, vz as usize);
            self.data[i] = mat;
        }
    }

    #[inline]
    pub fn is_solid(&self, vx: i32, vy: i32, vz: i32) -> bool {
        self.get(vx, vy, vz) != MAT_AIR
    }

    #[inline]
    pub fn voxel_to_world(vx: f32, vy: f32, vz: f32) -> [f32; 3] {
        [
            (vx - (GRID_X as f32 * 0.5)) * VOXEL_SIZE,
            vy * VOXEL_SIZE,
            (vz - (GRID_Z as f32 * 0.5)) * VOXEL_SIZE,
        ]
    }

    #[inline]
    pub fn world_to_voxel(wx: f32, wy: f32, wz: f32) -> [f32; 3] {
        [
            wx / VOXEL_SIZE + (GRID_X as f32 * 0.5),
            wy / VOXEL_SIZE,
            wz / VOXEL_SIZE + (GRID_Z as f32 * 0.5),
        ]
    }

    #[inline]
    pub fn world_point_solid(&self, p: [f32; 3]) -> bool {
        let v = Self::world_to_voxel(p[0], p[1], p[2]);
        self.is_solid(v[0].floor() as i32, v[1].floor() as i32, v[2].floor() as i32)
    }

    /// Проверяет пересечение цилиндра червячка с твёрдыми вокселями
    pub fn worm_collides(&self, pos: [f32; 3], radius: f32, height: f32) -> bool {
        let samples_y = [0.08, height * 0.5, height - 0.08];
        let offsets = [
            [0.0, 0.0],
            [radius, 0.0],
            [-radius, 0.0],
            [0.0, radius],
            [0.0, -radius],
            [radius * 0.7, radius * 0.7],
            [-radius * 0.7, radius * 0.7],
            [radius * 0.7, -radius * 0.7],
            [-radius * 0.7, -radius * 0.7],
        ];
        for &dy in &samples_y {
            for off in &offsets {
                if self.world_point_solid([pos[0] + off[0], pos[1] + dy, pos[2] + off[1]]) {
                    return true;
                }
            }
        }
        false
    }

    /// Находит высоту поверхности в мировых координатах над (wx, wz)
    pub fn top_surface_world_y(&self, wx: f32, wz: f32) -> Option<f32> {
        let v = Self::world_to_voxel(wx, 0.0, wz);
        let vx = v[0].floor() as i32;
        let vz = v[2].floor() as i32;
        for vy in (1..GRID_Y as i32 - 2).rev() {
            if self.is_solid(vx, vy, vz) && !self.is_solid(vx, vy + 1, vz) && !self.is_solid(vx, vy + 2, vz) {
                return Some((vy + 1) as f32 * VOXEL_SIZE);
            }
        }
        None
    }

    /// Быстрый 3D-рейкаст по воксельному миру: возвращает `(hit_point_world, normal_world, distance)`
    pub fn raycast(
        &self,
        origin: [f32; 3],
        dir: [f32; 3],
        max_dist: f32,
    ) -> Option<([f32; 3], [f32; 3], f32)> {
        let len = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
        if len < 1e-5 {
            return None;
        }
        let dx = dir[0] / len;
        let dy = dir[1] / len;
        let dz = dir[2] / len;
        let step = VOXEL_SIZE * 0.25;
        let mut t = 0.0f32;
        let mut prev_v = {
            let v = Self::world_to_voxel(origin[0], origin[1], origin[2]);
            [v[0].floor() as i32, v[1].floor() as i32, v[2].floor() as i32]
        };

        while t <= max_dist {
            let p = [origin[0] + dx * t, origin[1] + dy * t, origin[2] + dz * t];
            let v = Self::world_to_voxel(p[0], p[1], p[2]);
            let cur_v = [v[0].floor() as i32, v[1].floor() as i32, v[2].floor() as i32];
            if self.is_solid(cur_v[0], cur_v[1], cur_v[2]) {
                let mut n = [
                    (prev_v[0] - cur_v[0]) as f32,
                    (prev_v[1] - cur_v[1]) as f32,
                    (prev_v[2] - cur_v[2]) as f32,
                ];
                let nl = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
                if nl > 1e-4 {
                    n[0] /= nl;
                    n[1] /= nl;
                    n[2] /= nl;
                } else {
                    n = [0.0, 1.0, 0.0];
                }
                return Some((p, n, t));
            }
            prev_v = cur_v;
            t += step;
        }
        None
    }

    /// Детерминированный псевдослучайный хеш для рельефа (одинаков на Windows, macOS и Linux VPS!)
    #[inline]
    fn hash_noise(seed: u64, x: i32, z: i32) -> f32 {
        let mut h = seed
            ^ ((x as i64 as u64).wrapping_mul(0x9E3779B97F4A7C15))
            ^ ((z as i64 as u64).wrapping_mul(0xBF58476D1CE4E5B9));
        h = (h ^ (h >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        h = (h ^ (h >> 27)).wrapping_mul(0x94D049BB133111EB);
        h = h ^ (h >> 31);
        ((h & 0xFFFF) as f32) / 65535.0
    }

    /// Главный генератор 3D-архипелага:
    /// - У каждого из `player_count` (2..=10) игроков есть собственный остров;
    /// - В центре расположена пониженная Центральная Цитадель (не закрывает прострелы между островами!);
    /// - Кольцевые и радиальные 3D-мосты связывают все острова в единую тактическую сеть;
    /// - На внешних краях островов размещаются тематические декорации выбранного биома.
    pub fn generate(player_count: usize, biome: BiomeKind, seed: u64, bridges_enabled: bool) -> Self {
        Self::generate_with_layout(
            player_count,
            biome,
            seed,
            bridges_enabled,
            ArenaLayout::Archipelago,
        )
    }

    pub fn generate_with_layout(
        player_count: usize,
        biome: BiomeKind,
        seed: u64,
        bridges_enabled: bool,
        layout: ArenaLayout,
    ) -> Self {
        let n = player_count.clamp(2, 10);
        let mut world = Self {
            data: vec![MAT_AIR; GRID_X * GRID_Y * GRID_Z],
            biome,
            seed,
            islands: Vec::with_capacity(n),
            bridges: Vec::new(),
            hub_center_world: [0.0, 18.0 * VOXEL_SIZE, 0.0],
            base_liquid_y: 6.5 * VOXEL_SIZE,
        };

        let cx_grid = (GRID_X / 2) as f32;
        let cz_grid = (GRID_Z / 2) as f32;

        // Радиус кольца островов масштабируется под число игроков (2..10), чтобы острова не слипались,
        // но оставались в зоне досягаемости базуки, гранат, снайперки и перебежек по мостам!
        let ring_r_vox = if layout == ArenaLayout::Compact {
            match n { 2..=3 => 33.0, 4..=5 => 37.0, 6..=7 => 41.0, _ => 44.0 }
        } else { match n {
            2..=3 => 38.0,
            4..=5 => 45.0,
            6..=7 => 51.0,
            _ => 57.5,
        }};
        let island_r_vox = match n {
            2..=4 => 14.0,
            5..=7 => 12.5,
            _ => 11.2,
        };
        let hub_r_vox = if layout == ArenaLayout::Citadel { 20.0 } else { 13.5f32 };
        let hub_top_vy = 17i32; // Ниже террас игроков (21), поэтому обзор через центр открыт на 100%!
        let island_top_base = 21i32;

        // 1. Строим Центральный Остров-Алтарь (Hub)
        world.sculpt_island(cx_grid, cz_grid, hub_r_vox, hub_top_vy, seed.wrapping_add(777), true);
        world.hub_center_world = Self::voxel_to_world(cx_grid, (hub_top_vy + 1) as f32, cz_grid);

        // Небольшие открытые угловые пилоны на Центральном Острове (не мешают прямым линиям огня)
        for k in 0..4 {
            let ang = (k as f32) * std::f32::consts::FRAC_PI_2 + 0.39;
            let px = (cx_grid + ang.cos() * 7.5).round() as i32;
            let pz = (cz_grid + ang.sin() * 7.5).round() as i32;
            for y in (hub_top_vy + 1)..=(hub_top_vy + 3) {
                world.set(px, y, pz, MAT_PROP_TRUNK);
            }
            world.set(px, hub_top_vy + 4, pz, MAT_PROP_ACCENT);
        }

        // 2. Вычисляем центры островов каждого игрока
        let mut island_centers_vox = Vec::with_capacity(n);
        let phase_offset = ((seed % 360) as f32).to_radians() * 0.15;
        for i in 0..n {
            let angle = phase_offset + (i as f32) * std::f32::consts::TAU / (n as f32);
            let ix = cx_grid + angle.cos() * ring_r_vox;
            let iz = cz_grid + angle.sin() * ring_r_vox;
            // Небольшая вариация высоты в 0..1 воксель сохраняет рельеф живым и честным для всех
            let top_vy = island_top_base + ((i as i32 + (seed as i32 & 1)) % 2);
            island_centers_vox.push((ix, iz, top_vy, angle));
        }

        // 3. Лепим острова игроков
        for (i, &(ix, iz, top_vy, _angle)) in island_centers_vox.iter().enumerate() {
            world.sculpt_island(
                ix,
                iz,
                island_r_vox,
                top_vy,
                seed.wrapping_add((i as u64 + 1) * 1337),
                false,
            );
        }

        // 4. Строим 3D-мосты (кольцевые между соседями + радиальные к Центральному Острову)
        if bridges_enabled {
            for i in 0..n {
                let (ax, az, ay, aang) = island_centers_vox[i];
                let next = (i + 1) % n;
                let (bx, bz, by, bang) = island_centers_vox[next];

                // На карте Осколки мосты строятся только на половине внешних связей.
                if layout != ArenaLayout::Shattered || i % 2 == 0 {
                    // Кольцевой мост между соседними островами (для N=2 два боковых моста).
                    if n == 2 {
                        if i == 0 {
                            for side in [-1.0f32, 1.0f32] {
                                let perp_x = -(bz - az);
                                let perp_z = bx - ax;
                                let plen = (perp_x * perp_x + perp_z * perp_z).sqrt().max(1.0);
                                let nx = perp_x / plen * side * 9.0;
                                let nz = perp_z / plen * side * 9.0;
                                let s_pt = [ax + nx * 0.65, ay as f32, az + nz * 0.65];
                                let e_pt = [bx + nx * 0.65, by as f32, bz + nz * 0.65];
                                world.build_arched_bridge(s_pt, e_pt, 2, 3.0);
                            }
                        }
                    } else {
                        let dx = bx - ax;
                        let dz = bz - az;
                        let dlen = (dx * dx + dz * dz).sqrt().max(1.0);
                        let ux = dx / dlen;
                        let uz = dz / dlen;
                        let start = [ax + ux * (island_r_vox - 2.5), (ay - 2) as f32, az + uz * (island_r_vox - 2.5)];
                        let end = [bx - ux * (island_r_vox - 2.5), (by - 2) as f32, bz - uz * (island_r_vox - 2.5)];
                        world.build_arched_bridge(start, end, 2, 1.2);
                    }
                }

                // Радиальный мост от внутренней кромки острова игрока к Центральному Острову
                if layout != ArenaLayout::Shattered || i % 2 == 0 {
                let inward_x = -aang.cos();
                let inward_z = -aang.sin();
                let r_start = [
                    ax + inward_x * (island_r_vox - 2.4),
                    (ay - 2) as f32,
                    az + inward_z * (island_r_vox - 2.4),
                ];
                let r_end = [
                    cx_grid - inward_x * (hub_r_vox - 2.4),
                    (hub_top_vy - 1) as f32,
                    cz_grid - inward_z * (hub_r_vox - 2.4),
                ];
                let _ = bang;
                world.build_arched_bridge(r_start, r_end, 2, 0.9);
                }
            }
        }

        // 5. Размещаем тематические 3D-декорации на внешней стороне каждого острова
        // (чтобы ни одно дерево или тыква не перекрывали стрельбу внутрь арены!) и вычисляем точки спавна
        for (i, &(ix, iz, top_vy, angle)) in island_centers_vox.iter().enumerate() {
            let outward_x = angle.cos();
            let outward_z = angle.sin();
            let tang_x = -angle.sin();
            let tang_z = angle.cos();

            // Тематическая декорация №1 и №2 на внешних флангах острова
            let prop1_x = (ix + outward_x * (island_r_vox * 0.56) + tang_x * 3.8).round() as i32;
            let prop1_z = (iz + outward_z * (island_r_vox * 0.56) + tang_z * 3.8).round() as i32;
            world.place_biome_prop(prop1_x, top_vy + 1, prop1_z, biome, true);

            let prop2_x = (ix + outward_x * (island_r_vox * 0.54) - tang_x * 4.0).round() as i32;
            let prop2_z = (iz + outward_z * (island_r_vox * 0.54) - tang_z * 4.0).round() as i32;
            world.place_biome_prop(prop2_x, top_vy + 1, prop2_z, biome, false);

            // Небольшой тактический бруствер высотой 1 воксель на внешнем краю
            let cov_x = (ix + outward_x * (island_r_vox * 0.42)).round() as i32;
            let cov_z = (iz + outward_z * (island_r_vox * 0.42)).round() as i32;
            for dx in -1..=1 {
                world.set(cov_x + dx, top_vy + 1, cov_z, MAT_ROCK);
            }

            // Координаты флага игрока на внешнем гребне его острова
            let fx = ix + outward_x * (island_r_vox * 0.65);
            let fz = iz + outward_z * (island_r_vox * 0.65);
            let flag_world = {
                let mut w = Self::voxel_to_world(fx, (top_vy + 1) as f32, fz);
                if let Some(sy) = world.top_surface_world_y(w[0], w[2]) {
                    w[1] = sy;
                }
                w
            };

            // До 4 безопасных точек спавна червячков на боевой террасе острова
            let spawn_offsets = [
                (-outward_x * 2.4, -outward_z * 2.4),
                (tang_x * 3.2 - outward_x * 1.2, tang_z * 3.2 - outward_z * 1.2),
                (-tang_x * 3.2 - outward_x * 1.2, -tang_z * 3.2 - outward_z * 1.2),
                (outward_x * 1.4, outward_z * 1.4),
            ];
            let mut spawn_points = Vec::with_capacity(4);
            for (ox, oz) in spawn_offsets {
                let sw = Self::voxel_to_world(ix + ox, (top_vy + 2) as f32, iz + oz);
                let sy = world
                    .top_surface_world_y(sw[0], sw[2])
                    .unwrap_or((top_vy + 1) as f32 * VOXEL_SIZE);
                spawn_points.push([sw[0], sy + 0.05, sw[2]]);
            }

            let center_world = Self::voxel_to_world(ix, (top_vy + 1) as f32, iz);
            world.islands.push(IslandMeta {
                slot_index: i,
                center_world,
                flag_world,
                radius_world: island_r_vox * VOXEL_SIZE,
                spawn_points,
            });
        }

        world
    }

    fn sculpt_island(
        &mut self,
        cx: f32,
        cz: f32,
        radius: f32,
        top_vy: i32,
        local_seed: u64,
        is_hub: bool,
    ) {
        let min_x = (cx - radius - 2.0).floor() as i32;
        let max_x = (cx + radius + 2.0).ceil() as i32;
        let min_z = (cz - radius - 2.0).floor() as i32;
        let max_z = (cz + radius + 2.0).ceil() as i32;

        for vx in min_x..=max_x {
            for vz in min_z..=max_z {
                let dx = vx as f32 + 0.5 - cx;
                let dz = vz as f32 + 0.5 - cz;
                let dist = (dx * dx + dz * dz).sqrt();
                let ang_wobble = Self::hash_noise(local_seed, vx / 2, vz / 2) * 1.6 - 0.8;
                let eff_r = radius + ang_wobble * 0.65;
                if dist > eff_r {
                    continue;
                }

                let norm_d = (dist / eff_r).clamp(0.0, 1.0);
                // Плоская боевая вершина в радиусе 72%, плавный уступ к краю
                let rim_drop = if norm_d < 0.74 {
                    0
                } else if norm_d < 0.90 {
                    1
                } else {
                    2
                };
                let surface_y = top_vy - rim_drop;

                // Конусообразное скальное основание острова, уходящее под воду/лаву
                let bottom_taper = ((1.0 - norm_d * norm_d) * (top_vy as f32 + 2.0)) as i32;
                let min_vy = (top_vy - bottom_taper).max(1);

                for vy in min_vy..=surface_y {
                    let mat = if vy == 1 {
                        MAT_BEDROCK
                    } else if vy == surface_y {
                        if is_hub && norm_d < 0.36 {
                            MAT_PROP_ACCENT
                        } else {
                            MAT_TOPSOIL
                        }
                    } else if vy >= surface_y - 2 {
                        MAT_SUBSOIL
                    } else {
                        MAT_ROCK
                    };
                    self.set(vx, vy, vz, mat);
                }
            }
        }
    }

    fn build_arched_bridge(
        &mut self,
        start: [f32; 3],
        end: [f32; 3],
        half_width: i32,
        arch_height: f32,
    ) {
        let dx = end[0] - start[0];
        let dy = end[1] - start[1];
        let dz = end[2] - start[2];
        let horiz_len = (dx * dx + dz * dz).sqrt().max(1.0);
        let steps = (horiz_len * 2.4).ceil() as i32;

        let perp_x = -dz / horiz_len;
        let perp_z = dx / horiz_len;

        for s in 0..=steps {
            let t = (s as f32) / (steps as f32);
            // Мягкая параболическая арка 4 * t * (1 - t)
            let arch = 4.0 * t * (1.0 - t) * arch_height;
            let px = start[0] + dx * t;
            let py = start[1] + dy * t + arch;
            let pz = start[2] + dz * t;
            let deck_vy = py.round() as i32;

            for w in -half_width..=half_width {
                let vx = (px + perp_x * (w as f32 * 0.85)).round() as i32;
                let vz = (pz + perp_z * (w as f32 * 0.85)).round() as i32;

                // Двухслойный настил моста для надёжной 3D-ходьбы и красивого разрушения
                self.set(vx, deck_vy, vz, MAT_BRIDGE_DECK);
                self.set(vx, deck_vy - 1, vz, MAT_BRIDGE_DECK);

                // Невысокие боковые столбики-фонари через каждые 7 шагов
                if w.abs() == half_width && s % 14 == 7 {
                    self.set(vx, deck_vy + 1, vz, MAT_BRIDGE_RAIL);
                    if s % 28 == 7 {
                        self.set(vx, deck_vy + 2, vz, MAT_PROP_ACCENT);
                    }
                }
            }
        }

        self.bridges.push(BridgeMeta {
            from_world: Self::voxel_to_world(start[0], start[1], start[2]),
            to_world: Self::voxel_to_world(end[0], end[1], end[2]),
            is_radial: arch_height < 2.2,
        });
    }

    fn place_biome_prop(
        &mut self,
        bx: i32,
        by: i32,
        bz: i32,
        biome: BiomeKind,
        primary: bool,
    ) {
        if !self.is_solid(bx, by - 1, bz) {
            return;
        }
        match biome {
            BiomeKind::Tropical => {
                if primary {
                    // Наклонная пальма с кроной
                    for h in 0..5 {
                        self.set(bx + (h / 3), by + h, bz, MAT_PROP_TRUNK);
                    }
                    let tx = bx + 1;
                    let ty = by + 5;
                    self.set(tx, ty, bz, MAT_PROP_FOLIAGE);
                    for &(ox, oz) in &[(1i32, 0i32), (-1, 0), (0, 1), (0, -1), (2, 0), (-2, 0), (0, 2), (0, -2)] {
                        let drop = if ox.abs() + oz.abs() > 1 { -1 } else { 0 };
                        self.set(tx + ox, ty + drop, bz + oz, MAT_PROP_FOLIAGE);
                    }
                    self.set(tx, ty - 1, bz + 1, MAT_PROP_ACCENT);
                } else {
                    // Береговой рифовый валун
                    self.set(bx, by, bz, MAT_ROCK);
                    self.set(bx + 1, by, bz, MAT_ROCK);
                    self.set(bx, by + 1, bz, MAT_ROCK);
                }
            }
            BiomeKind::NewYear => {
                if primary {
                    // Наряженная новогодняя ёлка со звездой на макушке!
                    self.set(bx, by, bz, MAT_PROP_TRUNK);
                    for layer in 0..3 {
                        let y = by + 1 + layer * 2;
                        let rad = 2 - (layer / 2);
                        for dx in -rad..=rad {
                            for dz in -rad..=rad {
                                if dx.abs() + dz.abs() <= rad + 1 {
                                    let mat = if (dx + dz + layer) % 3 == 0 && (dx != 0 || dz != 0) {
                                        MAT_PROP_ACCENT
                                    } else {
                                        MAT_PROP_FOLIAGE
                                    };
                                    self.set(bx + dx, y, bz + dz, mat);
                                }
                            }
                        }
                        self.set(bx, y + 1, bz, MAT_PROP_FOLIAGE);
                    }
                    self.set(bx, by + 7, bz, MAT_PROP_ACCENT); // золотая звезда!
                } else {
                    // Новогодний леденец и коробка с подарком
                    for h in 0..4 {
                        let m = if h % 2 == 0 { MAT_PROP_TRUNK } else { MAT_TOPSOIL };
                        self.set(bx, by + h, bz, m);
                    }
                    self.set(bx + 1, by + 3, bz, MAT_PROP_TRUNK);
                    self.set(bx - 1, by, bz + 1, MAT_PROP_ACCENT);
                }
            }
            BiomeKind::Halloween => {
                if primary {
                    // Гигантская светящаяся тыква Хэллоуина!
                    for dx in -1i32..=1 {
                        for dz in -1i32..=1 {
                            for dy in 0i32..=1 {
                                if dx.abs() + dz.abs() <= 2 {
                                    let m = if dy == 1 && dz == -1 && dx != 0 {
                                        MAT_PROP_ACCENT // светящиеся глаза Джека!
                                    } else {
                                        MAT_PROP_FOLIAGE // ярко-оранжевая тыква
                                    };
                                    self.set(bx + dx, by + dy, bz + dz, m);
                                }
                            }
                        }
                    }
                    self.set(bx, by + 2, bz, MAT_PROP_TRUNK); // хвостик тыквы
                } else {
                    // Кривое мёртвое дерево и надгробие склепа
                    for h in 0..4 {
                        self.set(bx, by + h, bz, MAT_PROP_TRUNK);
                    }
                    self.set(bx + 1, by + 3, bz, MAT_PROP_TRUNK);
                    self.set(bx - 1, by + 2, bz + 1, MAT_PROP_TRUNK);
                    self.set(bx + 2, by, bz, MAT_BRIDGE_RAIL);
                    self.set(bx + 2, by + 1, bz, MAT_BRIDGE_RAIL);
                }
            }
            BiomeKind::Volcano => {
                // Обсидиановый шпиль с раскалёнными жилами магмы
                let h_max = if primary { 5 } else { 3 };
                for h in 0..h_max {
                    let m = if h == h_max - 1 { MAT_PROP_ACCENT } else { MAT_ROCK };
                    self.set(bx, by + h, bz, m);
                }
                self.set(bx + 1, by, bz, MAT_PROP_FOLIAGE);
                self.set(bx, by, bz + 1, MAT_PROP_FOLIAGE);
            }
            BiomeKind::Desert => {
                if primary {
                    // Высокий пустынный кактус Сагуаро
                    for h in 0..5 {
                        self.set(bx, by + h, bz, MAT_PROP_TRUNK);
                    }
                    self.set(bx + 1, by + 2, bz, MAT_PROP_TRUNK);
                    self.set(bx + 1, by + 3, bz, MAT_PROP_TRUNK);
                    self.set(bx - 1, by + 3, bz, MAT_PROP_TRUNK);
                } else {
                    // Древний песчаниковый обелиск с золотым навершием
                    for h in 0..3 {
                        self.set(bx, by + h, bz, MAT_SUBSOIL);
                    }
                    self.set(bx, by + 3, bz, MAT_PROP_ACCENT);
                }
            }
            BiomeKind::Arctic => {
                // Сияющий полярный кристалл льда
                let h_max = if primary { 5 } else { 3 };
                for h in 0..h_max {
                    let m = if h >= h_max - 2 { MAT_PROP_ACCENT } else { MAT_PROP_FOLIAGE };
                    self.set(bx, by + h, bz, m);
                }
                self.set(bx + 1, by, bz, MAT_PROP_FOLIAGE);
            }
            BiomeKind::CyberNeon => {
                // Голографический кибер-пилон с неоновым кольцом
                let h_max = if primary { 5 } else { 3 };
                for h in 0..h_max {
                    let m = if h % 2 == 1 { MAT_PROP_ACCENT } else { MAT_PROP_TRUNK };
                    self.set(bx, by + h, bz, m);
                }
                if primary {
                    self.set(bx + 1, by + 3, bz, MAT_PROP_FOLIAGE);
                    self.set(bx - 1, by + 3, bz, MAT_PROP_FOLIAGE);
                }
            }
        }
    }

    /// Применяет операцию изменения 3D-мира и возвращает список затронутых чанков `[cx, cy, cz]`
    pub fn apply_op(&mut self, op: &TerrainOp) -> Vec<[usize; 3]> {
        let mut dirty: HashSet<[usize; 3]> = HashSet::new();
        let mut mark_with_neighbors = |vx: i32, vy: i32, vz: i32| {
            if vx < 0 || vy < 0 || vz < 0 || vx >= GRID_X as i32 || vy >= GRID_Y as i32 || vz >= GRID_Z as i32 {
                return;
            }
            let cx = vx as usize / CHUNK_SIZE;
            let cy = vy as usize / CHUNK_SIZE;
            let cz = vz as usize / CHUNK_SIZE;
            dirty.insert([cx, cy, cz]);
            if vx as usize % CHUNK_SIZE == 0 && cx > 0 {
                dirty.insert([cx - 1, cy, cz]);
            }
            if vx as usize % CHUNK_SIZE == CHUNK_SIZE - 1 && cx + 1 < CHUNKS_X {
                dirty.insert([cx + 1, cy, cz]);
            }
            if vy as usize % CHUNK_SIZE == 0 && cy > 0 {
                dirty.insert([cx, cy - 1, cz]);
            }
            if vy as usize % CHUNK_SIZE == CHUNK_SIZE - 1 && cy + 1 < CHUNKS_Y {
                dirty.insert([cx, cy + 1, cz]);
            }
            if vz as usize % CHUNK_SIZE == 0 && cz > 0 {
                dirty.insert([cx, cy, cz - 1]);
            }
            if vz as usize % CHUNK_SIZE == CHUNK_SIZE - 1 && cz + 1 < CHUNKS_Z {
                dirty.insert([cx, cy, cz + 1]);
            }
        };

        match *op {
            TerrainOp::CarveSphere {
                center,
                radius_vox,
                scorch_rim,
                heavy_pierce,
            } => {
                if radius_vox <= 0.1 {
                    return Vec::new();
                }
                let cv = Self::world_to_voxel(center[0], center[1], center[2]);
                let outer_r = radius_vox + if scorch_rim { 1.15 } else { 0.0 };
                let min_x = (cv[0] - outer_r).floor() as i32;
                let max_x = (cv[0] + outer_r).ceil() as i32;
                let min_y = (cv[1] - outer_r).floor().max(1.0) as i32;
                let max_y = (cv[1] + outer_r).ceil() as i32;
                let min_z = (cv[2] - outer_r).floor() as i32;
                let max_z = (cv[2] + outer_r).ceil() as i32;

                let r2 = radius_vox * radius_vox;
                let rim2 = outer_r * outer_r;

                for vx in min_x..=max_x {
                    for vy in min_y..=max_y {
                        for vz in min_z..=max_z {
                            let cur = self.get(vx, vy, vz);
                            if cur == MAT_AIR || cur == MAT_BEDROCK {
                                continue;
                            }
                            let dx = vx as f32 + 0.5 - cv[0];
                            let dy = vy as f32 + 0.5 - cv[1];
                            let dz = vz as f32 + 0.5 - cv[2];
                            let d2 = dx * dx + dy * dy + dz * dz;

                            // Стальная балка выдерживает край слабых взрывов, но пробивается прямым центром или мощным оружием
                            let eff_r2 = if cur == MAT_STEEL_GIRDER && !heavy_pierce {
                                r2 * 0.45
                            } else {
                                r2
                            };

                            if d2 <= eff_r2 {
                                self.set(vx, vy, vz, MAT_AIR);
                                mark_with_neighbors(vx, vy, vz);
                            } else if scorch_rim && d2 <= rim2 && cur != MAT_STEEL_GIRDER {
                                self.set(vx, vy, vz, MAT_SCORCHED);
                                mark_with_neighbors(vx, vy, vz);
                            }
                        }
                    }
                }
            }
            TerrainOp::CarveTunnel {
                start,
                dir,
                length_world,
                radius_vox,
            } => {
                let dlen = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2])
                    .sqrt()
                    .max(1e-4);
                let ux = dir[0] / dlen;
                let uy = dir[1] / dlen;
                let uz = dir[2] / dlen;
                let steps = (length_world / (VOXEL_SIZE * 0.5)).ceil() as i32;
                for i in 0..=steps {
                    let t = (i as f32 / steps.max(1) as f32) * length_world;
                    let p = [start[0] + ux * t, start[1] + uy * t, start[2] + uz * t];
                    for ch in self.apply_op(&TerrainOp::CarveSphere {
                        center: p,
                        radius_vox,
                        scorch_rim: false,
                        heavy_pierce: false,
                    }) {
                        dirty.insert(ch);
                    }
                }
            }
            TerrainOp::BuildGirder {
                center,
                yaw,
                half_len_vox,
                half_wid_vox,
            } => {
                let cv = Self::world_to_voxel(center[0], center[1], center[2]);
                let fwd_x = yaw.sin();
                let fwd_z = yaw.cos();
                let right_x = yaw.cos();
                let right_z = -yaw.sin();

                for l in (-half_len_vox * 2)..=(half_len_vox * 2) {
                    let fl = l as f32 * 0.5;
                    for w in (-half_wid_vox * 2)..=(half_wid_vox * 2) {
                        let fw = w as f32 * 0.5;
                        let vx = (cv[0] + fwd_x * fl + right_x * fw).round() as i32;
                        let vy = cv[1].round() as i32;
                        let vz = (cv[2] + fwd_z * fl + right_z * fw).round() as i32;
                        if vy >= 1 && vy < GRID_Y as i32 - 2 {
                            self.set(vx, vy, vz, MAT_STEEL_GIRDER);
                            mark_with_neighbors(vx, vy, vz);
                        }
                    }
                }
            }
        }

        dirty.into_iter().collect()
    }
}
