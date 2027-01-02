// F1 in-place mode switches, #71 simultaneous pick-up/drop ordering,
// and dispatch 128 solver-group unit tests.

use rapier3d_f64::parry::query::details::ShapeCastOptions;
use rapier3d_f64::parry::shape::ShapeType;
use rapier3d_f64::prelude::*;

use super::{box_at, snap_f64, snap_pairs, TestLaw, FLOOR};
use crate::law::math::{quat_from_body, WX, WY, WZ};
use crate::law::switch::{held, to_driven, to_dynamic, Load};
use crate::law::world_build::{body_for, body_solver_groups, dynamic_sleep, solver_grouped};
use crate::law::SEPARATE_DRIVEN;
use crate::{BODY_STRIDE, DRIVEN, HX, HY, HZ};

#[test]
fn a_mode_change_switches_in_place_and_only_a_build_counts() {
    let mut law = TestLaw::new();
    law.stack();
    let turn = law.next_turn();
    let before = law.rebuilds();
    assert_eq!(law.ensure(turn, 2, 1, 0, 0, 0.0, 0), Ok(Load::Built));
    assert_eq!(law.rebuilds(), before.wrapping_add(1), "the load is one build");
    let expected = [
        (1.0, Load::Switched),
        (2.0, Load::Kept),
        (0.0, Load::Switched),
        (3.0, Load::Switched),
        (0.0, Load::Switched),
        (2.0, Load::Switched),
        (3.0, Load::Switched),
        (0.0, Load::Switched),
    ];
    for (mode, load) in expected {
        law.set_slot(1, DRIVEN, mode);
        assert_eq!(law.ensure(turn, 2, 1, 0, 0, 0.0, 0), Ok(load), "mode {mode}");
        for _ in 0..4 {
            assert_eq!(law.solver_step(turn, 2, 1, 0, 0, 0.0, 0), 1, "mode {mode}");
        }
    }
    assert_eq!(law.rebuilds(), before.wrapping_add(1), "a switch built a world");
    law.set_collider(0, [-4.0, 4.0, -1.0, 0.0, -4.0, 3.5, 0.0, 0.0, 0.0, 1.0]);
    assert_eq!(law.ensure(turn, 2, 1, 0, 0, 0.0, 0), Ok(Load::Built));
    assert_eq!(law.rebuilds(), before.wrapping_add(2));
    let turn2 = law.next_turn();
    assert_eq!(law.ensure(turn2, 2, 1, 0, 0, 0.0, 0), Ok(Load::Built));
    assert_eq!(law.rebuilds(), before.wrapping_add(3));
}

fn sleeping_stack_and_box(law: &mut TestLaw, turn: u32) {
    law.set_body(0, box_at(0.0, 0.26, 0.0));
    law.set_body(1, box_at(0.0, 0.77, 0.0));
    law.set_body(2, box_at(2.0, 0.26, 0.0));
    law.set_collider(0, FLOOR);
    assert_eq!(law.ensure(turn, 3, 1, 0, 0, 0.0, 0), Ok(Load::Built));
    for _ in 0..160 {
        assert_eq!(law.solver_step(turn, 3, 1, 0, 0, 0.0, 0), 1);
    }
    let snap = law.snapshot();
    for i in 0..3 {
        assert_eq!(snap_f64(&snap, i * 15 + 14), 1.0, "box {i} sleeps before the switch");
    }
}

fn stack_state(snap: &[u8]) -> (Vec<u8>, Vec<Vec<u8>>) {
    let bodies = snap[..2 * 15 * 8].to_vec();
    let pairs = snap_pairs(snap, 3)
        .into_iter()
        .filter(|p| p.first.0 <= 2 && p.second.0 <= 2)
        .map(|p| p.bytes)
        .collect();
    (bodies, pairs)
}

#[test]
fn an_untouched_sleeping_stack_keeps_its_sleep_and_warm_start_through_a_switch() {
    let mut law = TestLaw::new();
    let t1 = law.next_turn();
    sleeping_stack_and_box(&mut law, t1);
    let (bodies, pairs) = stack_state(&law.snapshot());
    assert_eq!(pairs.len(), 2, "the stack rests on its two pairs");
    law.set_slot(2, DRIVEN, 1.0);
    assert_eq!(law.ensure(t1, 3, 1, 0, 0, 0.0, 0), Ok(Load::Switched));
    assert_eq!(stack_state(&law.snapshot()), (bodies.clone(), pairs.clone()), "the switch touched the stack");
    assert_eq!(law.solver_step(t1, 3, 1, 0, 0, 0.0, 0), 1);
    assert_eq!(stack_state(&law.snapshot()), (bodies.clone(), pairs.clone()), "the quantum of the switch touched the stack");

    let t2 = law.next_turn();
    law.set_slot(2, DRIVEN, 0.0);
    sleeping_stack_and_box(&mut law, t2);
    assert_eq!(stack_state(&law.snapshot()), (bodies.clone(), pairs.clone()), "the same run reached the same stack");
    law.set_slot(2, DRIVEN, 1.0);
    let t3 = law.next_turn();
    assert_eq!(law.solver_step(t3, 3, 1, 0, 0, 0.0, 0), 1);
    let (rebuilt_bodies, rebuilt_pairs) = stack_state(&law.snapshot());
    assert_ne!(rebuilt_bodies, bodies, "a rebuild left the stack's sleep as it was, so this check could not go red");
    assert_ne!(rebuilt_pairs, pairs, "a rebuild left the stack's warm start as it was, so this check could not go red");
    let snap = law.snapshot();
    assert_eq!(snap_f64(&snap, 14), 0.0, "the rebuild woke the lower box");
}

#[test]
fn a_picked_up_body_leaves_the_queries_at_once_and_a_dropped_one_enters_them_at_the_step() {
    let mut law = TestLaw::new();
    let here = Vector::new(0.0, 0.26, 0.0);
    law.set_body(0, box_at(0.0, 0.26, 0.0));
    law.set_collider(0, FLOOR);
    let turn = law.next_turn();
    assert_eq!(law.ensure(turn, 1, 1, 0, 0, 0.0, 0), Ok(Load::Built));
    for _ in 0..8 {
        assert_eq!(law.solver_step(turn, 1, 1, 0, 0, 0.0, 0), 1);
    }
    assert_eq!(law.bodies_found_at(here), 1, "the box is in the queries");
    law.set_slot(0, DRIVEN, 3.0);
    assert_eq!(law.ensure(turn, 1, 1, 0, 0, 0.0, 0), Ok(Load::Switched));
    assert_eq!(law.bodies_found_at(here), 0, "a picked-up body is in the queries before the step");
    assert_eq!(law.solver_step(turn, 1, 1, 0, 0, 0.0, 0), 1);
    assert_eq!(law.bodies_found_at(here), 0);
    law.set_body(0, box_at(0.0, 0.26, 0.0));
    assert_eq!(law.ensure(turn, 1, 1, 0, 0, 0.0, 0), Ok(Load::Switched));
    assert_eq!(law.bodies_found_at(here), 0, "a dropped body is in the queries before its step");
    assert_eq!(law.solver_step(turn, 1, 1, 0, 0, 0.0, 0), 1);
    assert_eq!(law.bodies_found_at(here), 1, "the step's broad phase took the dropped body in");
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Role {
    PickedUp,
    Dropped,
}

const DROPPED_FACE: f64 = 3.0 - 0.25 - 0.1;

#[derive(Clone, Debug, PartialEq)]
struct Seen {
    footprint: Vec<Role>,
    old_place: Option<(Role, f64)>,
    new_place: Option<(Role, f64)>,
    both: Option<(Role, f64)>,
}

fn seen(law: &TestLaw, dropped: usize, was: RigidBodyHandle, footprint: Aabb) -> Seen {
    let loaded = law.state.loaded.as_ref().expect("a loaded world");
    let world = &loaded.world;
    let query = world.broad_phase.as_query_pipeline(
        world.narrow_phase.query_dispatcher(),
        &world.bodies,
        &world.colliders,
        QueryFilter::exclude_fixed(),
    );
    let role = |co: &Collider| -> Role {
        match co.parent() {
            Some(parent) if Some(parent) == loaded.handles[dropped] => Role::Dropped,
            Some(parent) if parent == was => Role::PickedUp,
            other => panic!("a query found the collider of body {other:?}, which is neither body of the scene"),
        }
    };
    let probe = SharedShape::cuboid(0.1, 0.1, 0.1);
    let cast = |from: f64, to: f64| -> Option<(Role, f64)> {
        let start = Pose::from_translation(Vector::new(from, 0.25, 0.0));
        let travel = Vector::new(to - from, 0.0, 0.0);
        query
            .cast_shape(&start, travel, &*probe, ShapeCastOptions::with_max_time_of_impact(1.0))
            .map(|(handle, hit)| (role(&world.colliders[handle]), from + hit.time_of_impact * (to - from)))
    };
    Seen {
        footprint: query.intersect_aabb_conservative(footprint).map(|(_, co)| role(co)).collect(),
        old_place: cast(-1.0, 1.0),
        new_place: cast(2.0, 4.0),
        both: cast(-1.0, 4.0),
    }
}

fn pick_and_drop_scene(law: &mut TestLaw, turn: u32, picked: usize, dropped: usize) -> (RigidBodyHandle, ColliderHandle, Aabb) {
    law.set_body(picked, box_at(0.0, 0.26, 0.0));
    let mut carried = box_at(3.0, 0.26, 0.0);
    carried[DRIVEN] = 3.0;
    law.set_body(dropped, carried);
    law.set_collider(0, FLOOR);
    assert_eq!(law.ensure(turn, 2, 1, 0, 0, 0.0, 0), Ok(Load::Built));
    for _ in 0..8 {
        assert_eq!(law.solver_step(turn, 2, 1, 0, 0, 0.0, 0), 1);
    }
    let b = law.body_at(picked);
    let footprint = Aabb::from_half_extents(Vector::new(b[0], b[1], b[2]), Vector::new(b[HX], b[HY], b[HZ]));
    let (handle, collider) = held(law.state.loaded.as_ref().expect("a loaded world"), picked).expect("the resting body");
    (handle, collider, footprint)
}

#[test]
fn a_body_put_down_as_another_is_picked_up_enters_the_queries_at_the_step_in_either_record_order() {
    let mut law = TestLaw::new();
    let mut orders = Vec::new();
    for (picked, dropped) in [(0, 1), (1, 0)] {
        let turn = law.next_turn();
        let (was, freed, footprint) = pick_and_drop_scene(&mut law, turn, picked, dropped);
        let resting = seen(&law, dropped, was, footprint);
        law.set_slot(picked, DRIVEN, 3.0);
        law.set_slot(dropped, DRIVEN, 0.0);
        assert_eq!(law.ensure(turn, 2, 1, 0, 0, 0.0, 0), Ok(Load::Switched), "picked-up body {picked}");
        let taken = law.collider_of(dropped).into_raw_parts().0 == freed.into_raw_parts().0;
        let before = seen(&law, dropped, was, footprint);
        assert_eq!(law.solver_step(turn, 2, 1, 0, 0, 0.0, 0), 1);
        let after = seen(&law, dropped, was, footprint);
        println!("body {picked} picked up and body {dropped} put down: at rest {resting:?}; the drop took the freed slot: {taken}; before the step {before:?}; after it {after:?}");
        orders.push((picked, resting, taken, before, after));
    }
    for (picked, resting, taken, before, after) in &orders {
        assert_eq!(resting.footprint, vec![Role::PickedUp], "picked-up body {picked}: at rest, the query over its footprint did not find it, so the check could not go red");
        assert!(!before.footprint.contains(&Role::Dropped), "picked-up body {picked}: before the step, the query over its old footprint found the dropped body: {before:?}");
        assert!(!taken, "picked-up body {picked}: the drop took the collider slot the pick-up freed in its quantum");
        assert_eq!(*before, Seen { footprint: vec![], old_place: None, new_place: None, both: None }, "picked-up body {picked}: the queries found a body before the step");
        assert!(after.footprint.is_empty() && after.old_place.is_none(), "picked-up body {picked}: after the step, a query found a body where the picked-up body was: {after:?}");
        for hit in [after.new_place, after.both] {
            assert!(hit.is_some_and(|(role, x)| role == Role::Dropped && (x - DROPPED_FACE).abs() < 1.0e-6), "picked-up body {picked}: after the step, the dropped body is not hit at its face: {after:?}");
        }
    }
    assert_eq!(orders[0].3, orders[1].3, "the two record orders see different bodies before the step");
    assert_eq!(orders[0].4, orders[1].4, "the two record orders see different bodies after the step");

    let turn = law.next_turn();
    let (was, freed, footprint) = pick_and_drop_scene(&mut law, turn, 0, 1);
    law.set_slot(0, DRIVEN, 3.0);
    assert_eq!(law.ensure(turn, 2, 1, 0, 0, 0.0, 0), Ok(Load::Switched));
    law.set_slot(1, DRIVEN, 0.0);
    assert_eq!(law.ensure(turn, 2, 1, 0, 0, 0.0, 0), Ok(Load::Switched));
    let (slot, generation) = law.collider_of(1).into_raw_parts();
    let (freed_slot, freed_generation) = freed.into_raw_parts();
    let aliased = seen(&law, 1, was, footprint);
    println!("the pick-up switched before the drop: the dropped body's collider is at slot {slot} generation {generation}, the freed one at slot {freed_slot} generation {freed_generation}; before the step {aliased:?}");
    assert!(slot == freed_slot && generation != freed_generation, "the drop did not take the freed slot at a new generation, so the check could not go red");
    assert_eq!(aliased.footprint, vec![Role::Dropped], "the old footprint did not find the dropped body, so the check could not go red");
    assert_eq!(aliased.old_place, None, "a cast through the picked-up body's old place alone hit a body");
    assert_eq!(aliased.new_place, None, "a cast through the dropped body's place alone found it before the step, which has no leaf for it yet");
    assert!(aliased.both.is_some_and(|(role, x)| role == Role::Dropped && (x - DROPPED_FACE).abs() < 1.0e-6), "a cast crossing both places hit elsewhere than the dropped body's face: {aliased:?}");
}

fn to_dynamic_velocities_first(body: &mut RigidBody, b: &[f64; BODY_STRIDE], rotation: Rotation) {
    body.set_linvel(Vector::new(b[3], b[4], b[5]), false);
    body.set_angvel(Vector::new(b[WX], b[WY], b[WZ]), false);
    body.set_body_type(RigidBodyType::Dynamic, false);
    body.lock_rotations(false, false);
    body.set_additional_mass_properties(MassProperties::default(), false);
    body.set_rotation(rotation, false);
    dynamic_sleep(body.activation_mut());
    body.wake_up(true);
}

fn keeps_record_velocity(apply: fn(&mut RigidBody, &[f64; BODY_STRIDE], Rotation)) -> bool {
    let mut record = box_at(0.0, 1.0, 0.0);
    record[3] = 0.5;
    record[4] = 0.75;
    record[5] = -0.25;
    record[WX] = 0.125;
    record[WY] = -0.5;
    record[WZ] = 0.25;
    let Ok((mut body, _)) = body_for(&record, true, 0, SEPARATE_DRIVEN) else {
        return false;
    };
    let Ok(rotation) = quat_from_body(&record) else {
        return false;
    };
    apply(&mut body, &record, rotation);
    body.is_dynamic() && body.linvel() == Vector::new(0.5, 0.75, -0.25) && body.angvel() == Vector::new(0.125, -0.5, 0.25)
}

#[test]
fn driven_and_dynamic_solver_groups_exclude_each_other_and_the_handle_stays() {
    let driven = body_solver_groups(true);
    let dynamic = body_solver_groups(false);
    let floor = InteractionGroups::all();
    assert!(!driven.test(dynamic) && !dynamic.test(driven), "a driven body still solves with a dynamic body");
    assert!(driven.test(floor) && floor.test(driven), "a driven body no longer solves with a static");
    assert!(dynamic.test(floor) && floor.test(dynamic), "a dynamic body no longer solves with a static");
    assert!(driven.test(driven), "two driven bodies no longer solve");
    assert!(dynamic.test(dynamic), "two dynamic bodies no longer solve");

    let mut bodies = RigidBodySet::new();
    let mut colliders = ColliderSet::new();
    let body = bodies.insert(RigidBodyBuilder::dynamic().build());
    let handle = colliders.insert_with_parent(ColliderBuilder::cuboid(0.5, 0.5, 0.5).build(), body, &mut bodies);
    let raw = handle.into_raw_parts();
    colliders.get_mut(handle).unwrap().set_solver_groups(dynamic);
    let after = colliders.get(handle).unwrap();
    assert_eq!(handle.into_raw_parts(), raw, "setting solver groups changed the collider handle");
    assert_eq!(after.parent(), Some(body));
    assert!(!after.solver_groups().test(driven));
    let plain = solver_grouped(ColliderBuilder::cuboid(0.5, 0.5, 0.5), false, false).build();
    assert_eq!(plain.solver_groups(), InteractionGroups::all(), "the switch off left Rapier's default solver groups");
}

#[test]
fn a_body_switched_back_to_dynamic_keeps_its_record_velocity_and_the_wrong_order_is_caught() {
    let mut law = TestLaw::new();
    assert!(keeps_record_velocity(to_dynamic), "the law's order lost the record velocity");
    assert!(!keeps_record_velocity(to_dynamic_velocities_first), "velocities set before the type survived, so the check could not go red");

    law.stack();
    let turn = law.next_turn();
    assert_eq!(law.ensure(turn, 2, 1, 0, 0, 0.0, 0), Ok(Load::Built));
    law.set_slot(1, DRIVEN, 1.0);
    for _ in 0..4 {
        assert_eq!(law.solver_step(turn, 2, 1, 0, 0, 0.0, 0), 1);
    }
    for (slot, v) in [(3, 0.5), (4, 0.75), (5, -0.25), (WX, 0.125), (WY, -0.5), (WZ, 0.25)] {
        law.set_slot(1, slot, v);
    }
    law.set_slot(1, DRIVEN, 0.0);
    assert_eq!(law.ensure(turn, 2, 1, 0, 0, 0.0, 0), Ok(Load::Switched));
    let loaded = law.state.loaded.as_ref().expect("a loaded world");
    let body = &loaded.world.bodies[loaded.handles[1].expect("the upper box")];
    assert!(body.is_dynamic());
    assert_eq!(body.linvel(), Vector::new(0.5, 0.75, -0.25));
    assert_eq!(body.angvel(), Vector::new(0.125, -0.5, 0.25));
}

#[test]
fn in_a_capsule_world_a_switch_sets_the_collider_shape_with_the_type() {
    let mut law = TestLaw::new();
    for shape in [1u32, 0] {
        let capsule = if shape == 1 { ShapeType::Capsule } else { ShapeType::Cuboid };
        law.stack();
        let turn = law.next_turn();
        assert_eq!(law.ensure(turn, 2, 1, 0, 0, 0.0, shape), Ok(Load::Built));
        assert_eq!((law.shape_of(0), law.shape_of(1)), (Some(ShapeType::Cuboid), Some(ShapeType::Cuboid)));
        let expected = [
            (1.0, Some(capsule)),
            (0.0, Some(ShapeType::Cuboid)),
            (3.0, None),
            (1.0, Some(capsule)),
            (0.0, Some(ShapeType::Cuboid)),
        ];
        for (mode, want) in expected {
            law.set_slot(1, DRIVEN, mode);
            assert_eq!(law.ensure(turn, 2, 1, 0, 0, 0.0, shape), Ok(Load::Switched), "shape {shape} mode {mode}");
            assert_eq!(law.shape_of(1), want, "shape {shape} mode {mode}");
            assert_eq!(law.shape_of(0), Some(ShapeType::Cuboid), "the untouched box, shape {shape} mode {mode}");
            for _ in 0..4 {
                assert_eq!(law.solver_step(turn, 2, 1, 0, 0, 0.0, shape), 1);
            }
        }
    }
    law.stack();
    let turn = law.next_turn();
    assert_eq!(law.ensure(turn, 2, 1, 0, 0, 0.0, 1), Ok(Load::Built));
    let loaded = law.state.loaded.as_mut().expect("a loaded world");
    to_driven(&mut loaded.world.bodies[loaded.handles[1].expect("the upper box")]);
    assert_ne!(law.shape_of(1), Some(ShapeType::Capsule), "a switch without set_shape made a capsule, so the check could not go red");
}
