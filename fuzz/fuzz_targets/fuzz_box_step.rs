#![no_main]

use libfuzzer_sys::fuzz_target;

const MAX_BODIES: usize = 64;
const MAX_COLLIDERS: usize = 64;
const BODY_STRIDE: usize = 17;
const COLLIDER_STRIDE: usize = 10;

fuzz_target!(|data: &[u8]| {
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
        assert!(cz.is_sign_positive(), "canon_zero(-0.0) must be +0.0");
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
        let colliders = core::slice::from_raw_parts_mut(si_solver::colliders_ptr(), collider_count * COLLIDER_STRIDE);
        for slot in colliders.iter_mut() {
            *slot = take_f64();
        }
    }

    let ok = si_solver::step(n_bodies, n_colliders);
    if n_bodies as usize > MAX_BODIES || n_colliders as usize > MAX_COLLIDERS || bad_mode {
        assert_eq!(ok, 0, "invalid counts or body mode must be refused");
    } else if ok == 1 {
        let bodies = unsafe { core::slice::from_raw_parts(si_solver::bodies_ptr(), body_count * BODY_STRIDE) };
        for i in 0..body_count {
            let base = i * BODY_STRIDE;
            for slot in 0..6 {
                assert!(!bodies[base + slot].is_nan(), "accepted box step must not emit NaN");
            }
        }
    }
});
