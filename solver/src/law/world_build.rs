// Rapier world construction, character controller configuration, solver-group
// policies, and broadphase warmup.

use rapier3d_f64::control::{CharacterAutostep, CharacterLength, KinematicCharacterController};
use rapier3d_f64::pipeline::CollisionPipeline;
use rapier3d_f64::prelude::*;

use crate::law::math::{body_at, canon, canon_quat, collider_at, finite, quat_from_body, WX, WY, WZ};
use crate::law::signature::{MeshInput, Signature};
use crate::law::{CLIMB_ANGLE, DT, G, SKIN, SLEEP_QUANTA, SLIDE_ANGLE, SNAP, STEP_HEIGHT, STEP_MIN_WIDTH};
use crate::{Refusal, BODY_STRIDE, HX, HY, HZ};

pub(crate) struct Loaded {
    pub(crate) world: PhysicsWorld,
    pub(crate) n_bodies: usize,
    pub(crate) kinematic: Vec<bool>,
    pub(crate) handles: Vec<Option<RigidBodyHandle>>,
    pub(crate) halves: Vec<Vector>,
    pub(crate) signature: Signature,
    pub(crate) controller: KinematicCharacterController,
}

pub(crate) fn character_shape(shape: u32, half: Vector) -> SharedShape {
    if shape == 1 {
        let radius = half.x.min(half.z);
        let cylinder = (half.y - radius).max(0.0);
        SharedShape::capsule_y(cylinder, radius)
    } else {
        SharedShape::cuboid(half.x, half.y, half.z)
    }
}

pub(crate) fn controller() -> KinematicCharacterController {
    KinematicCharacterController {
        up: Vector::new(0.0, 1.0, 0.0),
        offset: CharacterLength::Absolute(SKIN),
        slide: true,
        autostep: Some(CharacterAutostep {
            max_height: CharacterLength::Absolute(STEP_HEIGHT),
            min_width: CharacterLength::Absolute(STEP_MIN_WIDTH),
            include_dynamic_bodies: false,
        }),
        max_slope_climb_angle: CLIMB_ANGLE,
        min_slope_slide_angle: SLIDE_ANGLE,
        snap_to_ground: Some(CharacterLength::Absolute(SNAP)),
        normal_nudge_factor: 1.0e-4,
    }
}

// One collision pass at load through Rapier's own pipeline. The character's
// first query runs before the first step, so the broad phase must hold the
// colliders by then. Updating the broad phase by hand and discarding its pair
// events left pairs unregistered with the narrow phase: a box dropped above
// the centre of a rotated slab passed through it. The pipeline takes the
// modified colliders once, so the first step does not update them twice.
pub(crate) fn warm_broadphase(world: &mut PhysicsWorld) {
    let prediction = world.integration_parameters.prediction_distance();
    let mut pipeline = CollisionPipeline::new();
    pipeline.step(
        prediction,
        &mut world.islands,
        &mut world.broad_phase,
        &mut world.narrow_phase,
        &mut world.bodies,
        &mut world.colliders,
        &(),
        &(),
    );
    // The pass takes the body set's modified list and clears it, and the
    // physics pipeline admits a new body to its active set only from that
    // list. What puts every body back on it is `bodies.iter_mut()` itself:
    // RigidBodySet::iter_mut pushes each body it yields onto the modified list.
    // `wake_up` does not re-admit anything: it raises a change flag only for a
    // body that is asleep, and none is at load. It is kept for what it does
    // do, which is to zero each body's sleep timer after the pass. Any restore
    // path that reuses this pass depends on the iter_mut, not on the wake_up.
    // (rapier3d-f64 0.35.3: rigid_body_set.rs iter_mut, collision_pipeline.rs
    // take_modified, rigid_body.rs wake_up.)
    //
    // This pass is for a world just built, and only build_world calls it. It
    // cannot be reused for an in-place switch (S1 pin 12): it consumes the
    // bodies' type-change flags without updating the islands, and trips
    // Rapier's island-manager debug_assert (manager.rs:140). The switch in
    // place (switch_in_place, F1) does not call it, and pins what that costs
    // instead of hiding it (F1 pin 3).
    for (_, body) in world.bodies.iter_mut() {
        if !body.is_fixed() {
            body.wake_up(true);
        }
    }
}

/// The shape of a body's collider: a capsule for a driven body in a capsule
/// world (shape 1), else the box of its half-extents. build_world builds it
/// and a switch sets it in place, so the two give a body the same shape.
pub(crate) fn collider_shape(driven: bool, shape: u32, half: Vector) -> SharedShape {
    if driven && shape == 1 {
        let radius = half.x.min(half.z);
        let cylinder = (half.y - radius).max(0.0);
        SharedShape::capsule_y(cylinder, radius)
    } else {
        SharedShape::cuboid(half.x, half.y, half.z)
    }
}

/// Solver groups for one body. A driven body is group 3 and does not solve
/// with group 2. A dynamic body is group 2 and does not solve with group 3.
/// Each still solves with the other of its own kind. A static collider is
/// left at Rapier's default, so both solve with the floor and the walls.
/// Collision groups are not touched: the narrow phase still finds the pairs.
pub(crate) fn body_solver_groups(driven: bool) -> InteractionGroups {
    let (membership, excluded) = if driven {
        (Group::GROUP_3, Group::GROUP_2)
    } else {
        (Group::GROUP_2, Group::GROUP_3)
    };
    InteractionGroups::new(
        membership,
        Group::from_bits_truncate(Group::ALL.bits() & !excluded.bits()),
        InteractionTestMode::And,
    )
}

/// The builder, with dispatch 128's solver groups when `separate` is on.
pub(crate) fn solver_grouped(builder: ColliderBuilder, driven: bool, separate: bool) -> ColliderBuilder {
    if separate {
        builder.solver_groups(body_solver_groups(driven))
    } else {
        builder
    }
}

/// Writes dispatch 128's solver groups onto a collider that just switched
/// driven mode. Off, the groups are left as the build wrote them.
pub(crate) fn set_body_solver_groups(co: &mut Collider, driven: bool, separate: bool) {
    if separate {
        co.set_solver_groups(body_solver_groups(driven));
    }
}

/// The sleep settings a driven body is built with: `can_sleep(false)`, which
/// sets both thresholds to -1, and the default time until sleep.
pub(crate) fn driven_sleep(act: &mut RigidBodyActivation) {
    act.normalized_linear_threshold = -1.0;
    act.angular_threshold = -1.0;
    act.time_until_sleep = RigidBodyActivation::default_time_until_sleep();
}

/// The sleep settings a dynamic body is built with: the default thresholds
/// and a time until sleep of 32 quanta.
pub(crate) fn dynamic_sleep(act: &mut RigidBodyActivation) {
    act.normalized_linear_threshold = RigidBodyActivation::default_normalized_linear_threshold();
    act.angular_threshold = RigidBodyActivation::default_angular_threshold();
    act.time_until_sleep = SLEEP_QUANTA * DT;
}

/// The body and collider build_world makes from record `b`. Driven: a
/// kinematic, position-based body at the record's position with identity
/// rotation, rotations locked, an additional mass of 1, and sleep off.
/// Dynamic: the record's position, velocities, and rotation through
/// canon_quat, sleeping after 32 quanta at rest. A drop at a switch inserts
/// exactly this (F1 pin 2), so a body put back is the body a build would make.
/// `separate` is dispatch 128's solver groups, the same value the build and
/// the switch pass.
pub(crate) fn body_for(
    b: &[f64; BODY_STRIDE],
    driven: bool,
    shape: u32,
    separate: bool,
) -> Result<(RigidBody, Collider), Refusal> {
    let pos = Vector::new(b[0], b[1], b[2]);
    let vel = Vector::new(b[3], b[4], b[5]);
    let half = Vector::new(b[HX], b[HY], b[HZ]);
    let rotation = quat_from_body(b)?;
    let ang = Vector::new(b[WX], b[WY], b[WZ]);
    let body = if driven {
        let mut body = RigidBodyBuilder::kinematic_position_based()
            .translation(pos)
            .lock_rotations()
            .additional_mass(1.0)
            .can_sleep(false)
            .ccd_enabled(false)
            .build();
        body.set_rotation(Rotation::from_xyzw(0.0, 0.0, 0.0, 1.0), false);
        body
    } else {
        let mut body = RigidBodyBuilder::dynamic()
            .translation(pos)
            .linvel(vel)
            .angvel(ang)
            .can_sleep(true)
            .ccd_enabled(false)
            .build();
        body.set_rotation(rotation, false);
        body.activation_mut().time_until_sleep = SLEEP_QUANTA * DT;
        body
    };
    let co = solver_grouped(
        ColliderBuilder::new(collider_shape(driven, shape, half)).restitution(0.0).friction(0.8),
        driven,
        separate,
    )
    .build();
    Ok((body, co))
}

pub(crate) fn build_world(
    bodies: &[f64],
    colliders: &[f64],
    heights_buf: &[f64],
    mesh: &MeshInput,
    sig: Signature,
    separate: bool,
) -> Result<Loaded, Refusal> {
    let n_bodies = sig.n_bodies as usize;
    let n_colliders = sig.n_colliders as usize;
    let mut world = PhysicsWorld::new();
    world.gravity = Vector::new(0.0, G, 0.0);
    world.integration_parameters.dt = DT;
    // The warm-start the snapshot hashes is the manifold point cache. Clustering
    // keeps a second cache in a crate-private buffer, so it stays off.
    world.integration_parameters.contact_clustering = false;
    world.integration_parameters.warmstart_coefficient = 1.0;
    // At 0.35.3 every fast dynamic body is swept against fixed colliders
    // whether or not it is ccd_enabled; 0 here is the only off switch, and a
    // thin fast box then passes through a thin slab. 1 is the default, written
    // out so the behaviour does not rest on it. Above 1 the pre-solve pass
    // reads the previous quantum's crate-private ccd_vels, which a restore
    // could not set, so it stays 1.
    world.integration_parameters.max_ccd_substeps = 1;

    let mut collider_handles: Vec<ColliderHandle> = Vec::new();

    for j in 0..n_colliders {
        // Signed zero canonicalized, as the signature compares it, so a world
        // kept across a -0.0 is the world that value would build.
        let c = collider_at(colliders, j).map(canon);
        let cx = (c[0] + c[1]) * 0.5;
        let cy = (c[2] + c[3]) * 0.5;
        let cz = (c[4] + c[5]) * 0.5;
        let hx = (c[1] - c[0]) * 0.5;
        let hy = (c[3] - c[2]) * 0.5;
        let hz = (c[5] - c[4]) * 0.5;
        if !(hx > 0.0) || !(hy > 0.0) || !(hz > 0.0) {
            return Err(Refusal::Extent);
        }
        let (qx, qy, qz, qw) = canon_quat(c[6], c[7], c[8], c[9])?;
        let mut body = RigidBodyBuilder::fixed().translation(Vector::new(cx, cy, cz)).build();
        body.set_rotation(Rotation::from_xyzw(qx, qy, qz, qw), false);
        let co = ColliderBuilder::cuboid(hx, hy, hz).restitution(0.0).friction(0.8).build();
        let (_b, ch) = world.insert(body, co);
        collider_handles.push(ch);
    }

    if sig.rows > 0 {
        let rows = sig.rows as usize;
        let cols = sig.cols as usize;
        let cell = f64::from_bits(sig.cell);
        // The world record is row-major (row advances z, column advances x).
        // Parry stores the grid column-major: data[row + col * nrows].
        let mut data = vec![0.0; rows * cols];
        for row in 0..rows {
            for col in 0..cols {
                data[row + col * rows] = canon(heights_buf[row * cols + col]);
            }
        }
        let heights = Array2::new(rows, cols, data);
        let scale = Vector::new((cols as f64 - 1.0) * cell, 1.0, (rows as f64 - 1.0) * cell);
        let body = RigidBodyBuilder::fixed().build();
        // FIX_INTERNAL_EDGES corrects contact normals at the edges between
        // the field's triangles. It does not change the triangles, so
        // supportAt is unchanged. Without it a box sliding down a 20 degree
        // field catches on the first cell boundary in every direction and a
        // sled on a 35 degree field catches moving +x and -z (T4 pin 3,
        // harness/outcome.test.js).
        let co = ColliderBuilder::heightfield_with_flags(
            heights,
            scale,
            HeightFieldFlags::FIX_INTERNAL_EDGES,
        )
        .restitution(0.0)
        .friction(0.8)
        .build();
        let (_b, ch) = world.insert(body, co);
        collider_handles.push(ch);
    }

    let n_idx = mesh.indices.len();
    if n_idx > 0 {
        let n_verts = mesh.positions.len() / 3;
        if mesh.indices.len() % 3 != 0 {
            return Err(Refusal::Mesh);
        }
        for v in &mesh.positions {
            finite(*v)?;
        }
        let mut vertices = Vec::with_capacity(n_verts);
        for i in 0..n_verts {
            vertices.push(Vector::new(
                mesh.positions[i * 3],
                mesh.positions[i * 3 + 1],
                mesh.positions[i * 3 + 2],
            ));
        }
        let mut indices = Vec::with_capacity(n_idx / 3);
        for t in 0..n_idx / 3 {
            let a = mesh.indices[t * 3];
            let b = mesh.indices[t * 3 + 1];
            let c = mesh.indices[t * 3 + 2];
            let (au, bu, cu) = (a as usize, b as usize, c as usize);
            if au >= n_verts || bu >= n_verts || cu >= n_verts || a == b || b == c || a == c {
                return Err(Refusal::Mesh);
            }
            indices.push([a, b, c]);
        }
        let co = ColliderBuilder::trimesh(vertices, indices)
            .map_err(|_| Refusal::Extent)?
            .restitution(0.0)
            .friction(0.8)
            .build();
        let body = RigidBodyBuilder::fixed().build();
        let (_b, ch) = world.insert(body, co);
        collider_handles.push(ch);
    }

    let mut handles = Vec::with_capacity(n_bodies);
    let mut kinematic = Vec::with_capacity(n_bodies);
    let mut halves = Vec::with_capacity(n_bodies);
    for i in 0..n_bodies {
        let b = body_at(bodies, i);
        let half = Vector::new(b[HX], b[HY], b[HZ]);
        let driven = (sig.driven & (1u64 << i)) != 0;
        let carried_body = (sig.carried & (1u64 << i)) != 0;
        if carried_body {
            handles.push(None);
            kinematic.push(false);
            halves.push(half);
            continue;
        }
        let (body, co) = body_for(&b, driven, sig.shape, separate)?;
        let (handle, ch) = world.insert(body, co);
        collider_handles.push(ch);
        handles.push(Some(handle));
        kinematic.push(driven);
        halves.push(half);
    }

    warm_broadphase(&mut world);

    Ok(Loaded {
        world,
        n_bodies,
        kinematic,
        handles,
        halves,
        signature: sig,
        controller: controller(),
    })
}
