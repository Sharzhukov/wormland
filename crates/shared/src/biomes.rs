use serde::{Deserialize, Serialize};

/// Тип опасной субстанции под островами и мостами (поднимается со временем по настройкам матча)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum HazardLiquid {
    #[default]
    Water,
    Lava,
    DeepSnow,
    Quicksand,
    ToxicSlime,
    PlasmaSea,
}

impl HazardLiquid {
    pub const ALL: [HazardLiquid; 6] = [
        HazardLiquid::Water,
        HazardLiquid::Lava,
        HazardLiquid::DeepSnow,
        HazardLiquid::Quicksand,
        HazardLiquid::ToxicSlime,
        HazardLiquid::PlasmaSea,
    ];

    pub fn name_ru(self) -> &'static str {
        match self {
            Self::Water => "Морская вода",
            Self::Lava => "Вулканическая лава",
            Self::DeepSnow => "Ледяной снег / шуга",
            Self::Quicksand => "Зыбучие пески",
            Self::ToxicSlime => "Кислотная эктоплазма",
            Self::PlasmaSea => "Неоновая плазма",
        }
    }

    pub fn death_verb_ru(self) -> &'static str {
        match self {
            Self::Water => "ушел на дно океана!",
            Self::Lava => "сгорел в кипящей лаве!",
            Self::DeepSnow => "замерз в ледяной пучине!",
            Self::Quicksand => "увяз в зыбучих песках!",
            Self::ToxicSlime => "растворился в эктоплазме!",
            Self::PlasmaSea => "испарился в плазменном море!",
        }
    }

    /// (Базовый RGB, гребень волны RGB, emissive RGB, прозрачность alpha)
    pub fn visual_style(self) -> ([f32; 3], [f32; 3], [f32; 3], f32) {
        match self {
            Self::Water => (
                [0.06, 0.44, 0.78],
                [0.42, 0.84, 0.98],
                [0.02, 0.14, 0.28],
                0.84,
            ),
            Self::Lava => (
                [0.85, 0.20, 0.03],
                [1.00, 0.72, 0.12],
                [2.10, 0.52, 0.05],
                0.97,
            ),
            Self::DeepSnow => (
                [0.78, 0.90, 0.99],
                [0.95, 0.99, 1.00],
                [0.18, 0.34, 0.52],
                0.95,
            ),
            Self::Quicksand => (
                [0.82, 0.66, 0.36],
                [0.94, 0.80, 0.50],
                [0.12, 0.08, 0.02],
                0.98,
            ),
            Self::ToxicSlime => (
                [0.14, 0.76, 0.24],
                [0.52, 1.00, 0.34],
                [0.36, 1.45, 0.22],
                0.90,
            ),
            Self::PlasmaSea => (
                [0.18, 0.06, 0.42],
                [0.10, 0.94, 1.00],
                [0.24, 0.95, 1.65],
                0.88,
            ),
        }
    }
}

/// Выбор жидкости в настройках лобби (Автоматически по биому или принудительный выбор)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum LiquidSetting {
    #[default]
    ByBiome,
    Custom(HazardLiquid),
}

impl LiquidSetting {
    pub const OPTIONS: [LiquidSetting; 7] = [
        LiquidSetting::ByBiome,
        LiquidSetting::Custom(HazardLiquid::Water),
        LiquidSetting::Custom(HazardLiquid::Lava),
        LiquidSetting::Custom(HazardLiquid::DeepSnow),
        LiquidSetting::Custom(HazardLiquid::Quicksand),
        LiquidSetting::Custom(HazardLiquid::ToxicSlime),
        LiquidSetting::Custom(HazardLiquid::PlasmaSea),
    ];

    pub fn name_ru(self) -> &'static str {
        match self {
            Self::ByBiome => "По теме карты (Авто)",
            Self::Custom(h) => h.name_ru(),
        }
    }

    pub fn resolve(self, biome: BiomeKind) -> HazardLiquid {
        match self {
            Self::ByBiome => biome.default_liquid(),
            Self::Custom(h) => h,
        }
    }

    pub fn from_slug(s: &str) -> Option<Self> {
        match s.trim().to_lowercase().as_str() {
            "auto" | "biome" => Some(Self::ByBiome),
            "water" | "вода" => Some(Self::Custom(HazardLiquid::Water)),
            "lava" | "лава" => Some(Self::Custom(HazardLiquid::Lava)),
            "snow" | "снег" => Some(Self::Custom(HazardLiquid::DeepSnow)),
            "sand" | "песок" => Some(Self::Custom(HazardLiquid::Quicksand)),
            "acid" | "slime" | "кислота" => Some(Self::Custom(HazardLiquid::ToxicSlime)),
            "plasma" | "плазма" => Some(Self::Custom(HazardLiquid::PlasmaSea)),
            _ => None,
        }
    }
}

/// Погодные 3D-эффекты для каждого биома
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WeatherKind {
    SeaBreeze,
    Snowfall,
    SpookySpores,
    VolcanicAsh,
    Sandstorm,
    Blizzard,
    NeonRain,
}

impl WeatherKind {
    pub fn name_ru(self) -> &'static str {
        match self {
            Self::SeaBreeze => "Морской бриз и солнечные блики",
            Self::Snowfall => "Новогодний пушистый снегопад",
            Self::SpookySpores => "Призрачные огни и туман Хэллоуина",
            Self::VolcanicAsh => "Пепел и восходящие искры магмы",
            Self::Sandstorm => "Пустынный хамсин и песчаная позёмка",
            Self::Blizzard => "Полярная ледяная метель",
            Self::NeonRain => "Цифровой неоновый дождь",
        }
    }
}

/// 7 тематических биомов карт
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BiomeKind {
    #[default]
    Tropical,
    NewYear,
    Halloween,
    Volcano,
    Desert,
    Arctic,
    CyberNeon,
}

impl BiomeKind {
    pub const ALL: [BiomeKind; 7] = [
        BiomeKind::Tropical,
        BiomeKind::NewYear,
        BiomeKind::Halloween,
        BiomeKind::Volcano,
        BiomeKind::Desert,
        BiomeKind::Arctic,
        BiomeKind::CyberNeon,
    ];

    pub fn name_ru(self) -> &'static str {
        match self {
            Self::Tropical => "Тропический Архипелаг",
            Self::NewYear => "Новогодняя Сказка",
            Self::Halloween => "Хэллоуин: Острова Теней",
            Self::Volcano => "Жерло Вулкана",
            Self::Desert => "Древний Мираж",
            Self::Arctic => "Арктический Ледник",
            Self::CyberNeon => "Кибер-Неон Арена",
        }
    }

    pub fn subtitle_ru(self) -> &'static str {
        match self {
            Self::Tropical => "Пальмы, лазурный океан, канатные мосты и солнечное небо",
            Self::NewYear => "Наряженные ёлки, подарки, леденцы, северное сияние и снегопад",
            Self::Halloween => "Светящиеся тыквы, склепы, кровавая луна, туман и эктоплазма",
            Self::Volcano => "Обсидиановые утёсы, железные мосты, пепел и кипящая лава",
            Self::Desert => "Песчаные бастионы, обелиски, кактусы и зыбучие пески",
            Self::Arctic => "Хрустальные айсберги, ледяные переправы и полярная вьюга",
            Self::CyberNeon => "Голографические острова, лазерные мосты и плазменное море",
        }
    }

    pub fn default_liquid(self) -> HazardLiquid {
        match self {
            Self::Tropical => HazardLiquid::Water,
            Self::NewYear => HazardLiquid::DeepSnow,
            Self::Halloween => HazardLiquid::ToxicSlime,
            Self::Volcano => HazardLiquid::Lava,
            Self::Desert => HazardLiquid::Quicksand,
            Self::Arctic => HazardLiquid::DeepSnow,
            Self::CyberNeon => HazardLiquid::PlasmaSea,
        }
    }

    pub fn weather(self) -> WeatherKind {
        match self {
            Self::Tropical => WeatherKind::SeaBreeze,
            Self::NewYear => WeatherKind::Snowfall,
            Self::Halloween => WeatherKind::SpookySpores,
            Self::Volcano => WeatherKind::VolcanicAsh,
            Self::Desert => WeatherKind::Sandstorm,
            Self::Arctic => WeatherKind::Blizzard,
            Self::CyberNeon => WeatherKind::NeonRain,
        }
    }

    pub fn from_slug(s: &str) -> Option<Self> {
        match s.trim().to_lowercase().as_str() {
            "tropical" | "тропики" | "1" => Some(Self::Tropical),
            "newyear" | "ny" | "christmas" | "новыйгод" | "2" => Some(Self::NewYear),
            "halloween" | "spooky" | "хэллоуин" | "3" => Some(Self::Halloween),
            "volcano" | "lava" | "вулкан" | "4" => Some(Self::Volcano),
            "desert" | "sand" | "пустыня" | "5" => Some(Self::Desert),
            "arctic" | "ice" | "арктика" | "6" => Some(Self::Arctic),
            "cyber" | "neon" | "кибер" | "7" => Some(Self::CyberNeon),
            _ => None,
        }
    }

    /// Атмосфера и освещение: (sky_rgb, fog_rgb, fog_start, fog_end, sun_rgb, sun_lux, ambient_rgb, ambient_brightness)
    pub fn atmosphere(self) -> ([f32; 3], [f32; 3], f32, f32, [f32; 3], f32, [f32; 3], f32) {
        match self {
            Self::Tropical => (
                [0.36, 0.72, 0.98],
                [0.54, 0.82, 0.98],
                95.0,
                250.0,
                [1.00, 0.96, 0.86],
                13500.0,
                [0.68, 0.84, 1.00],
                420.0,
            ),
            Self::NewYear => (
                [0.07, 0.14, 0.30],
                [0.14, 0.24, 0.44],
                80.0,
                220.0,
                [0.82, 0.90, 1.00],
                8200.0,
                [0.48, 0.68, 0.98],
                460.0,
            ),
            Self::Halloween => (
                [0.11, 0.05, 0.18],
                [0.18, 0.08, 0.26],
                68.0,
                195.0,
                [1.00, 0.62, 0.34],
                6800.0,
                [0.52, 0.32, 0.68],
                360.0,
            ),
            Self::Volcano => (
                [0.18, 0.06, 0.05],
                [0.28, 0.10, 0.06],
                72.0,
                205.0,
                [1.00, 0.56, 0.28],
                9200.0,
                [0.72, 0.32, 0.20],
                380.0,
            ),
            Self::Desert => (
                [0.94, 0.74, 0.46],
                [0.92, 0.76, 0.52],
                85.0,
                225.0,
                [1.00, 0.90, 0.70],
                14800.0,
                [0.92, 0.78, 0.58],
                440.0,
            ),
            Self::Arctic => (
                [0.66, 0.84, 0.98],
                [0.76, 0.90, 1.00],
                80.0,
                215.0,
                [0.92, 0.97, 1.00],
                11800.0,
                [0.78, 0.90, 1.00],
                500.0,
            ),
            Self::CyberNeon => (
                [0.04, 0.04, 0.12],
                [0.08, 0.05, 0.20],
                80.0,
                220.0,
                [0.45, 0.88, 1.00],
                7600.0,
                [0.36, 0.28, 0.72],
                420.0,
            ),
        }
    }

    /// Цвет воксельного материала `mat_id` с учётом биома
    pub fn voxel_color(self, mat: u8) -> [f32; 3] {
        match mat {
            // 1 = Коренная порода
            1 => [0.20, 0.22, 0.25],
            // 2 = Верхний покров острова (трава / снег / проклятый дёрн / обсидиан / песок / лёд / неон)
            2 => match self {
                Self::Tropical => [0.24, 0.76, 0.30],
                Self::NewYear => [0.93, 0.97, 1.00],
                Self::Halloween => [0.30, 0.18, 0.40],
                Self::Volcano => [0.22, 0.16, 0.16],
                Self::Desert => [0.92, 0.78, 0.46],
                Self::Arctic => [0.80, 0.93, 1.00],
                Self::CyberNeon => [0.12, 0.16, 0.28],
            },
            // 3 = Подпочва / береговой слой
            3 => match self {
                Self::Tropical => [0.86, 0.76, 0.50], // золотой пляжный песок и грунт
                Self::NewYear => [0.58, 0.68, 0.82],
                Self::Halloween => [0.24, 0.18, 0.22],
                Self::Volcano => [0.34, 0.18, 0.14],
                Self::Desert => [0.78, 0.58, 0.32],
                Self::Arctic => [0.50, 0.74, 0.92],
                Self::CyberNeon => [0.08, 0.58, 0.78],
            },
            // 4 = Скальное основание острова
            4 => match self {
                Self::Tropical => [0.52, 0.54, 0.56],
                Self::NewYear => [0.42, 0.48, 0.58],
                Self::Halloween => [0.22, 0.20, 0.26],
                Self::Volcano => [0.16, 0.14, 0.15],
                Self::Desert => [0.68, 0.48, 0.30],
                Self::Arctic => [0.38, 0.58, 0.78],
                Self::CyberNeon => [0.10, 0.10, 0.16],
            },
            // 5 = Полотно моста
            5 => match self {
                Self::Tropical => [0.64, 0.44, 0.24],
                Self::NewYear => [0.72, 0.88, 0.99],
                Self::Halloween => [0.28, 0.24, 0.32],
                Self::Volcano => [0.30, 0.26, 0.26],
                Self::Desert => [0.84, 0.68, 0.42],
                Self::Arctic => [0.66, 0.86, 0.98],
                Self::CyberNeon => [0.08, 0.88, 0.96],
            },
            // 6 = Перила и арки моста
            6 => match self {
                Self::Tropical => [0.48, 0.32, 0.16],
                Self::NewYear => [0.88, 0.18, 0.24], // праздничные красно-золотые перила!
                Self::Halloween => [0.44, 0.38, 0.48],
                Self::Volcano => [0.88, 0.36, 0.08],
                Self::Desert => [0.66, 0.48, 0.26],
                Self::Arctic => [0.86, 0.95, 1.00],
                Self::CyberNeon => [0.94, 0.18, 0.82],
            },
            // 7 = Стволы / колонны / карамель / кость
            7 => match self {
                Self::Tropical => [0.56, 0.38, 0.20],
                Self::NewYear => [0.92, 0.22, 0.26],
                Self::Halloween => [0.26, 0.20, 0.18],
                Self::Volcano => [0.24, 0.20, 0.20],
                Self::Desert => [0.24, 0.62, 0.28], // кактусы!
                Self::Arctic => [0.62, 0.88, 1.00],
                Self::CyberNeon => [0.20, 0.24, 0.36],
            },
            // 8 = Листва / хвоя ёлок / тыквы / кристаллы
            8 => match self {
                Self::Tropical => [0.16, 0.68, 0.24],
                Self::NewYear => [0.12, 0.54, 0.26], // пушистая новогодняя ель
                Self::Halloween => [0.96, 0.46, 0.08], // оранжевые тыквы!
                Self::Volcano => [0.96, 0.32, 0.06], // раскалённые жилы
                Self::Desert => [0.94, 0.82, 0.42],
                Self::Arctic => [0.46, 0.86, 1.00],
                Self::CyberNeon => [0.95, 0.16, 0.78],
            },
            // 9 = Светящийся/праздничный акцент (шары на ёлке, глаза тыквы, золото, неон)
            9 => match self {
                Self::Tropical => [0.98, 0.84, 0.24],
                Self::NewYear => [1.00, 0.84, 0.18],
                Self::Halloween => [0.98, 0.92, 0.22],
                Self::Volcano => [1.00, 0.64, 0.12],
                Self::Desert => [0.98, 0.82, 0.20],
                Self::Arctic => [0.88, 0.98, 1.00],
                Self::CyberNeon => [0.14, 0.98, 0.96],
            },
            // 10 = Построенная игроком стальная балка (Girder)
            10 => [0.36, 0.52, 0.68],
            // 11 = Обожжённая порода кратера от взрывов!
            11 => match self {
                Self::Arctic | Self::NewYear => [0.34, 0.40, 0.48],
                Self::Volcano => [0.12, 0.09, 0.09],
                _ => [0.20, 0.18, 0.17],
            },
            _ => [0.7, 0.7, 0.7],
        }
    }
}
