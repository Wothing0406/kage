use serde::{Deserialize, Serialize};

/// Preset physics profiles tuned for 60-240Hz display refresh rates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpringPreset {
    /// Classic iOS Dynamic Island elastic overshoot and snappy settle.
    IosBouncy,
    /// Tight, responsive developer feel with minimal overshoot.
    SnappyNeo,
    /// Critically damped silky morph with zero bounce.
    SilkySmooth,
}

impl Default for SpringPreset {
    fn default() -> Self {
        Self::IosBouncy
    }
}

impl SpringPreset {
    pub fn params(self) -> SpringParams {
        match self {
            Self::IosBouncy => SpringParams {
                stiffness: 340.0,
                damping: 22.0,
                mass: 1.0,
            },
            Self::SnappyNeo => SpringParams {
                stiffness: 460.0,
                damping: 32.0,
                mass: 1.0,
            },
            Self::SilkySmooth => SpringParams {
                stiffness: 240.0,
                damping: 30.0,
                mass: 1.0,
            },
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::IosBouncy => "iOS Bouncy",
            Self::SnappyNeo => "Snappy Neo",
            Self::SilkySmooth => "Silky Smooth",
        }
    }

    pub fn all() -> [Self; 3] {
        [Self::IosBouncy, Self::SnappyNeo, Self::SilkySmooth]
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpringParams {
    pub stiffness: f32,
    pub damping: f32,
    pub mass: f32,
}

/// Damped harmonic oscillator with sub-stepping for deterministic stability across 60-240Hz.
#[derive(Debug, Clone, Copy)]
pub struct SpringValue {
    pub value: f32,
    pub target: f32,
    pub velocity: f32,
    pub epsilon: f32,
}

impl SpringValue {
    pub fn new(initial: f32) -> Self {
        Self {
            value: initial,
            target: initial,
            velocity: 0.0,
            epsilon: 0.05,
        }
    }

    pub fn with_epsilon(initial: f32, epsilon: f32) -> Self {
        Self {
            value: initial,
            target: initial,
            velocity: 0.0,
            epsilon,
        }
    }

    pub fn set_target(&mut self, target: f32) {
        self.target = target;
    }

    /// Injects an impulse velocity (useful for notification pop / bounce preview).
    pub fn impulse(&mut self, delta_v: f32) {
        self.velocity += delta_v;
    }

    pub fn snap(&mut self, value: f32) {
        self.value = value;
        self.target = value;
        self.velocity = 0.0;
    }

    pub fn is_settled(&self) -> bool {
        (self.value - self.target).abs() <= self.epsilon && self.velocity.abs() <= self.epsilon
    }

    /// Advances the spring by `dt` seconds using semi-implicit Euler sub-steps (max 4ms/step).
    /// Returns `true` while still animating.
    pub fn step(&mut self, dt: f32, params: SpringParams) -> bool {
        if self.is_settled() {
            self.value = self.target;
            self.velocity = 0.0;
            return false;
        }

        let clamped_dt = dt.clamp(0.0, 0.05);
        let max_substep = 0.004_f32;
        let steps = ((clamped_dt / max_substep).ceil() as usize).max(1);
        let h = clamped_dt / steps as f32;

        for _ in 0..steps {
            let displacement = self.value - self.target;
            let spring_force = -params.stiffness * displacement;
            let damping_force = -params.damping * self.velocity;
            let accel = (spring_force + damping_force) / params.mass.max(0.01);

            self.velocity += accel * h;
            self.value += self.velocity * h;
        }

        if self.is_settled() {
            self.value = self.target;
            self.velocity = 0.0;
            false
        } else {
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_converges_smoothly_to_target() {
        let mut s = SpringValue::new(180.0);
        s.set_target(380.0);
        let params = SpringPreset::IosBouncy.params();

        let mut max_val = 180.0_f32;
        let mut settled = false;
        for _ in 0..240 {
            let moving = s.step(1.0 / 120.0, params);
            max_val = max_val.max(s.value);
            if !moving {
                settled = true;
                break;
            }
        }

        assert!(settled, "spring should settle within 2s at 120Hz");
        assert!((s.value - 380.0).abs() < 0.05);
        assert!(max_val > 380.0, "iOS Bouncy preset should have natural overshoot");
    }

    #[test]
    fn silky_smooth_has_minimal_or_no_overshoot() {
        let mut s = SpringValue::new(40.0);
        s.set_target(120.0);
        let params = SpringPreset::SilkySmooth.params();

        let mut max_val = 40.0_f32;
        for _ in 0..240 {
            s.step(1.0 / 120.0, params);
            max_val = max_val.max(s.value);
        }

        assert!((s.value - 120.0).abs() < 0.05);
        assert!(max_val <= 121.0, "Silky Smooth should not overshoot significantly");
    }

    #[test]
    fn impulse_reawakens_settled_spring() {
        let mut s = SpringValue::new(200.0);
        assert!(s.is_settled());
        s.impulse(600.0);
        assert!(!s.is_settled());
        assert!(s.step(1.0 / 60.0, SpringPreset::SnappyNeo.params()));
    }
}
