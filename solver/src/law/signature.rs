// World geometry signature and reload-decision comparison (F1 pin 1, S1 pin 15).

use crate::law::math::{body_at, canon, canon_quat, collider_at, finite, QW, QX, QY, QZ};
use crate::law::MAX_HEIGHTS;
use crate::{mode, Mode, Refusal, COLLIDER_STRIDE, DRIVEN, HX, HY, HZ, MAX_BODIES, MAX_COLLIDERS};

/// The mesh the last `mesh_prepare` named. Empty unless a world has one.
/// The survey's maximum is 999474 triangles. The bytes are allocated when a
/// mesh is prepared, not as a static of that size: the binary's memory is
/// 512 pages and does not grow.
pub(crate) struct MeshInput {
    pub(crate) positions: Vec<f64>,
    pub(crate) indices: Vec<u32>,
}

impl MeshInput {
    pub(crate) const fn new() -> Self {
        Self {
            positions: Vec::new(),
            indices: Vec::new(),
        }
    }
}

pub(crate) const MAX_MESH_TRIANGLES: u32 = 999474;

// The driven and carried masks hold one bit per body, and `1u64 << 64` is 1
// on host and wasm with overflow checks off, so a limit above 64 would alias
// body 64 onto body 0. S1 pin 3.
const _: () = assert!(MAX_BODIES <= 64);

/// What a loaded Rapier world was built from, and the modes last applied to
/// it. Pose and velocity are not in it, so a later quantum keeps the same
/// Rapier state. `ensure` rebuilds the world only when `same_world` says the
/// world itself differs, so it compares the geometry itself (S1 pin 15): a
/// hash of it can collide, and the polynomial fold this replaced did, for
/// half-extents (0.5, 0.5) and (0.5000000000000001, 0.49993896484372585),
/// which would have kept a stale world. `geometry` is the bit pattern of every
/// value the build reads: each body's half-extents, each collider's ten
/// values, and the heights, with signed zero canonicalized as the snapshot
/// canonicalizes it (S1 pin 4). The modes are the two masks, which is how the
/// law reads them: 1 and 2 are both kinematic and differ only per quantum.
/// They are not in the reload test (F1 pin 1): they are the state last
/// applied, and when only they differ `ensure` switches the bodies in place.
/// At the limits it is 64 * 3 + 64 * 10 + 256 words, about 8.7 kilobytes.
pub(crate) struct Signature {
    pub(crate) world_id: u32,
    pub(crate) n_bodies: u32,
    pub(crate) n_colliders: u32,
    pub(crate) rows: u32,
    pub(crate) cols: u32,
    pub(crate) cell: u64,
    pub(crate) driven: u64,
    pub(crate) carried: u64,
    pub(crate) shape: u32,
    pub(crate) geometry: Vec<u64>,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn signature(
    bodies: &[f64],
    colliders: &[f64],
    heights_buf: &[f64],
    mesh: &MeshInput,
    world_id: u32,
    n_bodies: u32,
    n_colliders: u32,
    rows: u32,
    cols: u32,
    cell: f64,
    shape: u32,
) -> Result<Signature, Refusal> {
    if n_bodies as usize > MAX_BODIES || n_colliders as usize > MAX_COLLIDERS {
        return Err(Refusal::Limits);
    }
    if rows > 0 && (rows < 2 || cols < 2) {
        return Err(Refusal::Grid);
    }
    let n_heights = (rows as usize).saturating_mul(cols as usize);
    if rows > 0 && (n_heights == 0 || n_heights > MAX_HEIGHTS) {
        return Err(Refusal::Grid);
    }
    finite(cell)?;
    if rows > 0 && !(cell > 0.0) {
        return Err(Refusal::Grid);
    }
    let mut driven = 0u64;
    let mut carried = 0u64;
    for i in 0..n_bodies as usize {
        let b = body_at(bodies, i);
        for k in 0..13 {
            finite(b[k])?;
        }
        canon_quat(b[QX], b[QY], b[QZ], b[QW])?;
        // 1 is a kinematic action, 2 is the same action lifted (no gravity, no snap).
        // 3 is carried: the body stays in the record and leaves the solver.
        match mode(b[DRIVEN])? {
            Mode::Kinematic | Mode::Lifted => driven |= 1u64 << i,
            Mode::Carried => carried |= 1u64 << i,
            Mode::Dynamic => {}
        }
    }
    let heights = if rows > 0 { n_heights } else { 0 };
    let mut geometry =
        Vec::with_capacity(3 * n_bodies as usize + COLLIDER_STRIDE * n_colliders as usize + heights);
    for i in 0..n_bodies as usize {
        let b = body_at(bodies, i);
        for k in [HX, HY, HZ] {
            finite(b[k])?;
            if !(b[k] > 0.0) {
                return Err(Refusal::Extent);
            }
            geometry.push(b[k].to_bits());
        }
    }
    for j in 0..n_colliders as usize {
        let c = collider_at(colliders, j);
        for k in 0..COLLIDER_STRIDE {
            finite(c[k])?;
            geometry.push(canon(c[k]).to_bits());
        }
        canon_quat(c[6], c[7], c[8], c[9])?;
    }
    for &h in heights_buf.iter().take(heights) {
        finite(h)?;
        geometry.push(canon(h).to_bits());
    }
    let (n_verts, n_idx) = (mesh.positions.len() / 3, mesh.indices.len());
    geometry.push(n_verts as u64);
    geometry.push(n_idx as u64);
    if n_idx > 0 {
        // The same checks build_world makes before Parry indexes the vertex
        // buffer. An out-of-range index panics there instead of returning Err.
        if n_idx % 3 != 0 {
            return Err(Refusal::Mesh);
        }
        for v in &mesh.positions {
            finite(*v)?;
            geometry.push(canon(*v).to_bits());
        }
        for t in 0..n_idx / 3 {
            let a = mesh.indices[t * 3] as usize;
            let b = mesh.indices[t * 3 + 1] as usize;
            let c = mesh.indices[t * 3 + 2] as usize;
            if a >= n_verts || b >= n_verts || c >= n_verts || a == b || b == c || a == c {
                return Err(Refusal::Mesh);
            }
        }
        for ix in &mesh.indices {
            geometry.push(*ix as u64);
        }
    }
    Ok(Signature {
        world_id,
        n_bodies,
        n_colliders,
        rows,
        cols,
        cell: canon(cell).to_bits(),
        driven,
        carried,
        shape,
        geometry,
    })
}

/// The reload test (F1 pin 1): the world id, the body and collider counts,
/// the heightfield's shape, the geometry bytes (S1 pin 15), and the character
/// shape. The driven and carried masks are not in it; a world whose masks
/// alone differ is the same world with bodies to switch.
pub(crate) fn same_world(a: &Signature, b: &Signature) -> bool {
    a.world_id == b.world_id
        && a.n_bodies == b.n_bodies
        && a.n_colliders == b.n_colliders
        && a.rows == b.rows
        && a.cols == b.cols
        && a.cell == b.cell
        && a.shape == b.shape
        && a.geometry == b.geometry
}
