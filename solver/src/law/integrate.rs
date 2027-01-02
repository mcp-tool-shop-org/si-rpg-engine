// Per-quantum integration: driven character motion, dynamic impulse transfer,
// Rapier world step, and canonical writeback to body records.

use rapier3d_f64::control::CharacterCollision;
use rapier3d_f64::prelude::*;

use crate::impulses::Pusher;
use crate::kcc::Mover;
use crate::law::math::{bad, body_at, canon_quat, write_body};
use crate::law::world_build::{character_shape, Loaded};
use crate::law::{DT, G};
use crate::{mode, Mode, Refusal, DRIVEN};

struct Plan {
    index: usize,
    handle: RigidBodyHandle,
    translation: Vector,
    vy: f64,
    vx: f64,
    vz: f64,
    collisions: Vec<CharacterCollision>,
}

/// One quantum on the loaded world. Each driven character moves through
/// `mover` with the law's controller settings: the law passes `Stride`, the
/// engine's copy of Rapier's controller with its branch and its retry on
/// (kcc.rs, F2 and F4). The dynamic bodies each character touched are pushed
/// through `pusher`, with the character mass of 1: the law passes `Shove`,
/// the engine's copy of Rapier's impulse routine with effective mass on
/// (impulses.rs, F3 and F5).
pub(crate) fn integrate(
    bodies: &mut [f64],
    loaded: &mut Loaded,
    mover: &mut impl Mover,
    pusher: &mut impl Pusher,
) -> Result<(), Refusal> {
    let n = loaded.n_bodies;
    let mut plans: Vec<Plan> = Vec::new();
    let controller = loaded.controller;
    for i in 0..n {
        if !loaded.kinematic[i] {
            continue;
        }
        let Some(handle) = loaded.handles[i] else {
            continue;
        };
        let b = body_at(bodies, i);
        // A lifted kinematic takes its vertical velocity from the record.
        // Gravity and the controller's snap stay off for that quantum.
        if mode(b[DRIVEN])? == Mode::Lifted {
            let vy = b[4];
            if bad(vy) || bad(b[3]) || bad(b[5]) {
                return Err(Refusal::NotFinite);
            }
            let pos = *loaded.world.bodies[handle].position();
            let translation = pos.translation + Vector::new(b[3], vy, b[5]) * DT;
            if bad(translation.x) || bad(translation.y) || bad(translation.z) {
                return Err(Refusal::NotFinite);
            }
            plans.push(Plan {
                index: i,
                handle,
                translation,
                vy,
                vx: b[3],
                vz: b[5],
                collisions: Vec::new(),
            });
            continue;
        }
        let mut vy = b[4] + G * DT;
        if bad(vy) || bad(b[3]) || bad(b[5]) {
            return Err(Refusal::NotFinite);
        }
        let desired = Vector::new(b[3], vy, b[5]) * DT;
        let half = loaded.halves[i];
        let shape = character_shape(loaded.signature.shape, half);
        let mut collisions = Vec::new();
        let pos = *loaded.world.bodies[handle].position();
        let filter = QueryFilter::new().exclude_rigid_body(handle);
        let movement = {
            let world = &loaded.world;
            let query = world.broad_phase.as_query_pipeline(
                world.narrow_phase.query_dispatcher(),
                &world.bodies,
                &world.colliders,
                filter,
            );
            mover.move_shape(&controller, DT, &query, &*shape, &pos, desired, &mut collisions)
        };
        if movement.grounded {
            vy = 0.0;
        }
        let translation = pos.translation + movement.translation;
        if bad(translation.x) || bad(translation.y) || bad(translation.z) || bad(vy) {
            return Err(Refusal::NotFinite);
        }
        plans.push(Plan {
            index: i,
            handle,
            translation,
            vy,
            vx: b[3],
            vz: b[5],
            collisions,
        });
    }

    for plan in &plans {
        loaded.world.bodies[plan.handle].set_next_kinematic_translation(plan.translation);
    }

    for plan in &plans {
        let half = loaded.halves[plan.index];
        let shape = character_shape(loaded.signature.shape, half);
        let filter = QueryFilter::new().exclude_rigid_body(plan.handle);
        let world = &mut loaded.world;
        let PhysicsWorld { broad_phase, narrow_phase, bodies: world_bodies, colliders, .. } = world;
        let mut query = broad_phase.as_query_pipeline_mut(
            narrow_phase.query_dispatcher(),
            world_bodies,
            colliders,
            filter,
        );
        pusher.push(&controller, DT, &mut query, &*shape, 1.0, &plan.collisions);
    }

    loaded.world.step();

    for i in 0..n {
        let Some(handle) = loaded.handles[i] else {
            continue;
        };
        let body = &loaded.world.bodies[handle];
        let p = body.translation();
        if loaded.kinematic[i] {
            // Every kinematic body with a handle made a plan above; a missing
            // one is a refusal, not a panic.
            let plan = plans.iter().find(|plan| plan.index == i).ok_or(Refusal::Plan)?;
            write_body(bodies, i, p.x, p.y, p.z, plan.vx, plan.vy, plan.vz, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0)?;
        } else {
            let v = body.linvel();
            let w = body.angvel();
            let rot = body.rotation();
            let (qx, qy, qz, qw) = canon_quat(rot.x, rot.y, rot.z, rot.w)?;
            write_body(bodies, i, p.x, p.y, p.z, v.x, v.y, v.z, qx, qy, qz, qw, w.x, w.y, w.z)?;
        }
    }
    Ok(())
}
