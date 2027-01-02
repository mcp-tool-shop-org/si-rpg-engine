// F2 character controller control, red-stall verification, flat walk stride,
// 0.29 step scan, and per-call timing tests.

use std::time::Duration;

use rapier3d_f64::control::{
    CharacterCollision, EffectiveCharacterMovement, KinematicCharacterController,
};
use rapier3d_f64::prelude::*;

use super::{
    capsule_carry, course, flat_walk, movement_words, parting, slab, step_run, Noted, Rapier,
    Routine, Run, TestLaw, Timed, Unpatched, MILLION, QUANTA_FLAT, STEP_DIRECTIONS, STEP_QUANTA,
    STEP_STARTS,
};
use crate::impulses::Shove;
use crate::kcc::{Controller, Mover, Stride};
use crate::law::world_build::{character_shape, controller, warm_broadphase};
use crate::law::DT;
use crate::BODY_STRIDE;

#[derive(Default)]
struct Control {
    run: String,
    quantum: usize,
    calls: usize,
    parted: Option<String>,
    branch: Vec<usize>,
    degenerate: usize,
}

impl Mover for Control {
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
        self.calls += 1;
        let mut theirs = Vec::new();
        let rapier = controller.move_shape(dt, queries, character_shape, character_pos, desired_translation, |hit| theirs.push(hit));
        let mut ours = Vec::new();
        let off = Controller::<false, false>(controller).move_shape(dt, queries, character_shape, character_pos, desired_translation, |hit| ours.push(hit));
        let mut patched = Vec::new();
        let on = Controller::<true, false>(controller).move_shape(dt, queries, character_shape, character_pos, desired_translation, |hit| patched.push(hit));
        let want = movement_words(&rapier, &theirs);
        let got = movement_words(&off, &ours);
        if self.parted.is_none() && got != want {
            let word = want.iter().zip(got.iter()).position(|(a, b)| a != b).unwrap_or(want.len().min(got.len()));
            self.parted = Some(format!(
                "{} quantum {}: word {} of the movement differs.\nRapier: {:?} {:?}\nthe copy, branch off: {:?} {:?}",
                self.run, self.quantum, word, rapier, theirs, off, ours
            ));
        }
        if movement_words(&on, &patched) != want && self.branch.last() != Some(&self.quantum) {
            self.branch.push(self.quantum);
        }
        self.degenerate += theirs.iter().filter(|c| c.hit.normal1.cross(controller.up).try_normalize().is_none()).count();
        collisions.extend(theirs);
        rapier
    }
}

fn controlled(law: &mut TestLaw, run: &Run) -> Control {
    let mut control = Control { run: run.name.clone(), ..Control::default() };
    law.drive(run, &mut control, |c, q| c.quantum = q, |_, _| {});
    control
}

#[test]
fn the_copy_with_its_branch_off_moves_the_character_as_rapiers_controller_does_bit_for_bit() {
    let mut law = TestLaw::new();

    for offset in [0.0, MILLION] {
        let mut control = Control { run: format!("the flat walk at {offset:e}"), ..Control::default() };
        let walk = law.walk_flat(offset, &mut control, |c, q| c.quantum = q);
        println!(
            "flat walk at {offset:e}: {} calls, Rapier's run falls short on {} quanta; the branch changes {} quanta; {} hits with the normal parallel to up",
            control.calls, walk.short.len(), control.branch.len(), control.degenerate
        );
        assert_eq!(control.parted, None, "the copy with its branch off parted from Rapier");
        assert_eq!(control.calls, QUANTA_FLAT);
        assert!(control.degenerate > 0, "the flat walk at {offset:e} never hit a normal parallel to up, so the control test does not cover the branch's case");
    }

    for run in course() {
        let control = controlled(&mut law, &run);
        println!("{}: {} calls, the branch changes {} quanta", run.name, control.calls, control.branch.len());
        assert_eq!(control.parted, None, "the copy with its branch off parted from Rapier");
        assert!(control.calls >= run.quanta);
    }
    let mut changed = 0;
    for direction in 0..STEP_DIRECTIONS.len() {
        for k in 0..STEP_STARTS {
            let control = controlled(&mut law, &step_run(direction, k));
            assert_eq!(control.parted, None, "the copy with its branch off parted from Rapier");
            assert_eq!(control.calls, STEP_QUANTA);
            changed += control.branch.len();
        }
    }
    println!("the step scan: 80 runs, the branch changes {changed} quanta");

    let (run, finals) = capsule_carry();
    let mut control = Control { run: run.name.clone(), ..Control::default() };
    law.drive_separated(&run, &mut control, &mut Routine::Rapier, false, |c, _, q| c.quantum = q, |_, _| {});
    println!("{}: {} calls, the branch changes {} quanta", run.name, control.calls, control.branch.len());
    assert_eq!(control.parted, None, "the copy with its branch off parted from Rapier");
    for (i, want) in finals.iter().enumerate() {
        let b = law.body_at(i);
        assert_eq!([b[0], b[1], b[2]], *want, "body {i} of the capsule carry did not end where the fixture's run ended at 48da598");
    }
    let mut noted = Noted::new(Routine::Rapier);
    let rapier = law.driven_hashes(&run, &mut Rapier, &mut noted, |p, q| p.quantum = q);
    let law_hashes = law.driven_hashes(&run, &mut Rapier, &mut Shove, |_, _| {});
    let first = noted.pushed.first().copied();
    println!("{}: Rapier's routine pushes the crate on {} quanta, first {first:?}; pushed through the law's push, the run parts from it at {:?}", run.name, noted.pushed.len(), parting(&law_hashes, &rapier));
    assert!(first.is_some(), "the capsule carry pushed no dynamic body");
    assert_eq!(parting(&law_hashes, &rapier), first, "pushed through the law's push, the capsule carry did not part from Rapier's routine at the walker's first push of the crate");

    let mut world = PhysicsWorld::new();
    for c in [slab(-4.0, 4.0, -1.0, 0.0, -4.0, 4.0), slab(1.0, 2.0, 0.0, 2.0, -4.0, 4.0)] {
        let body = RigidBodyBuilder::fixed().translation(Vector::new((c[0] + c[1]) * 0.5, (c[2] + c[3]) * 0.5, (c[4] + c[5]) * 0.5)).build();
        let _ = world.insert(body, ColliderBuilder::cuboid((c[1] - c[0]) * 0.5, (c[3] - c[2]) * 0.5, (c[5] - c[4]) * 0.5).build());
    }
    warm_broadphase(&mut world);
    let query = world.broad_phase.as_query_pipeline(world.narrow_phase.query_dispatcher(), &world.bodies, &world.colliders, QueryFilter::new());
    let settings = controller();
    let mut pushed = 0;
    for shape in [0u32, 1] {
        let character = character_shape(shape, Vector::new(0.25, 0.25, 0.25));
        for (at, desired) in [
            (Vector::new(0.0, 0.2, 0.0), Vector::ZERO),
            (Vector::new(0.8, 0.26, 0.0), Vector::ZERO),
            (Vector::new(0.8, 0.2, 0.0), Vector::new(5.0e-6, 0.0, 0.0)),
        ] {
            let pos = Pose::from_translation(at);
            let mut theirs = Vec::new();
            let rapier = settings.move_shape(DT, &query, &*character, &pos, desired, |hit| theirs.push(hit));
            let mut ours = Vec::new();
            let off = Controller::<false, false>(&settings).move_shape(DT, &query, &*character, &pos, desired, |hit| ours.push(hit));
            assert_eq!(movement_words(&off, &ours), movement_words(&rapier, &theirs), "shape {shape} at {at:?}: {rapier:?} against {off:?}");
            if rapier.translation != Vector::ZERO {
                pushed += 1;
            }
        }
    }
    assert_eq!(pushed, 6, "a sunk character was not pushed out, so the depenetration was not compared");
}

#[test]
fn the_control_check_goes_red_on_the_copy_with_its_branch_on_exactly_where_rapier_stalls() {
    let mut law = TestLaw::new();
    for (offset, stalls, first_stall) in [(0.0, 332, 98), (MILLION, 323, 3)] {
        let mut control = Control { run: format!("the flat walk at {offset:e}"), ..Control::default() };
        let walk = law.walk_flat(offset, &mut control, |c, q| c.quantum = q);
        println!("flat walk at {offset:e}, Rapier's run: {} short quanta, first {:?}; the branch-on copy differs on {} quanta", walk.short.len(), walk.short.first(), control.branch.len());
        assert_eq!((walk.short.len(), walk.short.first()), (stalls, Some(&first_stall)), "Rapier's flat walk at {offset:e} is not the run main's binary makes");
        assert_eq!(control.branch, walk.short, "the branch changed a quantum Rapier did not stall on, or missed one");
        assert_eq!(control.parted, None);

        let run = flat_walk(offset);
        let mut rapier = Vec::new();
        law.drive(&run, &mut Rapier, |_, _| {}, |l, _| rapier.push(l.body_at(0)));
        let mut unpatched = Vec::new();
        law.drive(&run, &mut Unpatched, |_, _| {}, |l, _| unpatched.push(l.body_at(0)));
        let mut patched = Vec::new();
        law.drive(&run, &mut Stride, |_, _| {}, |l, _| patched.push(l.body_at(0)));
        let first = |a: &[[f64; BODY_STRIDE]], b: &[[f64; BODY_STRIDE]]| a.iter().zip(b.iter()).position(|(x, y)| x.map(f64::to_bits) != y.map(f64::to_bits)).map(|q| q + 1);
        assert_eq!(first(&unpatched, &rapier), None, "the law driven by the copy with its branch off parted from the law driven by Rapier");
        assert_eq!(first(&patched, &rapier), Some(first_stall), "the law driven by the copy with its branch on did not part at the first stall");
    }
}

#[test]
fn with_the_branch_the_flat_walk_keeps_its_stride_at_both_offsets() {
    let mut law = TestLaw::new();
    for offset in [0.0, MILLION] {
        let walk = law.walk_flat(offset, &mut Stride, |_, _| {});
        println!("flat walk at {offset:e} with the branch: {} short quanta, the least travel {} of a stride, {} quanta airborne", walk.short.len(), walk.least, walk.airborne);
        assert_eq!(walk.short, Vec::<usize>::new(), "the walker lost travel at {offset:e}");
        assert_eq!(walk.airborne, 0);
    }
}

#[test]
fn the_step_is_climbed_from_every_start_in_four_directions_and_a_tilted_up_refuses_it() {
    let mut law = TestLaw::new();
    let scan = |law: &mut TestLaw, up: Option<Vector>| -> [usize; 4] {
        let mut climbed = [0; 4];
        for (direction, count) in climbed.iter_mut().enumerate() {
            for k in 0..STEP_STARTS {
                let run = Run { up, ..step_run(direction, k) };
                law.drive(&run, &mut Stride, |_, _| {}, |_, _| {});
                if law.on_the_step(direction) {
                    *count += 1;
                }
            }
        }
        climbed
    };
    let climbed = scan(&mut law, None);
    println!("the 0.29 step, climbed from 20 starts in +x, -x, +z, -z: {climbed:?}");
    assert_eq!(climbed, [STEP_STARTS; 4]);
    let tilted = scan(&mut law, Some(Vector::new(0.0, 1.0, 1.0e-8)));
    println!("with up tilted to (0, 1, 1e-8): {tilted:?}");
    assert!(tilted.iter().any(|&c| c < STEP_STARTS), "a tilted up climbed from every start, so the step check could not go red");
}

#[test]
fn the_copy_costs_about_what_rapiers_controller_costs_on_the_product_walkers_flat_walk() {
    let mut law = TestLaw::new();
    let rounds = 5;
    let per_call = |law: &mut TestLaw, name: &str, mut run: Box<dyn FnMut(&mut TestLaw) -> (Duration, usize)>| {
        let mut times: Vec<f64> = (0..rounds)
            .map(|_| {
                let (spent, calls) = run(law);
                spent.as_secs_f64() * 1.0e6 / calls as f64
            })
            .collect();
        times.sort_by(|a, b| a.total_cmp(b));
        println!("{name}: median of {rounds} flat walks of {QUANTA_FLAT} quanta, {:.2} us a call (from {:.2} to {:.2})", times[rounds / 2], times[0], times[rounds - 1]);
        times[rounds / 2]
    };
    let rapier = per_call(&mut law, "Rapier's controller", Box::new(|law| {
        let mut m = Timed { inner: Rapier, spent: Duration::ZERO, calls: 0 };
        law.walk_flat(0.0, &mut m, |_, _| {});
        (m.spent, m.calls)
    }));
    let off = per_call(&mut law, "the copy, branch off", Box::new(|law| {
        let mut m = Timed { inner: Unpatched, spent: Duration::ZERO, calls: 0 };
        law.walk_flat(0.0, &mut m, |_, _| {});
        (m.spent, m.calls)
    }));
    let on = per_call(&mut law, "the copy, branch on (the law)", Box::new(|law| {
        let mut m = Timed { inner: Stride, spent: Duration::ZERO, calls: 0 };
        law.walk_flat(0.0, &mut m, |_, _| {});
        (m.spent, m.calls)
    }));
    assert!(rapier > 0.0 && off > 0.0 && on > 0.0);
}
