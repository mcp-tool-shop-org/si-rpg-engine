// Canonicalization, finiteness validation, quaternion normalization, and
// body/collider buffer accessors for the product law.

use rapier3d_f64::prelude::Rotation;

use crate::{BODY_STRIDE, COLLIDER_STRIDE, Refusal};

pub(crate) const QX: usize = 6;
pub(crate) const QY: usize = 7;
pub(crate) const QZ: usize = 8;
pub(crate) const QW: usize = 9;
pub(crate) const WX: usize = 10;
pub(crate) const WY: usize = 11;
pub(crate) const WZ: usize = 12;

// Below this sum of squares, canon_quat divides by the largest magnitude
// first: the squares of small components may have lost bits to underflow.
pub(crate) const SCALE_BELOW: f64 = 1.0e-270;

pub(crate) fn canon(x: f64) -> f64 {
    if x == 0.0 { 0.0 } else { x }
}

/// A value the law cannot use: NaN or either infinity. Testing NaN alone let
/// an infinite velocity reach Rapier, which disables the body and keeps its
/// state finite, so the step did not refuse. S1 pin 10.
pub(crate) fn bad(x: f64) -> bool {
    !x.is_finite()
}

pub(crate) fn finite(x: f64) -> Result<(), Refusal> {
    if bad(x) { Err(Refusal::NotFinite) } else { Ok(()) }
}

pub(crate) fn body_at(bodies: &[f64], i: usize) -> [f64; BODY_STRIDE] {
    let mut out = [0.0; BODY_STRIDE];
    let base = i * BODY_STRIDE;
    for k in 0..BODY_STRIDE {
        out[k] = bodies[base + k];
    }
    out
}

pub(crate) fn collider_at(colliders: &[f64], j: usize) -> [f64; COLLIDER_STRIDE] {
    let mut out = [0.0; COLLIDER_STRIDE];
    let base = j * COLLIDER_STRIDE;
    for k in 0..COLLIDER_STRIDE {
        out[k] = colliders[base + k];
    }
    out
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn write_body(
    bodies: &mut [f64],
    i: usize,
    x: f64,
    y: f64,
    z: f64,
    vx: f64,
    vy: f64,
    vz: f64,
    qx: f64,
    qy: f64,
    qz: f64,
    qw: f64,
    wx: f64,
    wy: f64,
    wz: f64,
) -> Result<(), Refusal> {
    let parts = [x, y, z, vx, vy, vz, qx, qy, qz, qw, wx, wy, wz];
    if parts.iter().any(|v| bad(*v)) {
        return Err(Refusal::NotFinite);
    }
    let base = i * BODY_STRIDE;
    for (k, v) in parts.iter().enumerate() {
        bodies[base + k] = canon(*v);
    }
    Ok(())
}

/// Unit quaternion, w non-negative, signed zero canonicalized.
///
/// It refuses what it cannot normalize: a component that is NaN or infinite,
/// and a quaternion whose components are all zero. Before S1 pin 11 an
/// infinite component returned a quaternion with a NaN inside, and a component
/// from about 1.34e154 up, where the square overflows, returned (0, 0, 0, 0),
/// which is not unit. When the sum of squares overflows, or falls below
/// `SCALE_BELOW` where the squares of small components lose bits to underflow,
/// it divides every component by the largest magnitude before normalizing.
/// Inside that range it normalizes without scaling, as it always did, so every
/// quaternion the product scene produces comes out bit for bit as before and
/// no golden moves; scaling there would change last bits.
///
/// Contract: canon_quat is not idempotent. A quaternion it returned can move
/// in its last bits when it is canonicalized again: over 200,000 inputs the
/// Rust knowledge base measured 31% of canonical quaternions moving under a
/// second application and 4,623 moving again under a third, so iterating does
/// not settle. The law canonicalizes at the output boundary (write_body's
/// callers and rebuild_snapshot), at the first load, and on a geometry change
/// only: build_world runs the records through canon_quat, and since F1 it runs
/// only when a world is first loaded or the world itself changes (its id, its
/// counts, its grid, its geometry, or the character shape).
pub(crate) fn canon_quat(x: f64, y: f64, z: f64, w: f64) -> Result<(f64, f64, f64, f64), Refusal> {
    if bad(x) || bad(y) || bad(z) || bad(w) {
        return Err(Refusal::Quaternion);
    }
    let s = x * x + y * y + z * z + w * w;
    let (x, y, z, w) = if s.is_finite() && s >= SCALE_BELOW {
        let n = s.sqrt();
        (x / n, y / n, z / n, w / n)
    } else {
        let m = x.abs().max(y.abs()).max(z.abs()).max(w.abs());
        if !(m > 0.0) {
            return Err(Refusal::Quaternion);
        }
        let (x, y, z, w) = (x / m, y / m, z / m, w / m);
        let n = (x * x + y * y + z * z + w * w).sqrt();
        (x / n, y / n, z / n, w / n)
    };
    let mut x = canon(x);
    let mut y = canon(y);
    let mut z = canon(z);
    let mut w = canon(w);
    if w.is_sign_negative() {
        x = canon(-x);
        y = canon(-y);
        z = canon(-z);
        w = canon(-w);
    }
    Ok((x, y, z, w))
}

pub(crate) fn quat_from_body(b: &[f64]) -> Result<Rotation, Refusal> {
    let (x, y, z, w) = canon_quat(b[QX], b[QY], b[QZ], b[QW])?;
    Ok(Rotation::from_xyzw(x, y, z, w))
}
