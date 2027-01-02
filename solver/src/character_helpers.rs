// Shared character-controller helpers used by both `kcc.rs` and `impulses.rs`.
//
// `CharacterLength::eval` and `KinematicCharacterController::predict_ground`
// are private in `rapier3d-f64`, so the engine's two controller forks share
// this single implementation rather than duplicating it across modules.

use rapier3d_f64::control::CharacterLength;
use rapier3d_f64::math::Real;

/// `CharacterLength::eval`, which is private in Rapier.
#[inline(always)]
pub(crate) fn length(l: CharacterLength, value: Real) -> Real {
    match l {
        CharacterLength::Relative(x) => value * x,
        CharacterLength::Absolute(x) => x,
    }
}

/// `KinematicCharacterController::predict_ground`, which is private in Rapier.
#[inline(always)]
pub(crate) fn predict_ground(offset: CharacterLength, up_extends: Real) -> Real {
    length(offset, up_extends) + 0.05
}
