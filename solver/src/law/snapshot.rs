// Canonical binary snapshot serialization for body state and narrow-phase
// contact warm-start manifolds.

use rapier3d_f64::geometry::{ContactData, ContactPair};

use crate::law::math::{bad, body_at, canon, canon_quat};
use crate::law::world_build::Loaded;
use crate::law::DT;
use crate::Refusal;

pub(crate) fn push_f64(out: &mut Vec<u8>, x: f64) -> Result<(), Refusal> {
    // A NaN warm-start would be hashed with its payload. Body state is already
    // refused at the boundary; this is the same refusal on the snapshot.
    if bad(x) {
        return Err(Refusal::NotFinite);
    }
    out.extend_from_slice(&canon(x).to_le_bytes());
    Ok(())
}

pub(crate) fn rebuild_snapshot(bodies: &[f64], loaded: &Loaded, out: &mut Vec<u8>) -> Result<(), Refusal> {
    out.clear();
    for i in 0..loaded.n_bodies {
        let Some(handle) = loaded.handles[i] else {
            continue;
        };
        let body = &loaded.world.bodies[handle];
        let p = body.translation();
        let (qx, qy, qz, qw, wx, wy, wz) = if loaded.kinematic[i] {
            (0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0)
        } else {
            let rot = body.rotation();
            let (qx, qy, qz, qw) = canon_quat(rot.x, rot.y, rot.z, rot.w)?;
            let w = body.angvel();
            (qx, qy, qz, qw, w.x, w.y, w.z)
        };
        if loaded.kinematic[i] {
            let b = body_at(bodies, i);
            push_f64(out, p.x)?;
            push_f64(out, p.y)?;
            push_f64(out, p.z)?;
            push_f64(out, b[3])?;
            push_f64(out, b[4])?;
            push_f64(out, b[5])?;
        } else {
            let v = body.linvel();
            push_f64(out, p.x)?;
            push_f64(out, p.y)?;
            push_f64(out, p.z)?;
            push_f64(out, v.x)?;
            push_f64(out, v.y)?;
            push_f64(out, v.z)?;
        }
        push_f64(out, qx)?;
        push_f64(out, qy)?;
        push_f64(out, qz)?;
        push_f64(out, qw)?;
        push_f64(out, wx)?;
        push_f64(out, wy)?;
        push_f64(out, wz)?;
        if loaded.kinematic[i] {
            push_f64(out, 0.0)?;
            push_f64(out, 0.0)?;
        } else {
            let act = body.activation();
            push_f64(out, act.time_since_can_sleep / DT)?;
            push_f64(out, if act.sleeping { 1.0 } else { 0.0 })?;
        }
    }

    let mut pairs: Vec<&ContactPair> = loaded.world.narrow_phase.contact_pairs().collect();
    // A stable sort, and it stays one (S1 pin 6). `sort_unstable` lost its
    // deterministic wording in Rust 1.81, and on 1.98.1 it reorders equal keys
    // from 21 elements up (Rust knowledge base). The key cannot tie at 0.35.3:
    // the narrow phase holds one contact pair per pair of colliders, so two
    // pairs never share both handles. The stable sort stays anyway, so that if
    // a later Rapier makes a tie possible, tied pairs keep the narrow phase's
    // own order, which is deterministic, instead of one the sort chooses.
    pairs.sort_by(|a, b| {
        let ka = (a.collider1.into_raw_parts(), a.collider2.into_raw_parts());
        let kb = (b.collider1.into_raw_parts(), b.collider2.into_raw_parts());
        ka.cmp(&kb)
    });
    push_f64(out, pairs.len() as f64)?;
    for pair in pairs {
        let (i1, g1) = pair.collider1.into_raw_parts();
        let (i2, g2) = pair.collider2.into_raw_parts();
        push_f64(out, i1 as f64)?;
        push_f64(out, g1 as f64)?;
        push_f64(out, i2 as f64)?;
        push_f64(out, g2 as f64)?;
        let manifolds = pair.solver_manifolds();
        let mut n_points = 0usize;
        for manifold in manifolds {
            n_points += manifold.points.len();
        }
        push_f64(out, n_points as f64)?;
        for manifold in manifolds {
            for point in &manifold.points {
                push_contact(out, &point.data)?;
            }
        }
    }
    Ok(())
}

fn push_contact(out: &mut Vec<u8>, data: &ContactData) -> Result<(), Refusal> {
    push_f64(out, data.warmstart_impulse)?;
    push_f64(out, data.warmstart_tangent_impulse.x)?;
    push_f64(out, data.warmstart_tangent_impulse.y)?;
    push_f64(out, data.warmstart_twist_impulse)?;
    push_f64(out, data.warmstart_tangent_world.x)?;
    push_f64(out, data.warmstart_tangent_world.y)?;
    push_f64(out, data.warmstart_tangent_world.z)?;
    Ok(())
}
