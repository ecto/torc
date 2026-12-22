//! Clarke transform: 3-phase (a,b,c) → orthogonal (α,β).
//!
//! Amplitude-invariant form (a balanced 1 A peak set gives a 1 A vector):
//!   I_α = (2/3) * (I_a - 0.5*I_b - 0.5*I_c)
//!   I_β = (2/3) * (√3/2*I_b - √3/2*I_c)

const TWO_THIRDS: f32 = 2.0 / 3.0;
const SQRT3_OVER_2: f32 = 0.866_025_4; // √3/2

/// Forward Clarke transform. Input: 3 phase currents. Output: [α, β].
#[inline]
pub fn forward(i_a: f32, i_b: f32, i_c: f32) -> [f32; 2] {
    let alpha = TWO_THIRDS * (i_a - 0.5 * i_b - 0.5 * i_c);
    let beta = TWO_THIRDS * (SQRT3_OVER_2 * i_b - SQRT3_OVER_2 * i_c);
    [alpha, beta]
}

/// Inverse Clarke transform. Input: [α, β]. Output: [a, b, c].
#[inline]
pub fn inverse(alpha: f32, beta: f32) -> [f32; 3] {
    let a = alpha;
    let b = -0.5 * alpha + SQRT3_OVER_2 * beta;
    let c = -0.5 * alpha - SQRT3_OVER_2 * beta;
    [a, b, c]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let (a, b, c) = (1.0, -0.5, -0.5);
        let [alpha, beta] = forward(a, b, c);
        let [a2, b2, c2] = inverse(alpha, beta);
        assert!((a - a2).abs() < 1e-6);
        assert!((b - b2).abs() < 1e-6);
        assert!((c - c2).abs() < 1e-6);
    }

    #[test]
    fn zero_input() {
        let [alpha, beta] = forward(0.0, 0.0, 0.0);
        assert_eq!(alpha, 0.0);
        assert_eq!(beta, 0.0);
    }
}
