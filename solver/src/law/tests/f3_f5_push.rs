// F3 & F5 character push impulse control, law-run replay, dispatch 128
// separation control, push-speed guard, square push, and timing tests.

use std::time::{Duration, Instant};

use rapier3d_f64::control::{CharacterCollision, CharacterLength, KinematicCharacterController};
use rapier3d_f64::parry::bounding_volume::BoundingVolume;
use rapier3d_f64::parry::query::ShapeCastStatus;
use rapier3d_f64::pipeline::QueryPipelineMut;
use rapier3d_f64::prelude::*;

use super::{
    capsule_carry, course, flat_walk, law_run, law_runs, mark, parting, planted, slab, step_run,
    velocities, walker, LawRun, Noted, Routine, Run, TestLaw, MILLION, STEP_DIRECTIONS,
    STEP_STARTS,
};
use crate::impulses::{Pusher, Shove};
use crate::kcc::Stride;
use crate::law::world_build::{body_for, character_shape, controller, warm_broadphase, Loaded};
use crate::law::{DT, SEPARATE_DRIVEN, SKIN};
use crate::{mode, Mode, BODY_STRIDE, DRIVEN, HZ};

/// How many times its bound a body may leave a push with, and still have
/// after the quantum's step (F3 pin 6, F5 pin 4).
const PUSH_MULTIPLE: f64 = 1.5;

fn aside(
    routine: Routine,
    controller: &KinematicCharacterController,
    dt: f64,
    queries: &QueryPipelineMut,
    character_shape: &dyn Shape,
    character_mass: f64,
    collisions: &[CharacterCollision],
) -> RigidBodySet {
    let mut bodies = queries.bodies.clone();
    let mut colliders = queries.colliders.clone();
    let mut copy = QueryPipelineMut {
        dispatcher: queries.dispatcher,
        bvh: queries.bvh,
        bodies: &mut bodies,
        colliders: &mut colliders,
        filter: queries.filter,
    };
    let mut routine = routine;
    routine.push(controller, dt, &mut copy, character_shape, character_mass, collisions);
    bodies
}

fn dynamic_near(
    controller: &KinematicCharacterController,
    queries: &QueryPipelineMut,
    character_shape: &dyn Shape,
    collision: &CharacterCollision,
) -> usize {
    let extents = character_shape.compute_local_aabb().extents();
    let up_extent = extents.dot(controller.up.abs());
    let offset = match controller.offset {
        CharacterLength::Relative(x) => up_extent * x,
        CharacterLength::Absolute(x) => x,
    };
    let aabb = character_shape.compute_aabb(&collision.character_pos).loosened(offset + 0.05);
    queries
        .as_ref()
        .intersect_aabb_conservative(aabb)
        .filter(|(_, collider)| {
            collider
                .parent()
                .and_then(|parent| queries.bodies.get(parent))
                .is_some_and(|body| body.is_dynamic())
        })
        .count()
}

fn text_difference(want: &str, got: &str) -> String {
    let at = want.bytes().zip(got.bytes()).position(|(a, b)| a != b).unwrap_or(want.len().min(got.len()));
    let from = at.saturating_sub(160);
    let window = |s: &str| s.get(from..(at + 160).min(s.len())).unwrap_or("").to_string();
    format!("at byte {at}:\nRapier: ...{}...\nthe copy: ...{}...", window(want), window(got))
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Moves {
    #[default]
    Law,
    Rapier,
}

#[derive(Default)]
struct PushControl {
    run: String,
    moves: Moves,
    quantum: usize,
    calls: usize,
    near: usize,
    two: Vec<usize>,
    parted: Option<String>,
    separate: Vec<usize>,
    separate_moved: Vec<usize>,
    pushed_rapier: Vec<usize>,
    pushed_linear: Vec<usize>,
    pushed_law: Vec<usize>,
    effective: Vec<usize>,
    apart: Vec<usize>,
}

impl Pusher for PushControl {
    fn push(
        &mut self,
        controller: &KinematicCharacterController,
        dt: f64,
        queries: &mut QueryPipelineMut,
        character_shape: &dyn Shape,
        character_mass: f64,
        collisions: &[CharacterCollision],
    ) {
        self.calls += 1;
        let q = self.quantum;
        for collision in collisions {
            let near = dynamic_near(controller, queries, character_shape, collision);
            if near > 0 {
                self.near += 1;
            }
            if near > 1 {
                mark(&mut self.two, q);
            }
        }
        let was = velocities(queries.bodies);
        let off = aside(Routine::Off, controller, dt, queries, character_shape, character_mass, collisions);
        let linear = aside(Routine::Linear, controller, dt, queries, character_shape, character_mass, collisions);
        let (mut moving, other) = match self.moves {
            Moves::Law => (Routine::Law, Routine::Rapier),
            Moves::Rapier => (Routine::Rapier, Routine::Law),
        };
        let other = aside(other, controller, dt, queries, character_shape, character_mass, collisions);
        moving.push(controller, dt, queries, character_shape, character_mass, collisions);
        let (rapier, law): (&RigidBodySet, &RigidBodySet) = match self.moves {
            Moves::Law => (&other, &*queries.bodies),
            Moves::Rapier => (&*queries.bodies, &other),
        };
        let (rapier_text, off_text, linear_text, law_text) = (
            format!("{rapier:?}"),
            format!("{off:?}"),
            format!("{linear:?}"),
            format!("{law:?}"),
        );
        let (rapier_v, linear_v, law_v) = (velocities(rapier), velocities(&linear), velocities(law));
        if self.parted.is_none() && off_text != rapier_text {
            self.parted = Some(format!(
                "{} quantum {q}: the copy with both changes off left the bodies differently from Rapier's routine, {}",
                self.run,
                text_difference(&rapier_text, &off_text)
            ));
        }
        if linear_text != rapier_text {
            mark(&mut self.separate, q);
        }
        if linear_v != rapier_v {
            mark(&mut self.separate_moved, q);
        }
        if rapier_v != was {
            mark(&mut self.pushed_rapier, q);
        }
        if linear_v != was {
            mark(&mut self.pushed_linear, q);
        }
        if law_v != was {
            mark(&mut self.pushed_law, q);
        }
        if law_text != linear_text {
            mark(&mut self.effective, q);
        }
        if law_v != rapier_v {
            mark(&mut self.apart, q);
        }
    }
}

fn judge(control: &PushControl) {
    let run = &control.run;
    assert_eq!(control.parted, None, "the copy with both changes off parted from Rapier's routine");
    let outside: Vec<&usize> = control.separate.iter().filter(|q| !control.two.contains(q)).collect();
    assert!(outside.is_empty(), "{run}: #1004 acted on quanta without two dynamic colliders near the character: {outside:?}");
    assert!(control.separate_moved.iter().all(|q| control.separate.contains(q)), "{run}: #1004 moved a velocity on a quantum it did not act on");
    assert_eq!(control.pushed_law, control.pushed_linear, "{run}: the law's push and F3's push pushed a dynamic body on different quanta");
    assert_eq!(control.effective, control.pushed_linear, "{run}: the push's mass acted where no dynamic body was pushed, or left a push bit for bit");
    let mut either = control.pushed_rapier.clone();
    either.extend(&control.pushed_law);
    either.sort_unstable();
    either.dedup();
    assert_eq!(control.apart, either, "{run}: the law's push parted from Rapier's routine where neither pushed a dynamic body, or kept with it where one did");
}

fn product_scene_count(control: &PushControl) -> Result<(), String> {
    if control.near == 0 {
        Ok(())
    } else {
        Err(format!("{}: {} collisions with a dynamic collider near the walker, where the product scene has none", control.run, control.near))
    }
}

#[test]
fn each_law_run_replays_through_the_law_to_the_product_binarys_digest() {
    let mut law = TestLaw::new();
    let runs = law_runs();
    let names: Vec<&str> = runs.iter().map(|run| run.name.as_str()).collect();
    for name in ["product-scene", "red-room-a", "push-mass-thin-box"] {
        assert!(names.contains(&name), "fixtures/law-runs/ holds {names:?}, not {name}");
    }
    for run in &runs {
        let (_, digest) = law.replay(run, &mut Stride, &mut Shove, |_, _, _| {}, |_, _, _| {});
        for (i, want) in run.finals.iter().enumerate() {
            assert_eq!(
                law.body_at(i).map(f64::to_bits),
                want.map(f64::to_bits),
                "{}: body {} ended elsewhere than the product binary left it",
                run.name,
                run.ids[i]
            );
        }
        assert_eq!(digest, run.digest, "{}: the replay is not the product binary's run", run.name);
        println!("{}: {} quanta, {} edits, {} pins, digest {digest}", run.name, run.quanta, run.edits.len(), run.pins.len());
    }
}

#[test]
fn with_the_groups_off_a_law_run_matches_the_groups_on_law_unless_a_driven_body_touches_a_dynamic_one() {
    let mut law = TestLaw::new();
    let runs = law_runs();
    assert!(runs.iter().any(|run| run.name == "product-scene"), "fixtures/law-runs/ has no product scene");
    let mut clear = Vec::new();
    let mut touched = Vec::new();
    for run in &runs {
        let mut on_warm = false;
        let (on, on_digest) = law.replay(run, &mut Stride, &mut Shove, |_, _, _| {}, |l, _, _| {
            on_warm |= l.driven_dynamic_touch().1;
        });
        let mut off_warm = false;
        let (off, off_digest) = law.replay_moved(run, &mut Stride, &mut Shove, false, |_, _, _, _| {}, |l, _, _, _| {
            off_warm |= l.driven_dynamic_touch().1;
        });
        assert_eq!(on.len(), off.len(), "{}: the two laws did not step the same quanta", run.name);
        assert!(!on_warm, "{}: the groups-on law warm-started a driven body against a dynamic one", run.name);
        let part = parting(&on, &off);
        if off_warm {
            let Some(at) = part else {
                panic!("{}: a driven body solves against a dynamic one and the per-quantum digests still match", run.name);
            };
            println!(
                "{name}: groups off parts at quantum {at}; groups-on {on_digest}, groups-off {off_digest}, committed {committed}",
                name = run.name,
                committed = run.digest
            );
            touched.push(run.name.as_str());
        } else {
            assert!(part.is_none(), "{}: no driven body solves against a dynamic one and the groups-off law parts at quantum {part:?}", run.name);
            assert_eq!(off_digest, on_digest, "{}: no driven-dynamic solve and the digests differ", run.name);
            clear.push(run.name.as_str());
        }
    }
    println!("groups off matches the groups-on law: {clear:?}");
    println!("groups off parts where a driven body solves against a dynamic one: {touched:?}");
    assert!(clear.contains(&"product-scene"), "the product scene solved a driven body against a dynamic one; parted: {touched:?}");
    assert_eq!(touched, ["red-room-a"], "the groups-off law parted on {touched:?}");
}

#[test]
fn the_copy_with_its_changes_off_pushes_as_rapiers_routine_does_and_the_push_mass_acts_on_every_push_of_a_dynamic_body_and_nowhere_else() {
    let mut law = TestLaw::new();
    let mut runs: Vec<Run> = vec![flat_walk(0.0), flat_walk(MILLION)];
    runs.extend(course());
    for direction in 0..STEP_DIRECTIONS.len() {
        for k in 0..STEP_STARTS {
            runs.push(step_run(direction, k));
        }
    }
    runs.push(capsule_carry().0);
    let mut scan = (0, 0, 0);
    for run in &runs {
        let mut control = PushControl { run: run.name.clone(), ..PushControl::default() };
        law.drive_pushed(run, &mut Stride, &mut control, |_, c, q| c.quantum = q, |_, _| {});
        if run.name.starts_with("the 0.29 step") {
            scan = (scan.0 + 1, scan.1 + control.near, scan.2 + control.pushed_law.len());
        } else {
            println!(
                "{}: {} pushes, {} collisions with a dynamic collider near, {} quanta with two or more; a dynamic body pushed on {} quanta, first {:?}; #1004 acts on {} quanta, the push's mass on {}",
                run.name, control.calls, control.near, control.two.len(), control.pushed_law.len(), control.pushed_law.first(), control.separate.len(), control.effective.len()
            );
        }
        judge(&control);
        assert!(control.calls > 0, "{} made no push", run.name);
        let first = control.pushed_law.first().copied();
        let rapier = law.driven_hashes(run, &mut Stride, &mut Routine::Rapier, |_, _| {});
        let off = law.driven_hashes(run, &mut Stride, &mut Routine::Off, |_, _| {});
        let linear = law.driven_hashes(run, &mut Stride, &mut Routine::Linear, |_, _| {});
        let law_hashes = law.driven_hashes(run, &mut Stride, &mut Shove, |_, _| {});
        assert_eq!(parting(&off, &rapier), None, "{}: the law pushing through the copy with both changes off parted from the law pushing through Rapier's routine", run.name);
        assert_eq!(parting(&law_hashes, &rapier), first, "{}: run whole, the law's push did not part from Rapier's routine at the run's first push of a dynamic body", run.name);
        assert_eq!(parting(&law_hashes, &linear), first, "{}: run whole, the law's push did not part from F3's push at the run's first push of a dynamic body", run.name);
    }
    println!("the 0.29 step from {} starts: {} collisions with a dynamic collider near, a dynamic body pushed on {} quanta", scan.0, scan.1, scan.2);
    let mut pushing = Vec::new();
    for run in law_runs() {
        let mut control = PushControl { run: run.name.clone(), ..PushControl::default() };
        let (law_hashes, digest) = law.replay(&run, &mut Stride, &mut control, |_, c, q| c.quantum = q, |_, _, _| {});
        println!(
            "{}: {} pushes, {} collisions with a dynamic collider near, {} quanta with two or more ({:?}); a dynamic body pushed on {} quanta, first {:?}; #1004 acts on {} quanta and the push's mass on {}",
            run.name, control.calls, control.near, control.two.len(), control.two.first().zip(control.two.last()), control.pushed_law.len(), control.pushed_law.first(), control.separate.len(), control.effective.len()
        );
        judge(&control);
        assert_eq!(digest, run.digest, "{}: moved by the law's push, the control's world is not the product binary's run", run.name);
        if run.name == "product-scene" {
            assert_eq!(product_scene_count(&control), Ok(()));
        }
        let (rapier, rapier_digest) = law.replay(&run, &mut Stride, &mut Routine::Rapier, |_, _, _| {}, |_, _, _| {});
        let (off, _) = law.replay(&run, &mut Stride, &mut Routine::Off, |_, _, _| {}, |_, _, _| {});
        let (linear, linear_digest) = law.replay(&run, &mut Stride, &mut Routine::Linear, |_, _, _| {}, |_, _, _| {});
        assert_eq!(parting(&off, &rapier), None, "{}: the law pushing through the copy with both changes off parted from the law pushing through Rapier's routine", run.name);
        match control.pushed_law.first().copied() {
            None => {
                assert_eq!(rapier_digest, run.digest, "{}: pushing no dynamic body, the law's run is not Rapier's", run.name);
                assert_eq!(linear_digest, run.digest, "{}: pushing no dynamic body, the law's run is not F3's", run.name);
            }
            Some(first) => {
                pushing.push(run.name.clone());
                assert_eq!(parting(&law_hashes, &rapier), Some(first), "{}: run whole, the law's push did not part from Rapier's routine at its first push of a dynamic body", run.name);
                assert_eq!(parting(&law_hashes, &linear), Some(first), "{}: run whole, the law's push did not part from F3's push at its first push of a dynamic body", run.name);
            }
        }
    }
    println!("the law runs that push a dynamic body: {pushing:?}");
    for name in ["red-room-a", "push-mass-thin-box"] {
        assert!(pushing.contains(&name.to_string()), "{name} pushes no dynamic body, so the control test does not cover the push's mass");
    }
}

#[test]
fn a_crate_planted_beside_the_product_walkers_path_fails_the_product_scenes_count() {
    let mut law = TestLaw::new();
    let mut run = law_run("product-scene");
    let walker_at = run.ids.iter().position(|id| id == "walker").expect("the product scene has a walker");
    let mut seen = None;
    law.replay(&run, &mut Stride, &mut Shove, |_, _, _| {}, |l, _, q| {
        if q == 3000 {
            seen = Some(l.body_at(walker_at));
        }
    });
    let w = seen.expect("the product scene reaches quantum 3000");
    run.ids.push("planted".to_string());
    run.bodies.push([w[0], 0.201, w[2] + w[HZ] + 0.03 + 0.12, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.12, 0.2, 0.12, 0.0]);
    let mut control = PushControl { run: "the product scene with a crate beside the walker's path".to_string(), ..PushControl::default() };
    law.replay(&run, &mut Stride, &mut control, |_, c, q| c.quantum = q, |_, _, _| {});
    let count = product_scene_count(&control);
    println!("walker at ({:.4}, {:.4}, {:.4}) at quantum 3000; with the crate planted beside it the count gives {count:?}", w[0], w[1], w[2]);
    assert!(count.is_err(), "a crate planted beside the walker's path passed the product scene's count, so the count cannot go red");
    judge(&control);
}

#[test]
fn through_f3s_push_the_red_world_and_red_room_a_are_mains_runs_and_the_law_parts_from_them_at_their_first_push() {
    let mut law = TestLaw::new();
    let speed_of = |b: [f64; BODY_STRIDE]| (b[3] * b[3] + b[4] * b[4] + b[5] * b[5]).sqrt();

    let run = law_run("push-mass-thin-box");
    let box_at = run.ids.iter().position(|id| id == "box").expect("the red world has a box");
    let mut linear_speeds = Vec::new();
    let (linear, linear_digest) = law.replay(&run, &mut Stride, &mut Routine::Linear, |_, _, _| {}, |l, _, _| linear_speeds.push(speed_of(l.body_at(box_at))));
    assert_eq!(linear_digest, "a8b19e75e86c9545", "through F3's push the red world is not main's binary's run");
    let mut noted = Noted::new(Shove);
    let mut law_speeds = Vec::new();
    let (law_hashes, digest) = law.replay(&run, &mut Stride, &mut noted, |_, p, q| p.quantum = q, |l, _, _| law_speeds.push(speed_of(l.body_at(box_at))));
    assert_eq!(digest, run.digest);
    let first = noted.pushed.first().copied().expect("the walker never pushes the box");
    let fastest = |speeds: &[f64]| speeds.iter().enumerate().fold((0, 0.0), |best, (i, &s)| if s > best.1 { (i + 1, s) } else { best });
    println!(
        "the red world: the walker first pushes the box at quantum {first}; through F3's push it leaves at {} and peaks at {:?}; through the law's push it leaves at {} and peaks at {:?}; the law parts from F3's push at {:?}",
        linear_speeds[first - 1], fastest(&linear_speeds), law_speeds[first - 1], fastest(&law_speeds), parting(&law_hashes, &linear)
    );
    assert_eq!(first, 29, "the walker does not reach the box at 29");
    assert_eq!(linear_speeds[first - 1], 40.94123133916884, "through F3's push the box does not leave quantum 29 as main's binary records it");
    assert_eq!(fastest(&linear_speeds).0, first, "through F3's push the box is fastest where the push launches it");
    assert!(law_speeds[first - 1] < 1.0, "through the law's push the box leaves the walker faster than the walker");
    assert_eq!(parting(&law_hashes, &linear), Some(first), "the law did not part from F3's push at the walker's first push");

    let run = law_run("red-room-a");
    let (linear, linear_digest) = law.replay(&run, &mut Stride, &mut Routine::Linear, |_, _, _| {}, |_, _, _| {});
    assert_eq!(linear_digest, "2693d776cda14f88", "through F3's push red room A is not main's binary's run");
    let mut noted = Noted::new(Shove);
    let (law_hashes, digest) = law.replay(&run, &mut Stride, &mut noted, |_, p, q| p.quantum = q, |_, _, _| {});
    assert_eq!(digest, run.digest);
    println!("red room A: the walker first pushes at quantum {:?}; the law parts from F3's push at {:?}", noted.pushed.first(), parting(&law_hashes, &linear));
    assert_eq!(noted.pushed.first(), Some(&24), "the walker does not first push the shade at 24");
    assert_eq!(parting(&law_hashes, &linear), Some(24), "the law did not part from F3's push at the walker's first push");

    let crate_at = run.ids.iter().position(|id| id == "crate").expect("red room A has a crate");
    let mut control = PushControl { run: run.name.clone(), moves: Moves::Rapier, ..PushControl::default() };
    let mut launch = None;
    let (rapier, rapier_digest) = law.replay_moved(&run, &mut Stride, &mut control, false, |_, _, c, q| c.quantum = q, |l, _, _, q| {
        let speed = speed_of(l.body_at(crate_at));
        if launch.is_none() && speed > 10.0 {
            launch = Some((q, speed));
        }
    });
    println!(
        "red room A through Rapier's routine: {} collisions with a dynamic collider near, quanta {:?} with two or more; the crate first exceeds 10 units a second at {:?}; #1004 acts on quanta {:?} and changes velocities on {:?}; a dynamic body pushed on {} quanta, first {:?}",
        control.near, control.two, launch, control.separate, control.separate_moved, control.pushed_rapier.len(), control.pushed_rapier.first()
    );
    judge(&control);
    let two: Vec<usize> = (42..=63).chain(74..=113).collect();
    assert_eq!(rapier_digest, "2693d776cda14f88", "through Rapier's routine the replay is not the old F3 push");
    assert_eq!(control.near, 281, "collisions with a dynamic collider near the walker");
    assert_eq!(control.two, two, "the quanta with the crate and the shade near the walker");
    assert!(control.separate.is_empty(), "#1004 is Rapier's routine, and it acted on {:?}", control.separate);
    assert!(control.separate_moved.is_empty(), "#1004 changed velocities on {:?}", control.separate_moved);
    assert_eq!(launch, None, "through Rapier's routine the crate exceeds 10 at {launch:?}");
    assert_eq!(control.pushed_rapier.first(), Some(&24));
    let (off, _) = law.replay_moved(&run, &mut Stride, &mut Routine::Off, false, |_, _, _, _| {}, |_, _, _, _| {});
    let (linear_off, _) = law.replay_moved(&run, &mut Stride, &mut Routine::Linear, false, |_, _, _, _| {}, |_, _, _, _| {});
    let (law_off, _) = law.replay_moved(&run, &mut Stride, &mut Shove, false, |_, _, _, _| {}, |_, _, _, _| {});
    assert_eq!(parting(&off, &rapier), None, "the law pushing through the copy with both changes off parted from the law pushing through Rapier's routine");
    assert_eq!(parting(&linear_off, &rapier), None, "F3's push parted from Rapier's routine, and rapier 0.36.0 carries #1004");
    assert_eq!(parting(&law_off, &rapier), Some(24), "the law's push did not part from Rapier's routine at the walker's first push");
}

#[derive(Clone, Debug)]
struct Fastest {
    multiple: f64,
    speed: f64,
    bound: f64,
    before: f64,
    quantum: usize,
    id: String,
    pusher: String,
}

impl Fastest {
    fn keep(slot: &mut Option<Fastest>, found: &Fastest) {
        if slot.as_ref().is_none_or(|f| found.multiple > f.multiple) {
            *slot = Some(found.clone());
        }
    }
}

fn at_rest(loaded: &Loaded) -> f64 {
    RigidBodyActivation::default_normalized_linear_threshold() * loaded.world.integration_parameters.length_unit
}

struct Guarded<P: Pusher> {
    inner: P,
    quantum: usize,
    pushes: usize,
    resting: usize,
    driven: Vec<Option<f64>>,
    pushed: Vec<(RigidBodyHandle, RigidBodyHandle, f64, f64)>,
    seen: Vec<Fastest>,
    left: Option<Fastest>,
    stepped: Option<Fastest>,
    over: Vec<Fastest>,
}

impl<P: Pusher> Guarded<P> {
    fn new(inner: P) -> Guarded<P> {
        Guarded {
            inner,
            quantum: 0,
            pushes: 0,
            resting: 0,
            driven: Vec::new(),
            pushed: Vec::new(),
            seen: Vec::new(),
            left: None,
            stepped: None,
            over: Vec::new(),
        }
    }

    fn before(&mut self, law: &TestLaw, q: usize, n: usize) {
        self.quantum = q;
        self.pushed.clear();
        self.driven = (0..n)
            .map(|i| law.body_at(i))
            .map(|b| (mode(b[DRIVEN]) == Ok(Mode::Kinematic)).then(|| (b[3] * b[3] + b[5] * b[5]).sqrt()))
            .collect();
    }

    fn after(&mut self, law: &TestLaw, ids: &[String]) {
        let loaded = law.state.loaded.as_ref().expect("a loaded world");
        let asleep = at_rest(loaded);
        let index = |h: RigidBodyHandle| loaded.handles.iter().position(|x| *x == Some(h));
        let name = |h: RigidBodyHandle| index(h).map_or_else(|| format!("{h:?}"), |i| ids[i].clone());
        let mut bounds: Vec<(RigidBodyHandle, f64, f64, String)> = Vec::new();
        for &(body, character, before, speed) in &self.pushed {
            let driven = index(character)
                .and_then(|i| self.driven[i])
                .unwrap_or_else(|| panic!("quantum {}: {} pushed without being a driven character", self.quantum, name(character)));
            let bound = if driven > 0.0 { driven } else { before.max(asleep) };
            let found = Fastest { multiple: speed / bound, speed, bound, before, quantum: self.quantum, id: name(body), pusher: name(character) };
            Fastest::keep(&mut self.left, &found);
            if found.multiple > PUSH_MULTIPLE {
                self.over.push(found.clone());
            }
            self.seen.push(found);
            if driven > 0.0 {
                match bounds.iter_mut().find(|(h, _, _, _)| *h == body) {
                    Some(entry) => {
                        if bound > entry.1 {
                            *entry = (body, bound, before, name(character));
                        }
                    }
                    None => bounds.push((body, bound, before, name(character))),
                }
            } else {
                self.resting += 1;
            }
        }
        for (body, bound, before, pusher) in bounds {
            if let Some(b) = loaded.world.bodies.get(body) {
                let speed = b.linvel().length();
                let found = Fastest { multiple: speed / bound, speed, bound, before, quantum: self.quantum, id: name(body), pusher };
                Fastest::keep(&mut self.stepped, &found);
                if found.multiple > PUSH_MULTIPLE {
                    self.over.push(found);
                }
            }
        }
    }
}

impl<P: Pusher> Pusher for Guarded<P> {
    fn push(
        &mut self,
        controller: &KinematicCharacterController,
        dt: f64,
        queries: &mut QueryPipelineMut,
        character_shape: &dyn Shape,
        character_mass: f64,
        collisions: &[CharacterCollision],
    ) {
        let character = queries.filter.exclude_rigid_body.expect("the law names the pushing character by excluding it from the push's queries");
        let words = |b: &RigidBody| [b.linvel().x, b.linvel().y, b.linvel().z, b.angvel().x, b.angvel().y, b.angvel().z].map(f64::to_bits);
        let was: Vec<(RigidBodyHandle, [u64; 6], f64)> = queries.bodies.iter().filter(|(_, b)| b.is_dynamic()).map(|(h, b)| (h, words(b), b.linvel().length())).collect();
        self.inner.push(controller, dt, queries, character_shape, character_mass, collisions);
        for (handle, before, speed) in was {
            let Some(body) = queries.bodies.get(handle) else {
                continue;
            };
            if words(body) == before {
                continue;
            }
            self.pushes += 1;
            self.pushed.push((handle, character, speed, body.linvel().length()));
        }
    }
}

fn guarded<P: Pusher>(law: &mut TestLaw, run: &LawRun, inner: P, label: &str) -> Guarded<P> {
    let mut guard = Guarded::new(inner);
    let n = run.bodies.len();
    law.replay(run, &mut Stride, &mut guard, |l, g, q| g.before(l, q, n), |l, g, _| g.after(l, &run.ids));
    match (&guard.left, &guard.stepped) {
        (Some(left), Some(stepped)) => println!(
            "{}, {label}: {} pushes, {} by a character at rest; the fastest leaves a push at {:.6}, {:.4} times its bound of {:.4} ({} pushed by {} at quantum {}), and after the step {:.6}, {:.4} times ({} at quantum {})",
            run.name, guard.pushes, guard.resting, left.speed, left.multiple, left.bound, left.id, left.pusher, left.quantum, stepped.speed, stepped.multiple, stepped.id, stepped.quantum
        ),
        (Some(left), None) => println!(
            "{}, {label}: {} pushes, {} by a character at rest; the fastest leaves a push at {:.6}, {:.4} times its bound of {:.4} ({} pushed by {} at quantum {})",
            run.name, guard.pushes, guard.resting, left.speed, left.multiple, left.bound, left.id, left.pusher, left.quantum
        ),
        _ => println!("{}, {label}: no body pushed", run.name),
    }
    guard
}

#[test]
fn no_body_leaves_a_push_faster_than_one_and_a_half_times_its_pushers_speed_and_through_f3s_push_the_red_world_and_red_room_a_do() {
    let mut law = TestLaw::new();
    let mut left: Option<(Fastest, String)> = None;
    let mut stepped: Option<(Fastest, String)> = None;
    let mut others: Option<(Fastest, String)> = None;
    let mut pushing = Vec::new();
    let mut over = Vec::new();
    let keep = |slot: &mut Option<(Fastest, String)>, f: &Fastest, name: &str| {
        if slot.as_ref().is_none_or(|h| f.multiple > h.0.multiple) {
            *slot = Some((f.clone(), name.to_string()));
        }
    };
    let mut resting = 0;
    for run in law_runs() {
        let guard = guarded(&mut law, &run, Routine::Law, "the law's push");
        over.extend(guard.over.iter().map(|f| (run.name.clone(), f.clone())));
        resting += guard.resting;
        let other = run.name != "push-mass-thin-box";
        if let Some(l) = &guard.left {
            pushing.push(run.name.clone());
            keep(&mut left, l, &run.name);
            if other {
                keep(&mut others, l, &run.name);
            }
        }
        if let Some(s) = &guard.stepped {
            keep(&mut stepped, s, &run.name);
            if other {
                keep(&mut others, s, &run.name);
            }
        }
    }
    println!("pushes by a character at rest over every law run: {resting}");
    assert!(over.is_empty(), "through the law's push these go over {PUSH_MULTIPLE} times their bound: {over:?}");
    let ((l, l_at), (s, s_at), (o, o_at)) = (left.expect("no law run pushed a body"), stepped.expect("a pushed body"), others.expect("a pushed body"));
    println!("the law runs that push a body: {pushing:?}");
    println!(
        "through the law's push the highest multiple as a push leaves a body is {:.4} ({l_at}, {} at quantum {}), and after the step {:.4} ({s_at}, {} at quantum {}); without the red world the highest is {:.4} ({o_at}, {} at quantum {}); the guard allows {PUSH_MULTIPLE}, headroom {:.2}",
        l.multiple, l.id, l.quantum, s.multiple, s.id, s.quantum, o.multiple, o.id, o.quantum, PUSH_MULTIPLE / l.multiple.max(s.multiple)
    );
    for name in ["red-room-a", "push-mass-thin-box"] {
        assert!(pushing.contains(&name.to_string()), "{name} pushed no body, so the guard measured nothing there: {pushing:?}");
    }
    for name in ["push-mass-thin-box", "red-room-a"] {
        let guard = guarded(&mut law, &law_run(name), Routine::Linear, "F3's push");
        let first = guard.over.first().unwrap_or_else(|| panic!("through F3's push {name} stays under the guard, so the guard cannot go red"));
        let (l, s) = (guard.left.expect("a pushed body"), guard.stepped.expect("a pushed body"));
        println!(
            "the guard's red, {name}: through F3's push {} pushed by {} first goes over at quantum {}, {:.4} times its bound; the fastest leaves a push at {:.4} times ({} at quantum {}), and after the step {:.4} times ({} at quantum {})",
            first.id, first.pusher, first.quantum, first.multiple, l.multiple, l.id, l.quantum, s.multiple, s.id, s.quantum
        );
        assert!(l.multiple > PUSH_MULTIPLE && s.multiple > PUSH_MULTIPLE);
    }
    let guard = guarded(&mut law, &law_run("red-room-a"), Routine::Rapier, "Rapier's routine");
    let first = guard.over.first().expect("through Rapier's routine red room A stays under the guard, so the guard cannot go red");
    let (l, s) = (guard.left.clone().expect("a pushed body"), guard.stepped.clone().expect("a pushed body"));
    println!(
        "the guard's red, red room A: through Rapier's routine {} first goes over at quantum {}, {:.4} times; the fastest leaves a push at {:.4} times ({} at quantum {}), and after the step {:.4} times",
        first.id, first.quantum, first.multiple, l.multiple, l.id, l.quantum, s.multiple
    );
    assert!(l.multiple > PUSH_MULTIPLE && s.multiple > PUSH_MULTIPLE);
}

fn small_crate(x: f64, z: f64, vx: f64) -> [f64; BODY_STRIDE] {
    [x, 0.201, z, vx, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.12, 0.2, 0.12, 0.0]
}

#[test]
fn two_characters_at_different_speeds_each_bound_the_bodies_they_push() {
    let mut law = TestLaw::new();
    let (slow, fast) = (0.4, 4.0);
    let run = planted(
        "two walkers at different speeds",
        &["slow", "fast", "crate"],
        vec![walker(0.0, 0.26, 0.0, slow, 0.0), walker(0.0, 0.26, 3.0, fast, 0.0), small_crate(0.25 + SKIN + 0.12 + 0.02, 0.0, 0.0)],
        vec![slab(-4.0, 8.0, -1.0, 0.0, -2.0, 5.0)],
        64,
    );
    let mut found = Vec::new();
    for routine in [Routine::Linear, Routine::Law] {
        let guard = guarded(&mut law, &run, routine, &format!("{routine:?}"));
        assert!(!guard.seen.is_empty(), "{routine:?}: the slow walker never pushed the crate");
        for f in &guard.seen {
            assert_eq!((f.id.as_str(), f.pusher.as_str(), f.bound), ("crate", "slow", slow), "{routine:?}: a push measured against another character's speed: {f:?}");
        }
        let l = guard.left.expect("a pushed body");
        println!("{routine:?}: the crate leaves a push at {:.4}, {:.4} times the slow walker's speed and {:.4} times the fast walker's", l.speed, l.multiple, l.speed / fast);
        found.push(l);
    }
    let (linear, law_l) = (&found[0], &found[1]);
    assert!(linear.multiple > PUSH_MULTIPLE, "through F3's push the crate leaves the slow walker under the guard, so this case cannot go red");
    assert!(linear.speed / fast < PUSH_MULTIPLE, "measured against the fast walker, as F3's guard measured, F3's push would already fail here");
    assert!(law_l.multiple <= 1.0, "through the law's push the crate leaves faster than the walker that pushed it");
}

#[test]
fn a_character_at_rest_met_by_a_moving_body_bounds_it_by_its_own_speed_before_the_push() {
    let mut law = TestLaw::new();
    let run = planted(
        "a walker at rest met by a crate",
        &["walker", "crate"],
        vec![walker(0.0, 0.26, 0.0, 0.0, 0.0), small_crate(0.25 + 0.12 + 0.08, 0.0, -1.0)],
        vec![slab(-4.0, 4.0, -1.0, 0.0, -4.0, 4.0)],
        32,
    );
    let mut found = Vec::new();
    for routine in [Routine::Linear, Routine::Law] {
        let guard = guarded(&mut law, &run, routine, &format!("{routine:?}"));
        let asleep = at_rest(law.state.loaded.as_ref().expect("a loaded world"));
        assert!(!guard.seen.is_empty(), "{routine:?}: the walker at rest never pushed the crate");
        assert_eq!(guard.resting, guard.seen.len(), "{routine:?}: the walker pushed while moving");
        for f in &guard.seen {
            assert_eq!((f.id.as_str(), f.pusher.as_str()), ("crate", "walker"), "{routine:?}: {f:?}");
            assert_eq!(f.bound, f.before.max(asleep), "{routine:?}: a push by the walker at rest was not bounded by the crate's own speed before it: {f:?}");
        }
        let first = &guard.seen[0];
        assert!(first.before > asleep, "{routine:?}: the crate arrived slower than a body at rest, so its bound is not its own speed");
        let noise = guard.seen.iter().filter(|f| f.before > 0.0 && f.before < asleep).map(|f| f.speed / f.before).fold(0.0, f64::max);
        let l = guard.left.expect("a pushed body");
        println!(
            "{routine:?}: the walker at rest first pushes the crate at quantum {}, which arrives at {:.4} and leaves at {:.4}; the fastest push leaves it at {:.4} times its bound; under {asleep} the highest ratio of a push's speed after to before is {noise:.4}",
            first.quantum, first.before, first.speed, l.multiple
        );
        found.push(l);
    }
    let (linear, law_l) = (&found[0], &found[1]);
    assert!(linear.multiple > PUSH_MULTIPLE, "through F3's push the crate leaves the walker at rest under the guard, so this case cannot go red");
    assert!(law_l.multiple < 1.0, "through the law's push the crate leaves the walker at rest faster than it came");
}

fn square_push(routine: Routine, listed: usize) -> f64 {
    let settings = controller();
    let character = character_shape(0, Vector::new(0.25, 0.25, 0.25));
    let record = [0.25 + SKIN + 0.12, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.12, 0.2, 0.12, 0.0];
    let speed = 1.0;
    let collision = CharacterCollision {
        handle: ColliderHandle::invalid(),
        character_pos: Pose::IDENTITY,
        translation_applied: Vector::ZERO,
        translation_remaining: Vector::new(speed * DT, 0.0, 0.0),
        hit: ShapeCastHit {
            time_of_impact: 0.0,
            witness1: Vector::new(0.25, 0.0, 0.0),
            witness2: Vector::new(-0.12, 0.0, 0.0),
            normal1: Vector::new(1.0, 0.0, 0.0),
            normal2: Vector::new(-1.0, 0.0, 0.0),
            status: ShapeCastStatus::Converged,
            subshape1: 0,
            subshape2: 0,
        },
    };
    let collisions = vec![collision; listed];
    let mut world = PhysicsWorld::new();
    let (body, co) = body_for(&record, false, 0, SEPARATE_DRIVEN).expect("the crate's record");
    let (handle, _) = world.insert(body, co);
    warm_broadphase(&mut world);
    let PhysicsWorld { broad_phase, narrow_phase, bodies, colliders, .. } = &mut world;
    let mut query = broad_phase.as_query_pipeline_mut(narrow_phase.query_dispatcher(), bodies, colliders, QueryFilter::new());
    let mut routine = routine;
    routine.push(&settings, DT, &mut query, &*character, 1.0, &collisions);
    assert_eq!(world.bodies[handle].mass(), 0.12 * 0.2 * 0.12 * 8.0, "the crate is not the engine's");
    world.bodies[handle].linvel().length() / speed
}

#[test]
fn the_smallest_crate_struck_square_leaves_the_laws_push_at_its_pushers_speed_and_f3s_at_about_six_and_a_half_times() {
    let mut linear = Vec::new();
    let mut law = Vec::new();
    for listed in 1..=5 {
        let (l, r, e) = (square_push(Routine::Linear, listed), square_push(Routine::Rapier, listed), square_push(Routine::Law, listed));
        println!("the square push listed {listed} times: the crate leaves at {e:.4} times the character's speed along the normal through the law's push, {l:.4} through F3's push, {r:.4} through Rapier's routine");
        assert_eq!(l.to_bits(), r.to_bits(), "with one dynamic collider in range F3's push and Rapier's routine push alike");
        linear.push(l);
        law.push(e);
    }
    assert!((linear[0] - 4.575).abs() < 0.001, "listed once the crate leaves F3's push at {}, not the measured 4.575", linear[0]);
    assert!((law[0] - 0.9031).abs() < 0.001, "listed once the crate leaves the law's push at {}, not the measured 0.9031", law[0]);
    for i in 1..5 {
        assert!((linear[i] - 6.375).abs() < 0.001, "listed {} times the crate leaves F3's push at {}, not the measured 6.375", i + 1, linear[i]);
        assert!((law[i] - 1.0006).abs() < 0.001, "listed {} times the crate leaves the law's push at {}, not the measured 1.0006", i + 1, law[i]);
    }
    assert!(linear.iter().all(|&m| m > PUSH_MULTIPLE), "F3's square push stays under the guard, so this case cannot go red");
    let highest = law.iter().copied().fold(0.0, f64::max);
    assert!(highest < PUSH_MULTIPLE);
    println!("through the law's push the highest is {highest:.4}; the guard's {PUSH_MULTIPLE} leaves {:.2} of headroom over it", PUSH_MULTIPLE / highest);
}

struct TimedPush<P: Pusher> {
    inner: P,
    spent: Duration,
}

impl<P: Pusher> Pusher for TimedPush<P> {
    fn push(
        &mut self,
        controller: &KinematicCharacterController,
        dt: f64,
        queries: &mut QueryPipelineMut,
        character_shape: &dyn Shape,
        character_mass: f64,
        collisions: &[CharacterCollision],
    ) {
        let start = Instant::now();
        self.inner.push(controller, dt, queries, character_shape, character_mass, collisions);
        self.spent += start.elapsed();
    }
}

const TIMED: [Routine; 4] = [Routine::Rapier, Routine::Off, Routine::Linear, Routine::Law];

#[derive(Default)]
struct SideBySide {
    spent: [Duration; 4],
}

impl Pusher for SideBySide {
    fn push(
        &mut self,
        controller: &KinematicCharacterController,
        dt: f64,
        queries: &mut QueryPipelineMut,
        character_shape: &dyn Shape,
        character_mass: f64,
        collisions: &[CharacterCollision],
    ) {
        for (k, routine) in TIMED.iter().enumerate() {
            let mut bodies = queries.bodies.clone();
            let mut colliders = queries.colliders.clone();
            let mut copy = QueryPipelineMut {
                dispatcher: queries.dispatcher,
                bvh: queries.bvh,
                bodies: &mut bodies,
                colliders: &mut colliders,
                filter: queries.filter,
            };
            let mut routine = *routine;
            let start = Instant::now();
            routine.push(controller, dt, &mut copy, character_shape, character_mass, collisions);
            self.spent[k] += start.elapsed();
        }
        Routine::Law.push(controller, dt, queries, character_shape, character_mass, collisions);
    }
}

#[test]
fn the_copy_costs_about_what_rapiers_routine_costs_a_quantum_with_either_change_on_the_red_world_red_room_a_and_the_product_scene() {
    let mut law = TestLaw::new();
    let rounds = 7;
    let labels = [
        "Rapier's routine",
        "the copy, both changes off",
        "F3's push, the push's mass off",
        "the law's push, the push's mass on",
    ];
    for name in ["push-mass-thin-box", "red-room-a", "product-scene"] {
        let run = law_run(name);
        let mut same: Vec<[f64; 4]> = (0..rounds)
            .map(|_| {
                let mut side = SideBySide::default();
                law.replay(&run, &mut Stride, &mut side, |_, _, _| {}, |_, _, _| {});
                side.spent.map(|d| d.as_secs_f64() * 1.0e6 / run.quanta as f64)
            })
            .collect();
        for (k, label) in labels.iter().enumerate() {
            same.sort_by(|a, b| a[k].total_cmp(&b[k]));
            println!(
                "{name}, {label}, on the same world before every push of the product binary's run: median of {rounds} runs, {:.3} us a quantum (from {:.3} to {:.3})",
                same[rounds / 2][k], same[0][k], same[rounds - 1][k]
            );
        }
        for (routine, label) in TIMED.iter().zip(labels) {
            let mut times: Vec<f64> = (0..rounds)
                .map(|_| {
                    let mut timed = TimedPush { inner: *routine, spent: Duration::ZERO };
                    law.replay(&run, &mut Stride, &mut timed, |_, _, _| {}, |_, _, _| {});
                    timed.spent.as_secs_f64() * 1.0e6 / run.quanta as f64
                })
                .collect();
            times.sort_by(|a, b| a.total_cmp(b));
            println!(
                "{name}, {label}, pushing its own run: median of {rounds} runs of {} quanta, {:.3} us a quantum (from {:.3} to {:.3})",
                run.quanta, times[rounds / 2], times[0], times[rounds - 1]
            );
            assert!(times[rounds / 2] > 0.0, "{name}, {label}: no time measured");
        }
    }
}
