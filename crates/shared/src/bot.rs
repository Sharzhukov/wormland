use crate::protocol::{BotDifficulty, GameMode, TurnPhase, WormControlInput};
use crate::sim::{predict_trajectory, MatchSim};
use crate::weapons::WeaponId;
use rand::Rng;

#[derive(Default)]
pub struct BotBrain {
    last_turn_seen: u32,
    think_elapsed: f32,
    chosen_target_worm: Option<u32>,
    chosen_weapon: WeaponId,
    aim_yaw: f32,
    aim_pitch: f32,
    fire_power: f32,
    target_point: Option<[f32; 3]>,
    plan_ready: bool,
}

impl BotBrain {
    pub fn step_if_bot_turn(&mut self, sim: &mut MatchSim, dt: f32) {
        if sim.phase != TurnPhase::Active {
            return;
        }
        let Some(bot_player) = sim
            .players
            .iter()
            .find(|p| p.id == sim.active_player_id && p.is_bot)
            .cloned()
        else {
            return;
        };

        if self.last_turn_seen != sim.turn_number {
            self.last_turn_seen = sim.turn_number;
            self.think_elapsed = 0.0;
            self.plan_ready = false;
            self.chosen_target_worm = None;
        }

        self.think_elapsed += dt;

        let Some(my_worm) = sim
            .worms
            .iter()
            .find(|w| w.id == sim.active_worm_id && w.alive)
            .cloned()
        else {
            return;
        };

        if !self.plan_ready {
            self.compute_plan(sim, &bot_player.bot_difficulty, &my_worm.pos, bot_player.id, bot_player.team);
        }

        // Плавный поворот червячка-бота к цели и короткий тактический шаг в первые 1.2 сек хода
        let walk_factor = if self.think_elapsed < 0.75 { 0.45 } else { 0.0 };
        let move_x = self.aim_yaw.sin() * walk_factor;
        let move_z = self.aim_yaw.cos() * walk_factor;

        sim.apply_player_input(
            bot_player.id,
            WormControlInput {
                move_x,
                move_z,
                yaw: self.aim_yaw,
                pitch: self.aim_pitch,
                jump: false,
                backflip: false,
                jetpack_thrust: false,
                selected_weapon: self.chosen_weapon,
                fuse_secs: 3,
            },
        );

        let fire_delay = match bot_player.bot_difficulty {
            BotDifficulty::Easy => 1.65,
            BotDifficulty::Normal => 1.35,
            BotDifficulty::Pro => 1.10,
        };

        if self.think_elapsed >= fire_delay {
            let dir = [
                self.aim_yaw.sin() * self.aim_pitch.cos(),
                self.aim_pitch.sin(),
                self.aim_yaw.cos() * self.aim_pitch.cos(),
            ];
            let muzzle = [my_worm.pos[0], my_worm.pos[1] + 0.78, my_worm.pos[2]];
            sim.fire_weapon(
                bot_player.id,
                self.chosen_weapon,
                self.fire_power,
                3,
                muzzle,
                dir,
                self.target_point,
                self.aim_yaw,
            );
            // Если это был первый выстрел из двустволки — готовим второй через 0.7 сек!
            if sim.phase == TurnPhase::Active && sim.shots_remaining > 0 {
                self.think_elapsed = fire_delay - 0.65;
            }
        }
    }

    fn compute_plan(
        &mut self,
        sim: &MatchSim,
        difficulty: &BotDifficulty,
        my_pos: &[f32; 3],
        my_player_id: u32,
        my_team: u8,
    ) {
        let mut rng = rand::thread_rng();

        // Выбираем вражеского червячка
        let enemies: Vec<_> = sim
            .worms
            .iter()
            .filter(|w| {
                if !w.alive || w.owner_id == my_player_id {
                    return false;
                }
                if sim.settings.mode == GameMode::Teams {
                    let wt = sim
                        .players
                        .iter()
                        .find(|p| p.id == w.owner_id)
                        .map(|p| p.team)
                        .unwrap_or(99);
                    if wt == my_team {
                        return false;
                    }
                }
                true
            })
            .collect();

        let Some(target) = enemies.iter().min_by(|a, b| {
            let da = (a.pos[0] - my_pos[0]).powi(2) + (a.pos[2] - my_pos[2]).powi(2);
            let db = (b.pos[0] - my_pos[0]).powi(2) + (b.pos[2] - my_pos[2]).powi(2);
            da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
        }) else {
            self.chosen_weapon = WeaponId::SkipTurn;
            self.plan_ready = true;
            return;
        };

        self.chosen_target_worm = Some(target.id);
        let tpos = [target.pos[0], target.pos[1] + 0.55, target.pos[2]];
        let dx = tpos[0] - my_pos[0];
        let dy = tpos[1] - (my_pos[1] + 0.78);
        let dz = tpos[2] - my_pos[2];
        let horiz_dist = (dx * dx + dz * dz).sqrt().max(0.5);
        let base_yaw = dx.atan2(dz);

        let inv = sim.inventories.get(&my_player_id);
        let has_wep = |w: WeaponId| inv.map(|i| i.has(w)).unwrap_or(false);

        // Вплотную используем биту или дробовик!
        if horiz_dist < 2.6 && dy.abs() < 2.0 {
            self.chosen_weapon = WeaponId::BaseballBat;
            self.aim_yaw = base_yaw;
            self.aim_pitch = 0.15;
            self.fire_power = 1.0;
            self.target_point = None;
            self.plan_ready = true;
            return;
        }

        // Иногда используем Авиаудар или ПТУР, если прошёл разогрев супероружия!
        if sim.round_number > sim.settings.warmup_rounds && rng.gen_bool(0.22) {
            if has_wep(WeaponId::Airstrike) {
                self.chosen_weapon = WeaponId::Airstrike;
                self.aim_yaw = base_yaw;
                self.aim_pitch = 0.2;
                self.fire_power = 1.0;
                let jitter = match difficulty {
                    BotDifficulty::Easy => 4.2,
                    BotDifficulty::Normal => 2.0,
                    BotDifficulty::Pro => 0.6,
                };
                self.target_point = Some([
                    tpos[0] + rng.gen_range(-jitter..jitter),
                    tpos[1],
                    tpos[2] + rng.gen_range(-jitter..jitter),
                ]);
                self.plan_ready = true;
                return;
            }
            if has_wep(WeaponId::HomingMissile) {
                self.chosen_weapon = WeaponId::HomingMissile;
                self.aim_yaw = base_yaw;
                self.aim_pitch = 0.55;
                self.fire_power = 1.0;
                self.target_point = Some(tpos);
                self.plan_ready = true;
                return;
            }
        }

        // Проверяем прямую видимость для снайперской винтовки / двустволки
        let direct_len = (dx * dx + dy * dy + dz * dz).sqrt().max(1.0);
        let direct_dir = [dx / direct_len, dy / direct_len, dz / direct_len];
        let origin = [my_pos[0] + direct_dir[0] * 0.8, my_pos[1] + 0.82, my_pos[2] + direct_dir[2] * 0.8];
        let clear_los = match sim.world.raycast(origin, direct_dir, direct_len - 1.2) {
            None => true,
            Some((_, _, hit_d)) => hit_d > direct_len - 1.8,
        };

        if clear_los && horiz_dist > 28.0 && has_wep(WeaponId::SniperRifle) && rng.gen_bool(0.45) {
            let spread = match difficulty {
                BotDifficulty::Easy => 0.065,
                BotDifficulty::Normal => 0.025,
                BotDifficulty::Pro => 0.006,
            };
            self.chosen_weapon = WeaponId::SniperRifle;
            self.aim_yaw = base_yaw + rng.gen_range(-spread..spread);
            self.aim_pitch = (dy / horiz_dist).atan() + 0.015 + rng.gen_range(-spread * 0.5..spread * 0.5);
            self.fire_power = 1.0;
            self.target_point = None;
            self.plan_ready = true;
            return;
        }

        if clear_los && horiz_dist < 18.0 && rng.gen_bool(0.35) {
            let spread = match difficulty {
                BotDifficulty::Easy => 0.08,
                BotDifficulty::Normal => 0.03,
                BotDifficulty::Pro => 0.01,
            };
            self.chosen_weapon = WeaponId::Shotgun;
            self.aim_yaw = base_yaw + rng.gen_range(-spread..spread);
            self.aim_pitch = (dy / horiz_dist).atan() + 0.03;
            self.fire_power = 1.0;
            self.target_point = None;
            self.plan_ready = true;
            return;
        }

        // Баллистический подбор (Базука / Кассетная бомба / Осколочная граната) с полной компенсацией ветра!
        let bal_weapon = if has_wep(WeaponId::ClusterBomb) && horiz_dist < 38.0 && rng.gen_bool(0.32) {
            WeaponId::ClusterBomb
        } else if horiz_dist < 26.0 && rng.gen_bool(0.28) {
            WeaponId::FragGrenade
        } else {
            WeaponId::Bazooka
        };

        let mut best_err = f32::MAX;
        let mut best_sol = (base_yaw, 0.52f32, 0.72f32);

        for yaw_off in [-0.18f32, -0.09, -0.04, 0.0, 0.04, 0.09, 0.18] {
            let cand_yaw = base_yaw + yaw_off;
            for pitch_step in 2..=12 {
                let cand_pitch = 0.18 + (pitch_step as f32) * 0.085;
                let dir = [
                    cand_yaw.sin() * cand_pitch.cos(),
                    cand_pitch.sin(),
                    cand_yaw.cos() * cand_pitch.cos(),
                ];
                // Не стрелять себе под ноги в скалу перед носом!
                if let Some((_, _, hd)) = sim.world.raycast(origin, dir, 4.0) {
                    if hd < 3.5 {
                        continue;
                    }
                }
                for p_step in 3..=10 {
                    let cand_pow = (p_step as f32) * 0.10;
                    let pts = predict_trajectory(
                        origin,
                        dir,
                        bal_weapon,
                        cand_pow,
                        sim.wind,
                        sim.settings.low_gravity,
                        90,
                        0.05,
                    );
                    for pt in pts {
                        let ex = pt[0] - tpos[0];
                        let ey = pt[1] - tpos[1];
                        let ez = pt[2] - tpos[2];
                        let err = ex * ex + ey * ey + ez * ez;
                        if err < best_err {
                            best_err = err;
                            best_sol = (cand_yaw, cand_pitch, cand_pow);
                        }
                    }
                }
            }
        }

        let jitter = match difficulty {
            BotDifficulty::Easy => 0.09,
            BotDifficulty::Normal => 0.038,
            BotDifficulty::Pro => 0.010,
        };
        self.chosen_weapon = bal_weapon;
        self.aim_yaw = best_sol.0 + rng.gen_range(-jitter..jitter);
        self.aim_pitch = best_sol.1 + rng.gen_range(-jitter * 0.6..jitter * 0.6);
        self.fire_power = (best_sol.2 + rng.gen_range(-jitter..jitter)).clamp(0.15, 1.0);
        self.target_point = None;
        self.plan_ready = true;
    }
}
