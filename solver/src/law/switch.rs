// In-place body mode transitions on a running Rapier world (F1 pin 2, #71).

use rapier3d_f64::prelude::*;

use crate::law::math::{body_at, quat_from_body, WX, WY, WZ};
use crate::law::world_build::{
    body_for, collider_shape, driven_sleep, dynamic_sleep, set_body_solver_groups, Loaded,
};
use crate::{Refusal, BODY_STRIDE};

/// What `ensure` did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Load {
    /// The loaded world is the same world with the same modes, and stays.
    Kept,
    /// The loaded world is the same world and only the modes changed: its
    /// bodies switched in place, in record order with the drops before the
    /// pick-ups (F1 pin 2, #71).
    Switched,
    /// A new world was built.
    Built,
}

/// Dynamic to driven, on the running body (F1 pin 2). The velocities are
/// zeroed first, while the body is still dynamic: Rapier ignores `set_linvel`
/// and `set_angvel` on a position-based kinematic body, so zeroed after the
/// type they would keep the dynamic velocities. Then the type, the rotation
/// lock, the additional mass, identity rotation, and the sleep settings a
/// driven body is built with, and the body is woken. The collider's shape is
/// the caller's, since it lives in the collider set.
pub(crate) fn to_driven(body: &mut RigidBody) {
    body.set_linvel(Vector::new(0.0, 0.0, 0.0), false);
    body.set_angvel(Vector::new(0.0, 0.0, 0.0), false);
    body.set_body_type(RigidBodyType::KinematicPositionBased, false);
    body.lock_rotations(true, false);
    body.set_additional_mass(1.0, false);
    body.set_rotation(Rotation::from_xyzw(0.0, 0.0, 0.0, 1.0), false);
    driven_sleep(body.activation_mut());
    body.wake_up(true);
}

/// Driven to dynamic, on the running body, from record `b` (F1 pin 2). The
/// type is set first, because Rapier drops a velocity set on a
/// position-based kinematic body; then the rotation unlocked, the additional
/// mass removed (the recompute treats `MassProperties::default()` as no
/// additional mass), the record's rotation through canon_quat, the record's
/// linear and angular velocity, and the sleep settings a dynamic body is
/// built with, and the body is woken.
pub(crate) fn to_dynamic(body: &mut RigidBody, b: &[f64; BODY_STRIDE], rotation: Rotation) {
    body.set_body_type(RigidBodyType::Dynamic, false);
    body.lock_rotations(false, false);
    body.set_additional_mass_properties(MassProperties::default(), false);
    body.set_rotation(rotation, false);
    body.set_linvel(Vector::new(b[3], b[4], b[5]), false);
    body.set_angvel(Vector::new(b[WX], b[WY], b[WZ]), false);
    dynamic_sleep(body.activation_mut());
    body.wake_up(true);
}

/// What one body does at a switch (F1 pin 2).
enum Transition {
    /// Dynamic to driven: the body and its collider.
    ToDriven(RigidBodyHandle, ColliderHandle),
    /// Driven to dynamic: the body, its collider, and the record's rotation
    /// through canon_quat.
    ToDynamic(RigidBodyHandle, ColliderHandle, Rotation),
    /// Picked up: the body leaves the running world.
    PickUp(RigidBodyHandle),
    /// Put down: build_world's body for the record, inserted, driven or not.
    Drop(RigidBody, Collider, bool),
}

/// The handle of a body the running world holds, and its one collider.
pub(crate) fn held(loaded: &Loaded, i: usize) -> Result<(RigidBodyHandle, ColliderHandle), Refusal> {
    let handle = loaded.handles[i].ok_or(Refusal::Handle)?;
    let collider = loaded
        .world
        .bodies
        .get(handle)
        .and_then(|body| body.colliders().first().copied())
        .ok_or(Refusal::Handle)?;
    if loaded.world.colliders.get(collider).is_none() {
        return Err(Refusal::Handle);
    }
    Ok((handle, collider))
}

/// Applies a change of the driven and carried masks to the running world, in
/// place (F1 pin 2). It walks the bodies in record order, never a map's
/// order, and applies what it planned in that order with every drop before
/// every pick-up (#71). Every lookup and every value that can refuse is taken
/// first, and nothing moves until all of them have, so a refusal leaves the
/// world as it was. Modes 1 and 2 are both in the driven mask, so lifted to
/// driving and back is no switch. A pick-up is `remove_body`; a drop inserts
/// build_world's body for the record, which takes the most recently freed
/// slot at the arena's next generation, never one freed in its own quantum,
/// so handle generations follow the carry history and reach the hash through
/// the snapshot's pair keys (S1 pin 9). In a capsule world a driven body's
/// collider becomes the capsule and a dynamic body's the box, as build_world
/// would make them. The load pass is never run here (S1 pin 12); see
/// warm_broadphase for what that costs.
pub(crate) fn switch_in_place(
    bodies: &[f64],
    loaded: &mut Loaded,
    driven: u64,
    carried: u64,
    separate: bool,
) -> Result<(), Refusal> {
    let shape = loaded.signature.shape;
    let mut plan: Vec<(usize, Transition)> = Vec::new();
    for i in 0..loaded.n_bodies {
        let bit = 1u64 << i;
        let was_carried = loaded.signature.carried & bit != 0;
        let now_carried = carried & bit != 0;
        let was_driven = loaded.signature.driven & bit != 0;
        let now_driven = driven & bit != 0;
        let transition = if was_carried != now_carried {
            if now_carried {
                Transition::PickUp(held(loaded, i)?.0)
            } else {
                if loaded.handles[i].is_some() {
                    return Err(Refusal::Handle);
                }
                let (body, co) = body_for(&body_at(bodies, i), now_driven, shape, separate)?;
                Transition::Drop(body, co, now_driven)
            }
        } else if now_carried || was_driven == now_driven {
            continue;
        } else if now_driven {
            let (handle, collider) = held(loaded, i)?;
            Transition::ToDriven(handle, collider)
        } else {
            let (handle, collider) = held(loaded, i)?;
            Transition::ToDynamic(handle, collider, quat_from_body(&body_at(bodies, i))?)
        };
        plan.push((i, transition));
    }
    // Drops before pick-ups (#71). Rapier's collider arena gives an insert
    // the slot the latest removal freed, and until this quantum's step the
    // broad phase keeps a removed collider's leaf, with its old box, under
    // that slot; the queries turn a leaf into a collider by slot alone. So a
    // drop applied after a pick-up took the picked-up body's slot, and until
    // the step every query over the picked-up body's old footprint found the
    // dropped body. Applied first, a drop takes no slot freed this quantum, so
    // a dropped body enters the queries at the step whatever the record order.
    // The sort is stable: the other transitions keep their record order, and
    // so do the pick-ups among themselves.
    plan.sort_by_key(|(_, transition)| matches!(transition, Transition::PickUp(_)));
    for (i, transition) in plan {
        match transition {
            Transition::ToDriven(handle, collider) => {
                to_driven(&mut loaded.world.bodies[handle]);
                if let Some(co) = loaded.world.colliders.get_mut(collider) {
                    if shape == 1 {
                        co.set_shape(collider_shape(true, shape, loaded.halves[i]));
                    }
                    set_body_solver_groups(co, true, separate);
                }
                loaded.kinematic[i] = true;
            }
            Transition::ToDynamic(handle, collider, rotation) => {
                to_dynamic(&mut loaded.world.bodies[handle], &body_at(bodies, i), rotation);
                if let Some(co) = loaded.world.colliders.get_mut(collider) {
                    if shape == 1 {
                        co.set_shape(collider_shape(false, shape, loaded.halves[i]));
                    }
                    set_body_solver_groups(co, false, separate);
                }
                loaded.kinematic[i] = false;
            }
            Transition::PickUp(handle) => {
                let _removed = loaded.world.remove_body(handle);
                loaded.handles[i] = None;
                loaded.kinematic[i] = false;
            }
            Transition::Drop(body, co, now_driven) => {
                let (handle, _) = loaded.world.insert(body, co);
                loaded.handles[i] = Some(handle);
                loaded.kinematic[i] = now_driven;
            }
        }
    }
    loaded.signature.driven = driven;
    loaded.signature.carried = carried;
    Ok(())
}
