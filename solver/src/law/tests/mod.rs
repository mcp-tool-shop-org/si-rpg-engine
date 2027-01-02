// Parallel unit tests for the product physics law.
//
// Each test instantiates its own isolated `TestLaw` (owning a private
// `Box<LawState>`) instead of mutating module globals under a global mutex,
// so `cargo test --release --locked` runs the suite concurrently.

mod ccd_and_s1;
mod f2_kcc;
mod f3_f5_push;
mod f4_retry;
mod switch;

use std::time::{Duration, Instant};

use rapier3d_f64::control::{
    CharacterCollision, EffectiveCharacterMovement, KinematicCharacterController,
};
use rapier3d_f64::parry::shape::ShapeType;
use rapier3d_f64::pipeline::QueryPipelineMut;
use rapier3d_f64::prelude::*;

use crate::impulses::{Impulses, Pusher, Shove};
use crate::kcc::{Controller, Mover, Stride};
use crate::law::state::LawState;
use crate::law::switch::{held, Load};
use crate::law::{DT, SEPARATE_DRIVEN, SKIN};
use crate::{Refusal, BODY_STRIDE, COLLIDER_STRIDE, DRIVEN, HY};

pub(super) const FLOOR: [f64; COLLIDER_STRIDE] =
    [-4.0, 4.0, -1.0, 0.0, -4.0, 4.0, 0.0, 0.0, 0.0, 1.0];

pub(super) const WALK: f64 = 0.4;
pub(super) const STRIDE: f64 = WALK * DT;
pub(super) const QUANTA_FLAT: usize = 10_000;
pub(super) const MILLION: f64 = 1.0e6;

pub(super) const STEP_DIRECTIONS: [(&str, [f64; 6], f64, f64); 4] = [
    ("+x", [1.0, 10.0, 0.0, 0.29, -5.0, 5.0], WALK, 0.0),
    ("-x", [-10.0, -1.0, 0.0, 0.29, -5.0, 5.0], -WALK, 0.0),
    ("+z", [-5.0, 5.0, 0.0, 0.29, 1.0, 10.0], 0.0, WALK),
    ("-z", [-5.0, 5.0, 0.0, 0.29, -10.0, -1.0], 0.0, -WALK),
];
pub(super) const STEP_STARTS: usize = 20;
pub(super) const STEP_QUANTA: usize = 480;

pub(super) struct TestLaw {
    pub(super) state: Box<LawState>,
    pub(super) turn: u32,
}

impl TestLaw {
    pub(super) fn new() -> Self {
        Self {
            state: Box::new(LawState::new()),
            turn: 1000,
        }
    }

    pub(super) fn next_turn(&mut self) -> u32 {
        self.turn += 1;
        self.turn
    }

    pub(super) fn set_body(&mut self, i: usize, record: [f64; BODY_STRIDE]) {
        self.state.set_body(i, record);
    }

    pub(super) fn set_slot(&mut self, i: usize, slot: usize, v: f64) {
        self.state.set_slot(i, slot, v);
    }

    pub(super) fn set_collider(&mut self, j: usize, record: [f64; COLLIDER_STRIDE]) {
        self.state.set_collider(j, record);
    }

    pub(super) fn set_heights(&mut self, values: &[f64]) {
        self.state.set_heights(values);
    }

    pub(super) fn body_at(&self, i: usize) -> [f64; BODY_STRIDE] {
        self.state.body_at(i)
    }

    pub(super) fn snapshot(&self) -> Vec<u8> {
        self.state.snapshot_bytes()
    }

    pub(super) fn rebuilds(&self) -> u32 {
        self.state.rebuilds()
    }

    pub(super) fn fill_mesh(&mut self, positions: &[f64], indices: &[u32]) {
        assert_eq!(self.state.mesh_prepare((positions.len() / 3) as u32, indices.len() as u32), Ok(()));
        self.state.mesh.positions.copy_from_slice(positions);
        self.state.mesh.indices.copy_from_slice(indices);
    }

    pub(super) fn stack(&mut self) {
        self.set_body(0, box_at(0.0, 0.26, 0.0));
        self.set_body(1, box_at(0.0, 0.77, 0.0));
        self.set_collider(0, FLOOR);
    }

    pub(super) fn box_step(&mut self, n_bodies: u32, n_colliders: u32) -> u32 {
        crate::step_buffers(&mut self.state.bodies, &self.state.colliders, n_bodies, n_colliders)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn ensure(
        &mut self,
        world_id: u32,
        n_bodies: u32,
        n_colliders: u32,
        rows: u32,
        cols: u32,
        cell: f64,
        shape: u32,
    ) -> Result<Load, Refusal> {
        self.state.ensure(world_id, n_bodies, n_colliders, rows, cols, cell, shape)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn ensure_separated(
        &mut self,
        world_id: u32,
        n_bodies: u32,
        n_colliders: u32,
        rows: u32,
        cols: u32,
        cell: f64,
        shape: u32,
        separate: bool,
    ) -> Result<Load, Refusal> {
        self.state.ensure_separated(world_id, n_bodies, n_colliders, rows, cols, cell, shape, separate)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn solver_load(
        &mut self,
        world_id: u32,
        n_bodies: u32,
        n_colliders: u32,
        rows: u32,
        cols: u32,
        cell: f64,
        shape: u32,
    ) -> u32 {
        match self.state.ensure(world_id, n_bodies, n_colliders, rows, cols, cell, shape) {
            Ok(_) => 1,
            Err(_) => 0,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn solver_step(
        &mut self,
        world_id: u32,
        n_bodies: u32,
        n_colliders: u32,
        rows: u32,
        cols: u32,
        cell: f64,
        shape: u32,
    ) -> u32 {
        match self.state.step_law(world_id, n_bodies, n_colliders, rows, cols, cell, shape, &mut Stride, &mut Shove) {
            Ok(()) => 1,
            Err(_) => 0,
        }
    }

    pub(super) fn record_bytes(&self, n: usize) -> Vec<u8> {
        (0..n).flat_map(|i| self.body_at(i)).flat_map(f64::to_le_bytes).collect()
    }

    pub(super) fn pin_carried(&mut self, body: usize, actor: usize) {
        let a = self.body_at(actor);
        let c = self.body_at(body);
        let pose = [a[0], a[1] + a[HY] + c[HY], a[2], 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0];
        for (slot, value) in pose.iter().enumerate() {
            self.set_slot(body, slot, *value);
        }
    }

    pub(super) fn bodies_found_at(&self, at: Vector) -> usize {
        let Some(loaded) = self.state.loaded.as_ref() else {
            return 0;
        };
        let world = &loaded.world;
        let query = world.broad_phase.as_query_pipeline(
            world.narrow_phase.query_dispatcher(),
            &world.bodies,
            &world.colliders,
            QueryFilter::exclude_fixed(),
        );
        let shape = SharedShape::cuboid(0.3, 0.3, 0.3);
        query.intersect_shape(Pose::from_translation(at), &*shape).count()
    }

    pub(super) fn collider_of(&self, i: usize) -> ColliderHandle {
        held(self.state.loaded.as_ref().expect("a loaded world"), i)
            .expect("a body in the world")
            .1
    }

    pub(super) fn shape_of(&self, i: usize) -> Option<ShapeType> {
        let loaded = self.state.loaded.as_ref()?;
        let handle = loaded.handles[i]?;
        let collider = *loaded.world.bodies.get(handle)?.colliders().first()?;
        Some(loaded.world.colliders.get(collider)?.shape().shape_type())
    }

    pub(super) fn on_the_step(&self, direction: usize) -> bool {
        let b = self.body_at(0);
        let along = match direction {
            0 => b[0],
            1 => -b[0],
            2 => b[2],
            _ => -b[2],
        };
        (b[1] - 0.25 - SKIN - 0.29).abs() <= 1.0e-3 && along - 0.25 > 1.0
    }

    pub(super) fn driven_dynamic_touch(&self) -> (bool, bool) {
        let Some(loaded) = self.state.loaded.as_ref() else {
            return (false, false);
        };
        let mut driven = Vec::new();
        let mut dynamic = Vec::new();
        for (i, handle) in loaded.handles.iter().enumerate() {
            let Some(handle) = *handle else { continue };
            let Some(body) = loaded.world.bodies.get(handle) else { continue };
            let Some(collider) = body.colliders().first().copied() else { continue };
            if loaded.kinematic[i] {
                driven.push(collider);
            } else {
                dynamic.push(collider);
            }
        }
        let mut active = false;
        let mut warm = false;
        for pair in loaded.world.narrow_phase.contact_pairs() {
            let between = (driven.contains(&pair.collider1) && dynamic.contains(&pair.collider2))
                || (driven.contains(&pair.collider2) && dynamic.contains(&pair.collider1));
            if !between || !pair.has_any_active_contact() {
                continue;
            }
            active = true;
            for manifold in pair.solver_manifolds() {
                for point in &manifold.points {
                    let t = &point.data.warmstart_tangent_impulse;
                    if point.data.warmstart_impulse != 0.0
                        || t.x != 0.0
                        || t.y != 0.0
                        || point.data.warmstart_twist_impulse != 0.0
                    {
                        warm = true;
                    }
                }
            }
        }
        (active, warm)
    }

    pub(super) fn drive<M: Mover>(
        &mut self,
        run: &Run,
        mover: &mut M,
        mut before: impl FnMut(&mut M, usize),
        after: impl FnMut(&TestLaw, usize),
    ) {
        self.drive_pushed(run, mover, &mut Shove, |m, _, q| before(m, q), after);
    }

    pub(super) fn drive_pushed<M: Mover, P: Pusher>(
        &mut self,
        run: &Run,
        mover: &mut M,
        pusher: &mut P,
        before: impl FnMut(&mut M, &mut P, usize),
        after: impl FnMut(&TestLaw, usize),
    ) {
        self.drive_separated(run, mover, pusher, SEPARATE_DRIVEN, before, after);
    }

    pub(super) fn drive_separated<M: Mover, P: Pusher>(
        &mut self,
        run: &Run,
        mover: &mut M,
        pusher: &mut P,
        separate: bool,
        mut before: impl FnMut(&mut M, &mut P, usize),
        mut after: impl FnMut(&TestLaw, usize),
    ) {
        let turn = self.next_turn();
        for (i, b) in run.bodies.iter().enumerate() {
            self.set_body(i, *b);
        }
        for (j, c) in run.colliders.iter().enumerate() {
            self.set_collider(j, *c);
        }
        let (n, m) = (run.bodies.len() as u32, run.colliders.len() as u32);
        run.edit(self, 0);
        assert_eq!(self.ensure_separated(turn, n, m, 0, 0, 0.0, run.shape, separate), Ok(Load::Built), "{}", run.name);
        if let Some(up) = run.up {
            self.state.loaded.as_mut().expect("a loaded world").controller.up = up;
        }
        for q in 0..run.quanta {
            if q > 0 {
                run.edit(self, q);
            }
            before(mover, pusher, q + 1);
            assert_eq!(
                self.state.step_separated(turn, n, m, 0, 0, 0.0, run.shape, mover, pusher, separate),
                Ok(()),
                "{} at quantum {}",
                run.name,
                q + 1
            );
            after(self, q + 1);
        }
    }

    pub(super) fn walk_flat<M: Mover>(
        &mut self,
        offset: f64,
        mover: &mut M,
        before: impl FnMut(&mut M, usize),
    ) -> FlatWalk {
        let run = flat_walk(offset);
        let mut x = run.bodies[0][0];
        let mut out = FlatWalk { short: Vec::new(), least: f64::INFINITY, airborne: 0 };
        self.drive(&run, mover, before, |law, q| {
            let b = law.body_at(0);
            let travel = b[0] - x;
            x = b[0];
            out.least = out.least.min(travel / STRIDE);
            if travel < STRIDE * (1.0 - 1.0e-6) {
                out.short.push(q);
            }
            if b[4] != 0.0 {
                out.airborne += 1;
            }
        });
        out
    }

    pub(super) fn driven_hashes<M: Mover, P: Pusher>(
        &mut self,
        run: &Run,
        mover: &mut M,
        pusher: &mut P,
        mut before: impl FnMut(&mut P, usize),
    ) -> Vec<String> {
        let mut out = Vec::new();
        let n = run.bodies.len();
        self.drive_pushed(run, mover, pusher, |_, p, q| before(p, q), |law, _| {
            let mut one = Lanes::new();
            one.bytes(&law.record_bytes(n));
            one.bytes(&law.snapshot());
            out.push(one.digest());
        });
        out
    }

    pub(super) fn driven_digests<M: Mover>(
        &mut self,
        run: &Run,
        mover: &mut M,
        span: &mut Lanes,
        mut before: impl FnMut(&mut M, usize),
    ) -> Vec<String> {
        let n = run.bodies.len();
        let mut quanta = Vec::with_capacity(run.quanta);
        self.drive(run, mover, |m, q| before(m, q), |law, _| {
            let records = law.record_bytes(n);
            let snap = law.snapshot();
            let mut one = Lanes::new();
            one.bytes(&records);
            one.bytes(&snap);
            quanta.push(one.digest());
            span.bytes(&records);
            span.bytes(&snap);
        });
        quanta
    }

    pub(super) fn replay<M: Mover, P: Pusher>(
        &mut self,
        run: &LawRun,
        mover: &mut M,
        pusher: &mut P,
        mut before: impl FnMut(&TestLaw, &mut P, usize),
        mut after: impl FnMut(&TestLaw, &mut P, usize),
    ) -> (Vec<String>, String) {
        self.replay_moved(
            run,
            mover,
            pusher,
            SEPARATE_DRIVEN,
            |law, _, p, q| before(law, p, q),
            |law, _, p, q| after(law, p, q),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn replay_moved<M: Mover, P: Pusher>(
        &mut self,
        run: &LawRun,
        mover: &mut M,
        pusher: &mut P,
        separate: bool,
        mut before: impl FnMut(&TestLaw, &mut M, &mut P, usize),
        mut after: impl FnMut(&TestLaw, &mut M, &mut P, usize),
    ) -> (Vec<String>, String) {
        let turn = self.next_turn();
        for (i, b) in run.bodies.iter().enumerate() {
            self.set_body(i, *b);
        }
        for (j, c) in run.colliders.iter().enumerate() {
            self.set_collider(j, *c);
        }
        self.set_heights(&run.heights);
        let (n, m) = (run.bodies.len() as u32, run.colliders.len() as u32);
        assert_eq!(
            self.ensure_separated(turn, n, m, run.rows, run.cols, run.cell, run.shape, separate),
            Ok(Load::Built),
            "{}",
            run.name
        );
        let mut lanes = Lanes::new();
        let mut quanta = Vec::with_capacity(run.quanta);
        let mut edits = run.edits.iter().peekable();
        for q in 1..=run.quanta {
            for &(first, last, body, actor) in &run.pins {
                if first <= q && q <= last {
                    self.pin_carried(body, actor);
                }
            }
            while let Some(&&(at, i, slot, value)) = edits.peek() {
                if at != q {
                    break;
                }
                self.set_slot(i, slot, value);
                edits.next();
            }
            before(self, mover, pusher, q);
            assert_eq!(
                self.state.step_separated(turn, n, m, run.rows, run.cols, run.cell, run.shape, mover, pusher, separate),
                Ok(()),
                "{} at quantum {q}",
                run.name
            );
            let records = self.record_bytes(run.bodies.len());
            let snap = self.snapshot();
            let mut one = Lanes::new();
            one.bytes(&records);
            one.bytes(&snap);
            quanta.push(one.digest());
            lanes.bytes(&records);
            lanes.bytes(&snap);
            after(self, mover, pusher, q);
        }
        (quanta, lanes.digest())
    }
}

pub(super) fn box_at(x: f64, y: f64, z: f64) -> [f64; BODY_STRIDE] {
    [x, y, z, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.25, 0.25, 0.25, 0.0]
}

pub(super) fn walker(x: f64, y: f64, z: f64, vx: f64, vz: f64) -> [f64; BODY_STRIDE] {
    [x, y, z, vx, 0.0, vz, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.25, 0.25, 0.25, 1.0]
}

pub(super) fn slab(min_x: f64, max_x: f64, min_y: f64, max_y: f64, min_z: f64, max_z: f64) -> [f64; COLLIDER_STRIDE] {
    [min_x, max_x, min_y, max_y, min_z, max_z, 0.0, 0.0, 0.0, 1.0]
}

pub(super) fn snap_f64(snap: &[u8], word: usize) -> f64 {
    let mut bytes = [0u8; 8];
    bytes.copy_from_slice(&snap[word * 8..word * 8 + 8]);
    f64::from_le_bytes(bytes)
}

pub(super) struct SnapPair {
    pub(super) first: (u32, u32),
    pub(super) second: (u32, u32),
    pub(super) points: usize,
    pub(super) bytes: Vec<u8>,
}

pub(super) fn snap_pairs(snap: &[u8], bodies: usize) -> Vec<SnapPair> {
    let mut w = bodies * 15;
    let count = snap_f64(snap, w) as usize;
    w += 1;
    let mut out = Vec::new();
    for _ in 0..count {
        let points = snap_f64(snap, w + 4) as usize;
        out.push(SnapPair {
            first: (snap_f64(snap, w) as u32, snap_f64(snap, w + 1) as u32),
            second: (snap_f64(snap, w + 2) as u32, snap_f64(snap, w + 3) as u32),
            points,
            bytes: snap[(w + 4) * 8..(w + 5 + points * 7) * 8].to_vec(),
        });
        w += 5 + points * 7;
    }
    out
}

pub(super) fn movement_words(m: &EffectiveCharacterMovement, collisions: &[CharacterCollision]) -> Vec<u64> {
    fn v(out: &mut Vec<u64>, v: Vector) {
        out.extend([v.x.to_bits(), v.y.to_bits(), v.z.to_bits()]);
    }
    let mut out = Vec::new();
    v(&mut out, m.translation);
    out.push(m.grounded as u64);
    out.push(m.is_sliding_down_slope as u64);
    out.push(collisions.len() as u64);
    for c in collisions {
        let (index, generation) = c.handle.into_raw_parts();
        out.extend([index as u64, generation as u64]);
        v(&mut out, c.character_pos.translation);
        let r = c.character_pos.rotation;
        out.extend([r.x.to_bits(), r.y.to_bits(), r.z.to_bits(), r.w.to_bits()]);
        v(&mut out, c.translation_applied);
        v(&mut out, c.translation_remaining);
        out.push(c.hit.time_of_impact.to_bits());
        v(&mut out, c.hit.witness1);
        v(&mut out, c.hit.witness2);
        v(&mut out, c.hit.normal1);
        v(&mut out, c.hit.normal2);
        out.push(c.hit.status as u64);
    }
    out
}

pub(super) struct Rapier;

impl Mover for Rapier {
    fn move_shape(
        &mut self,
        controller: &KinematicCharacterController,
        dt: f64,
        queries: &QueryPipeline,
        character_shape: &dyn Shape,
        character_pos: &Pose,
        desired_translation: Vector,
        collisions: &mut Vec<CharacterCollision>,
    ) -> EffectiveCharacterMovement {
        controller.move_shape(dt, queries, character_shape, character_pos, desired_translation, |hit| collisions.push(hit))
    }
}

pub(super) struct Unpatched;

impl Mover for Unpatched {
    fn move_shape(
        &mut self,
        controller: &KinematicCharacterController,
        dt: f64,
        queries: &QueryPipeline,
        character_shape: &dyn Shape,
        character_pos: &Pose,
        desired_translation: Vector,
        collisions: &mut Vec<CharacterCollision>,
    ) -> EffectiveCharacterMovement {
        Controller::<false, false>(controller).move_shape(dt, queries, character_shape, character_pos, desired_translation, |hit| collisions.push(hit))
    }
}

pub(super) struct Today;

impl Mover for Today {
    fn move_shape(
        &mut self,
        controller: &KinematicCharacterController,
        dt: f64,
        queries: &QueryPipeline,
        character_shape: &dyn Shape,
        character_pos: &Pose,
        desired_translation: Vector,
        collisions: &mut Vec<CharacterCollision>,
    ) -> EffectiveCharacterMovement {
        Controller::<true, false>(controller).move_shape(dt, queries, character_shape, character_pos, desired_translation, |hit| collisions.push(hit))
    }
}

pub(super) struct Timed<M: Mover> {
    pub(super) inner: M,
    pub(super) spent: Duration,
    pub(super) calls: usize,
}

impl<M: Mover> Mover for Timed<M> {
    fn move_shape(
        &mut self,
        controller: &KinematicCharacterController,
        dt: f64,
        queries: &QueryPipeline,
        character_shape: &dyn Shape,
        character_pos: &Pose,
        desired_translation: Vector,
        collisions: &mut Vec<CharacterCollision>,
    ) -> EffectiveCharacterMovement {
        let start = Instant::now();
        let out = self.inner.move_shape(controller, dt, queries, character_shape, character_pos, desired_translation, collisions);
        self.spent += start.elapsed();
        self.calls += 1;
        out
    }
}

pub(super) struct Run {
    pub(super) name: String,
    pub(super) bodies: Vec<[f64; BODY_STRIDE]>,
    pub(super) colliders: Vec<[f64; COLLIDER_STRIDE]>,
    pub(super) quanta: usize,
    pub(super) shape: u32,
    pub(super) edits: Vec<(usize, usize, usize, f64)>,
    pub(super) up: Option<Vector>,
}

impl Run {
    pub(super) fn new(name: &str, bodies: Vec<[f64; BODY_STRIDE]>, colliders: Vec<[f64; COLLIDER_STRIDE]>, quanta: usize) -> Run {
        Run { name: name.to_string(), bodies, colliders, quanta, shape: 0, edits: Vec::new(), up: None }
    }

    pub(super) fn edit(&self, law: &mut TestLaw, q: usize) {
        for &(at, i, slot, v) in &self.edits {
            if at == q {
                law.set_slot(i, slot, v);
            }
        }
    }
}

pub(super) struct FlatWalk {
    pub(super) short: Vec<usize>,
    pub(super) least: f64,
    pub(super) airborne: usize,
}

pub(super) fn flat_walk(offset: f64) -> Run {
    Run::new(
        &format!("the flat walk at {offset:e}"),
        vec![walker(10.0 + offset, 0.26, 0.0 + offset, WALK, 0.0)],
        vec![slab(4.0 + offset, 80.0 + offset, -1.0, 0.0, -2.0 + offset, 6.0 + offset)],
        QUANTA_FLAT,
    )
}

pub(super) fn course() -> Vec<Run> {
    let floor = slab(-10.0, 60.0, -1.0, 0.0, -5.0, 5.0);
    let ramp44 = [10.35020615013476, 13.15020615013476, 0.3707527885240681, 1.070752788524068, -0.5, 0.5, 0.0, 0.0, 0.374606593415912, 0.9271838545667874];
    let ramp46 = [10.324290648761124, 13.124290648761125, 0.4139452908134623, 1.1139452908134624, -0.5, 0.5, 0.0, 0.0, 0.3907311284892737, 0.9205048534524404];
    let drop = |d: f64| vec![slab(-10.0, 12.0, -1.0, 0.0, -5.0, 5.0), slab(12.0, 60.0, -1.0 - d, -d, -5.0, 5.0)];
    let meet = |speed: f64| vec![walker(10.0, 0.26, 0.0, speed, 0.0), walker(12.0, 0.26, 0.0, -speed, 0.0)];
    vec![
        Run::new("course 5.1, the 0.29 step", vec![walker(10.0, 0.26, 0.0, WALK, 0.0)], vec![floor, slab(11.0, 20.0, 0.0, 0.29, -5.0, 5.0)], 480),
        Run::new("course 5.2, the 0.33 step", vec![walker(10.0, 0.26, 0.0, WALK, 0.0)], vec![floor, slab(11.0, 20.0, 0.0, 0.33, -5.0, 5.0)], 480),
        Run::new("course 5.3, the 44 degree slope", vec![walker(10.0, 0.26, 0.0, WALK, 0.0)], vec![floor, ramp44], 960),
        Run::new("course 5.4, the 46 degree slope", vec![walker(10.0, 0.26, 0.0, WALK, 0.0)], vec![floor, ramp46], 960),
        Run::new("course 5.5, the 0.19 drop", vec![walker(11.5, 0.26, 0.0, WALK, 0.0)], drop(0.19), 240),
        Run::new("course 5.6, the 0.22 drop", vec![walker(11.5, 0.26, 0.0, WALK, 0.0)], drop(0.22), 240),
        Run::new("course 5.7, feet 0.1 inside the floor", vec![walker(0.0, 0.16, 0.0, WALK, 0.0)], vec![floor], 1300),
        Run::new("course 5.8, centre 0.1 inside the floor", vec![walker(0.0, -0.1, 0.0, WALK, 0.0)], vec![floor], 4000),
        Run::new("course 5.9, walkers meeting at 1", meet(1.0), vec![floor], 192),
        Run::new("course 5.10, walkers meeting at 8", meet(8.0), vec![floor], 192),
    ]
}

pub(super) fn step_run(direction: usize, k: usize) -> Run {
    let (name, s, vx, vz) = STEP_DIRECTIONS[direction];
    let back = k as f64 * STRIDE / STEP_STARTS as f64;
    let (x, z) = match direction {
        0 => (0.0 - back, 0.0),
        1 => (back, 0.0),
        2 => (0.0, 0.0 - back),
        _ => (0.0, back),
    };
    Run::new(
        &format!("the 0.29 step {name} from start {k}"),
        vec![walker(x, 0.26, z, vx, vz)],
        vec![slab(-10.0, 10.0, -1.0, 0.0, -10.0, 10.0), slab(s[0], s[1], s[2], s[3], s[4], s[5])],
        STEP_QUANTA,
    )
}

pub(super) fn capsule_carry() -> (Run, [[f64; 3]; 2]) {
    let mut walker_box = walker(0.0, 0.3, 0.0, 0.0, 0.0);
    walker_box[DRIVEN] = 0.0;
    let crate_box = [1.1, 0.26, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.12, 0.2, 0.12, 0.0];
    let mut edits = vec![
        (41, 0, 3, 1.0),
        (41, 0, 5, 4.869862308973424e-20),
        (41, 0, DRIVEN, 1.0),
        (103, 1, DRIVEN, 3.0),
        (104, 0, 5, -1.5145179960926063e-11),
        (256, 0, 3, -1.0),
        (256, 0, 5, 2.577034723244152e-10),
    ];
    let put_down = [3.1436155842291598, 0.25, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0];
    for (slot, v) in put_down.iter().enumerate() {
        edits.push((259, 1, slot, *v));
    }
    edits.extend([(259, 1, DRIVEN, 0.0), (260, 0, 3, 0.0), (260, 0, 5, 0.0), (260, 0, DRIVEN, 0.0)]);
    let run = Run {
        name: "the capsule carry".to_string(),
        bodies: vec![walker_box, crate_box],
        colliders: vec![slab(-2.0, 1.6, -1.0, 0.0, -1.0, 1.0), slab(1.85, 6.0, -1.0, 0.0, -1.0, 1.0)],
        quanta: 262,
        shape: 1,
        edits,
        up: None,
    };
    let finals = [
        [3.135213727477656, 0.2557054694165416, 5.671878432180297e-12],
        [3.0131310282146035, 0.2431685875530545, 8.224034844550117e-12],
    ];
    (run, finals)
}

pub(super) struct LawRun {
    pub(super) name: String,
    pub(super) quanta: usize,
    pub(super) shape: u32,
    pub(super) rows: u32,
    pub(super) cols: u32,
    pub(super) cell: f64,
    pub(super) colliders: Vec<[f64; COLLIDER_STRIDE]>,
    pub(super) heights: Vec<f64>,
    pub(super) ids: Vec<String>,
    pub(super) bodies: Vec<[f64; BODY_STRIDE]>,
    pub(super) pins: Vec<(usize, usize, usize, usize)>,
    pub(super) edits: Vec<(usize, usize, usize, f64)>,
    pub(super) finals: Vec<[f64; BODY_STRIDE]>,
    pub(super) digest: String,
}

fn bit_word(word: &str) -> f64 {
    f64::from_bits(u64::from_str_radix(word, 16).unwrap_or_else(|e| panic!("{word} is not a bit pattern: {e}")))
}

fn bit_record<const N: usize>(words: &[&str]) -> [f64; N] {
    assert_eq!(words.len(), N, "a record of {N} values has {}", words.len());
    let mut out = [0.0; N];
    for (value, word) in out.iter_mut().zip(words) {
        *value = bit_word(word);
    }
    out
}

pub(super) fn planted(
    name: &str,
    ids: &[&str],
    bodies: Vec<[f64; BODY_STRIDE]>,
    colliders: Vec<[f64; COLLIDER_STRIDE]>,
    quanta: usize,
) -> LawRun {
    LawRun {
        name: name.to_string(),
        quanta,
        shape: 0,
        rows: 0,
        cols: 0,
        cell: 0.0,
        colliders,
        heights: Vec::new(),
        ids: ids.iter().map(|id| id.to_string()).collect(),
        bodies,
        pins: Vec::new(),
        edits: Vec::new(),
        finals: Vec::new(),
        digest: String::new(),
    }
}

fn parse_law_run(text: &str) -> LawRun {
    let mut run = planted("", &[], Vec::new(), Vec::new(), 0);
    let count = |word: &str| -> usize { word.parse().unwrap_or_else(|e| panic!("{word} is not a count: {e}")) };
    for line in text.lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        match words.first().copied() {
            Some("run") => {
                run.name = words[1].to_string();
                run.quanta = count(words[2]);
                run.shape = count(words[3]) as u32;
                run.rows = count(words[4]) as u32;
                run.cols = count(words[5]) as u32;
                run.cell = bit_word(words[6]);
            }
            Some("collider") => run.colliders.push(bit_record(&words[1..])),
            Some("heights") => run.heights = words[1..].iter().map(|w| bit_word(w)).collect(),
            Some("body") => {
                run.ids.push(words[1].to_string());
                run.bodies.push(bit_record(&words[2..]));
            }
            Some("pin") => run.pins.push((count(words[1]), count(words[2]), count(words[3]), count(words[4]))),
            Some("edit") => run.edits.push((count(words[1]), count(words[2]), count(words[3]), bit_word(words[4]))),
            Some("final") => run.finals.push(bit_record(&words[2..])),
            Some("digest") => run.digest = words[1].to_string(),
            None => {}
            Some(other) => panic!("a law run has no line that starts {other}"),
        }
    }
    assert!(run.edits.windows(2).all(|w| w[0].0 <= w[1].0), "{}: the edits are not in quantum order", run.name);
    run
}

pub(super) fn law_runs() -> Vec<LawRun> {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../fixtures/law-runs");
    let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("{dir}: {e}"))
        .map(|entry| entry.expect("a directory entry").path())
        .filter(|path| path.extension().is_some_and(|x| x == "txt"))
        .collect();
    files.sort();
    files
        .iter()
        .map(|path| parse_law_run(&std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))))
        .collect()
}

pub(super) fn law_run(name: &str) -> LawRun {
    law_runs()
        .into_iter()
        .find(|run| run.name == name)
        .unwrap_or_else(|| panic!("fixtures/law-runs/ has no run {name}"))
}

pub(super) struct Lanes(u32, u32);

impl Lanes {
    pub(super) fn new() -> Lanes {
        Lanes(0x811c_9dc5, 0x811c_9dc5)
    }

    pub(super) fn bytes(&mut self, data: &[u8]) {
        for (i, &byte) in data.iter().enumerate() {
            if i & 4 == 0 {
                self.0 = (self.0 ^ byte as u32).wrapping_mul(0x0100_0193);
            } else {
                self.1 = (self.1 ^ byte as u32).wrapping_mul(0x0100_0193);
            }
        }
    }

    pub(super) fn digest(&self) -> String {
        format!("{:08x}{:08x}", self.0, self.1)
    }
}

pub(super) fn parting(a: &[String], b: &[String]) -> Option<usize> {
    a.iter().zip(b.iter()).position(|(x, y)| x != y).map(|q| q + 1)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Routine {
    Rapier,
    Off,
    Linear,
    Law,
}

impl Pusher for Routine {
    fn push(
        &mut self,
        controller: &KinematicCharacterController,
        dt: f64,
        queries: &mut QueryPipelineMut,
        character_shape: &dyn Shape,
        character_mass: f64,
        collisions: &[CharacterCollision],
    ) {
        match self {
            Routine::Rapier => controller.solve_character_collision_impulses(dt, queries, character_shape, character_mass, collisions),
            Routine::Off => Impulses::<false>(controller).solve_character_collision_impulses(dt, queries, character_shape, character_mass, collisions),
            Routine::Linear => Impulses::<false>(controller).solve_character_collision_impulses(dt, queries, character_shape, character_mass, collisions),
            Routine::Law => Impulses::<true>(controller).solve_character_collision_impulses(dt, queries, character_shape, character_mass, collisions),
        }
    }
}

pub(super) fn velocities(set: &RigidBodySet) -> Vec<u64> {
    set.iter()
        .flat_map(|(_, b)| [b.linvel().x, b.linvel().y, b.linvel().z, b.angvel().x, b.angvel().y, b.angvel().z].map(f64::to_bits))
        .collect()
}

pub(super) fn mark(quanta: &mut Vec<usize>, q: usize) {
    if quanta.last() != Some(&q) {
        quanta.push(q);
    }
}

pub(super) struct Noted<P: Pusher> {
    pub(super) inner: P,
    pub(super) quantum: usize,
    pub(super) pushed: Vec<usize>,
}

impl<P: Pusher> Noted<P> {
    pub(super) fn new(inner: P) -> Noted<P> {
        Noted { inner, quantum: 0, pushed: Vec::new() }
    }
}

impl<P: Pusher> Pusher for Noted<P> {
    fn push(
        &mut self,
        controller: &KinematicCharacterController,
        dt: f64,
        queries: &mut QueryPipelineMut,
        character_shape: &dyn Shape,
        character_mass: f64,
        collisions: &[CharacterCollision],
    ) {
        let was = velocities(queries.bodies);
        self.inner.push(controller, dt, queries, character_shape, character_mass, collisions);
        if velocities(queries.bodies) != was {
            mark(&mut self.pushed, self.quantum);
        }
    }
}
