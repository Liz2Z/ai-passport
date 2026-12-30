//! Fusion AHRS relative air mouse with gravity projection, continuous gyro
//! bias tracking, adaptive response curve, and click-jitter suppression.
use fusion_ahrs::{Ahrs, AhrsSettings, Bias, BiasSettings, Convention, Quaternion, Vector};
use passport_core::Sample;

const NOMINAL_SAMPLE_RATE_HZ: f32 = 50.0;
const MIN_DT_S: f32 = 0.002;
const MAX_DT_S: f32 = 0.100;

/// Quick initial stillness seed (~0.8 s at 50 Hz) before entering Tracking.
/// Afterwards `fusion_ahrs::Bias` continues refining temperature drift whenever
/// the device stays stationary for `BIAS_STATIONARY_PERIOD_S`.
const SEED_SAMPLES: u16 = 40;
const SEED_MAX_GYRO_DPS: f32 = 6.0;
const SEED_ACCEL_SPREAD_G: f32 = 0.06;
const SEED_GYRO_SPREAD_DPS: f32 = 1.8;

const BIAS_STATIONARY_THRESHOLD_DPS: f32 = 2.5;
const BIAS_STATIONARY_PERIOD_S: f32 = 3.0;
const BIAS_CUTOFF_HZ: f32 = 0.05;

/// QMI8658A is configured for +/-512 deg/s in `passport_bsp::motion`.
const GYRO_RANGE_DPS: f32 = 512.0;

/// Forward pointing axis in sensor frame when held screen-up like a remote.
/// Verified on hardware: back-mounted right-handed QMI8658A with `+X` toward
/// the top edge (forward), `+Y` toward the right edge, and `+Z` into the back
/// of the device (`up ~= -Z`, `up x forward = -Y` for pitch-down).
const FORWARD: Vector = Vector::new(1.0, 0.0, 0.0);
const DEFAULT_PITCH_AXIS: Vector = Vector::new(0.0, -1.0, 0.0);
const MIN_PITCH_AXIS_NORM_SQ: f32 = 0.04;

/// Pointer feel defaults: radial deadzone, speed-adaptive smoothing, and
/// smoothstep gain. Tuned for wide Mac displays (e.g. 2560x1440) and
/// adjustable at runtime over BLE (`MouseConfig`).
const SMOOTH_LOW_DPS: f32 = 12.0;
const SMOOTH_HIGH_DPS: f32 = 75.0;
const MAX_STEP_PIXELS: f32 = 100.0;

pub const CONFIG_BYTES: usize = 16;
const CONFIG_VERSION: u8 = 1;
const FLAG_INVERT_X: u8 = 1 << 0;
const FLAG_INVERT_Y: u8 = 1 << 1;

/// Runtime air-mouse tuning parameters, persisted in NVS and editable over BLE.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MouseConfig {
    pub flags: u8,
    /// Low-speed gain in 0.1 px/deg (e.g. 120 = 12.0 px/deg).
    pub min_gain_x10: u16,
    /// High-speed gain cap in 0.1 px/deg (e.g. 300 = 30.0 px/deg).
    pub max_gain_x10: u16,
    /// Radial deadzone in 0.01 deg/s (e.g. 65 = 0.65 deg/s).
    pub dead_zone_x100: u16,
    /// Speed where gain ramp begins, in 0.1 deg/s.
    pub accel_low_x10: u16,
    /// Speed where gain ramp reaches max, in 0.1 deg/s.
    pub accel_high_x10: u16,
    /// Low-speed smoothing time constant in milliseconds.
    pub tau_slow_ms: u16,
    /// High-speed smoothing time constant in milliseconds.
    pub tau_fast_ms: u16,
}

impl MouseConfig {
    pub const DEFAULT: Self = Self {
        flags: 0,
        min_gain_x10: 120,
        max_gain_x10: 300,
        dead_zone_x100: 65,
        accel_low_x10: 100,
        accel_high_x10: 800,
        tau_slow_ms: 30,
        tau_fast_ms: 4,
    };

    pub const fn to_bytes(self) -> [u8; CONFIG_BYTES] {
        let min_g = self.min_gain_x10.to_le_bytes();
        let max_g = self.max_gain_x10.to_le_bytes();
        let dz = self.dead_zone_x100.to_le_bytes();
        let al = self.accel_low_x10.to_le_bytes();
        let ah = self.accel_high_x10.to_le_bytes();
        let ts = self.tau_slow_ms.to_le_bytes();
        let tf = self.tau_fast_ms.to_le_bytes();
        [
            CONFIG_VERSION,
            self.flags,
            min_g[0],
            min_g[1],
            max_g[0],
            max_g[1],
            dz[0],
            dz[1],
            al[0],
            al[1],
            ah[0],
            ah[1],
            ts[0],
            ts[1],
            tf[0],
            tf[1],
        ]
    }

    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        if bytes.len() != CONFIG_BYTES || bytes[0] != CONFIG_VERSION {
            return None;
        }
        let flags = bytes[1];
        if flags & !(FLAG_INVERT_X | FLAG_INVERT_Y) != 0 {
            return None;
        }
        let u16_at = |i: usize| u16::from_le_bytes([bytes[i], bytes[i + 1]]);
        let cfg = Self {
            flags,
            min_gain_x10: u16_at(2),
            max_gain_x10: u16_at(4),
            dead_zone_x100: u16_at(6),
            accel_low_x10: u16_at(8),
            accel_high_x10: u16_at(10),
            tau_slow_ms: u16_at(12),
            tau_fast_ms: u16_at(14),
        };
        if !(10..=1000).contains(&cfg.min_gain_x10)
            || !(cfg.min_gain_x10..=1500).contains(&cfg.max_gain_x10)
            || cfg.dead_zone_x100 > 1000
            || !(10..=2000).contains(&cfg.accel_low_x10)
            || cfg.accel_high_x10 < cfg.accel_low_x10.saturating_add(10)
            || cfg.accel_high_x10 > 4000
            || cfg.tau_slow_ms > 200
            || cfg.tau_fast_ms > cfg.tau_slow_ms
        {
            return None;
        }
        Some(cfg)
    }

    fn min_gain(self) -> f32 {
        f32::from(self.min_gain_x10) * 0.1
    }

    fn max_gain(self) -> f32 {
        f32::from(self.max_gain_x10) * 0.1
    }

    fn dead_zone(self) -> f32 {
        f32::from(self.dead_zone_x100) * 0.01
    }

    fn accel_low(self) -> f32 {
        f32::from(self.accel_low_x10) * 0.1
    }

    fn accel_high(self) -> f32 {
        f32::from(self.accel_high_x10) * 0.1
    }

    fn tau_slow(self) -> f32 {
        f32::from(self.tau_slow_ms) * 0.001
    }

    fn tau_fast(self) -> f32 {
        f32::from(self.tau_fast_ms) * 0.001
    }

    fn invert_x(self) -> bool {
        self.flags & FLAG_INVERT_X != 0
    }

    fn invert_y(self) -> bool {
        self.flags & FLAG_INVERT_Y != 0
    }
}

impl Default for MouseConfig {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Suppress residual hand jolt after button press/release while AHRS keeps running.
const CLICK_SUPPRESS_S: f32 = 0.120;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    NoHost,
    NoSensor,
    Paused,
    Calibrating,
    Tracking,
}

pub struct AirMouse {
    ready: bool,
    online: bool,
    paused: bool,
    seeded: bool,
    orientation_seeded: bool,
    ahrs: Ahrs,
    bias: Bias,
    config: MouseConfig,
    pitch_axis: Vector,
    last_us: Option<u64>,
    seed_anchor: Option<Sample>,
    seed_gyro_mean: [f32; 3],
    seed_accel_mean: [f32; 3],
    seed_samples: u16,
    filtered: [f32; 2],
    fraction: [f32; 2],
    suppress_s: f32,
}

impl Default for AirMouse {
    fn default() -> Self {
        Self::new()
    }
}

impl AirMouse {
    pub fn new() -> Self {
        Self {
            ready: false,
            online: false,
            paused: false,
            seeded: false,
            orientation_seeded: false,
            ahrs: new_ahrs(),
            bias: new_bias(),
            config: MouseConfig::DEFAULT,
            pitch_axis: DEFAULT_PITCH_AXIS,
            last_us: None,
            seed_anchor: None,
            seed_gyro_mean: [0.0; 3],
            seed_accel_mean: [0.0; 3],
            seed_samples: 0,
            filtered: [0.0; 2],
            fraction: [0.0; 2],
            suppress_s: 0.0,
        }
    }

    pub fn status(&self) -> Status {
        if !self.ready {
            Status::NoHost
        } else if !self.online {
            Status::NoSensor
        } else if self.paused {
            Status::Paused
        } else if !self.seeded {
            Status::Calibrating
        } else {
            Status::Tracking
        }
    }

    pub fn set_config(&mut self, config: MouseConfig) {
        if self.config != config {
            self.config = config;
            self.quiet();
        }
    }

    pub fn set_ready(&mut self, ready: bool) {
        if self.ready != ready {
            self.ready = ready;
            self.paused = false;
            self.last_us = None;
            self.orientation_seeded = false;
            self.reset_seed_window();
            self.quiet();
        }
    }

    pub fn on_mode_change(&mut self) {
        self.paused = false;
        self.last_us = None;
        self.orientation_seeded = false;
        self.reset_seed_window();
        self.quiet();
    }

    pub fn toggle_pause(&mut self) {
        self.set_paused(!self.paused);
    }

    pub fn set_paused(&mut self, paused: bool) {
        if self.paused != paused {
            self.paused = paused;
            self.quiet();
            self.reset_seed_window();
        }
    }

    pub fn lost(&mut self) {
        self.online = false;
        self.seeded = false;
        self.orientation_seeded = false;
        self.last_us = None;
        self.ahrs.restart();
        self.bias.restart();
        self.pitch_axis = DEFAULT_PITCH_AXIS;
        self.reset_seed_window();
        self.quiet();
    }

    /// Clear smoothing and fractional accumulator without wiping AHRS state.
    pub fn quiet(&mut self) {
        self.filtered = [0.0; 2];
        self.fraction = [0.0; 2];
    }

    /// Suppress click-induced tremor across press and post-release settling.
    pub fn suppress_click(&mut self) {
        self.quiet();
        self.suppress_s = CLICK_SUPPRESS_S;
    }

    fn reset_seed_window(&mut self) {
        self.seed_anchor = None;
        self.seed_gyro_mean = [0.0; 3];
        self.seed_accel_mean = [0.0; 3];
        self.seed_samples = 0;
    }

    fn seed_orientation(&mut self, accel: Vector) {
        let accel_sq = accel.norm_squared();
        self.ahrs.restart();
        if accel_sq > 1e-4 {
            self.ahrs.set_quaternion(quaternion_from_up(accel));
            if (0.75 * 0.75..=1.25 * 1.25).contains(&accel_sq) {
                self.ahrs.skip_startup();
            }
        }
        self.update_pitch_axis(self.ahrs.gravity());
        self.orientation_seeded = true;
    }

    fn update_pitch_axis(&mut self, up: Vector) {
        let raw = up.cross(FORWARD);
        if raw.norm_squared() > MIN_PITCH_AXIS_NORM_SQ {
            self.pitch_axis = raw.normalize();
        }
    }

    fn collect_seed(&mut self, sample: Sample) {
        let gravity_sq = sample.acceleration_g.iter().map(|a| a * a).sum::<f32>();
        let still = (0.85 * 0.85..=1.15 * 1.15).contains(&gravity_sq)
            && sample.gyro_dps.iter().all(|g| g.abs() < SEED_MAX_GYRO_DPS)
            && self.seed_anchor.is_none_or(|anchor| {
                (0..3).all(|axis| {
                    (sample.acceleration_g[axis] - anchor.acceleration_g[axis]).abs()
                        < SEED_ACCEL_SPREAD_G
                        && (sample.gyro_dps[axis] - anchor.gyro_dps[axis]).abs()
                            < SEED_GYRO_SPREAD_DPS
                })
            });
        if !still {
            self.reset_seed_window();
            return;
        }
        self.seed_anchor.get_or_insert(sample);
        self.seed_samples += 1;
        let n = f32::from(self.seed_samples);
        for axis in 0..3 {
            self.seed_gyro_mean[axis] += (sample.gyro_dps[axis] - self.seed_gyro_mean[axis]) / n;
            self.seed_accel_mean[axis] +=
                (sample.acceleration_g[axis] - self.seed_accel_mean[axis]) / n;
        }
        if self.seed_samples == SEED_SAMPLES {
            self.bias.restart();
            self.bias.set_offset(self.seed_gyro_mean);
            self.seed_orientation(Vector::from(self.seed_accel_mean));
            self.seeded = true;
            self.reset_seed_window();
        }
    }

    pub fn sample(&mut self, sample: Sample, now_us: u64, key_held: bool) -> Option<[i8; 2]> {
        if !sample.acceleration_g.iter().all(|v| v.is_finite())
            || !sample.gyro_dps.iter().all(|v| v.is_finite())
        {
            self.lost();
            return None;
        }
        self.online = true;
        if !self.ready {
            return None;
        }
        let prev_us = match self.last_us {
            Some(prev) => prev,
            None => {
                self.last_us = Some(now_us);
                if self.seeded && !self.orientation_seeded {
                    self.seed_orientation(Vector::from(sample.acceleration_g));
                }
                return None;
            }
        };
        if now_us <= prev_us {
            return None;
        }
        let dt = (now_us - prev_us) as f32 * 1e-6;
        if !dt.is_finite() || dt < MIN_DT_S {
            return None;
        }
        self.last_us = Some(now_us);

        if dt > MAX_DT_S {
            self.quiet();
            if self.seeded {
                self.seed_orientation(Vector::from(sample.acceleration_g));
            } else {
                self.reset_seed_window();
            }
            return None;
        }

        if !self.seeded {
            if !self.paused {
                self.collect_seed(sample);
            }
            return None;
        }

        let accel = Vector::from(sample.acceleration_g);
        if !self.orientation_seeded {
            self.seed_orientation(accel);
            return None;
        }

        let gyro = self.bias.update(sample.gyro_dps);
        self.ahrs.set_sample_period(dt);
        self.ahrs.update_no_magnetometer(gyro, accel);

        let up = self.ahrs.gravity();
        self.update_pitch_axis(up);

        if key_held {
            self.suppress_click();
            return None;
        }
        if self.suppress_s > 0.0 {
            self.suppress_s = (self.suppress_s - dt).max(0.0);
            self.quiet();
            return None;
        }
        if self.paused {
            return None;
        }

        // World-space gravity projection:
        // - Horizontal cursor X tracks rotation around world-up (-gyro . up).
        // - Vertical cursor Y tracks pitch around the horizontal left axis
        //   perpendicular to the remote's forward axis (gyro . (up x forward)).
        let cfg = self.config;
        let x_sign = if cfg.invert_x() { -1.0 } else { 1.0 };
        let y_sign = if cfg.invert_y() { -1.0 } else { 1.0 };
        let raw_rate = [-gyro.dot(up) * x_sign, gyro.dot(self.pitch_axis) * y_sign];
        let speed = libm::hypotf(raw_rate[0], raw_rate[1]);
        let dead_zone = cfg.dead_zone();

        let effective = if speed <= dead_zone {
            [0.0, 0.0]
        } else {
            let scale = (speed - dead_zone) / speed;
            [raw_rate[0] * scale, raw_rate[1] * scale]
        };
        let eff_speed = (speed - dead_zone).max(0.0);

        let smooth_t =
            ((eff_speed - SMOOTH_LOW_DPS) / (SMOOTH_HIGH_DPS - SMOOTH_LOW_DPS)).clamp(0.0, 1.0);
        let tau = cfg.tau_slow() + smooth_t * (cfg.tau_fast() - cfg.tau_slow());
        let alpha = dt / (tau + dt);

        for (filtered, target) in self.filtered.iter_mut().zip(effective) {
            *filtered += alpha * (target - *filtered);
        }
        let filtered_speed = libm::hypotf(self.filtered[0], self.filtered[1]);
        if eff_speed == 0.0 && filtered_speed < 0.08 {
            self.quiet();
            return None;
        }

        let gain = response_gain(cfg, filtered_speed);
        let mut delta = [0i8; 2];
        for ((step, filtered), fraction) in delta
            .iter_mut()
            .zip(self.filtered)
            .zip(self.fraction.iter_mut())
        {
            let pixels =
                (filtered * dt * gain + *fraction).clamp(-MAX_STEP_PIXELS, MAX_STEP_PIXELS);
            *step = pixels as i8;
            *fraction = pixels - f32::from(*step);
        }
        (delta != [0; 2]).then_some(delta)
    }
}

fn new_ahrs() -> Ahrs {
    Ahrs::with_settings(AhrsSettings {
        sample_rate: NOMINAL_SAMPLE_RATE_HZ,
        convention: Convention::Nwu,
        gain: 0.5,
        gyroscope_range: GYRO_RANGE_DPS,
        acceleration_rejection: 10.0,
        magnetic_rejection: 0.0,
        rejection_timeout: 5.0,
    })
}

fn new_bias() -> Bias {
    Bias::with_settings(BiasSettings {
        sample_rate: NOMINAL_SAMPLE_RATE_HZ,
        stationary_threshold: BIAS_STATIONARY_THRESHOLD_DPS,
        stationary_period: BIAS_STATIONARY_PERIOD_S,
        cutoff_frequency: BIAS_CUTOFF_HZ,
    })
}

/// Smoothstep acceleration curve: precise at low speed, wide reach on flicks.
fn response_gain(cfg: MouseConfig, speed_dps: f32) -> f32 {
    let low = cfg.accel_low();
    let high = cfg.accel_high();
    let t = ((speed_dps - low) / (high - low)).clamp(0.0, 1.0);
    let s = t * t * (3.0 - 2.0 * t);
    cfg.min_gain() + s * (cfg.max_gain() - cfg.min_gain())
}

/// Shortest-arc quaternion mapping sensor `up` to world +Z (NWU), so
/// `ahrs.gravity()` aligns immediately without a 180-degree startup flip.
fn quaternion_from_up(up: Vector) -> Quaternion {
    let u = up.normalize();
    if u.is_zero() {
        return Quaternion::IDENTITY;
    }
    if u.z <= -0.999_999 {
        return Quaternion::new(0.0, 0.0, 1.0, 0.0);
    }
    Quaternion::new(1.0 + u.z, u.y, -u.x, 0.0).normalize()
}
