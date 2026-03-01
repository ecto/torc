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
    libm::sqrtf(x)
}

#[inline]
pub fn atan2(y: f32, x: f32) -> f32 {
    libm::atan2f(y, x)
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
