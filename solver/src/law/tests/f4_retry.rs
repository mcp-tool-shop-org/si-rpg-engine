// F4 floor-cast retry control (retry off vs pre-F4 digests, retry on vs
// boundary starts) and per-quantum timing tests.

use std::time::{Duration, Instant};

use rapier3d_f64::control::{
    CharacterCollision, EffectiveCharacterMovement, KinematicCharacterController,
};
use rapier3d_f64::prelude::*;

use super::{
    course, flat_walk, law_run, law_runs, movement_words, parting, step_run, Lanes, LawRun, Run,
    TestLaw, Timed, Today, MILLION, STEP_DIRECTIONS, STEP_STARTS,
};
use crate::impulses::Shove;
use crate::kcc::{Controller, Mover, Retry, Stride, RETRY_EXTRA_SKIN};
use crate::law::{SEPARATE_DRIVEN, SKIN};

const BOUNDARY: f64 = 2.5e-15;

const PRODUCT_SCENE_BEFORE_F4: &str = "feb8a18fcbbe0975";

const FLAT_WALKS_BEFORE_F4: [&str; 2] = ["75dfc64549d82edd", "624b5a19fc22dfad"];
const COURSE_BEFORE_F4: [&str; 10] = [
    "077138f1170521b9",
    "7cfcf2a9727b6f55",
    "b0dffa0d50eada9d",
    "ba04d3f55751a765",
    "7db3b4754ce6230d",
    "37c44721d70febc1",
    "a3e8eb219cf8e9e9",
    "b9b22805107fb409",
    "1b7de6e9bc01ad75",
    "9b29e7d1aafbfa6d",
];
const STEP_BEFORE_F4: &str = "02bc2be98a079485";

fn translated(run: &LawRun, dx: f64, dz: f64) -> LawRun {
    LawRun {
        name: format!("{} at ({dx:e}, 0, {dz:e})", run.name),
        quanta: run.quanta,
        shape: run.shape,
        rows: run.rows,
        cols: run.cols,
        cell: run.cell,
        colliders: run
            .colliders
            .iter()
            .map(|c| {
                let mut c = *c;
                c[0] += dx;
                c[1] += dx;
                c[4] += dz;
                c[5] += dz;
                c
            })
            .collect(),
        heights: run.heights.clone(),
        ids: run.ids.clone(),
        bodies: run
            .bodies
            .iter()
            .map(|b| {
                let mut b = *b;
                b[0] += dx;
                b[2] += dz;
                b
            })
            .collect(),
        pins: run.pins.clone(),
        edits: run
            .edits
            .iter()
            .map(|&(q, i, slot, v)| {
                (
                    q,
                    i,
                    slot,
                    match slot {
                        0 => v + dx,
                        2 => v + dz,
                        _ => v,
                    },
                )
            })
            .collect(),
        finals: Vec::new(),
        digest: String::new(),
    }
}

#[derive(Default)]
struct RetryControl {
    run: String,
    quantum: usize,
    calls: usize,
    fired: Vec<usize>,
    hits: Vec<usize>,
    parted: Option<String>,
    boundary: f64,
}

impl Mover for RetryControl {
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
        let law = Controller::<true, true>(controller);
        let mut ours = Vec::new();
        let on = law.move_shape(dt, queries, character_shape, character_pos, desired_translation, |hit| ours.push(hit));
        let mut theirs = Vec::new();
        let off = Controller::<true, false>(controller).move_shape(dt, queries, character_shape, character_pos, desired_translation, |hit| theirs.push(hit));
        let same = movement_words(&on, &ours) == movement_words(&off, &theirs);
        let retry = law.retry(dt, queries, character_shape, character_pos, desired_translation);
        let hit = match &retry {
            Retry::Idle => None,
            Retry::Missed => {
                self.fired.push(self.quantum);
                None
            }
            Retry::Hit(handle) => {
                self.fired.push(self.quantum);
                self.hits.push(self.quantum);
                Some(*handle)
            }
        };
        if self.parted.is_none() && same != hit.is_none() {
            self.parted = Some(format!(
                "{} quantum {}: the retry {:?}, and the copy with it on moved the character {} the copy with it off.\nwith it: {:?} {:?}\nwithout: {:?} {:?}",
                self.run, self.quantum, retry, if same { "as" } else { "differently from" }, on, ours, off, theirs
            ));
        }
        if let Some(handle) = hit {
            let collider = queries.colliders.get(handle).expect("the collider the retry hit");
            let pos12 = character_pos.inv_mul(collider.position());
            let distance = queries.dispatcher.distance(&pos12, character_shape, collider.shape()).expect("a distance from the character to the collider");
            self.boundary = self.boundary.max((distance.distance - SKIN).abs());
        }
        collisions.extend(ours);
        on
    }
}

#[test]
fn the_copy_with_its_retry_off_moves_the_character_as_the_law_did_before_f4_bit_for_bit() {
    let mut law = TestLaw::new();
    for run in law_runs() {
        let (_, digest) = law.replay(&run, &mut Today, &mut Shove, |_, _, _| {}, |_, _, _| {});
        let before = if run.name == "product-scene" { PRODUCT_SCENE_BEFORE_F4 } else { run.digest.as_str() };
        println!("{}: the copy with its retry off makes {digest}, before F4 {before}", run.name);
        assert_eq!(digest, before, "{}: the copy with its retry off is not the law before F4", run.name);
    }
    let digest = |law: &mut TestLaw, run: &Run| {
        let mut span = Lanes::new();
        law.driven_digests(run, &mut Today, &mut span, |_, _| {});
        span.digest()
    };
    for (offset, before) in [0.0, MILLION].into_iter().zip(FLAT_WALKS_BEFORE_F4) {
        let run = flat_walk(offset);
        let got = digest(&mut law, &run);
        println!("{}: the copy with its retry off makes {got}, before F4 {before}", run.name);
        assert_eq!(got, before, "{}: the copy with its retry off is not the law before F4", run.name);
    }
    for (run, before) in course().iter().zip(COURSE_BEFORE_F4) {
        let got = digest(&mut law, run);
        println!("{}: the copy with its retry off makes {got}, before F4 {before}", run.name);
        assert_eq!(got, before, "{}: the copy with its retry off is not the law before F4", run.name);
    }
    let mut span = Lanes::new();
    for direction in 0..STEP_DIRECTIONS.len() {
        for k in 0..STEP_STARTS {
            law.driven_digests(&step_run(direction, k), &mut Today, &mut span, |_, _| {});
        }
    }
    println!("the 0.29 step from 80 starts: the copy with its retry off makes {}, before F4 {STEP_BEFORE_F4}", span.digest());
    assert_eq!(span.digest(), STEP_BEFORE_F4, "the step from 80 starts: the copy with its retry off is not the law before F4");
}

struct Counted {
    run: String,
    calls: usize,
    fired: Vec<usize>,
    hits: Vec<usize>,
    boundary: f64,
}

fn count_driven(law: &mut TestLaw, run: &Run) -> Counted {
    let mut control = RetryControl { run: run.name.clone(), ..RetryControl::default() };
    let law_hashes = law.driven_digests(run, &mut control, &mut Lanes::new(), |c, q| c.quantum = q);
    let today = law.driven_digests(run, &mut Today, &mut Lanes::new(), |_, _| {});
    counted(control, &law_hashes, &today)
}

fn count_replayed(law: &mut TestLaw, run: &LawRun) -> Counted {
    let mut control = RetryControl { run: run.name.clone(), ..RetryControl::default() };
    let (law_hashes, digest) = law.replay_moved(run, &mut control, &mut Shove, SEPARATE_DRIVEN, |_, c, _, q| c.quantum = q, |_, _, _, _| {});
    if !run.digest.is_empty() {
        assert_eq!(digest, run.digest, "{}: the run under the control is not the product binary's", run.name);
    }
    let (today, _) = law.replay(run, &mut Today, &mut Shove, |_, _, _| {}, |_, _, _| {});
    counted(control, &law_hashes, &today)
}

fn counted(control: RetryControl, law: &[String], today: &[String]) -> Counted {
    if let Some(parted) = &control.parted {
        panic!("{parted}");
    }
    assert_eq!(parting(law, today), control.hits.first().copied(), "{}: run whole, the law does not part from the law with the retry off at the first hit", control.run);
    assert!(control.boundary <= BOUNDARY, "{}: a hit started {:e} from the skin, not on it", control.run, control.boundary);
    Counted { run: control.run, calls: control.calls, fired: control.fired, hits: control.hits, boundary: control.boundary }
}

fn print_counted(c: &Counted) {
    println!(
        "{}: {} calls; the retry fired {} times{}, hit {} times{}{}",
        c.run,
        c.calls,
        c.fired.len(),
        if c.fired.is_empty() { String::new() } else { format!(" (quanta {:?})", c.fired) },
        c.hits.len(),
        if c.hits.is_empty() { String::new() } else { format!(" (quanta {:?})", c.hits) },
        if c.hits.is_empty() { String::new() } else { format!(", each start within {:e} of the skin", c.boundary) },
    );
}

#[test]
fn with_the_retry_on_the_law_parts_from_the_law_before_f4_only_where_the_retry_hits_and_each_hit_starts_on_the_skin() {
    let mut law = TestLaw::new();
    let mut all: Vec<Counted> = Vec::new();

    let flat: Vec<Counted> = [0.0, MILLION].into_iter().map(|offset| count_driven(&mut law, &flat_walk(offset))).collect();
    let course: Vec<Counted> = course().iter().map(|run| count_driven(&mut law, run)).collect();
    let mut step = Counted { run: "the 0.29 step from 80 starts".to_string(), calls: 0, fired: Vec::new(), hits: Vec::new(), boundary: 0.0 };
    for direction in 0..STEP_DIRECTIONS.len() {
        for k in 0..STEP_STARTS {
            let c = count_driven(&mut law, &step_run(direction, k));
            step.calls += c.calls;
            step.fired.extend(c.fired);
            step.hits.extend(c.hits);
            step.boundary = step.boundary.max(c.boundary);
        }
    }
    let runs = law_runs();
    let scene = runs.iter().find(|run| run.name == "product-scene").expect("the product scene's law run");
    let far = count_replayed(&mut law, &translated(scene, MILLION, MILLION));
    let replayed: Vec<Counted> = runs.iter().map(|run| count_replayed(&mut law, run)).collect();

    let hits = |cs: &[Counted]| cs.iter().map(|c| c.hits.len()).sum::<usize>();
    for c in flat.iter().chain(&course).chain([&step, &far]).chain(&replayed) {
        print_counted(c);
    }
    let near = replayed.iter().find(|c| c.run == "product-scene").expect("the product scene's count");
    assert_eq!(hits(&flat), 8, "the retry's hits in the flat walks");
    assert_eq!(near.hits.len() + far.hits.len(), 8, "the retry's hits in the product scene at the origin and at (1e6, 0, 1e6)");
    assert_eq!(course.iter().map(|c| c.hits.len()).collect::<Vec<usize>>(), [0, 0, 0, 0, 0, 0, 0, 0, 2, 1], "the retry's hits in the course");
    assert_eq!(step.hits.len(), 3, "the retry's hits in the step from 80 starts");
    let elsewhere: Vec<&str> = replayed.iter().filter(|c| c.run != "product-scene" && !c.hits.is_empty()).map(|c| c.run.as_str()).collect();
    assert!(elsewhere.is_empty(), "the retry hit in law runs F4 does not move: {elsewhere:?}");

    all.extend(flat);
    all.extend(course);
    all.push(step);
    all.push(far);
    all.extend(replayed);
    let fired: usize = all.iter().map(|c| c.fired.len()).sum();
    let boundary = all.iter().map(|c| c.boundary).fold(0.0, f64::max);
    println!("over the course, the outcome runs, and the law runs: the retry fired {fired} times and hit {} times, every hit's start within {boundary:e} of the skin; the retry's skin is {RETRY_EXTRA_SKIN:e} larger", hits(&all));
    assert_eq!(hits(&all), 22);
}

#[derive(Default)]
struct RetryTimed {
    spent: [Duration; 2],
    calls: usize,
}

impl Mover for RetryTimed {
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
        let mut aside = Vec::new();
        let mut time_off = |spent: &mut Duration| {
            let start = Instant::now();
            let _ = Controller::<true, false>(controller).move_shape(dt, queries, character_shape, character_pos, desired_translation, |hit| aside.push(hit));
            *spent += start.elapsed();
        };
        let mut on = None;
        let mut time_on = |spent: &mut Duration, collisions: &mut Vec<CharacterCollision>| {
            let start = Instant::now();
            on = Some(Controller::<true, true>(controller).move_shape(dt, queries, character_shape, character_pos, desired_translation, |hit| collisions.push(hit)));
            *spent += start.elapsed();
        };
        let [off_spent, on_spent] = &mut self.spent;
        if self.calls % 2 == 0 {
            time_off(off_spent);
            time_on(on_spent, collisions);
        } else {
            time_on(on_spent, collisions);
            time_off(off_spent);
        }
        self.calls += 1;
        on.expect("the law's movement")
    }
}

#[test]
fn the_retry_costs_about_what_the_law_before_f4_cost_a_quantum_on_the_flat_walk_and_the_product_scene() {
    let mut law = TestLaw::new();
    let rounds = 7;
    let median = |mut times: Vec<f64>| -> (f64, f64, f64) {
        times.sort_by(|a, b| a.total_cmp(b));
        (times[times.len() / 2], times[0], times[times.len() - 1])
    };
    let scene = law_run("product-scene");
    let walk = flat_walk(0.0);
    for name in ["the flat walk at the origin", "the product scene"] {
        let quanta = (if name == "the product scene" { scene.quanta } else { walk.quanta }) as f64;
        let mut same: Vec<[f64; 2]> = Vec::new();
        let mut own: Vec<[f64; 2]> = Vec::new();
        for _ in 0..rounds {
            let mut side = RetryTimed::default();
            let mut off = Timed { inner: Today, spent: Duration::ZERO, calls: 0 };
            let mut on = Timed { inner: Stride, spent: Duration::ZERO, calls: 0 };
            if name == "the product scene" {
                law.replay(&scene, &mut side, &mut Shove, |_, _, _| {}, |_, _, _| {});
                law.replay(&scene, &mut off, &mut Shove, |_, _, _| {}, |_, _, _| {});
                law.replay(&scene, &mut on, &mut Shove, |_, _, _| {}, |_, _, _| {});
            } else {
                law.drive(&walk, &mut side, |_, _| {}, |_, _| {});
                law.drive(&walk, &mut off, |_, _| {}, |_, _| {});
                law.drive(&walk, &mut on, |_, _| {}, |_, _| {});
            }
            same.push(side.spent.map(|d| d.as_secs_f64() * 1.0e6 / quanta));
            own.push([off.spent, on.spent].map(|d| d.as_secs_f64() * 1.0e6 / quanta));
        }
        for (k, label) in ["the retry off (the law before F4)", "the retry on (the law)"].iter().enumerate() {
            let (m, lo, hi) = median(same.iter().map(|t| t[k]).collect());
            println!("{name}, {label}, on the same inputs at every call of the law's run: median of {rounds} runs, {m:.3} us a quantum (from {lo:.3} to {hi:.3})");
            let (m, lo, hi) = median(own.iter().map(|t| t[k]).collect());
            println!("{name}, {label}, each driving its own run: median of {rounds} runs, {m:.3} us a quantum (from {lo:.3} to {hi:.3})");
        }
        assert!(same.iter().chain(&own).all(|t| t[0] > 0.0 && t[1] > 0.0));
    }
}
