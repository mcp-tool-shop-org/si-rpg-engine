// T4 CCD evidence and S1 boundary/canonicalization/signature tests.
// Every test runs on an isolated `TestLaw` with zero shared global state.

use rapier3d_f64::prelude::*;

use super::{box_at, snap_f64, snap_pairs, TestLaw, FLOOR};
use crate::law::math::{bad, canon, canon_quat, QW, QX, QY, QZ, SCALE_BELOW};
use crate::law::signature::signature;
use crate::law::snapshot::push_f64;
use crate::law::switch::Load;
use crate::law::world_build::build_world;
use crate::law::DT;
use crate::{mode, Refusal, DRIVEN, HX, HY, HZ};

const HALF: f64 = 0.05;
const SLAB: f64 = 0.02;
const SPEED: f64 = 20.0;
const PHASES: usize = 7;
const QUANTA: usize = 64;

fn run_ccd(law: &mut TestLaw, falling: bool, phase: usize, substeps: Option<usize>) -> f64 {
    let turn = law.next_turn();
    let offset = (phase as f64 / PHASES as f64) * (SPEED * DT);
    let (pos, vel) = if falling {
        ([0.0, 1.0 + offset, 0.0], [0.0, -SPEED, 0.0])
    } else {
        ([-1.0 - offset, 0.0, 0.0], [SPEED, 0.0, 0.0])
    };
    let slab = if falling {
        [-2.0, 2.0, -SLAB, SLAB, -2.0, 2.0]
    } else {
        [-SLAB, SLAB, -20.0, 20.0, -2.0, 2.0]
    };
    let record = [
        pos[0], pos[1], pos[2], vel[0], vel[1], vel[2], 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, HALF, HALF, HALF, 0.0,
    ];
    law.set_body(0, record);
    law.set_collider(0, [slab[0], slab[1], slab[2], slab[3], slab[4], slab[5], 0.0, 0.0, 0.0, 1.0]);
    assert_eq!(law.solver_load(turn, 1, 1, 0, 0, 0.0, 0), 1);
    if let Some(n) = substeps {
        law.state.loaded.as_mut().unwrap().world.integration_parameters.max_ccd_substeps = n;
    }
    for _ in 0..QUANTA {
        assert_eq!(law.solver_step(turn, 1, 1, 0, 0, 0.0, 0), 1);
    }
    let b = law.body_at(0);
    if falling { b[1] } else { b[0] }
}

fn near(falling: bool, at: f64) -> bool {
    if falling { at > 0.0 } else { at < 0.0 }
}

#[test]
fn thin_fast_box_stays_on_the_near_side_as_the_law_builds_it() {
    let mut law = TestLaw::new();
    for falling in [true, false] {
        for phase in 0..PHASES {
            let at = run_ccd(&mut law, falling, phase, None);
            assert!(near(falling, at), "falling {falling} phase {phase}: ended at {at}, past the slab");
        }
    }
}

#[test]
fn thin_fast_box_passes_through_with_max_ccd_substeps_0() {
    let mut law = TestLaw::new();
    let mut far = Vec::new();
    for falling in [true, false] {
        for phase in 0..PHASES {
            let at = run_ccd(&mut law, falling, phase, Some(0));
            if !near(falling, at) {
                far.push((falling, phase, at));
            }
        }
    }
    println!("max_ccd_substeps 0: {} of {} runs passed through the slab: {:?}", far.len(), 2 * PHASES, far);
    assert!(!far.is_empty(), "with CCD off no run passed through, so the near-side test could not go red");
}

#[test]
fn a_mode_outside_0_to_3_is_refused_by_the_box_step_and_the_product_step() {
    let mut law = TestLaw::new();
    for good in [0.0, -0.0, 1.0, 2.0, 3.0] {
        assert!(mode(good).is_ok(), "{good} is a mode");
    }
    for wrong in [1.5, 4.0, f64::NAN, -1.0, 0.5, 2.5, f64::INFINITY, 1.0 + f64::EPSILON] {
        assert_eq!(mode(wrong), Err(Refusal::Mode), "{wrong} is not a mode");
        law.stack();
        law.set_slot(1, DRIVEN, wrong);
        assert_eq!(law.box_step(2, 1), 0, "the box step stepped mode {wrong}");
        assert_eq!(law.body_at(0)[1], 0.26, "the box step moved a body before refusing mode {wrong}");
        let turn = law.next_turn();
        assert_eq!(law.solver_load(turn, 2, 1, 0, 0, 0.0, 0), 0, "the product law loaded mode {wrong}");
        assert_eq!(law.solver_step(turn, 2, 1, 0, 0, 0.0, 0), 0, "the product law stepped mode {wrong}");
    }
    law.stack();
    let turn = law.next_turn();
    assert_eq!(law.solver_step(turn, 2, 1, 0, 0, 0.0, 0), 1);
    law.set_slot(1, DRIVEN, 1.5);
    assert_eq!(law.solver_step(turn, 2, 1, 0, 0, 0.0, 0), 0);
    assert_eq!(law.box_step(2, 1), 0);
}

#[test]
fn a_bad_mesh_is_refused_before_parry_builds_it_and_a_non_finite_snapshot_value_is_too() {
    let mut law = TestLaw::new();
    law.set_body(0, box_at(0.0, 1.0, 0.0));
    law.set_collider(0, FLOOR);
    let tri = [0.0, 0.0, 0.0, 4.0, 0.0, 0.0, 0.0, 0.0, 4.0];

    let sign_now = |law: &TestLaw, id: u32| {
        signature(&law.state.bodies, &law.state.colliders, &law.state.heights, &law.state.mesh, id, 1, 1, 0, 0, 0.0, 0)
    };

    law.fill_mesh(&tri, &[0, 1, 9]);
    let turn = law.next_turn();
    assert!(matches!(sign_now(&law, turn), Err(Refusal::Mesh)));
    assert_eq!(law.solver_load(turn, 1, 1, 0, 0, 0.0, 0), 0);

    law.fill_mesh(&tri, &[0, 1, 1]);
    let turn = law.next_turn();
    assert!(matches!(sign_now(&law, turn), Err(Refusal::Mesh)));
    assert_eq!(law.solver_load(turn, 1, 1, 0, 0, 0.0, 0), 0);

    let mut nan = tri;
    nan[1] = f64::NAN;
    law.fill_mesh(&nan, &[0, 1, 2]);
    let turn = law.next_turn();
    assert!(matches!(sign_now(&law, turn), Err(Refusal::NotFinite)));
    assert_eq!(law.solver_load(turn, 1, 1, 0, 0, 0.0, 0), 0);

    law.fill_mesh(&tri, &[0, 1, 2]);
    let turn = law.next_turn();
    let signed = sign_now(&law, turn).expect("a good triangle signs");
    law.fill_mesh(&tri, &[0, 1, 9]);
    assert!(matches!(
        build_world(&law.state.bodies, &law.state.colliders, &law.state.heights, &law.state.mesh, signed, true),
        Err(Refusal::Mesh)
    ));
    law.fill_mesh(&tri, &[0, 1, 2]);
    let turn = law.next_turn();
    let signed = sign_now(&law, turn).expect("a good triangle signs");
    law.fill_mesh(&tri, &[0, 0, 1]);
    assert!(matches!(
        build_world(&law.state.bodies, &law.state.colliders, &law.state.heights, &law.state.mesh, signed, true),
        Err(Refusal::Mesh)
    ));
    law.fill_mesh(&tri, &[0, 1, 2]);
    let turn = law.next_turn();
    let signed = sign_now(&law, turn).expect("a good triangle signs");
    law.fill_mesh(&nan, &[0, 1, 2]);
    assert!(matches!(
        build_world(&law.state.bodies, &law.state.colliders, &law.state.heights, &law.state.mesh, signed, true),
        Err(Refusal::NotFinite)
    ));

    law.fill_mesh(&tri, &[0, 1, 2]);
    let id = law.next_turn();
    assert_eq!(law.solver_load(id, 1, 1, 0, 0, 0.0, 0), 1);
    assert_eq!(law.solver_step(id, 1, 1, 0, 0, 0.0, 0), 1);

    let mut out = Vec::new();
    assert_eq!(push_f64(&mut out, f64::NAN), Err(Refusal::NotFinite));
    assert!(out.is_empty());
    assert!(push_f64(&mut out, 1.0).is_ok());
    assert_eq!(out.len(), 8);
}

#[test]
fn a_signed_zero_in_a_bound_or_a_height_is_the_same_world() {
    let mut law = TestLaw::new();
    law.stack();
    let turn = law.next_turn();
    assert_eq!(law.ensure(turn, 2, 1, 0, 0, 0.0, 0), Ok(Load::Built));
    let plus = law.snapshot();
    let mut floor = FLOOR;
    floor[3] = -0.0;
    law.set_collider(0, floor);
    let turn = law.next_turn();
    assert_eq!(law.ensure(turn, 2, 1, 0, 0, 0.0, 0), Ok(Load::Built));
    assert_eq!(law.snapshot(), plus);

    let run = |law: &mut TestLaw, turn: u32, flip: bool| -> Vec<u8> {
        law.stack();
        assert_eq!(law.ensure(turn, 2, 1, 0, 0, 0.0, 0), Ok(Load::Built));
        for q in 0..48 {
            if flip && q == 24 {
                let mut floor = FLOOR;
                floor[3] = -0.0;
                law.set_collider(0, floor);
            }
            assert_eq!(law.ensure(turn, 2, 1, 0, 0, 0.0, 0), Ok(Load::Kept), "quantum {q} rebuilt the world");
            assert_eq!(law.solver_step(turn, 2, 1, 0, 0, 0.0, 0), 1);
        }
        law.snapshot()
    };
    let t1 = law.next_turn();
    let whole = run(&mut law, t1, false);
    let t2 = law.next_turn();
    let flipped = run(&mut law, t2, true);
    assert_eq!(flipped, whole);

    law.set_body(0, box_at(0.5, 0.26, 0.5));
    law.set_heights(&[0.0, 0.0, 0.0, 0.0]);
    let turn = law.next_turn();
    assert_eq!(law.ensure(turn, 1, 0, 2, 2, 1.0, 0), Ok(Load::Built));
    assert_eq!(law.solver_step(turn, 1, 0, 2, 2, 1.0, 0), 1);
    law.set_heights(&[0.0, -0.0, 0.0, -0.0]);
    assert_eq!(law.ensure(turn, 1, 0, 2, 2, 1.0, 0), Ok(Load::Kept));
    law.stack();
    let turn = law.next_turn();
    assert_eq!(law.ensure(turn, 2, 1, 0, 0, 0.0, 0), Ok(Load::Built));
    assert_eq!(law.ensure(turn, 2, 1, 0, 0, -0.0, 0), Ok(Load::Kept));
}

#[test]
fn removal_history_decides_rapier_handles_and_a_drop_carries_it_into_the_snapshot() {
    let mut law = TestLaw::new();
    let mut world = PhysicsWorld::new();
    let (body, first) = world.insert(
        RigidBodyBuilder::dynamic().build(),
        ColliderBuilder::cuboid(0.5, 0.5, 0.5).build(),
    );
    assert!(world.remove_body(body).is_some());
    let (_, again) = world.insert(
        RigidBodyBuilder::dynamic().build(),
        ColliderBuilder::cuboid(0.5, 0.5, 0.5).build(),
    );
    let (i1, g1) = first.into_raw_parts();
    let (i2, g2) = again.into_raw_parts();
    assert_eq!(i1, i2, "the slot is reused");
    assert_ne!(g1, g2, "the generation records the removal");

    law.stack();
    let turn = law.next_turn();
    assert_eq!(law.ensure(turn, 2, 1, 0, 0, 0.0, 0), Ok(Load::Built));
    for _ in 0..8 {
        assert_eq!(law.solver_step(turn, 2, 1, 0, 0, 0.0, 0), 1);
    }
    let before: Vec<(u32, u32)> = snap_pairs(&law.snapshot(), 2)
        .iter()
        .flat_map(|p| [p.first, p.second])
        .collect();
    assert!(before.iter().all(|&(_, g)| g == 0), "a fresh build: every generation is 0, {before:?}");
    law.set_slot(1, DRIVEN, 3.0);
    assert_eq!(law.ensure(turn, 2, 1, 0, 0, 0.0, 0), Ok(Load::Switched), "a carry switches in place");
    assert_eq!(law.solver_step(turn, 2, 1, 0, 0, 0.0, 0), 1);
    law.set_slot(1, DRIVEN, 0.0);
    assert_eq!(law.ensure(turn, 2, 1, 0, 0, 0.0, 0), Ok(Load::Switched), "a release switches in place");
    for _ in 0..8 {
        assert_eq!(law.solver_step(turn, 2, 1, 0, 0, 0.0, 0), 1);
    }
    let pairs = snap_pairs(&law.snapshot(), 2);
    assert!(pairs.iter().any(|p| p.points > 0), "the stack has contact points");
    let keys: Vec<((u32, u32), (u32, u32))> = pairs.iter().map(|p| (p.first, p.second)).collect();
    assert!(keys.contains(&((1, 0), (2, 1))), "the dropped box's pair carries generation 1: {keys:?}");
    assert!(keys.contains(&((0, 0), (1, 0))), "the untouched pair keeps generation 0: {keys:?}");
}

#[test]
fn an_infinity_in_a_pose_or_a_velocity_is_refused() {
    let mut law = TestLaw::new();
    for (slot, v) in [
        (0, f64::INFINITY),
        (1, f64::NEG_INFINITY),
        (2, f64::INFINITY),
        (3, f64::INFINITY),
        (4, f64::NEG_INFINITY),
        (5, f64::INFINITY),
        (10, f64::INFINITY),
    ] {
        law.stack();
        law.set_slot(0, slot, v);
        let turn = law.next_turn();
        assert_eq!(law.solver_load(turn, 2, 1, 0, 0, 0.0, 0), 0, "loaded {v} in slot {slot}");
        assert_eq!(law.solver_step(turn, 2, 1, 0, 0, 0.0, 0), 0, "stepped {v} in slot {slot}");
    }
    for (slot, v) in [(3, f64::INFINITY), (4, f64::NEG_INFINITY), (0, f64::INFINITY)] {
        law.stack();
        let turn = law.next_turn();
        assert_eq!(law.solver_step(turn, 2, 1, 0, 0, 0.0, 0), 1);
        law.set_slot(0, slot, v);
        assert_eq!(law.solver_step(turn, 2, 1, 0, 0, 0.0, 0), 0, "stepped {v} in slot {slot} on a running world");
    }
    assert!(bad(f64::INFINITY) && bad(f64::NEG_INFINITY) && bad(f64::NAN) && !bad(f64::MAX) && !bad(-0.0));
}

fn is_unit(q: (f64, f64, f64, f64)) -> bool {
    let (x, y, z, w) = q;
    let n = x * x + y * y + z * z + w * w;
    (n - 1.0).abs() <= 8.0 * f64::EPSILON
        && w.is_sign_positive()
        && [x, y, z, w].iter().all(|c| c.is_finite() && !(*c == 0.0 && c.is_sign_negative()))
}

fn unscaled(x: f64, y: f64, z: f64, w: f64) -> (f64, f64, f64, f64) {
    let n = (x * x + y * y + z * z + w * w).sqrt();
    let (mut x, mut y, mut z, mut w) = (canon(x / n), canon(y / n), canon(z / n), canon(w / n));
    if w.is_sign_negative() {
        x = canon(-x);
        y = canon(-y);
        z = canon(-z);
        w = canon(-w);
    }
    (x, y, z, w)
}

struct Xorshift(u64);

impl Xorshift {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn unit(&mut self) -> f64 {
        ((self.next() >> 11) as f64) / ((1u64 << 52) as f64) - 1.0
    }
}

fn cq(q: (f64, f64, f64, f64)) -> (f64, f64, f64, f64) {
    canon_quat(q.0, q.1, q.2, q.3).unwrap()
}

fn bits(q: (f64, f64, f64, f64)) -> [u64; 4] {
    [q.0.to_bits(), q.1.to_bits(), q.2.to_bits(), q.3.to_bits()]
}

#[test]
fn canon_quat_refuses_a_non_finite_component_and_all_zeros() {
    for v in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        for k in 0..4 {
            let mut q = [0.0, 0.0, 0.0, 1.0];
            q[k] = v;
            assert_eq!(canon_quat(q[0], q[1], q[2], q[3]), Err(Refusal::Quaternion), "{v} at {k}");
        }
    }
    for signs in 0..16u32 {
        let z = |bit: u32| if signs & (1 << bit) != 0 { -0.0 } else { 0.0 };
        assert_eq!(canon_quat(z(0), z(1), z(2), z(3)), Err(Refusal::Quaternion));
    }
}

#[test]
fn canon_quat_normalizes_components_whose_squares_overflow_or_underflow() {
    for v in [1.34e154, 1.4e154, 1.0e200, 1.0e300, f64::MAX, 1.0e-160, 1.0e-200, 1.0e-310, f64::MIN_POSITIVE, 5.0e-324] {
        assert_eq!(cq((v, 0.0, 0.0, 0.0)), (1.0, 0.0, 0.0, 0.0), "({v}, 0, 0, 0)");
        assert_eq!(cq((0.0, 0.0, 0.0, -v)), (0.0, 0.0, 0.0, 1.0), "(0, 0, 0, -{v})");
        assert_eq!(cq((v, v, v, v)), (0.5, 0.5, 0.5, 0.5), "({v}, {v}, {v}, {v})");
        assert_eq!(cq((v, -v, v, -v)), (-0.5, 0.5, -0.5, 0.5), "({v}, -{v}, {v}, -{v})");
        for q in [(v, 0.0, 0.0, v), (-v, v, 0.0, 0.0), (v, v * 0.5, v * 0.25, v * 0.125), (0.0, v, -v * 0.75, 0.0)] {
            assert!(is_unit(cq(q)), "{q:?} gave {:?}", cq(q));
        }
    }
    assert_eq!(cq((1.0e300, 1.0, 0.0, 0.0)), (1.0, 1.0 / 1.0e300, 0.0, 0.0));
}

#[test]
fn canon_quat_in_range_is_the_unscaled_formula_bit_for_bit() {
    let mut rng = Xorshift(0x9e3779b97f4a7c15);
    let mut scaled = 0;
    for i in 0..200_000 {
        let e = [1.0, 1.0e-3, 1.0e3, 1.0e-100, 1.0e100][i % 5];
        let q = (rng.unit() * e, rng.unit() * e, rng.unit() * e, rng.unit() * e);
        let s = q.0 * q.0 + q.1 * q.1 + q.2 * q.2 + q.3 * q.3;
        if !(s.is_finite() && s >= SCALE_BELOW) {
            scaled += 1;
            continue;
        }
        assert_eq!(bits(cq(q)), bits(unscaled(q.0, q.1, q.2, q.3)), "{q:?}");
    }
    assert!(scaled < 10, "{scaled} of the sweep left the range");
}

#[test]
fn canon_quat_is_not_idempotent_and_iterating_does_not_settle() {
    let mut rng = Xorshift(0x2545f4914f6cdd1d);
    let mut second = 0;
    let mut third = 0;
    for _ in 0..200_000 {
        let once = cq((rng.unit(), rng.unit(), rng.unit(), rng.unit()));
        assert!(is_unit(once));
        let twice = cq(once);
        let thrice = cq(twice);
        if bits(twice) != bits(once) {
            second += 1;
        }
        if bits(thrice) != bits(twice) {
            third += 1;
        }
    }
    println!("canon_quat over 200000 inputs: {second} moved under a second application, {third} under a third");
    assert!(second > 0, "a second application moved nothing, so the contract's premise is gone");
    assert!(third > 0, "a third application moved nothing: iterating settled");
}

#[test]
fn a_record_reloaded_through_build_world_may_differ_in_the_last_bits_of_its_quaternion() {
    let mut law = TestLaw::new();
    let mut rng = Xorshift(0x5851f42d4c957f2d);
    let mut moved = 0;
    for _ in 0..64 {
        let saved = cq((rng.unit(), rng.unit(), rng.unit(), rng.unit()));
        let mut record = box_at(0.0, 2.0, 0.0);
        record[QX] = saved.0;
        record[QY] = saved.1;
        record[QZ] = saved.2;
        record[QW] = saved.3;
        law.set_body(0, record);
        law.set_collider(0, FLOOR);
        let turn = law.next_turn();
        assert_eq!(law.ensure(turn, 1, 1, 0, 0, 0.0, 0), Ok(Load::Built));
        let snap = law.snapshot();
        let reloaded = (snap_f64(&snap, 6), snap_f64(&snap, 7), snap_f64(&snap, 8), snap_f64(&snap, 9));
        assert_eq!(bits(reloaded), bits(cq(cq(saved))), "the load canonicalizes the record, and the snapshot canonicalizes its output");
        for (a, b) in bits(reloaded).iter().zip(bits(saved).iter()) {
            assert!(a.abs_diff(*b) <= 4, "{reloaded:?} is more than last bits from {saved:?}");
        }
        if bits(reloaded) != bits(saved) {
            moved += 1;
        }
    }
    println!("{moved} of 64 records came back from build_world with other last bits");
    assert!(moved > 0);
}

#[test]
fn colliding_half_extents_reload_the_world() {
    let mut law = TestLaw::new();
    let fold = |values: &[f64]| {
        values.iter().fold(0xcbf29ce484222325u64, |h, v| h.wrapping_mul(0x100000001b3).wrapping_add(v.to_bits()))
    };
    let a = [0.5, 0.5, 0.25];
    let b = [0.5000000000000001, 0.49993896484372585, 0.25];
    assert_ne!(bits((a[0], a[1], a[2], 0.0)), bits((b[0], b[1], b[2], 0.0)));
    assert_eq!(fold(&a), fold(&b), "the premise: the old fold collides on these");

    let with = |law: &mut TestLaw, half: [f64; 3]| {
        let mut record = box_at(0.0, 1.0, 0.0);
        record[HX] = half[0];
        record[HY] = half[1];
        record[HZ] = half[2];
        law.set_body(0, record);
        law.set_collider(0, FLOOR);
    };
    with(&mut law, b);
    let t1 = law.next_turn();
    assert_eq!(law.ensure(t1, 1, 1, 0, 0, 0.0, 0), Ok(Load::Built));
    let fresh = law.snapshot();

    with(&mut law, a);
    let t2 = law.next_turn();
    assert_eq!(law.ensure(t2, 1, 1, 0, 0, 0.0, 0), Ok(Load::Built));
    for _ in 0..16 {
        assert_eq!(law.solver_step(t2, 1, 1, 0, 0, 0.0, 0), 1);
    }
    with(&mut law, b);
    assert_eq!(law.ensure(t2, 1, 1, 0, 0, 0.0, 0), Ok(Load::Built), "a world whose geometry changed was kept");
    assert_eq!(law.snapshot(), fresh, "the rebuilt world is not the one those half-extents build");
}

#[test]
fn independent_law_state_instances_step_concurrently_without_shared_globals() {
    let handles: Vec<_> = (0..4)
        .map(|id| {
            std::thread::spawn(move || {
                let mut law = TestLaw::new();
                law.set_body(0, box_at(0.0, 0.26 + (id as f64) * 0.2, 0.0));
                law.set_collider(0, FLOOR);
                assert_eq!(law.ensure(10 + id, 1, 1, 0, 0, 0.0, 0), Ok(Load::Built));
                for _ in 0..32 {
                    assert_eq!(law.solver_step(10 + id, 1, 1, 0, 0, 0.0, 0), 1);
                }
                (law.rebuilds(), law.snapshot())
            })
        })
        .collect();
    let results: Vec<(u32, Vec<u8>)> = handles.into_iter().map(|h| h.join().unwrap()).collect();
    for (rebuilds, snap) in &results {
        assert_eq!(*rebuilds, 1);
        assert!(!snap.is_empty());
    }
    assert_ne!(results[0].1, results[1].1);
}
