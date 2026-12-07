#![no_main]

use libfuzzer_sys::fuzz_target;

const BODY_STRIDE: usize = 17;

fuzz_target!(|data: &[u8]| {
    if data.len() < 4 {
        return;
    }
    let world_id = u32::from_le_bytes([data[0], data[1], 0x55, 0xAA]);
    let n_verts = (data[2] as u32) % 24;
    let n_idx = (data[3] as u32) % 36;

    let prepared = si_solver::mesh_prepare(n_verts, n_idx);
    if n_idx % 3 != 0 {
        assert_eq!(prepared, 0, "index count not divisible by 3 must be refused");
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
        // Single valid dynamic box above origin.
        let b_dst = core::slice::from_raw_parts_mut(si_solver::bodies_ptr(), BODY_STRIDE);
        b_dst.copy_from_slice(&[
            0.0, 2.0, 0.0,
            0.0, 0.0, 0.0,
            0.0, 0.0, 0.0, 1.0,
            0.0, 0.0, 0.0,
            0.5, 0.5, 0.5,
            0.0,
        ]);
    }

    let loaded = si_solver::solver_load(world_id, 1, 0, 0, 0, 0.0, 0);
    if n_idx > 0 && (has_non_finite || has_bad_index) {
        assert_eq!(loaded, 0, "invalid mesh must be refused before trimesh build");
    } else if loaded == 1 {
        let stepped = si_solver::solver_step(world_id, 1, 0, 0, 0, 0.0, 0);
        if stepped == 1 {
            let out = unsafe { core::slice::from_raw_parts(si_solver::bodies_ptr(), BODY_STRIDE) };
            for slot in 0..13 {
                assert!(out[slot].is_finite(), "mesh step emitted non-finite state");
            }
        }
    }

    assert_eq!(si_solver::mesh_prepare(0, 0), 1);
});
