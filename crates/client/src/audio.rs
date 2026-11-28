use bevy::prelude::*;
use rodio::{OutputStream, Sink, Source};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Default, Clone)]
pub struct AudioSynthState {
    pub enabled: bool,
    pub master_vol: f32,
    pub jetpack_active: bool,
    pub lava_ambient: f32,

    // Импульсные огибающие звуковых эффектов (0.0 ..= 1.0+)
    pub ui_click: f32,
    pub coin_chime: f32,
    pub turn_horn: f32,
    pub rocket_whoosh: f32,
    pub shotgun_blast: f32,
    pub sniper_crack: f32,
    pub bat_crack: f32,
    pub explosion_boom: f32,
    pub holy_choir: f32,
    pub liquid_splash: f32,
    pub rising_siren: f32,
}

#[derive(Resource)]
pub struct GameAudio {
    pub state: Arc<Mutex<AudioSynthState>>,
}

impl GameAudio {
    pub fn start() -> Self {
        let state = Arc::new(Mutex::new(AudioSynthState {
            enabled: true,
            master_vol: 0.72,
            ..Default::default()
        }));
        let thread_state = state.clone();

        std::thread::Builder::new()
            .name("worms3d-dsp-audio".to_string())
            .spawn(move || {
                if let Ok((_stream, handle)) = OutputStream::try_default() {
                    if let Ok(sink) = Sink::try_new(&handle) {
                        sink.append(WormsDspSource::new(thread_state));
                        sink.sleep_until_end();
                    }
                }
            })
            .ok();

        Self { state }
    }

    pub fn trigger<F: FnOnce(&mut AudioSynthState)>(&self, f: F) {
        if let Ok(mut guard) = self.state.lock() {
            f(&mut guard);
        }
    }
}

struct WormsDspSource {
    state: Arc<Mutex<AudioSynthState>>,
    cached: AudioSynthState,
    sample_idx: u64,
    rng_state: u32,
    lp_boom: f32,
    lp_wind: f32,
}

impl WormsDspSource {
    fn new(state: Arc<Mutex<AudioSynthState>>) -> Self {
        Self {
            state,
            cached: AudioSynthState::default(),
            sample_idx: 0,
            rng_state: 0x1234_5678,
            lp_boom: 0.0,
            lp_wind: 0.0,
        }
    }

    #[inline]
    fn white_noise(&mut self) -> f32 {
        let mut x = self.rng_state;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng_state = x;
        ((x & 0xFFFF) as f32 / 32767.5) - 1.0
    }
}

impl Iterator for WormsDspSource {
    type Item = f32;

    fn next(&mut self) -> Option<Self::Item> {
        let sr = 44_100.0f32;
        let dt = 1.0 / sr;

        // Синхронизируемся с потоком игры раз в 128 отсчётов (~2.9 мс)
        if self.sample_idx % 128 == 0 {
            if let Ok(mut g) = self.state.lock() {
                // Подхватываем новые пики импульсов
                self.cached.enabled = g.enabled;
                self.cached.master_vol = g.master_vol;
                self.cached.jetpack_active = g.jetpack_active;
                self.cached.lava_ambient = g.lava_ambient;

                macro_rules! latch {
                    ($field:ident) => {
                        if g.$field > self.cached.$field {
                            self.cached.$field = g.$field;
                        }
                        g.$field = 0.0;
                    };
                }
                latch!(ui_click);
                latch!(coin_chime);
                latch!(turn_horn);
                latch!(rocket_whoosh);
                latch!(shotgun_blast);
                latch!(sniper_crack);
                latch!(bat_crack);
                latch!(explosion_boom);
                latch!(holy_choir);
                latch!(liquid_splash);
                latch!(rising_siren);
            }
        }

        self.sample_idx = self.sample_idx.wrapping_add(1);
        if !self.cached.enabled || self.cached.master_vol <= 0.001 {
            return Some(0.0);
        }

        let t = (self.sample_idx as f32) * dt;
        let noise = self.white_noise();
        let mut out = 0.0f32;

        // 1. Щелчок UI
        if self.cached.ui_click > 0.001 {
            out += (t * 980.0 * std::f32::consts::TAU).sin() * self.cached.ui_click * 0.25;
            self.cached.ui_click *= 0.9965;
        }

        // 2. Перезвон монет W-Coins!
        if self.cached.coin_chime > 0.001 {
            let freq = if self.cached.coin_chime > 0.55 { 1046.5 } else { 1567.98 };
            out += (t * freq * std::f32::consts::TAU).sin() * self.cached.coin_chime * 0.28;
            self.cached.coin_chime *= 0.99972;
        }

        // 3. Горн начала хода
        if self.cached.turn_horn > 0.001 {
            let f = if self.cached.turn_horn > 0.5 { 440.0 } else { 587.33 };
            out += ((t * f * std::f32::consts::TAU).sin() * 0.7
                + (t * f * 2.0 * std::f32::consts::TAU).sin() * 0.3)
                * self.cached.turn_horn
                * 0.22;
            self.cached.turn_horn *= 0.99978;
        }

        // 4. Пуск ракеты / бросок
        if self.cached.rocket_whoosh > 0.001 {
            self.lp_wind += (noise - self.lp_wind) * 0.08;
            let sweep = 220.0 + self.cached.rocket_whoosh * 320.0;
            out += (self.lp_wind * 0.7 + (t * sweep * std::f32::consts::TAU).sin() * 0.3)
                * self.cached.rocket_whoosh
                * 0.34;
            self.cached.rocket_whoosh *= 0.99965;
        }

        // 5. Выстрел двустволки / снайперки / биты
        if self.cached.shotgun_blast > 0.001 {
            out += (noise * 0.8 + (t * 110.0 * std::f32::consts::TAU).sin() * 0.4)
                * self.cached.shotgun_blast
                * 0.55;
            self.cached.shotgun_blast *= 0.99935;
        }
        if self.cached.sniper_crack > 0.001 {
            let whip = 600.0 + self.cached.sniper_crack * 1600.0;
            out += (noise * 0.65 + (t * whip * std::f32::consts::TAU).sin() * 0.5)
                * self.cached.sniper_crack
                * 0.52;
            self.cached.sniper_crack *= 0.99930;
        }
        if self.cached.bat_crack > 0.001 {
            out += ((t * 820.0 * std::f32::consts::TAU).sin() + noise * 0.5)
                * self.cached.bat_crack
                * 0.52;
            self.cached.bat_crack *= 0.99910;
        }

        // 6. Мощный 3D-взрыв с саб-басом
        if self.cached.explosion_boom > 0.001 {
            self.lp_boom += (noise - self.lp_boom) * 0.032;
            let sub = (t * (42.0 + self.cached.explosion_boom * 36.0) * std::f32::consts::TAU).sin();
            out += (self.lp_boom * 1.35 + sub * 0.65) * self.cached.explosion_boom.min(1.4) * 0.62;
            self.cached.explosion_boom *= 0.99984;
        }

        // 7. Хор «АЛЛИЛУЙЯ!» Святой Гранаты!
        if self.cached.holy_choir > 0.001 {
            let c1 = (t * 523.25 * std::f32::consts::TAU).sin();
            let c2 = (t * 659.25 * std::f32::consts::TAU).sin();
            let c3 = (t * 783.99 * std::f32::consts::TAU).sin();
            let c4 = (t * 1046.50 * std::f32::consts::TAU).sin();
            out += (c1 + c2 + c3 + c4 * 0.7) * 0.14 * self.cached.holy_choir;
            self.cached.holy_choir *= 0.99988;
        }

        // 8. Всплеск воды / шипение лавы
        if self.cached.liquid_splash > 0.001 {
            let bp = (t * (280.0 + self.cached.liquid_splash * 420.0) * std::f32::consts::TAU).sin();
            out += (noise * 0.55 + bp * 0.35) * self.cached.liquid_splash * 0.42;
            self.cached.liquid_splash *= 0.99968;
        }

        // 9. Предупредительный сигнал подъёма уровня жидкости
        if self.cached.rising_siren > 0.001 {
            let mod_f = 340.0 + (t * 5.0 * std::f32::consts::TAU).sin() * 90.0;
            out += (t * mod_f * std::f32::consts::TAU).sin() * self.cached.rising_siren * 0.22;
            self.cached.rising_siren *= 0.99980;
        }

        // 10. Реактивная струя джетпака
        if self.cached.jetpack_active {
            self.lp_wind += (noise - self.lp_wind) * 0.12;
            out += self.lp_wind * 0.16;
        }

        Some((out * self.cached.master_vol).clamp(-0.92, 0.92))
    }
}

impl Source for WormsDspSource {
    fn current_frame_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> u16 {
        1
    }
    fn sample_rate(&self) -> u32 {
        44_100
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}
