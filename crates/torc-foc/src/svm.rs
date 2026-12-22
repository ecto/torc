//! Space Vector Modulation (SVM).
//!
//! Converts α-β voltage reference to 3-phase PWM duty cycles with optimal
//! harmonic performance and DC bus utilization.

use crate::math;

const SQRT3: f32 = 1.732_050_8;

/// Space vector modulation. Converts V_α, V_β and bus voltage to 3-phase duty
/// cycles in [0.0, 1.0].
///
/// Uses the standard sector-based approach with center-aligned PWM.
pub fn modulate(v_alpha: f32, v_beta: f32, v_bus: f32) -> [f32; 3] {
    if v_bus < 1e-6 {
        return [0.5, 0.5, 0.5];
    }

    // Normalize to bus voltage
    let v_a = v_alpha;
    let v_b = (-v_alpha + SQRT3 * v_beta) * 0.5;
    let v_c = (-v_alpha - SQRT3 * v_beta) * 0.5;

    let v_min = min3(v_a, v_b, v_c);
    let v_max = max3(v_a, v_b, v_c);

    // Center-aligned: shift so waveform is symmetric around 0.5
    let v_offset = -(v_max + v_min) * 0.5;

    let scale = 1.0 / v_bus;
    let duty_a = math::clamp((v_a + v_offset) * scale + 0.5, 0.0, 1.0);
    let duty_b = math::clamp((v_b + v_offset) * scale + 0.5, 0.0, 1.0);
    let duty_c = math::clamp((v_c + v_offset) * scale + 0.5, 0.0, 1.0);

    [duty_a, duty_b, duty_c]
}

fn min3(a: f32, b: f32, c: f32) -> f32 {
    if a < b {
        if a < c { a } else { c }
    } else if b < c {
        b
    } else {
        c
    }
}

fn max3(a: f32, b: f32, c: f32) -> f32 {
    if a > b {
        if a > c { a } else { c }
    } else if b > c {
        b
    } else {
        c
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_voltage_gives_fifty_percent() {
        let [a, b, c] = modulate(0.0, 0.0, 48.0);
        assert!((a - 0.5).abs() < 1e-6);
        assert!((b - 0.5).abs() < 1e-6);
        assert!((c - 0.5).abs() < 1e-6);
    }

    #[test]
    fn duties_in_range() {
        for angle_deg in (0..360).step_by(10) {
            let theta = (angle_deg as f32) * core::f32::consts::PI / 180.0;
            let v_alpha = 20.0 * libm::cosf(theta);
            let v_beta = 20.0 * libm::sinf(theta);
            let [a, b, c] = modulate(v_alpha, v_beta, 48.0);
            assert!(a >= 0.0 && a <= 1.0, "duty_a out of range: {a}");
            assert!(b >= 0.0 && b <= 1.0, "duty_b out of range: {b}");
            assert!(c >= 0.0 && c <= 1.0, "duty_c out of range: {c}");
        }
    }
}
