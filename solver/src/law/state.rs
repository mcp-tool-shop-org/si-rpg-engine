// Encapsulated, instantiable solver state (`LawState`).
//
// Owns all mutable buffers (bodies, colliders, heights, trimesh input),
// the loaded Rapier world, the canonical snapshot buffer, and the rebuild
// counter. The wasm C ABI facade in `rapier_law.rs` holds one `static mut`
// instance of `LawState`, while native unit tests instantiate independent
// `LawState::new()` instances and run concurrently without a global mutex.

use crate::impulses::Pusher;
use crate::kcc::Mover;
use crate::law::integrate::integrate;
use crate::law::signature::{same_world, signature, MeshInput, MAX_MESH_TRIANGLES};
use crate::law::snapshot::rebuild_snapshot;
use crate::law::switch::{switch_in_place, Load};
use crate::law::world_build::{build_world, Loaded};
use crate::law::{MAX_HEIGHTS, SEPARATE_DRIVEN};
use crate::{Refusal, BODY_STRIDE, COLLIDER_STRIDE, MAX_BODIES, MAX_COLLIDERS};

pub(crate) struct LawState {
    pub(crate) bodies: [f64; MAX_BODIES * BODY_STRIDE],
    pub(crate) colliders: [f64; MAX_COLLIDERS * COLLIDER_STRIDE],
    pub(crate) heights: [f64; MAX_HEIGHTS],
    pub(crate) mesh: MeshInput,
    pub(crate) loaded: Option<Loaded>,
    pub(crate) snapshot: Vec<u8>,
    pub(crate) builds: u32,
}

impl LawState {
    pub(crate) const fn new() -> Self {
        Self {
            bodies: [0.0; MAX_BODIES * BODY_STRIDE],
            colliders: [0.0; MAX_COLLIDERS * COLLIDER_STRIDE],
            heights: [0.0; MAX_HEIGHTS],
            mesh: MeshInput::new(),
            loaded: None,
            snapshot: Vec::new(),
            builds: 0,
        }
    }

    /// Sizes the mesh buffers. Zero clears them, which a world without a mesh
    /// must do so the previous world's mesh does not stay loaded.
    pub(crate) fn mesh_prepare(&mut self, n_verts: u32, n_idx: u32) -> Result<(), Refusal> {
        if n_idx % 3 != 0 {
            return Err(Refusal::Mesh);
        }
        let triangles = n_idx / 3;
        if triangles > MAX_MESH_TRIANGLES || n_verts > MAX_MESH_TRIANGLES.saturating_mul(3) {
            return Err(Refusal::Mesh);
        }
        self.mesh.positions.resize(n_verts as usize * 3, 0.0);
        self.mesh.indices.resize(n_idx as usize, 0);
        Ok(())
    }

    /// Makes the loaded world the one the records describe. The same world with
    /// the same modes is kept. The same world with other modes switches its
    /// bodies in place (F1 pins 1 and 2) and stores the new masks. Anything else
    /// (no world yet, another world id, other counts, grid, geometry, or
    /// character shape) builds a new world from the records and counts the build.
    /// The solver groups are `SEPARATE_DRIVEN`, on. A test that builds with them
    /// off calls `ensure_separated`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn ensure(
        &mut self,
        world_id: u32,
        n_bodies: u32,
        n_colliders: u32,
        rows: u32,
        cols: u32,
        cell: f64,
        shape: u32,
    ) -> Result<Load, Refusal> {
        self.ensure_separated(world_id, n_bodies, n_colliders, rows, cols, cell, shape, SEPARATE_DRIVEN)
    }

    /// `ensure` with dispatch 128's solver groups named. The build and every
    /// driven switch of this call use `separate`. Off, both leave Rapier's
    /// default solver groups. A world already built has to be stepped with the
    /// same value: a kept world does not rewrite the groups it was built with.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn ensure_separated(
        &mut self,
        world_id: u32,
        n_bodies: u32,
        n_colliders: u32,
        rows: u32,
        cols: u32,
        cell: f64,
        shape: u32,
        separate: bool,
    ) -> Result<Load, Refusal> {
        let sig = signature(
            &self.bodies,
            &self.colliders,
            &self.heights,
            &self.mesh,
            world_id,
            n_bodies,
            n_colliders,
            rows,
            cols,
            cell,
            shape,
        )?;
        if let Some(loaded) = self.loaded.as_mut() {
            if same_world(&loaded.signature, &sig) {
                if loaded.signature.driven == sig.driven && loaded.signature.carried == sig.carried {
                    return Ok(Load::Kept);
                }
                switch_in_place(&self.bodies, loaded, sig.driven, sig.carried, separate)?;
                rebuild_snapshot(&self.bodies, loaded, &mut self.snapshot)?;
                return Ok(Load::Switched);
            }
        }
        let loaded = build_world(&self.bodies, &self.colliders, &self.heights, &self.mesh, sig, separate)?;
        self.loaded = Some(loaded);
        self.builds = self.builds.wrapping_add(1);
        if let Some(loaded) = self.loaded.as_ref() {
            rebuild_snapshot(&self.bodies, loaded, &mut self.snapshot)?;
        }
        Ok(Load::Built)
    }

    /// The quantum `solver_step` runs, with the character's movement and push
    /// named: the export passes `Stride` and `Shove`; only the tests pass others.
    /// The solver groups are `SEPARATE_DRIVEN`, on. A test that steps with them
    /// off calls `step_separated`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn step_law(
        &mut self,
        world_id: u32,
        n_bodies: u32,
        n_colliders: u32,
        rows: u32,
        cols: u32,
        cell: f64,
        shape: u32,
        mover: &mut impl Mover,
        pusher: &mut impl Pusher,
    ) -> Result<(), Refusal> {
        self.step_separated(
            world_id,
            n_bodies,
            n_colliders,
            rows,
            cols,
            cell,
            shape,
            mover,
            pusher,
            SEPARATE_DRIVEN,
        )
    }

    /// `step_law` with dispatch 128's solver groups named. Off, the build and
    /// every driven switch leave Rapier's default solver groups.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn step_separated(
        &mut self,
        world_id: u32,
        n_bodies: u32,
        n_colliders: u32,
        rows: u32,
        cols: u32,
        cell: f64,
        shape: u32,
        mover: &mut impl Mover,
        pusher: &mut impl Pusher,
        separate: bool,
    ) -> Result<(), Refusal> {
        self.ensure_separated(world_id, n_bodies, n_colliders, rows, cols, cell, shape, separate)?;
        let loaded = self.loaded.as_mut().ok_or(Refusal::Unloaded)?;
        integrate(&mut self.bodies, loaded, mover, pusher)?;
        rebuild_snapshot(&self.bodies, loaded, &mut self.snapshot)
    }

    #[cfg(test)]
    pub(crate) fn body_at(&self, i: usize) -> [f64; BODY_STRIDE] {
        crate::law::math::body_at(&self.bodies, i)
    }

    #[cfg(test)]
    pub(crate) fn set_body(&mut self, i: usize, record: [f64; BODY_STRIDE]) {
        self.bodies[i * BODY_STRIDE..(i + 1) * BODY_STRIDE].copy_from_slice(&record);
    }

    #[cfg(test)]
    pub(crate) fn set_slot(&mut self, i: usize, slot: usize, v: f64) {
        self.bodies[i * BODY_STRIDE + slot] = v;
    }

    #[cfg(test)]
    pub(crate) fn set_collider(&mut self, j: usize, record: [f64; COLLIDER_STRIDE]) {
        self.colliders[j * COLLIDER_STRIDE..(j + 1) * COLLIDER_STRIDE].copy_from_slice(&record);
    }

    #[cfg(test)]
    pub(crate) fn set_heights(&mut self, values: &[f64]) {
        self.heights[..values.len()].copy_from_slice(values);
    }

    #[cfg(test)]
    pub(crate) fn snapshot_bytes(&self) -> Vec<u8> {
        self.snapshot.clone()
    }

    #[cfg(test)]
    pub(crate) fn rebuilds(&self) -> u32 {
        self.builds
    }
}
