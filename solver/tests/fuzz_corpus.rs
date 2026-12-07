// Seed-corpus property tests mirroring the three cargo-fuzz targets under fuzz/.
// Executed directly by `cargo test --release --locked` in solver/ so every CI run
// exercises adversarial and randomized byte streams against the real solver exports.

use std::sync::Mutex;

const MAX_BODIES: usize = 64;
const MAX_COLLIDERS: usize = 64;
const BODY_STRIDE: usize = 17;
const COLLIDER_STRIDE: usize = 10;
const MAX_HEIGHTS: usize = 256;

// Global C ABI buffers in si-solver are static mut; serialize corpus tests.
static SOLVER_LOCK: Mutex<()> = Mutex::new(());

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn next_u8(&mut self) -> u8 {
        (self.next_u64() & 0xff) as u8
    }

    fn fill_bytes(&mut self, buf: &mut [u8]) {
        for slot in buf.iter_mut() {
            *slot = self.next_u8();
        }
    }
}

fn write_valid_body(buf: &mut [f64], index: usize, y: f64, mode: f64) {
    let base = index * BODY_STRIDE;
    buf[base..base + BODY_STRIDE].copy_from_slice(&[
        0.0, y, 0.0,
        0.0, 0.0, 0.0,
        0.0, 0.0, 0.0, 1.0,
        0.0, 0.0, 0.0,
        0.5, 0.5, 0.5,
        mode,
    ]);
}

fn run_box_step_case(data: &[u8]) {
    if data.len() < 10 {
        return;
    }
    let sample = f64::from_le_bytes([
        data[0], data[1], data[2], data[3], data[4], data[5], data[6], data[7],
    ]);
    let cz = si_solver::canon_zero(sample);
    if sample.is_nan() {
        assert!(cz.is_nan());
    } else if sample == 0.0 {
        assert_eq!(cz, 0.0);
        assert!(cz.is_sign_positive());
    } else {
        assert_eq!(cz.to_bits(), sample.to_bits());
    }

    let n_bodies = (data[8] as u32) % 70;
    let n_colliders = (data[9] as u32) % 70;
    let body_count = (n_bodies as usize).min(MAX_BODIES);
    let collider_count = (n_colliders as usize).min(MAX_COLLIDERS);

    let mut idx = 10usize;
    let mut take_f64 = || -> f64 {
        let mut buf = [0u8; 8];
        for b in &mut buf {
            if idx < data.len() {
                *b = data[idx];
                idx += 1;
            }
        }
        f64::from_le_bytes(buf)
    };

    let mut bad_mode = false;
    unsafe {
        let bodies = core::slice::from_raw_parts_mut(si_solver::bodies_ptr(), body_count * BODY_STRIDE);
        for i in 0..body_count {
            let base = i * BODY_STRIDE;
            for k in 0..BODY_STRIDE {
                bodies[base + k] = take_f64();
            }
            let m = bodies[base + 16];
            if m != 0.0 && m != 1.0 && m != 2.0 && m != 3.0 {
                bad_mode = true;
            }
        }
        let colliders = core::slice::from_raw_parts_mut(
            si_solver::colliders_ptr(),
            collider_count * COLLIDER_STRIDE,
        );
        for slot in colliders.iter_mut() {
            *slot = take_f64();
        }
    }

    let ok = si_solver::step(n_bodies, n_colliders);
    if n_bodies as usize > MAX_BODIES || n_colliders as usize > MAX_COLLIDERS || bad_mode {
        assert_eq!(ok, 0);
    } else if ok == 1 {
        let bodies = unsafe { core::slice::from_raw_parts(si_solver::bodies_ptr(), body_count * BODY_STRIDE) };
        for i in 0..body_count {
            let base = i * BODY_STRIDE;
            for slot in 0..6 {
                assert!(!bodies[base + slot].is_nan());
            }
        }
    }
}

fn run_mesh_case(data: &[u8]) {
    if data.len() < 4 {
        return;
    }
    let world_id = u32::from_le_bytes([data[0], data[1], 0x55, 0xAA]);
    let n_verts = (data[2] as u32) % 16;
    let n_idx = (data[3] as u32) % 24;

    let prepared = si_solver::mesh_prepare(n_verts, n_idx);
    if n_idx % 3 != 0 {
        assert_eq!(prepared, 0);
        return;
    }
    assert_eq!(prepared, 1);

    let mut pos = 4usize;
    let mut next_u8 = || -> u8 {
        if pos < data.len() {
            let b = data[pos];
            pos += 1;
            b
        } else {
            0
        }
    };

    let mut positions = vec![0.0f64; n_verts as usize * 3];
    let mut has_non_finite = false;
    for v in &mut positions {
        let tag = next_u8();
        *v = match tag {
            0 => f64::NAN,
            1 => f64::INFINITY,
            2 => f64::NEG_INFINITY,
            _ => ((tag as i32) - 128) as f64 * 0.25,
        };
        if !v.is_finite() {
            has_non_finite = true;
        }
    }

    let mut indices = vec![0u32; n_idx as usize];
    let mut has_bad_index = false;
    for idx in &mut indices {
        let raw = next_u8() as u32;
        *idx = if raw == 255 {
            n_verts.saturating_add(1)
        } else if n_verts > 0 {
            raw % (n_verts + 2)
        } else {
            raw
        };
        if *idx >= n_verts {
            has_bad_index = true;
        }
    }
    for tri in indices.chunks_exact(3) {
        if tri[0] == tri[1] || tri[1] == tri[2] || tri[0] == tri[2] {
            has_bad_index = true;
        }
    }

    unsafe {
        if !positions.is_empty() {
            let p_dst = core::slice::from_raw_parts_mut(si_solver::mesh_positions_ptr(), positions.len());
            p_dst.copy_from_slice(&positions);
        }
        if !indices.is_empty() {
            let i_dst = core::slice::from_raw_parts_mut(si_solver::mesh_indices_ptr(), indices.len());
            i_dst.copy_from_slice(&indices);
        }
        let b_dst = core::slice::from_raw_parts_mut(si_solver::bodies_ptr(), BODY_STRIDE);
        write_valid_body(b_dst, 0, 2.0, 0.0);
    }

    let loaded = si_solver::solver_load(world_id, 1, 0, 0, 0, 0.0, 0);
    if n_idx > 0 && (has_non_finite || has_bad_index) {
        assert_eq!(loaded, 0);
    } else if loaded == 1 {
        let stepped = si_solver::solver_step(world_id, 1, 0, 0, 0, 0.0, 0);
        if stepped == 1 {
            let out = unsafe { core::slice::from_raw_parts(si_solver::bodies_ptr(), BODY_STRIDE) };
            for slot in 0..13 {
                assert!(out[slot].is_finite());
            }
        }
    }
    assert_eq!(si_solver::mesh_prepare(0, 0), 1);
}

#[test]
fn corpus_box_step_and_canon_zero() {
    let _guard = SOLVER_LOCK.lock().unwrap();
    // Explicit edge seeds: -0.0, +0.0, NaN, +/-Inf, subnormal.
    for value in [-0.0f64, 0.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY, f64::MIN_POSITIVE / 2.0] {
        let mut seed = Vec::with_capacity(64);
        seed.extend_from_slice(&value.to_le_bytes());
        seed.push(1); // n_bodies
        seed.push(0); // n_colliders
        for _ in 0..BODY_STRIDE {
            seed.extend_from_slice(&0.0f64.to_le_bytes());
        }
        run_box_step_case(&seed);
    }

    // Over-limit counts and invalid body modes must be refused.
    assert_eq!(si_solver::step((MAX_BODIES + 1) as u32, 0), 0);
    assert_eq!(si_solver::step(0, (MAX_COLLIDERS + 1) as u32), 0);
    for bad_mode in [-1.0, 0.5, 1.5, 4.0, f64::NAN, f64::INFINITY] {
        unsafe {
            let bodies = core::slice::from_raw_parts_mut(si_solver::bodies_ptr(), BODY_STRIDE);
            write_valid_body(bodies, 0, 1.0, bad_mode);
        }
        assert_eq!(si_solver::step(1, 0), 0);
    }

    // Deterministic randomized byte corpus (256 cases).
    let mut rng = Rng::new(0x51_52_50_47_0000_0001);
    let mut buf = vec![0u8; 256];
    for _ in 0..256 {
        rng.fill_bytes(&mut buf);
        run_box_step_case(&buf);
    }
}

#[test]
fn corpus_mesh_validation_and_recovery() {
    let _guard = SOLVER_LOCK.lock().unwrap();

    // Non-multiple-of-3 index counts and excessive triangle counts must be refused.
    assert_eq!(si_solver::mesh_prepare(3, 1), 0);
    assert_eq!(si_solver::mesh_prepare(3, 2), 0);
    assert_eq!(si_solver::mesh_prepare(3, 3_000_000), 0);

    // Valid two-triangle floor mesh must load and step cleanly.
    assert_eq!(si_solver::mesh_prepare(4, 6), 1);
    unsafe {
        let p = core::slice::from_raw_parts_mut(si_solver::mesh_positions_ptr(), 12);
        p.copy_from_slice(&[
            -5.0, 0.0, -5.0,
             5.0, 0.0, -5.0,
             5.0, 0.0,  5.0,
            -5.0, 0.0,  5.0,
        ]);
        let idx = core::slice::from_raw_parts_mut(si_solver::mesh_indices_ptr(), 6);
        idx.copy_from_slice(&[0, 1, 2, 0, 2, 3]);
        let bodies = core::slice::from_raw_parts_mut(si_solver::bodies_ptr(), BODY_STRIDE);
        write_valid_body(bodies, 0, 1.5, 0.0);
    }
    assert_eq!(si_solver::solver_load(9101, 1, 0, 0, 0, 0.0, 0), 1);
    assert_eq!(si_solver::solver_step(9101, 1, 0, 0, 0, 0.0, 0), 1);

    // Repeated index and out-of-range index must be refused cleanly.
    assert_eq!(si_solver::mesh_prepare(3, 3), 1);
    unsafe {
        let p = core::slice::from_raw_parts_mut(si_solver::mesh_positions_ptr(), 9);
        p.copy_from_slice(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]);
        let idx = core::slice::from_raw_parts_mut(si_solver::mesh_indices_ptr(), 3);
        idx.copy_from_slice(&[0, 1, 1]);
    }
    assert_eq!(si_solver::solver_load(9102, 1, 0, 0, 0, 0.0, 0), 0);
    unsafe {
        let idx = core::slice::from_raw_parts_mut(si_solver::mesh_indices_ptr(), 3);
        idx.copy_from_slice(&[0, 1, 99]);
    }
    assert_eq!(si_solver::solver_load(9103, 1, 0, 0, 0, 0.0, 0), 0);
    assert_eq!(si_solver::mesh_prepare(0, 0), 1);

    // Deterministic randomized mesh corpus (256 cases).
    let mut rng = Rng::new(0x51_52_50_47_0000_0002);
    let mut buf = vec![0u8; 160];
    for _ in 0..256 {
        rng.fill_bytes(&mut buf);
        run_mesh_case(&buf);
    }
}

#[test]
fn corpus_solver_load_step_and_determinism() {
    let _guard = SOLVER_LOCK.lock().unwrap();
    assert_eq!(si_solver::mesh_prepare(0, 0), 1);

    // Adversarial quaternion and scalar seeds (zero quat, overflow 1e154, underflow 1e-280, NaN/Inf).
    let extreme_quats: [[f64; 4]; 6] = [
        [0.0, 0.0, 0.0, 0.0],
        [1.0e154, 1.0e154, 0.0, 1.0e154],
        [1.0e-280, 0.0, 0.0, 1.0e-280],
        [f64::NAN, 0.0, 0.0, 1.0],
        [f64::INFINITY, 0.0, 0.0, 1.0],
        [0.0, 0.0, 0.0, -1.0],
    ];
    for (idx, q) in extreme_quats.iter().enumerate() {
        unsafe {
            let bodies = core::slice::from_raw_parts_mut(si_solver::bodies_ptr(), BODY_STRIDE);
            write_valid_body(bodies, 0, 2.0, 0.0);
            bodies[6..10].copy_from_slice(q);
        }
        let wid = 9200 + idx as u32;
        let ok = si_solver::solver_load(wid, 1, 0, 0, 0, 0.0, 0);
        if idx == 0 || idx == 3 || idx == 4 {
            assert_eq!(ok, 0, "unnormalizable quaternion case {idx} must be refused");
        } else {
            assert_eq!(ok, 1, "valid scalable quaternion case {idx} must load");
            assert_eq!(si_solver::solver_step(wid, 1, 0, 0, 0, 0.0, 0), 1);
            let out = unsafe { core::slice::from_raw_parts(si_solver::bodies_ptr(), BODY_STRIDE) };
            assert!(out[9] >= 0.0 && out[9].is_finite());
        }
    }

    // Randomized multi-body + collider + heightfield corpus (128 cases) with determinism checks.
    let mut rng = Rng::new(0x51_52_50_47_0000_0003);
    for case in 0..128u32 {
        let n_bodies = (rng.next_u8() as u32 % 4) + 1;
        let n_colliders = rng.next_u8() as u32 % 4;
        let use_hf = (rng.next_u8() & 3) == 0;
        let (rows, cols, cell) = if use_hf {
            let r = (rng.next_u8() as u32 % 3) + 2;
            let c = (rng.next_u8() as u32 % 3) + 2;
            (r, c, 1.0 + (rng.next_u8() as f64 / 255.0))
        } else {
            (0, 0, 0.0)
        };
        let shape = (rng.next_u8() as u32) % 2;

        let mut bodies = vec![0.0f64; n_bodies as usize * BODY_STRIDE];
        for i in 0..n_bodies as usize {
            let base = i * BODY_STRIDE;
            let mode = (rng.next_u8() % 4) as f64;
            bodies[base] = ((rng.next_u8() as i32 - 128) as f64) * 0.05;
            bodies[base + 1] = 1.5 + (i as f64) * 1.5;
            bodies[base + 2] = ((rng.next_u8() as i32 - 128) as f64) * 0.05;
            bodies[base + 3] = ((rng.next_u8() as i32 - 128) as f64) * 0.01;
            bodies[base + 4] = ((rng.next_u8() as i32 - 128) as f64) * 0.01;
            bodies[base + 5] = ((rng.next_u8() as i32 - 128) as f64) * 0.01;
            bodies[base + 6] = 0.0;
            bodies[base + 7] = 0.0;
            bodies[base + 8] = 0.0;
            bodies[base + 9] = 1.0;
            bodies[base + 10] = 0.0;
            bodies[base + 11] = 0.0;
            bodies[base + 12] = 0.0;
            bodies[base + 13] = 0.25 + (rng.next_u8() as f64 / 512.0);
            bodies[base + 14] = 0.25 + (rng.next_u8() as f64 / 512.0);
            bodies[base + 15] = 0.25 + (rng.next_u8() as f64 / 512.0);
            bodies[base + 16] = mode;
        }

        let mut colliders = vec![0.0f64; n_colliders as usize * COLLIDER_STRIDE];
        for j in 0..n_colliders as usize {
            let base = j * COLLIDER_STRIDE;
            let cx = ((rng.next_u8() as i32 - 128) as f64) * 0.05;
            let cz = ((rng.next_u8() as i32 - 128) as f64) * 0.05;
            colliders[base] = cx - 2.0;
            colliders[base + 1] = cx + 2.0;
            colliders[base + 2] = -1.0;
            colliders[base + 3] = 0.0;
            colliders[base + 4] = cz - 2.0;
            colliders[base + 5] = cz + 2.0;
            colliders[base + 6] = 0.0;
            colliders[base + 7] = 0.0;
            colliders[base + 8] = 0.0;
            colliders[base + 9] = 1.0;
        }

        let mut heights = [0.0f64; MAX_HEIGHTS];
        for h in heights.iter_mut().take((rows * cols) as usize) {
            *h = ((rng.next_u8() as i32 - 128) as f64) * 0.005;
        }

        let load_inputs = |b: &[f64], c: &[f64], h: &[f64]| unsafe {
            core::slice::from_raw_parts_mut(si_solver::bodies_ptr(), b.len()).copy_from_slice(b);
            core::slice::from_raw_parts_mut(si_solver::colliders_ptr(), c.len()).copy_from_slice(c);
            core::slice::from_raw_parts_mut(si_solver::heights_ptr(), MAX_HEIGHTS).copy_from_slice(h);
        };

        let w1 = 10_000 + case * 2;
        load_inputs(&bodies, &colliders, &heights);
        assert_eq!(si_solver::solver_load(w1, n_bodies, n_colliders, rows, cols, cell, shape), 1);
        assert_eq!(si_solver::solver_step(w1, n_bodies, n_colliders, rows, cols, cell, shape), 1);
        let snap1 = unsafe {
            core::slice::from_raw_parts(si_solver::snapshot_ptr(), si_solver::snapshot_len() as usize)
        }
        .to_vec();
        assert!(!snap1.is_empty());

        let w2 = w1 + 1;
        load_inputs(&bodies, &colliders, &heights);
        assert_eq!(si_solver::solver_load(w2, n_bodies, n_colliders, rows, cols, cell, shape), 1);
        assert_eq!(si_solver::solver_step(w2, n_bodies, n_colliders, rows, cols, cell, shape), 1);
        let snap2 = unsafe {
            core::slice::from_raw_parts(si_solver::snapshot_ptr(), si_solver::snapshot_len() as usize)
        };
        assert_eq!(snap1.as_slice(), snap2, "case {case} snapshot was non-deterministic");
    }
}
