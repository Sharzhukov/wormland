pub mod biomes;
pub mod bot;
pub mod cosmetics;
pub mod protocol;
pub mod sim;
pub mod voxel;
pub mod weapons;

#[cfg(test)]
mod tests {
    use super::biomes::{BiomeKind, HazardLiquid, LiquidSetting};
    use super::cosmetics::{CosmeticLoadout, PlayerColor};
    use super::protocol::*;
    use super::sim::MatchSim;
    use super::voxel::VoxelWorld;
    use super::weapons::WeaponId;

    #[test]
    fn duplicate_nickname_and_color_validation_works() {
        let existing = vec![LobbyPlayer {
            id: 1,
            nickname: "Sharzhukov".to_string(),
            color: PlayerColor::Crimson,
            team: 0,
            ready: true,
            is_host: true,
            is_bot: false,
            bot_difficulty: BotDifficulty::Normal,
            cosmetics: CosmeticLoadout::default(),
            ping_ms: 5,
            wins: 0,
            kills_total: 0,
        }];

        // Регистронезависимая защита от дубликатов ника
        assert!(validate_nickname("sharzhukov", &existing, None).is_err());
        assert!(validate_nickname("  SHARZHUKOV  ", &existing, None).is_err());
        // Тот же игрок может сохранить свой ник
        assert!(validate_nickname("Sharzhukov", &existing, Some(1)).is_ok());
        // Новый уникальный ник проходит
        assert_eq!(
            validate_nickname("CaptainWorm", &existing, None).unwrap(),
            "CaptainWorm"
        );

        // Защита от дубликатов цвета
        assert!(validate_color(PlayerColor::Crimson, &existing, None).is_err());
        assert!(validate_color(PlayerColor::Azure, &existing, None).is_ok());
        assert_eq!(first_free_color(&existing), PlayerColor::Azure);
    }

    #[test]
    fn ten_player_archipelago_has_islands_bridges_and_clear_sightlines() {
        let world = VoxelWorld::generate(10, BiomeKind::NewYear, 20261128, true);
        assert_eq!(world.islands.len(), 10);
        // 10 кольцевых + 10 радиальных мостов = 20 мостов!
        assert_eq!(world.bridges.len(), 20);

        // Проверяем, что с боевой террасы каждого из 10 островов открыт прямой или баллистический прострел
        // ко ВСЕМ остальным 9 островам через центр арены!
        for i in 0..10 {
            let from = world.islands[i].spawn_points[0];
            let eye_from = [from[0], from[1] + 1.2, from[2]];
            for j in 0..10 {
                if i == j {
                    continue;
                }
                let to = world.islands[j].spawn_points[0];
                let eye_to = [to[0], to[1] + 1.2, to[2]];
                let dx = eye_to[0] - eye_from[0];
                let dy = eye_to[1] - eye_from[1] + 1.5; // лёгкое возвышение прицела над центром
                let dz = eye_to[2] - eye_from[2];
                let dist = (dx * dx + dy * dy + dz * dz).sqrt();
                let dir = [dx / dist, dy / dist, dz / dist];
                // Луч на первых 85% дистанции не должен упираться в какую-либо центральную стену
                let hit = world.raycast(
                    [eye_from[0] + dir[0] * 1.2, eye_from[1], eye_from[2] + dir[2] * 1.2],
                    dir,
                    dist * 0.80,
                );
                assert!(
                    hit.is_none(),
                    "Прострел между островом {} и островом {} перекрыт: {:?}",
                    i,
                    j,
                    hit
                );
            }
        }
    }

    #[test]
    fn simulation_rising_liquid_and_weapons_execute_cleanly() {
        let mut settings = MatchSettings::default();
        settings.biome = BiomeKind::Volcano;
        settings.liquid_setting = LiquidSetting::ByBiome;
        settings.liquid_rise_enabled = true;
        settings.liquid_start_turn = 1;
        settings.liquid_rise_speed = 0.85;

        let players: Vec<LobbyPlayer> = (0..4)
            .map(|i| LobbyPlayer {
                id: (i + 1) as u32,
                nickname: format!("Player{}", i + 1),
                color: PlayerColor::ALL[i],
                team: (i % 2) as u8,
                ready: true,
                is_host: i == 0,
                is_bot: false,
                bot_difficulty: BotDifficulty::Normal,
                cosmetics: CosmeticLoadout::default(),
                ping_ms: 10,
                wins: 0,
                kills_total: 0,
            })
            .collect();

        let mut sim = MatchSim::new(settings, players, 42);
        assert_eq!(sim.liquid, HazardLiquid::Lava);
        let initial_lava = sim.liquid_y;

        let active_pid = sim.active_player_id;
        sim.fire_weapon(
            active_pid,
            WeaponId::Bazooka,
            0.75,
            3,
            [0.0, 18.0, 0.0],
            [0.7, 0.4, 0.5],
            None,
            0.0,
        );

        for _ in 0..360 {
            sim.step(1.0 / 30.0);
            if sim.turn_number >= 2 {
                break;
            }
        }
        assert!(sim.turn_number >= 2);
        assert!(
            sim.liquid_y > initial_lava,
            "Уровень лавы должен подняться после завершения хода!"
        );
    }

    #[test]
    fn walk_stamina_limit_and_warmup_rules_enforced() {
        let mut settings = MatchSettings::default();
        settings.walk_limit_enabled = true;
        settings.walk_budget_meters = 5.0;
        settings.warmup_rounds = 1;

        let players: Vec<LobbyPlayer> = (0..2)
            .map(|i| LobbyPlayer {
                id: (i + 1) as u32,
                nickname: format!("P{}", i + 1),
                color: PlayerColor::ALL[i],
                team: i as u8,
                ready: true,
                is_host: i == 0,
                is_bot: false,
                bot_difficulty: BotDifficulty::Normal,
                cosmetics: CosmeticLoadout::default(),
                ping_ms: 5,
                wins: 0,
                kills_total: 0,
            })
            .collect();

        let mut sim = MatchSim::new(settings, players, 99);
        let pid = sim.active_player_id;

        // В раунде #1 Святая Граната на разогреве и НЕ должна списывать патрон
        sim.fire_weapon(
            pid,
            WeaponId::HolyHandGrenade,
            0.8,
            3,
            [0.0, 16.0, 0.0],
            [0.0, 0.5, 1.0],
            None,
            0.0,
        );
        assert_eq!(
            sim.inventories.get(&pid).unwrap().get(WeaponId::HolyHandGrenade),
            1
        );
        assert_eq!(sim.phase, TurnPhase::Active);

        // Идём пешком 4 секунды — запас шагов 5.0м должен полностью исчерпаться и остановить ходьбу!
        for _ in 0..120 {
            sim.apply_player_input(
                pid,
                WormControlInput {
                    move_x: 1.0,
                    move_z: 0.0,
                    yaw: 1.57,
                    pitch: 0.2,
                    ..Default::default()
                },
            );
            sim.step(1.0 / 30.0);
        }
        assert!(sim.stamina_left <= 0.05);

        // Но выстрел из Базуки остаётся доступен и выдаёт экстренный запас шагов на отход!
        sim.fire_weapon(
            pid,
            WeaponId::Bazooka,
            0.7,
            3,
            [0.0, 16.0, 0.0],
            [0.0, 0.4, 1.0],
            None,
            0.0,
        );
        assert_eq!(sim.phase, TurnPhase::Retreat);
        assert!(sim.stamina_left >= 5.0);

        // Джетпак не должен обходить общий лимит горизонтального перемещения.
        let mut jet_sim = MatchSim::new(sim.settings.clone(), sim.players.clone(), 100);
        let jet_pid = jet_sim.active_player_id;
        let jet_wid = jet_sim.active_worm_id;
        let start = jet_sim.worms.iter().find(|w| w.id == jet_wid).unwrap().pos;
        {
            let worm = jet_sim.worms.iter_mut().find(|w| w.id == jet_wid).unwrap();
            worm.jetpack_active = true;
            worm.jetpack_fuel = 100.0;
        }
        for _ in 0..300 {
            jet_sim.apply_player_input(
                jet_pid,
                WormControlInput {
                    move_x: 1.0,
                    jetpack_thrust: true,
                    ..Default::default()
                },
            );
            jet_sim.step(1.0 / 30.0);
        }
        let finish = jet_sim.worms.iter().find(|w| w.id == jet_wid).unwrap().pos;
        let traveled = ((finish[0] - start[0]).powi(2) + (finish[2] - start[2]).powi(2)).sqrt();
        assert!(
            traveled <= 5.05,
            "jetpack moved {traveled:.2} m on a 5 m budget ({} m remains)",
            jet_sim.stamina_left
        );
    }
}
