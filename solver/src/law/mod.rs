// Product physics law modules, decomposed by responsibility with explicit
// `LawState` ownership rather than module-level mutable globals.

pub(crate) mod integrate;
pub(crate) mod math;
pub(crate) mod signature;
pub(crate) mod snapshot;
pub(crate) mod state;
pub(crate) mod switch;
pub(crate) mod world_build;

#[cfg(test)]
mod tests;

pub(crate) const DT: f64 = 1.0 / 64.0;
pub(crate) const G: f64 = -8.0;
pub(crate) const SLEEP_QUANTA: f64 = 32.0;
pub(crate) const MAX_HEIGHTS: usize = 256;
pub(crate) const STEP_HEIGHT: f64 = 0.3;
pub(crate) const STEP_MIN_WIDTH: f64 = 0.2;
pub(crate) const CLIMB_ANGLE: f64 = core::f64::consts::FRAC_PI_4;
pub(crate) const SLIDE_ANGLE: f64 = 50.0 * core::f64::consts::PI / 180.0;
pub(crate) const SNAP: f64 = 0.2;
pub(crate) const SKIN: f64 = 0.01;

/// On in the product law (dispatch 128). `ensure` and `step_law` pass it, and
/// the wasm exports call those, so the product steps with the groups on. A
/// test passes false through `ensure_separated` and `step_separated`. Off, a
/// body's collider keeps Rapier's default solver groups, membership and
/// filter both all, which is the law before this slice.
pub(crate) const SEPARATE_DRIVEN: bool = true;
