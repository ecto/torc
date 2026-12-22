//! Math utilities. Wraps libm for no_std float operations.

/// Fast sine approximation (or libm::sinf).
#[inline]
pub fn sin(x: f32) -> f32 {
    libm::sinf(x)
}

/// Fast cosine approximation (or libm::cosf).
#[inline]
pub fn cos(x: f32) -> f32 {
    libm::cosf(x)
}

#[inline]
pub fn sqrt(x: f32) -> f32 {
    // Cortex-M4F has an instruction for it, which libm does not use. rustc has no
    // float registers for this target's assembly, so borrow one and restore it.
    #[cfg(all(target_arch = "arm", target_abi = "eabihf"))]
    {
        let bits: u32;
        // SAFETY: changes only its own operand. s0 is put back.
        unsafe {
            core::arch::asm!(
                "vpush {{s0}}",
                "vmov s0, {x}",
                "vsqrt.f32 s0, s0",
                "vmov {x}, s0",
                "vpop {{s0}}",
                x = inout(reg) x.to_bits() => bits,
            );
        }
        f32::from_bits(bits)
    }
    #[cfg(not(all(target_arch = "arm", target_abi = "eabihf")))]
    libm::sqrtf(x)
}

#[inline]
pub fn atan2(y: f32, x: f32) -> f32 {
    libm::atan2f(y, x)
}

/// Largest absolute error of [`sin_cos`] for `|theta|` up to 4π.
pub const SIN_COS_MAX_ERROR: f32 = 5e-7;

/// Sine and cosine together, in f32 only. Returns `(sin, cos)`.
///
/// `libm::sinf`/`cosf` compute in f64. That is slow on parts whose FPU is
/// single precision (Cortex-M4F), so control loops should use this one.
/// Absolute error is below [`SIN_COS_MAX_ERROR`] for `|theta|` up to 4π.
#[inline]
pub fn sin_cos(theta: f32) -> (f32, f32) {
    // Reduce to r in [-π/4, π/4] around the nearest multiple of π/2.
    // π/2 is split in two so that k * PIO2_HI is exact.
    const PIO2_HI: f32 = 1.570_312_5;
    const PIO2_LO: f32 = 4.838_268e-4;
    let t = theta * core::f32::consts::FRAC_2_PI;
    let k = (if t >= 0.0 { t + 0.5 } else { t - 0.5 }) as i32;
    let r = (theta - k as f32 * PIO2_HI) - k as f32 * PIO2_LO;
    let r2 = r * r;

    // Taylor terms; the first one dropped is below 4e-7 at π/4.
    let s = r * (1.0 + r2 * (-1.0 / 6.0 + r2 * (1.0 / 120.0 + r2 * (-1.0 / 5040.0))));
    let c = 1.0
        + r2 * (-0.5 + r2 * (1.0 / 24.0 + r2 * (-1.0 / 720.0 + r2 * (1.0 / 40320.0))));

    match k & 3 {
        0 => (s, c),
        1 => (c, -s),
        2 => (-s, -c),
        _ => (-c, s),
    }
}

/// Clamp value to [min, max].
#[inline]
pub fn clamp(val: f32, min: f32, max: f32) -> f32 {
    if val < min {
        min
    } else if val > max {
        max
    } else {
        val
    }
}

/// Normalize angle to [0, 2π).
#[inline]
pub fn wrap_angle(theta: f32) -> f32 {
    let tau = core::f32::consts::TAU;
    let mut a = theta % tau;
    if a < 0.0 {
        a += tau;
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Steps through the f32 bit patterns, so tiny angles are covered as
    /// densely as large ones. The reference is f64.
    #[test]
    fn sin_cos_error_bound() {
        let end = (2.0 * core::f32::consts::TAU).to_bits();
        let mut worst = 0.0f64;
        for bits in (0..=end).step_by(499) {
            for theta in [f32::from_bits(bits), -f32::from_bits(bits)] {
                let (s, c) = sin_cos(theta);
                let ds = (s as f64 - libm::sin(theta as f64)).abs();
                let dc = (c as f64 - libm::cos(theta as f64)).abs();
                worst = worst.max(ds).max(dc);
            }
        }
        assert!(worst < SIN_COS_MAX_ERROR as f64, "worst error {worst:e}");
    }
}
