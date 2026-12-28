//! Contas de áudio compartilhadas pela captura e pela interface: conversão
//! entre ganho e decibéis, nível das amostras e comportamento dos medidores.
//!
//! Ganho (dB) é o que o usuário ajusta. Nível (dBFS) é o que foi medido.

use std::time::Duration;

/// Menor nível representado. Evita infinitos no protocolo e nas contas.
pub const FLOOR_DB: f32 = -100.0;
/// Extremos do controle de ganho. No mínimo, o canal fica em silêncio.
pub const GAIN_MIN_DB: f32 = -60.0;
pub const GAIN_MAX_DB: f32 = 12.0;
/// Maior ganho linear aceito, equivalente a `GAIN_MAX_DB`.
pub const GAIN_MAX: f64 = 4.0;

/// Onde a cor do medidor muda, em dBFS.
pub const YELLOW_DB: f32 = -18.0;
pub const ORANGE_DB: f32 = -9.0;
pub const RED_DB: f32 = -3.0;

/// Ganho linear correspondente a uma posição do controle.
pub fn gain_from_db(db: f32) -> f64 {
    if !db.is_finite() || db <= GAIN_MIN_DB {
        return 0.0;
    }
    10f64.powf(db as f64 / 20.0).min(GAIN_MAX)
}

/// Ganho em dB; silêncio fica no mínimo do controle.
pub fn gain_to_db(linear: f64) -> f32 {
    if !linear.is_finite() || linear <= 0.0 {
        return GAIN_MIN_DB;
    }
    ((20.0 * linear.log10()) as f32).clamp(GAIN_MIN_DB, GAIN_MAX_DB)
}

/// Nível digital de uma amplitude normalizada.
pub fn dbfs(amplitude: f32) -> f32 {
    if !amplitude.is_finite() || amplitude <= 0.0 {
        return FLOOR_DB;
    }
    (20.0 * amplitude.log10()).max(FLOOR_DB)
}

/// Pico e soma dos quadrados de um bloco de amostras.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Block {
    pub peak: f32,
    pub squares: f64,
    pub count: u32,
}

impl Block {
    /// Valores não finitos vêm de defeitos na origem e não contam como som.
    pub fn add(&mut self, sample: f32) {
        self.count += 1;
        if sample.is_finite() {
            self.peak = self.peak.max(sample.abs());
            self.squares += sample as f64 * sample as f64;
        }
    }

    pub fn rms(&self) -> f32 {
        if self.count == 0 { 0.0 } else { (self.squares / self.count as f64).sqrt() as f32 }
    }

    /// A amostra chegou ao limite digital.
    pub fn clipped(&self) -> bool {
        self.peak >= 1.0
    }
}

/// Mudança gradual de ganho dentro de um bloco, para não estalar.
pub fn ramp(from: f32, to: f32, index: usize, frames: usize) -> f32 {
    if frames == 0 || index >= frames { to } else { from + (to - from) * (index + 1) as f32 / frames as f32 }
}

const ATTACK: f32 = 0.020;
const RELEASE: f32 = 0.300;
const HOLD: f32 = 1.0;
const CLIP: f32 = 1.5;

/// Movimento de um medidor na tela. Depende do tempo decorrido, não da
/// quantidade de quadros desenhados, e nunca altera o som.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ballistics {
    pub peak: f32,
    pub rms: f32,
    /// Pico retido e há quanto tempo, em segundos.
    pub held: f32,
    held_for: f32,
    clip_left: f32,
}

impl Default for Ballistics {
    fn default() -> Self {
        Self { peak: FLOOR_DB, rms: FLOOR_DB, held: FLOOR_DB, held_for: 0.0, clip_left: 0.0 }
    }
}

impl Ballistics {
    pub fn update(&mut self, peak: f32, rms: f32, clipped: bool, elapsed: Duration) {
        let dt = elapsed.as_secs_f32();
        let clean = |v: f32| if v.is_finite() { v.max(FLOOR_DB) } else { FLOOR_DB };
        let (peak, rms) = (clean(peak), clean(rms));
        let follow = |now: f32, to: f32| {
            let time = if to > now { ATTACK } else { RELEASE };
            now + (to - now) * (1.0 - (-dt / time).exp())
        };
        self.peak = follow(self.peak, peak);
        self.rms = follow(self.rms, rms);
        self.held_for += dt;
        if peak >= self.held || self.held_for > HOLD {
            (self.held, self.held_for) = (peak.max(self.peak), 0.0);
        }
        self.clip_left = if clipped { CLIP } else { (self.clip_left - dt).max(0.0) };
    }

    pub fn clipping(&self) -> bool {
        self.clip_left > 0.0
    }

    /// Ainda há movimento para desenhar.
    pub fn moving(&self) -> bool {
        self.clipping() || self.held > GAIN_MIN_DB || self.peak > GAIN_MIN_DB
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn gain_and_decibels_convert_both_ways() {
        assert_eq!(gain_from_db(0.0), 1.0);
        assert!((gain_from_db(-6.0206) - 0.5).abs() < 1e-4);
        assert!((gain_to_db(2.0) - 6.0206).abs() < 1e-3);
        for db in [-48.0, -12.5, 0.0, 6.0, 11.9] {
            assert!((gain_to_db(gain_from_db(db)) - db).abs() < 1e-3, "{db}");
        }
        assert_eq!((gain_from_db(-60.0), gain_from_db(f32::NAN)), (0.0, 0.0), "silêncio");
        assert_eq!(gain_to_db(0.0), GAIN_MIN_DB);
        assert_eq!(gain_to_db(f64::INFINITY), GAIN_MIN_DB);
        assert!(gain_from_db(40.0) <= GAIN_MAX);
        assert_eq!(gain_to_db(GAIN_MAX), GAIN_MAX_DB, "o máximo salvo cabe no controle");
    }

    #[test]
    fn samples_become_dbfs() {
        let mut b = Block::default();
        for i in 0..48_000 {
            b.add(0.5 * (i as f32 * std::f32::consts::TAU * 440.0 / 48_000.0).sin());
        }
        assert!((dbfs(b.peak) + 6.02).abs() < 0.02, "{}", dbfs(b.peak));
        assert!((dbfs(b.rms()) + 9.03).abs() < 0.02, "senoide: 3 dB abaixo do pico");
        assert!(!b.clipped());
        assert_eq!(dbfs(Block::default().rms()), FLOOR_DB, "bloco vazio");
        assert_eq!((dbfs(0.0), dbfs(f32::NAN), dbfs(1.0)), (FLOOR_DB, FLOOR_DB, 0.0));
    }

    #[test]
    fn broken_samples_are_ignored_and_clipping_is_seen() {
        let mut b = Block::default();
        [f32::NAN, f32::INFINITY, 0.25, -0.25].into_iter().for_each(|s| b.add(s));
        assert_eq!((b.peak, b.count), (0.25, 4));
        assert!(b.rms().is_finite() && !b.clipped());
        b.add(-1.3);
        assert!(b.clipped());
    }

    #[test]
    fn gain_changes_are_gradual() {
        let v: Vec<f32> = (0..4).map(|i| ramp(1.0, 0.0, i, 4)).collect();
        assert_eq!(v, [0.75, 0.5, 0.25, 0.0]);
        assert_eq!(ramp(0.2, 0.8, 9, 4), 0.8);
    }

    #[test]
    fn meter_rises_fast_and_falls_slowly() {
        let mut m = Ballistics::default();
        m.update(-6.0, -9.0, false, ms(100));
        assert!(m.peak > -7.0, "{}", m.peak);
        m.update(FLOOR_DB, FLOOR_DB, false, ms(100));
        assert!(m.peak < -20.0 && m.peak > -50.0, "{}", m.peak);
        assert!(m.held > -7.0, "o pico fica retido");
        for _ in 0..30 {
            m.update(FLOOR_DB, FLOOR_DB, false, ms(100));
        }
        assert!(!m.moving(), "{m:?}");
    }

    #[test]
    fn decay_does_not_depend_on_the_frame_rate() {
        let run = |step: u64| {
            let mut m = Ballistics::default();
            m.update(0.0, 0.0, false, ms(500));
            for _ in 0..(300 / step) {
                m.update(FLOOR_DB, FLOOR_DB, false, ms(step));
            }
            m.peak
        };
        assert!((run(5) - run(50)).abs() < 0.1);
    }

    #[test]
    fn clipping_stays_visible_for_a_moment() {
        let mut m = Ballistics::default();
        m.update(0.0, -3.0, true, ms(16));
        m.update(-20.0, -23.0, false, ms(1000));
        assert!(m.clipping());
        m.update(-20.0, -23.0, false, ms(600));
        assert!(!m.clipping());
        m.update(f32::NAN, f32::NEG_INFINITY, false, ms(16));
        assert!(m.peak.is_finite() && m.rms.is_finite() && m.held.is_finite());
    }
}
