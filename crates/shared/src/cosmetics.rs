use serde::{Deserialize, Serialize};

/// Палитра из 12 ярких различимых цветов для игроков (до 10 игроков + запас для смены цвета без дубликатов)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PlayerColor {
    #[default]
    Crimson,
    Azure,
    Emerald,
    SolarGold,
    RoyalViolet,
    NeonCyan,
    BlazeOrange,
    HotMagenta,
    ToxicLime,
    CoralPink,
    FrostWhite,
    DeepIndigo,
}

impl PlayerColor {
    pub const ALL: [PlayerColor; 12] = [
        PlayerColor::Crimson,
        PlayerColor::Azure,
        PlayerColor::Emerald,
        PlayerColor::SolarGold,
        PlayerColor::RoyalViolet,
        PlayerColor::NeonCyan,
        PlayerColor::BlazeOrange,
        PlayerColor::HotMagenta,
        PlayerColor::ToxicLime,
        PlayerColor::CoralPink,
        PlayerColor::FrostWhite,
        PlayerColor::DeepIndigo,
    ];

    pub fn name_ru(self) -> &'static str {
        match self {
            Self::Crimson => "Алый",
            Self::Azure => "Лазурный",
            Self::Emerald => "Изумрудный",
            Self::SolarGold => "Золотой",
            Self::RoyalViolet => "Фиолетовый",
            Self::NeonCyan => "Неоновый циан",
            Self::BlazeOrange => "Огненно-рыжий",
            Self::HotMagenta => "Пурпурный",
            Self::ToxicLime => "Кислотный лайм",
            Self::CoralPink => "Коралловый",
            Self::FrostWhite => "Серебристый",
            Self::DeepIndigo => "Кобальт",
        }
    }

    pub fn rgb(self) -> [f32; 3] {
        match self {
            Self::Crimson => [0.93, 0.22, 0.25],
            Self::Azure => [0.20, 0.56, 0.98],
            Self::Emerald => [0.18, 0.82, 0.44],
            Self::SolarGold => [0.98, 0.78, 0.16],
            Self::RoyalViolet => [0.66, 0.32, 0.96],
            Self::NeonCyan => [0.12, 0.90, 0.90],
            Self::BlazeOrange => [0.98, 0.48, 0.12],
            Self::HotMagenta => [0.95, 0.22, 0.72],
            Self::ToxicLime => [0.62, 0.95, 0.16],
            Self::CoralPink => [0.98, 0.52, 0.58],
            Self::FrostWhite => [0.90, 0.94, 0.99],
            Self::DeepIndigo => [0.34, 0.38, 0.95],
        }
    }

    pub fn hex(self) -> &'static str {
        match self {
            Self::Crimson => "#ED3840",
            Self::Azure => "#338FFA",
            Self::Emerald => "#2ED170",
            Self::SolarGold => "#FAC729",
            Self::RoyalViolet => "#A852F5",
            Self::NeonCyan => "#1FE6E6",
            Self::BlazeOrange => "#FA7A1F",
            Self::HotMagenta => "#F238B8",
            Self::ToxicLime => "#9EF229",
            Self::CoralPink => "#FA8594",
            Self::FrostWhite => "#E6F0FC",
            Self::DeepIndigo => "#5761F2",
        }
    }

    pub fn from_slug(s: &str) -> Option<Self> {
        let lower = s.trim().to_lowercase();
        Self::ALL.iter().copied().find(|c| {
            format!("{:?}", c).to_lowercase() == lower || c.name_ru().to_lowercase() == lower
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ItemRarity {
    Common,
    Rare,
    Epic,
    Festive,
    Legendary,
}

impl ItemRarity {
    pub fn name_ru(self) -> &'static str {
        match self {
            Self::Common => "Базовый",
            Self::Rare => "Редкий",
            Self::Epic => "Эпический",
            Self::Festive => "Праздничный",
            Self::Legendary => "Легендарный",
        }
    }

    pub fn rgb(self) -> [f32; 3] {
        match self {
            Self::Common => [0.72, 0.76, 0.82],
            Self::Rare => [0.28, 0.65, 0.98],
            Self::Epic => [0.72, 0.36, 0.98],
            Self::Festive => [0.22, 0.92, 0.62],
            Self::Legendary => [1.00, 0.78, 0.18],
        }
    }
}

/// Головные уборы (реальная 3D-геометрия на голове червячка)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum HatSkin {
    #[default]
    None,
    ArmyHelmet,
    TopHat,
    SantaHat,
    PumpkinHead,
    WitchHat,
    VikingHorns,
    CowboyHat,
    NinjaBand,
    CyberVisor,
    AngelHalo,
    RoyalCrown,
}

impl HatSkin {
    pub const ALL: [HatSkin; 12] = [
        HatSkin::None,
        HatSkin::ArmyHelmet,
        HatSkin::TopHat,
        HatSkin::SantaHat,
        HatSkin::PumpkinHead,
        HatSkin::WitchHat,
        HatSkin::VikingHorns,
        HatSkin::CowboyHat,
        HatSkin::NinjaBand,
        HatSkin::CyberVisor,
        HatSkin::AngelHalo,
        HatSkin::RoyalCrown,
    ];

    pub fn id_key(self) -> &'static str {
        match self {
            Self::None => "hat_none",
            Self::ArmyHelmet => "hat_army",
            Self::TopHat => "hat_tophat",
            Self::SantaHat => "hat_santa",
            Self::PumpkinHead => "hat_pumpkin",
            Self::WitchHat => "hat_witch",
            Self::VikingHorns => "hat_viking",
            Self::CowboyHat => "hat_cowboy",
            Self::NinjaBand => "hat_ninja",
            Self::CyberVisor => "hat_cyber",
            Self::AngelHalo => "hat_halo",
            Self::RoyalCrown => "hat_crown",
        }
    }

    pub fn name_ru(self) -> &'static str {
        match self {
            Self::None => "Без шапки",
            Self::ArmyHelmet => "Боевая каска",
            Self::TopHat => "Цилиндр Лорда",
            Self::SantaHat => "Колпак Санты",
            Self::PumpkinHead => "Тыква Джека",
            Self::WitchHat => "Шляпа Ведьмы",
            Self::VikingHorns => "Шлем Викинга",
            Self::CowboyHat => "Шляпа Шерифа",
            Self::NinjaBand => "Повязка Шиноби",
            Self::CyberVisor => "Кибер-Шлем",
            Self::AngelHalo => "Святой Нимб",
            Self::RoyalCrown => "Корона Императора",
        }
    }

    pub fn desc_ru(self) -> &'static str {
        match self {
            Self::None => "Классическая причёска бесстрашного червячка.",
            Self::ArmyHelmet => "Стальная каска десантника с ремешком.",
            Self::TopHat => "Высокий шёлковый цилиндр с алой лентой.",
            Self::SantaHat => "Новогодний красный колпак с белым помпоном!",
            Self::PumpkinHead => "Хэллоуинская резная тыква с огненным свечением!",
            Self::WitchHat => "Остроконечная шляпа ночного ковена с пряжкой.",
            Self::VikingHorns => "Кованый северный шлем с изогнутыми рогами.",
            Self::CowboyHat => "Кожаная шляпа стрелка Дикого Запада.",
            Self::NinjaBand => "Тёмная повязка с металлической пластиной.",
            Self::CyberVisor => "Футуристический шлем с неоновым гребнем.",
            Self::AngelHalo => "Парящее золотое кольцо света над головой.",
            Self::RoyalCrown => "Чистое золото и рубины властелина архипелага.",
        }
    }

    pub fn price(self) -> u32 {
        match self {
            Self::None | Self::ArmyHelmet => 0,
            Self::TopHat => 250,
            Self::CowboyHat => 300,
            Self::NinjaBand => 320,
            Self::SantaHat => 350,
            Self::WitchHat => 380,
            Self::PumpkinHead => 420,
            Self::VikingHorns => 460,
            Self::CyberVisor => 600,
            Self::AngelHalo => 750,
            Self::RoyalCrown => 1000,
        }
    }

    pub fn rarity(self) -> ItemRarity {
        match self {
            Self::None | Self::ArmyHelmet => ItemRarity::Common,
            Self::TopHat | Self::CowboyHat | Self::NinjaBand => ItemRarity::Rare,
            Self::SantaHat | Self::WitchHat | Self::PumpkinHead => ItemRarity::Festive,
            Self::VikingHorns | Self::CyberVisor => ItemRarity::Epic,
            Self::AngelHalo | Self::RoyalCrown => ItemRarity::Legendary,
        }
    }
}

/// Очки и маски
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum EyewearSkin {
    #[default]
    None,
    CoolShades,
    PiratePatch,
    Monocle,
    WelderGoggles,
    SkiGoggles,
    SpookyMask,
    NeonScouter,
}

impl EyewearSkin {
    pub const ALL: [EyewearSkin; 8] = [
        EyewearSkin::None,
        EyewearSkin::CoolShades,
        EyewearSkin::PiratePatch,
        EyewearSkin::Monocle,
        EyewearSkin::WelderGoggles,
        EyewearSkin::SkiGoggles,
        EyewearSkin::SpookyMask,
        EyewearSkin::NeonScouter,
    ];

    pub fn id_key(self) -> &'static str {
        match self {
            Self::None => "eye_none",
            Self::CoolShades => "eye_shades",
            Self::PiratePatch => "eye_pirate",
            Self::Monocle => "eye_monocle",
            Self::WelderGoggles => "eye_welder",
            Self::SkiGoggles => "eye_ski",
            Self::SpookyMask => "eye_spooky",
            Self::NeonScouter => "eye_scouter",
        }
    }

    pub fn name_ru(self) -> &'static str {
        match self {
            Self::None => "Без очков",
            Self::CoolShades => "Крутые очки",
            Self::PiratePatch => "Повязка Корсара",
            Self::Monocle => "Золотой монокль",
            Self::WelderGoggles => "Гогглы подрывника",
            Self::SkiGoggles => "Зимний визор",
            Self::SpookyMask => "Маска Фантома",
            Self::NeonScouter => "Кибер-Скаутер",
        }
    }

    pub fn desc_ru(self) -> &'static str {
        match self {
            Self::None => "Открытый выразительный взгляд.",
            Self::CoolShades => "Чёрные очки для эффектных взрывов без оглядки.",
            Self::PiratePatch => "Чёрная повязка морского волка островов.",
            Self::Monocle => "Аристократический прицельный монокль.",
            Self::WelderGoggles => "Латунные очки с янтарными линзами.",
            Self::SkiGoggles => "Зеркальные горнолыжные очки для снежных бурь.",
            Self::SpookyMask => "Светящаяся маска духа Хэллоуина.",
            Self::NeonScouter => "Голографический тактический визор.",
        }
    }

    pub fn price(self) -> u32 {
        match self {
            Self::None => 0,
            Self::PiratePatch => 180,
            Self::CoolShades => 220,
            Self::Monocle => 260,
            Self::WelderGoggles => 300,
            Self::SkiGoggles => 340,
            Self::SpookyMask => 420,
            Self::NeonScouter => 560,
        }
    }

    pub fn rarity(self) -> ItemRarity {
        match self {
            Self::None => ItemRarity::Common,
            Self::PiratePatch | Self::CoolShades | Self::Monocle => ItemRarity::Rare,
            Self::SkiGoggles | Self::SpookyMask => ItemRarity::Festive,
            Self::WelderGoggles | Self::NeonScouter => ItemRarity::Epic,
        }
    }
}

/// Одежда, шарфы, броня и плащи
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum OutfitSkin {
    #[default]
    Classic,
    RedBowtie,
    TacticalVest,
    WinterScarf,
    SkeletonSuit,
    HeroCape,
    RoyalMantle,
    CyberExo,
    GoldenArmor,
}

impl OutfitSkin {
    pub const ALL: [OutfitSkin; 9] = [
        OutfitSkin::Classic,
        OutfitSkin::RedBowtie,
        OutfitSkin::TacticalVest,
        OutfitSkin::WinterScarf,
        OutfitSkin::SkeletonSuit,
        OutfitSkin::HeroCape,
        OutfitSkin::RoyalMantle,
        OutfitSkin::CyberExo,
        OutfitSkin::GoldenArmor,
    ];

    pub fn id_key(self) -> &'static str {
        match self {
            Self::Classic => "out_classic",
            Self::RedBowtie => "out_bowtie",
            Self::TacticalVest => "out_vest",
            Self::WinterScarf => "out_scarf",
            Self::SkeletonSuit => "out_skeleton",
            Self::HeroCape => "out_cape",
            Self::RoyalMantle => "out_mantle",
            Self::CyberExo => "out_cyber",
            Self::GoldenArmor => "out_gold",
        }
    }

    pub fn name_ru(self) -> &'static str {
        match self {
            Self::Classic => "Классический",
            Self::RedBowtie => "Галстук-бабочка",
            Self::TacticalVest => "Бронежилет Спецназа",
            Self::WinterScarf => "Новогодний шарф",
            Self::SkeletonSuit => "Костюм Скелета",
            Self::HeroCape => "Плащ Супергероя",
            Self::RoyalMantle => "Мантия Монарха",
            Self::CyberExo => "Кибер-Экзокостюм",
            Self::GoldenArmor => "Золотые Доспехи",
        }
    }

    pub fn desc_ru(self) -> &'static str {
        match self {
            Self::Classic => "Естественный боевой окрас червячка.",
            Self::RedBowtie => "Элегантная алая бабочка на воротнике.",
            Self::TacticalVest => "Разгрузочный жилет с подсумками для гранат.",
            Self::WinterScarf => "Уютный полосатый красно-белый зимний шарф.",
            Self::SkeletonSuit => "Светящиеся костяные рёбра для ночных карт.",
            Self::HeroCape => "Развевающийся за спиной боевой плащ.",
            Self::RoyalMantle => "Пурпурно-золотая мантия короля арены.",
            Self::CyberExo => "Тёмные пластины со светящимися энергоканалами.",
            Self::GoldenArmor => "Сияющий наплечный и нагрудный доспех чемпиона.",
        }
    }

    pub fn price(self) -> u32 {
        match self {
            Self::Classic => 0,
            Self::RedBowtie => 150,
            Self::WinterScarf => 280,
            Self::TacticalVest => 350,
            Self::SkeletonSuit => 420,
            Self::HeroCape => 500,
            Self::RoyalMantle => 780,
            Self::CyberExo => 850,
            Self::GoldenArmor => 980,
        }
    }

    pub fn rarity(self) -> ItemRarity {
        match self {
            Self::Classic => ItemRarity::Common,
            Self::RedBowtie | Self::TacticalVest => ItemRarity::Rare,
            Self::WinterScarf | Self::SkeletonSuit => ItemRarity::Festive,
            Self::HeroCape | Self::CyberExo => ItemRarity::Epic,
            Self::RoyalMantle | Self::GoldenArmor => ItemRarity::Legendary,
        }
    }
}

/// Скины оружия (меняют PBR-материал и эмиссию 3D-пушек в руках червячка)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WeaponSkin {
    #[default]
    MilitaryOlive,
    CrimsonTiger,
    CandyCane,
    FrostCrystal,
    SpookyEcto,
    CyberNeon,
    MagmaCore,
    SolidGold,
}

impl WeaponSkin {
    pub const ALL: [WeaponSkin; 8] = [
        WeaponSkin::MilitaryOlive,
        WeaponSkin::CrimsonTiger,
        WeaponSkin::CandyCane,
        WeaponSkin::FrostCrystal,
        WeaponSkin::SpookyEcto,
        WeaponSkin::CyberNeon,
        WeaponSkin::MagmaCore,
        WeaponSkin::SolidGold,
    ];

    pub fn id_key(self) -> &'static str {
        match self {
            Self::MilitaryOlive => "wep_olive",
            Self::CrimsonTiger => "wep_tiger",
            Self::CandyCane => "wep_candy",
            Self::FrostCrystal => "wep_frost",
            Self::SpookyEcto => "wep_ecto",
            Self::CyberNeon => "wep_neon",
            Self::MagmaCore => "wep_magma",
            Self::SolidGold => "wep_gold",
        }
    }

    pub fn name_ru(self) -> &'static str {
        match self {
            Self::MilitaryOlive => "Армейский Хаки",
            Self::CrimsonTiger => "Багровый Тигр",
            Self::CandyCane => "Карамельный Новый Год",
            Self::FrostCrystal => "Ледяной Кристалл",
            Self::SpookyEcto => "Эктоплазма Хэллоуина",
            Self::CyberNeon => "Неоновый Импульс",
            Self::MagmaCore => "Сердце Вулкана",
            Self::SolidGold => "Золотой Магнат 24K",
        }
    }

    pub fn desc_ru(self) -> &'static str {
        match self {
            Self::MilitaryOlive => "Надёжное матовое армейское покрытие.",
            Self::CrimsonTiger => "Агрессивный красно-угольный штурмовой камуфляж.",
            Self::CandyCane => "Праздничный красно-белый глянец.",
            Self::FrostCrystal => "Полупрозрачный сияющий арктический лёд.",
            Self::SpookyEcto => "Фиолетово-зелёное мистическое свечение.",
            Self::CyberNeon => "Хромированный корпус с циановыми линиями.",
            Self::MagmaCore => "Раскалённый обсидиан с прожилками лавы.",
            Self::SolidGold => "Зеркальное чистое золото с высокой металличностью.",
        }
    }

    pub fn price(self) -> u32 {
        match self {
            Self::MilitaryOlive => 0,
            Self::CrimsonTiger => 280,
            Self::CandyCane => 380,
            Self::FrostCrystal => 420,
            Self::SpookyEcto => 450,
            Self::CyberNeon => 580,
            Self::MagmaCore => 750,
            Self::SolidGold => 1200,
        }
    }

    pub fn rarity(self) -> ItemRarity {
        match self {
            Self::MilitaryOlive => ItemRarity::Common,
            Self::CrimsonTiger => ItemRarity::Rare,
            Self::CandyCane | Self::SpookyEcto => ItemRarity::Festive,
            Self::FrostCrystal | Self::CyberNeon => ItemRarity::Epic,
            Self::MagmaCore | Self::SolidGold => ItemRarity::Legendary,
        }
    }

    /// Возвращает (основной RGB, акцентный RGB, emissive RGB, metallic, roughness)
    pub fn material_params(self) -> ([f32; 3], [f32; 3], [f32; 3], f32, f32) {
        match self {
            Self::MilitaryOlive => ([0.28, 0.34, 0.22], [0.18, 0.20, 0.16], [0.0, 0.0, 0.0], 0.45, 0.65),
            Self::CrimsonTiger => ([0.75, 0.14, 0.16], [0.14, 0.14, 0.16], [0.15, 0.02, 0.02], 0.55, 0.42),
            Self::CandyCane => ([0.92, 0.16, 0.22], [0.96, 0.96, 0.98], [0.12, 0.04, 0.06], 0.25, 0.22),
            Self::FrostCrystal => ([0.52, 0.86, 0.99], [0.85, 0.96, 1.00], [0.18, 0.55, 0.95], 0.35, 0.16),
            Self::SpookyEcto => ([0.26, 0.12, 0.38], [0.22, 0.96, 0.42], [0.16, 0.85, 0.30], 0.50, 0.35),
            Self::CyberNeon => ([0.12, 0.15, 0.22], [0.08, 0.95, 0.98], [0.08, 0.85, 1.10], 0.85, 0.20),
            Self::MagmaCore => ([0.16, 0.12, 0.12], [0.98, 0.38, 0.06], [1.35, 0.38, 0.04], 0.60, 0.48),
            Self::SolidGold => ([1.00, 0.82, 0.24], [0.92, 0.64, 0.12], [0.28, 0.20, 0.03], 0.96, 0.14),
        }
    }
}

/// Надгробия побеждённых червячков
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum GraveSkin {
    #[default]
    StoneCross,
    WoodRip,
    JackLantern,
    Snowman,
    SwordInStone,
    GoldenTrophy,
}

impl GraveSkin {
    pub const ALL: [GraveSkin; 6] = [
        GraveSkin::StoneCross,
        GraveSkin::WoodRip,
        GraveSkin::JackLantern,
        GraveSkin::Snowman,
        GraveSkin::SwordInStone,
        GraveSkin::GoldenTrophy,
    ];

    pub fn id_key(self) -> &'static str {
        match self {
            Self::StoneCross => "grave_stone",
            Self::WoodRip => "grave_wood",
            Self::JackLantern => "grave_pumpkin",
            Self::Snowman => "grave_snowman",
            Self::SwordInStone => "grave_sword",
            Self::GoldenTrophy => "grave_trophy",
        }
    }

    pub fn name_ru(self) -> &'static str {
        match self {
            Self::StoneCross => "Гранитный крест",
            Self::WoodRip => "Табличка R.I.P.",
            Self::JackLantern => "Фонарь Джека",
            Self::Snowman => "Снеговик",
            Self::SwordInStone => "Меч в камне",
            Self::GoldenTrophy => "Золотой Кубок",
        }
    }

    pub fn desc_ru(self) -> &'static str {
        match self {
            Self::StoneCross => "Классический каменный памятник павшему бойцу.",
            Self::WoodRip => "Сколоченная деревянная дощечка Дикого Запада.",
            Self::JackLantern => "Ухмыляющаяся светящаяся тыква на месте гибели.",
            Self::Snowman => "Праздничный снеговик с морковкой.",
            Self::SwordInStone => "Рыцарский клинок, вонзённый в валун.",
            Self::GoldenTrophy => "Даже уходя, чемпион оставляет золотой кубок!",
        }
    }

    pub fn price(self) -> u32 {
        match self {
            Self::StoneCross => 0,
            Self::WoodRip => 150,
            Self::JackLantern => 350,
            Self::Snowman => 350,
            Self::SwordInStone => 600,
            Self::GoldenTrophy => 900,
        }
    }

    pub fn rarity(self) -> ItemRarity {
        match self {
            Self::StoneCross => ItemRarity::Common,
            Self::WoodRip => ItemRarity::Rare,
            Self::JackLantern | Self::Snowman => ItemRarity::Festive,
            Self::SwordInStone => ItemRarity::Epic,
            Self::GoldenTrophy => ItemRarity::Legendary,
        }
    }
}

/// Полный косметический набор игрока, передаваемый на сервер и видимый всем 10 игрокам в 3D
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CosmeticLoadout {
    pub hat: HatSkin,
    pub eyewear: EyewearSkin,
    pub outfit: OutfitSkin,
    pub weapon_skin: WeaponSkin,
    pub grave: GraveSkin,
}
