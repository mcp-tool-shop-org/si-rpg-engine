// Thin C ABI / WebAssembly facade for the product physics law.
//
// All solver logic and state live under `crate::law`:
//   - `law::math`        — canonicalization, finiteness, quaternion normalization
//   - `law::signature`   — world geometry signatures and reload decisions (F1/S1)
//   - `law::world_build` — Rapier world construction, solver groups, broadphase warmup
//   - `law::switch`      — in-place body mode switches (F1/#71)
//   - `law::integrate`   — per-quantum character motion, pushes, and stepping (F2/F3/F4/F5)
//   - `law::snapshot`    — canonical binary snapshot serialization
//   - `law::state`       — `LawState`, encapsulating all mutable buffers and world state
//
// This module holds the single static `LawState` instance required by the
// WebAssembly C ABI and forwards every `#[unsafe(no_mangle)] pub extern "C"`
// entrypoint to it through `&raw mut LAW` / `&raw const LAW`.

use crate::impulses::Shove;
use crate::kcc::Stride;
use crate::law::math::canon;
use crate::law::state::LawState;

pub(crate) static mut LAW: LawState = LawState::new();

#[unsafe(no_mangle)]
pub extern "C" fn heights_ptr() -> *mut f64 {
    unsafe { (&mut *(&raw mut LAW)).heights.as_mut_ptr() }
}

/// Sizes the mesh buffers. Zero clears them, which a world without a mesh
/// must do so the previous world's mesh does not stay loaded.
#[unsafe(no_mangle)]
pub extern "C" fn mesh_prepare(n_verts: u32, n_idx: u32) -> u32 {
    let law = unsafe { &mut *(&raw mut LAW) };
    match law.mesh_prepare(n_verts, n_idx) {
        Ok(()) => 1,
        Err(_) => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn mesh_positions_ptr() -> *mut f64 {
    unsafe { (&mut *(&raw mut LAW)).mesh.positions.as_mut_ptr() }
}

#[unsafe(no_mangle)]
pub extern "C" fn mesh_indices_ptr() -> *mut u32 {
    unsafe { (&mut *(&raw mut LAW)).mesh.indices.as_mut_ptr() }
}

#[unsafe(no_mangle)]
pub extern "C" fn canon_zero(x: f64) -> f64 {
    if x.is_nan() { x } else { canon(x) }
}

#[unsafe(no_mangle)]
pub extern "C" fn solver_load(
    world_id: u32,
    n_bodies: u32,
    n_colliders: u32,
    rows: u32,
    cols: u32,
    cell: f64,
    shape: u32,
) -> u32 {
    let law = unsafe { &mut *(&raw mut LAW) };
    match law.ensure(world_id, n_bodies, n_colliders, rows, cols, cell, shape) {
        Ok(_) => 1,
        Err(_) => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn solver_step(
    world_id: u32,
    n_bodies: u32,
    n_colliders: u32,
    rows: u32,
    cols: u32,
    cell: f64,
    shape: u32,
) -> u32 {
    let law = unsafe { &mut *(&raw mut LAW) };
    match law.step_law(world_id, n_bodies, n_colliders, rows, cols, cell, shape, &mut Stride, &mut Shove) {
        Ok(()) => 1,
        Err(_) => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn snapshot_ptr() -> *const u8 {
    unsafe { (*(&raw const LAW)).snapshot.as_ptr() }
}

#[unsafe(no_mangle)]
pub extern "C" fn snapshot_len() -> u32 {
    unsafe { (*(&raw const LAW)).snapshot.len() as u32 }
}

/// The number of worlds `ensure` has built since instantiation (F1 pin 4):
/// one per first load, change of world, or change of geometry, and none for
/// a switch in place.
#[unsafe(no_mangle)]
pub extern "C" fn solver_rebuilds() -> u32 {
    unsafe { (*(&raw const LAW)).builds }
}
