use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WeaponCategory {
    Heavy,
    Thrown,
    Firearms,
    Strike,
    CloseAndBuild,
    Mobility,
}

impl WeaponCategory {
    pub fn name_ru(self) -> &'static str {
        match self {
            Self::Heavy => "Ракеты",
            Self::Thrown => "Гранаты",
            Self::Firearms => "Стрелковое",
            Self::Strike => "Авиаудары",
            Self::CloseAndBuild => "Инженерия и Бой",
            Self::Mobility => "Перемещение",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FireStyle {
    /// Зажать ЛКМ для набора силы броска/выстрела (Базука, Гранаты)
    ChargePower,
    /// Мгновенный выстрел по перекрестию (Дробовик, Снайперка, Бейсбольная бита, Дрель)
    InstantAim,
    /// Наведение в точку острова/моста (Самонаводящаяся ракета, Авиаудар, Метеориты, Телепорт, Балка)
    TargetPoint,
    /// Установка под ноги червячку (Динамит, Мина) или пропуск хода
    DropAtFeet,
}

/// Полный арсенал из 18 видов оружия и гаджетов Worms 3D
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WeaponId {
    #[default]
    Bazooka,
    HomingMissile,
    FragGrenade,
    ClusterBomb,
    HolyHandGrenade,
    BananaBomb,
    Shotgun,
    SniperRifle,
    Dynamite,
    ProximityMine,
    Airstrike,
    MeteorStorm,
    BaseballBat,
    PneumaticDrill,
    SteelGirder,
    Jetpack,
    Teleport,
    SkipTurn,
}

#[derive(Clone, Copy, Debug)]
pub struct WeaponSpec {
    pub id: WeaponId,
    pub category: WeaponCategory,
    pub style: FireStyle,
    pub name_ru: &'static str,
    pub short_ru: &'static str,
    pub desc_ru: &'static str,
    pub default_ammo: Option<u8>, // None = бесконечный боезапас
    pub max_damage: f32,
    pub blast_radius_world: f32,
    pub carve_radius_vox: f32,
    pub knockback: f32,
    pub speed_min: f32,
    pub speed_max: f32,
    pub gravity_scale: f32,
    pub wind_factor: f32,
    pub has_fuse: bool,
    pub shots_per_turn: u8,
}

impl WeaponId {
    pub const ALL: [WeaponId; 18] = [
        WeaponId::Bazooka,
        WeaponId::HomingMissile,
        WeaponId::FragGrenade,
        WeaponId::ClusterBomb,
        WeaponId::HolyHandGrenade,
        WeaponId::BananaBomb,
        WeaponId::Shotgun,
        WeaponId::SniperRifle,
        WeaponId::Dynamite,
        WeaponId::ProximityMine,
        WeaponId::Airstrike,
        WeaponId::MeteorStorm,
        WeaponId::BaseballBat,
        WeaponId::PneumaticDrill,
        WeaponId::SteelGirder,
        WeaponId::Jetpack,
        WeaponId::Teleport,
        WeaponId::SkipTurn,
    ];

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|&w| w == self).unwrap_or(0)
    }

    pub fn is_superweapon(self) -> bool {
        matches!(
            self,
            Self::HolyHandGrenade | Self::BananaBomb | Self::Airstrike | Self::MeteorStorm
        )
    }

    pub fn spec(self) -> WeaponSpec {
        match self {
            Self::Bazooka => WeaponSpec {
                id: self,
                category: WeaponCategory::Heavy,
                style: FireStyle::ChargePower,
                name_ru: "Базука",
                short_ru: "БАЗ",
                desc_ru: "Классический гранатомёт. Снаряд подвержен ветру и гравитации!",
                default_ammo: None,
                max_damage: 48.0,
                blast_radius_world: 4.6,
                carve_radius_vox: 4.4,
                knockback: 18.5,
                speed_min: 12.0,
                speed_max: 42.0,
                gravity_scale: 1.0,
                wind_factor: 1.0,
                has_fuse: false,
                shots_per_turn: 1,
            },
            Self::HomingMissile => WeaponSpec {
                id: self,
                category: WeaponCategory::Heavy,
                style: FireStyle::TargetPoint,
                name_ru: "Самонаведение",
                short_ru: "ПТУР",
                desc_ru: "Захватывает указанную точку на вражеском острове и пикирует в цель!",
                default_ammo: Some(2),
                max_damage: 52.0,
                blast_radius_world: 4.8,
                carve_radius_vox: 4.5,
                knockback: 19.0,
                speed_min: 26.0,
                speed_max: 30.0,
                gravity_scale: 0.25,
                wind_factor: 0.15,
                has_fuse: false,
                shots_per_turn: 1,
            },
            Self::FragGrenade => WeaponSpec {
                id: self,
                category: WeaponCategory::Thrown,
                style: FireStyle::ChargePower,
                name_ru: "Осколочная граната",
                short_ru: "ГРАН",
                desc_ru: "Прыгучая граната с настраиваемым таймером 1–5 сек.",
                default_ammo: None,
                max_damage: 50.0,
                blast_radius_world: 4.8,
                carve_radius_vox: 4.4,
                knockback: 18.0,
                speed_min: 10.0,
                speed_max: 36.0,
                gravity_scale: 1.0,
                wind_factor: 0.25,
                has_fuse: true,
                shots_per_turn: 1,
            },
            Self::ClusterBomb => WeaponSpec {
                id: self,
                category: WeaponCategory::Thrown,
                style: FireStyle::ChargePower,
                name_ru: "Кассетная бомба",
                short_ru: "КАСС",
                desc_ru: "Разлетается на 6 взрывных осколков и накрывает целый остров!",
                default_ammo: Some(3),
                max_damage: 32.0,
                blast_radius_world: 3.8,
                carve_radius_vox: 3.2,
                knockback: 14.0,
                speed_min: 10.0,
                speed_max: 35.0,
                gravity_scale: 1.0,
                wind_factor: 0.25,
                has_fuse: true,
                shots_per_turn: 1,
            },
            Self::HolyHandGrenade => WeaponSpec {
                id: self,
                category: WeaponCategory::Thrown,
                style: FireStyle::ChargePower,
                name_ru: "Святая Граната",
                short_ru: "СВЯТ",
                desc_ru: "АЛЛИЛУЙЯ! Исполинский взрыв, способный снести пол-острова!",
                default_ammo: Some(1),
                max_damage: 90.0,
                blast_radius_world: 8.6,
                carve_radius_vox: 8.2,
                knockback: 29.0,
                speed_min: 10.0,
                speed_max: 33.0,
                gravity_scale: 1.05,
                wind_factor: 0.15,
                has_fuse: true,
                shots_per_turn: 1,
            },
            Self::BananaBomb => WeaponSpec {
                id: self,
                category: WeaponCategory::Thrown,
                style: FireStyle::ChargePower,
                name_ru: "Банановая Бомба",
                short_ru: "БАНАН",
                desc_ru: "Супер-прыгучая связка из 5 мощнейших взрывных бананов!",
                default_ammo: Some(1),
                max_damage: 58.0,
                blast_radius_world: 5.5,
                carve_radius_vox: 5.0,
                knockback: 22.0,
                speed_min: 11.0,
                speed_max: 36.0,
                gravity_scale: 0.95,
                wind_factor: 0.20,
                has_fuse: true,
                shots_per_turn: 1,
            },
            Self::Shotgun => WeaponSpec {
                id: self,
                category: WeaponCategory::Firearms,
                style: FireStyle::InstantAim,
                name_ru: "Двустволка (x2)",
                short_ru: "ДРОБ",
                desc_ru: "ДВА выстрела за один ход! Идеально для сброса врагов с мостов!",
                default_ammo: None,
                max_damage: 26.0,
                blast_radius_world: 2.4,
                carve_radius_vox: 2.1,
                knockback: 16.5,
                speed_min: 75.0,
                speed_max: 75.0,
                gravity_scale: 0.08,
                wind_factor: 0.0,
                has_fuse: false,
                shots_per_turn: 2,
            },
            Self::SniperRifle => WeaponSpec {
                id: self,
                category: WeaponCategory::Firearms,
                style: FireStyle::InstantAim,
                name_ru: "Снайперка",
                short_ru: "СНАЙП",
                desc_ru: "Сверхскоростная пуля для дуэлей через всю арену из 10 островов!",
                default_ammo: Some(3),
                max_damage: 46.0,
                blast_radius_world: 2.0,
                carve_radius_vox: 1.7,
                knockback: 17.5,
                speed_min: 115.0,
                speed_max: 115.0,
                gravity_scale: 0.03,
                wind_factor: 0.05,
                has_fuse: false,
                shots_per_turn: 1,
            },
            Self::Dynamite => WeaponSpec {
                id: self,
                category: WeaponCategory::CloseAndBuild,
                style: FireStyle::DropAtFeet,
                name_ru: "Динамит",
                short_ru: "ТНТ",
                desc_ru: "Ставится у ног с фитилём 5 сек — успей убежать по мосту!",
                default_ammo: Some(2),
                max_damage: 76.0,
                blast_radius_world: 6.8,
                carve_radius_vox: 6.4,
                knockback: 26.0,
                speed_min: 0.0,
                speed_max: 0.0,
                gravity_scale: 1.0,
                wind_factor: 0.0,
                has_fuse: false,
                shots_per_turn: 1,
            },
            Self::ProximityMine => WeaponSpec {
                id: self,
                category: WeaponCategory::CloseAndBuild,
                style: FireStyle::DropAtFeet,
                name_ru: "Мина-ловушка",
                short_ru: "МИНА",
                desc_ru: "Минирует мосты и проходы: детонирует при приближении врага!",
                default_ammo: Some(3),
                max_damage: 48.0,
                blast_radius_world: 4.5,
                carve_radius_vox: 4.0,
                knockback: 20.0,
                speed_min: 0.0,
                speed_max: 0.0,
                gravity_scale: 1.0,
                wind_factor: 0.0,
                has_fuse: false,
                shots_per_turn: 1,
            },
            Self::Airstrike => WeaponSpec {
                id: self,
                category: WeaponCategory::Strike,
                style: FireStyle::TargetPoint,
                name_ru: "Авиаудар",
                short_ru: "АВИА",
                desc_ru: "Штурмовик сбрасывает ковровую серию из 5 ракет на остров врага!",
                default_ammo: Some(1),
                max_damage: 38.0,
                blast_radius_world: 4.2,
                carve_radius_vox: 3.8,
                knockback: 16.5,
                speed_min: 28.0,
                speed_max: 28.0,
                gravity_scale: 1.0,
                wind_factor: 0.35,
                has_fuse: false,
                shots_per_turn: 1,
            },
            Self::MeteorStorm => WeaponSpec {
                id: self,
                category: WeaponCategory::Strike,
                style: FireStyle::TargetPoint,
                name_ru: "Метеоритный Шторм",
                short_ru: "МЕТЕОР",
                desc_ru: "Обрушивает с небес огненные метеориты вокруг выбранной точки!",
                default_ammo: Some(1),
                max_damage: 55.0,
                blast_radius_world: 5.8,
                carve_radius_vox: 5.5,
                knockback: 23.0,
                speed_min: 32.0,
                speed_max: 32.0,
                gravity_scale: 1.1,
                wind_factor: 0.15,
                has_fuse: false,
                shots_per_turn: 1,
            },
            Self::BaseballBat => WeaponSpec {
                id: self,
                category: WeaponCategory::CloseAndBuild,
                style: FireStyle::InstantAim,
                name_ru: "Бейсбольная бита",
                short_ru: "БИТА",
                desc_ru: "ХОУМ-РАН! Мощнейший удар вблизи отправляет врага прямо в лаву/воду!",
                default_ammo: None,
                max_damage: 34.0,
                blast_radius_world: 3.4,
                carve_radius_vox: 0.0,
                knockback: 34.0,
                speed_min: 0.0,
                speed_max: 0.0,
                gravity_scale: 0.0,
                wind_factor: 0.0,
                has_fuse: false,
                shots_per_turn: 1,
            },
            Self::PneumaticDrill => WeaponSpec {
                id: self,
                category: WeaponCategory::CloseAndBuild,
                style: FireStyle::InstantAim,
                name_ru: "Пневмо-бур",
                short_ru: "БУР",
                desc_ru: "Пробуривает тоннель-укрытие в скале или обрушивает мост под врагом!",
                default_ammo: Some(3),
                max_damage: 30.0,
                blast_radius_world: 3.0,
                carve_radius_vox: 3.4,
                knockback: 10.0,
                speed_min: 0.0,
                speed_max: 0.0,
                gravity_scale: 0.0,
                wind_factor: 0.0,
                has_fuse: false,
                shots_per_turn: 1,
            },
            Self::SteelGirder => WeaponSpec {
                id: self,
                category: WeaponCategory::CloseAndBuild,
                style: FireStyle::TargetPoint,
                name_ru: "Стальная балка",
                short_ru: "МОСТ",
                desc_ru: "Строит новую 3D-переправу над пропастью или бронещит над головой!",
                default_ammo: Some(3),
                max_damage: 0.0,
                blast_radius_world: 0.0,
                carve_radius_vox: 0.0,
                knockback: 0.0,
                speed_min: 0.0,
                speed_max: 0.0,
                gravity_scale: 0.0,
                wind_factor: 0.0,
                has_fuse: false,
                shots_per_turn: 1,
            },
            Self::Jetpack => WeaponSpec {
                id: self,
                category: WeaponCategory::Mobility,
                style: FireStyle::DropAtFeet,
                name_ru: "Джетпак",
                short_ru: "ДЖЕТ",
                desc_ru: "Включает реактивный ранец (Пробел + WASD) для перелёта на другой остров!",
                default_ammo: Some(2),
                max_damage: 0.0,
                blast_radius_world: 0.0,
                carve_radius_vox: 0.0,
                knockback: 0.0,
                speed_min: 0.0,
                speed_max: 0.0,
                gravity_scale: 0.0,
                wind_factor: 0.0,
                has_fuse: false,
                shots_per_turn: 2, // после включения джетпака можно ещё и выстрелить!
            },
            Self::Teleport => WeaponSpec {
                id: self,
                category: WeaponCategory::Mobility,
                style: FireStyle::TargetPoint,
                name_ru: "Телепорт",
                short_ru: "ТП",
                desc_ru: "Мгновенный квантовый перенос на любой выбранный остров или мост!",
                default_ammo: Some(2),
                max_damage: 0.0,
                blast_radius_world: 0.0,
                carve_radius_vox: 0.0,
                knockback: 0.0,
                speed_min: 0.0,
                speed_max: 0.0,
                gravity_scale: 0.0,
                wind_factor: 0.0,
                has_fuse: false,
                shots_per_turn: 1,
            },
            Self::SkipTurn => WeaponSpec {
                id: self,
                category: WeaponCategory::Mobility,
                style: FireStyle::DropAtFeet,
                name_ru: "Пропуск хода",
                short_ru: "ПАС",
                desc_ru: "Занять оборону и спокойно передать ход следующему игроку.",
                default_ammo: None,
                max_damage: 0.0,
                blast_radius_world: 0.0,
                carve_radius_vox: 0.0,
                knockback: 0.0,
                speed_min: 0.0,
                speed_max: 0.0,
                gravity_scale: 0.0,
                wind_factor: 0.0,
                has_fuse: false,
                shots_per_turn: 1,
            },
        }
    }
}

/// Боезапас игрока в матче (по индексам `WeaponId::ALL`)
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AmmoInventory {
    /// `255` = бесконечные патроны
    pub counts: [u8; 18],
}

impl AmmoInventory {
    pub const INFINITE: u8 = 255;

    pub fn new_standard(mayhem_all: bool, artillery_only: bool) -> Self {
        let mut counts = [0u8; 18];
        for (i, &w) in WeaponId::ALL.iter().enumerate() {
            if mayhem_all {
                counts[i] = Self::INFINITE;
            } else if artillery_only {
                counts[i] = match w {
                    WeaponId::Bazooka | WeaponId::FragGrenade | WeaponId::SkipTurn => Self::INFINITE,
                    WeaponId::SniperRifle | WeaponId::ClusterBomb => 5,
                    WeaponId::HolyHandGrenade | WeaponId::BananaBomb => 2,
                    WeaponId::SteelGirder => 2,
                    _ => 0,
                };
            } else {
                counts[i] = w.spec().default_ammo.unwrap_or(Self::INFINITE);
            }
        }
        Self { counts }
    }

    pub fn get(&self, w: WeaponId) -> u8 {
        self.counts[w.index()]
    }

    pub fn has(&self, w: WeaponId) -> bool {
        self.counts[w.index()] > 0
    }

    pub fn consume(&mut self, w: WeaponId) -> bool {
        let idx = w.index();
        if self.counts[idx] == 0 {
            return false;
        }
        if self.counts[idx] != Self::INFINITE {
            self.counts[idx] -= 1;
        }
        true
    }

    pub fn add(&mut self, w: WeaponId, amount: u8) {
        let idx = w.index();
        if self.counts[idx] != Self::INFINITE {
            self.counts[idx] = self.counts[idx].saturating_add(amount).min(99);
        }
    }
}
