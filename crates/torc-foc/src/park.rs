//! Park transform: stationary (α,β) → rotating (d,q) frame.
//!
//!   I_d = I_α * cos(θ) + I_β * sin(θ)
//!   I_q = -I_α * sin(θ) + I_β * cos(θ)

use crate::math;

/// Forward Park transform. Requires electrical angle θ in radians.
#[inline]
pub fn forward(alpha: f32, beta: f32, theta: f32) -> [f32; 2] {
    forward_sc(alpha, beta, math::sin(theta), math::cos(theta))
}

/// Forward Park transform with sin θ and cos θ already computed, so a control
/// loop can share one evaluation between the forward and inverse transforms.
#[inline]
pub fn forward_sc(alpha: f32, beta: f32, sin_t: f32, cos_t: f32) -> [f32; 2] {
    let d = alpha * cos_t + beta * sin_t;
    let q = -alpha * sin_t + beta * cos_t;
    [d, q]
}

/// Inverse Park transform. Output: [α, β].
#[inline]
pub fn inverse(d: f32, q: f32, theta: f32) -> [f32; 2] {
    inverse_sc(d, q, math::sin(theta), math::cos(theta))
}

/// Inverse Park transform with sin θ and cos θ already computed.
#[inline]
pub fn inverse_sc(d: f32, q: f32, sin_t: f32, cos_t: f32) -> [f32; 2] {
    let alpha = d * cos_t - q * sin_t;
    let beta = d * sin_t + q * cos_t;
    [alpha, beta]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let (alpha, beta) = (1.0, 0.5);
        let theta = 0.7;
        let [d, q] = forward(alpha, beta, theta);
        let [a2, b2] = inverse(d, q, theta);
        assert!((alpha - a2).abs() < 1e-5);
        assert!((beta - b2).abs() < 1e-5);
    }

    #[test]
    fn zero_angle_is_identity() {
        let [d, q] = forward(1.0, 2.0, 0.0);
        assert!((d - 1.0).abs() < 1e-6);
        assert!((q - 2.0).abs() < 1e-6);
    }
}
