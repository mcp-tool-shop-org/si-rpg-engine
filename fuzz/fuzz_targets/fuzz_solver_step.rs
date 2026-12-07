#![no_main]

use libfuzzer_sys::fuzz_target;

const MAX_BODIES: usize = 64;
const MAX_COLLIDERS: usize = 64;
const BODY_STRIDE: usize = 17;
const COLLIDER_STRIDE: usize = 10;
const MAX_HEIGHTS: usize = 256;

struct Cursor<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn take_u8(&mut self) -> u8 {
        if self.pos < self.data.len() {
            let b = self.data[self.pos];
            self.pos += 1;
            b
        } else {
            0
        }
    }

    fn take_u32(&mut self) -> u32 {
        let mut bytes = [0u8; 4];
        for slot in &mut bytes {
            *slot = self.take_u8();
        }
        u32::from_le_bytes(bytes)
    }

    fn take_f64(&mut self) -> f64 {
        let mut bytes = [0u8; 8];
        for slot in &mut bytes {
            *slot = self.take_u8();
        }
        f64::from_le_bytes(bytes)
    }

    fn take_bounded_f64(&mut self, scale: f64) -> f64 {
        let raw = self.take_u8();
        match raw {
            0 => 0.0,
            1 => -0.0,
            2 => f64::NAN,
            3 => f64::INFINITY,
            4 => f64::NEG_INFINITY,
            _ => {
                let signed = (raw as i32) - 128;
                (signed as f64 / 128.0) * scale
            }
        }
    }
}

fuzz_target!(|data: &[u8]| {
    if data.len() < 8 {
        return;
    }
    let mut cur = Cursor::new(data);
    let world_id = cur.take_u32();
    let mode_selector = cur.take_u8();
    let n_bodies = if mode_selector & 1 == 0 {
        (cur.take_u8() as u32) % 9
    } else {
        (cur.take_u8() as u32) % 68
    };
    let n_colliders = if mode_selector & 2 == 0 {
        (cur.take_u8() as u32) % 9
    } else {
        (cur.take_u8() as u32) % 68
    };
    let rows = (cur.take_u8() as u32) % 6;
    let cols = (cur.take_u8() as u32) % 6;
    let shape = (cur.take_u8() as u32) % 3;
    let cell = if mode_selector & 4 == 0 {
        cur.take_bounded_f64(4.0)
    } else {
        cur.take_f64()
    };

    assert_eq!(si_solver::mesh_prepare(0, 0), 1);

    let body_count = (n_bodies as usize).min(MAX_BODIES);
    let collider_count = (n_colliders as usize).min(MAX_COLLIDERS);

    let mut body_backup = vec![0.0f64; body_count * BODY_STRIDE];
    let mut collider_backup = vec![0.0f64; collider_count * COLLIDER_STRIDE];
    let mut height_backup = [0.0f64; MAX_HEIGHTS];

    for i in 0..body_count {
        let base = i * BODY_STRIDE;
        let structured = (cur.take_u8() & 1) == 0;
        if structured {
            body_backup[base] = cur.take_bounded_f64(16.0);
            body_backup[base + 1] = cur.take_bounded_f64(16.0);
            body_backup[base + 2] = cur.take_bounded_f64(16.0);
            body_backup[base + 3] = cur.take_bounded_f64(4.0);
            body_backup[base + 4] = cur.take_bounded_f64(4.0);
            body_backup[base + 5] = cur.take_bounded_f64(4.0);
            body_backup[base + 6] = cur.take_bounded_f64(1.0);
            body_backup[base + 7] = cur.take_bounded_f64(1.0);
            body_backup[base + 8] = cur.take_bounded_f64(1.0);
            body_backup[base + 9] = cur.take_bounded_f64(1.0);
            body_backup[base + 10] = cur.take_bounded_f64(2.0);
            body_backup[base + 11] = cur.take_bounded_f64(2.0);
            body_backup[base + 12] = cur.take_bounded_f64(2.0);
            body_backup[base + 13] = cur.take_bounded_f64(2.0).abs().max(0.05);
            body_backup[base + 14] = cur.take_bounded_f64(2.0).abs().max(0.05);
            body_backup[base + 15] = cur.take_bounded_f64(2.0).abs().max(0.05);
            body_backup[base + 16] = (cur.take_u8() % 5) as f64;
        } else {
            for k in 0..BODY_STRIDE {
                body_backup[base + k] = cur.take_f64();
            }
        }
    }

    for j in 0..collider_count {
        let base = j * COLLIDER_STRIDE;
        let x0 = cur.take_bounded_f64(16.0);
        let y0 = cur.take_bounded_f64(16.0);
        let z0 = cur.take_bounded_f64(16.0);
        collider_backup[base] = x0;
        collider_backup[base + 1] = x0 + cur.take_bounded_f64(4.0).abs();
        collider_backup[base + 2] = y0;
        collider_backup[base + 3] = y0 + cur.take_bounded_f64(4.0).abs();
        collider_backup[base + 4] = z0;
        collider_backup[base + 5] = z0 + cur.take_bounded_f64(4.0).abs();
        collider_backup[base + 6] = 0.0;
        collider_backup[base + 7] = 0.0;
        collider_backup[base + 8] = 0.0;
        collider_backup[base + 9] = 1.0;
    }

    let h_len = ((rows as usize).saturating_mul(cols as usize)).min(MAX_HEIGHTS);
    for h in &mut height_backup[..h_len] {
        *h = cur.take_bounded_f64(4.0);
    }

    let write_inputs = |bodies: &[f64], colliders: &[f64], heights: &[f64]| unsafe {
        let b_dst = core::slice::from_raw_parts_mut(si_solver::bodies_ptr(), bodies.len());
        b_dst.copy_from_slice(bodies);
        let c_dst = core::slice::from_raw_parts_mut(si_solver::colliders_ptr(), colliders.len());
        c_dst.copy_from_slice(colliders);
        let h_dst = core::slice::from_raw_parts_mut(si_solver::heights_ptr(), MAX_HEIGHTS);
        h_dst.copy_from_slice(heights);
    };

    write_inputs(&body_backup, &collider_backup, &height_backup);
    let loaded = si_solver::solver_load(world_id, n_bodies, n_colliders, rows, cols, cell, shape);

    if n_bodies as usize > MAX_BODIES || n_colliders as usize > MAX_COLLIDERS {
        assert_eq!(loaded, 0, "over-limit counts must be refused");
        return;
    }

    if loaded == 1 {
        let stepped = si_solver::solver_step(world_id, n_bodies, n_colliders, rows, cols, cell, shape);
        if stepped == 1 {
            let snap_len = si_solver::snapshot_len() as usize;
            assert!(snap_len > 0, "accepted step must emit a non-empty snapshot");
            let snap1 = unsafe { core::slice::from_raw_parts(si_solver::snapshot_ptr(), snap_len) }.to_vec();
            let out_bodies = unsafe {
                core::slice::from_raw_parts(si_solver::bodies_ptr(), body_count * BODY_STRIDE)
            };
            for i in 0..body_count {
                let base = i * BODY_STRIDE;
                for slot in 0..13 {
                    assert!(out_bodies[base + slot].is_finite(), "accepted step wrote non-finite slot");
                }
                assert!(out_bodies[base + 9] >= 0.0, "canonical quaternion must have qw >= 0");
            }

            // Deterministic reload check on a distinct world_id.
            let replay_id = world_id.wrapping_add(1);
            write_inputs(&body_backup, &collider_backup, &height_backup);
            assert_eq!(
                si_solver::solver_load(replay_id, n_bodies, n_colliders, rows, cols, cell, shape),
                1
            );
            assert_eq!(
                si_solver::solver_step(replay_id, n_bodies, n_colliders, rows, cols, cell, shape),
                1
            );
            let snap2 = unsafe {
                core::slice::from_raw_parts(si_solver::snapshot_ptr(), si_solver::snapshot_len() as usize)
            };
            assert_eq!(snap1.as_slice(), snap2, "deterministic replay snapshot diverged");
        }
    }
});
