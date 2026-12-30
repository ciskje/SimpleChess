//! LOT 17A — pure software 3D renderer for the chess board and pieces.
//!
//! No UI wiring in this lot: the module is self-contained, dependency-free
//! and deterministic. It consumes only the public `crate::board` API and
//! produces an RGBA image buffer that a later lot can hand to the Slint UI.
//!
//! Geometry (millimetres, Z up, same proportions as the SolidCraft model):
//! - Board field: 50 mm squares, centers at x = -175 + 50*file (a..h),
//!   y = -175 + 50*rank (rank 1..8). Square top plane at z = 24
//!   (base 18 + tile 6).
//! - Board base slab: 480 x 480 x 18 (z 0..18).
//! - Square tiles: 49.6 x 49.6 x 6 (z 18..24), 0.4 mm gap between tiles.
//! - Pieces are turned (revolved) profiles around Z with 24 radial
//!   segments, plus box merlons (rook), spheres (bishop/queen) and an
//!   extruded head (knight).
//!
//! Rendering: triangle rasterizer with a reusable f32 z-buffer, Lambert +
//! Blinn-Phong shading (shininess derived from roughness), no texture
//! sampling. **No backface culling** — triangles are drawn two-sided
//! (the normal is flipped toward the viewer before shading), which keeps
//! the mesh builders winding-agnostic; the z-buffer resolves occlusion.
//!
//! Background: fully transparent (alpha = 0 where no fragment is drawn)
//! so the .slint side can composite the board over any surface.
//!
//! Overlays (colors follow the existing 2D UI conventions, see
//! `slint_ui::square_bg`):
//! - last move: (255, 220, 80) blended at alpha 80/255 over the tile;
//! - selection: white blended at 0.22 (no 3D precedent in the UI yet);
//! - check: red (230, 40, 40) blended at 0.55;
//! - destination tints (codes 0/1/2 = safe/capturable/illegal, matching
//!   `analysis::DestTint::{Safe, Attacked, Illegal}`): green (40, 170, 80)
//!   a=80/255, yellow (250, 200, 20) a=165/255, red (230, 40, 40) a=1.0;
//! - analysis arrows (at most 2): gold, drawn as a shaft box + triangular
//!   head prism floating just above the tiles.

use crate::board::{Board, Color, PieceKind, Square};

// ---------------------------------------------------------------------------
// World geometry constants (mm)
// ---------------------------------------------------------------------------

/// Square pitch in mm.
const SQ: f32 = 50.0;
/// Half width of the 8x8 field (mm): field spans [-200, 200]^2.
const HALF_FIELD: f32 = 200.0;
/// Z of the square top plane (base 18 + tile 6).
const BOARD_TOP: f32 = 24.0;
/// Board base slab: 480 x 480 x 18, z 0..18.
const BASE_HALF: f32 = 240.0;
const BASE_H: f32 = 18.0;
/// Tile half extents: 49.6 x 49.6 footprint, 6 tall (z 18..24).
const TILE_HALF: f32 = 24.8;
const TILE_H: f32 = 6.0;

/// Orbit target: the board center on the square-top plane,
/// (0, 0, z = 24). The camera orbits this point at the fixed
/// [`CAM_DIST`], so the observer distance is identical for every
/// azimuth/elevation pose (LOT 18: no per-pose distance change).
const TARGET: [f32; 3] = [0.0, 0.0, BOARD_TOP];
/// Camera orbit distance (mm), constant for all poses.
const CAM_DIST: f32 = 1400.0;
/// Worst-case fit half-height (mm at the target plane) behind the
/// single fixed focal length at zoom 1.0 in [`viewport`].
///
/// Derived once from the former per-pose fit (fraction 0.98 of the
/// half-canvas, fit set = base corners, field corners and king tops
/// on the corner squares) evaluated at the worst case — diagonal
/// azimuth 45°, elevation 80° — which requires a half-height of
/// 355.6 mm; rounded up to 360 mm (a dense azimuth/elevation grid
/// worst case measures ~358 mm). Because this one constant is used
/// for every pose, orbiting cannot "breathe": at zoom 1.0 the whole
/// board fits the canvas at every allowed pose (azimuth 0..360,
/// elevation 10..80), at the cost of the board occupying roughly
/// three quarters of the canvas at square-on poses. Zoom > 1.0 is
/// expected to crop at the edges.
const FIT_HALF_WORST: f32 = 360.0;
/// Mouse-wheel zoom clamp: 1.0 is the fitted view above, 0.55 zooms
/// out, 3.0 zooms in (LOT 18).
const ZOOM_MIN: f32 = 0.55;
const ZOOM_MAX: f32 = 3.0;
/// Near plane (camera-space depth) in mm.
const NEAR: f32 = 1.0;

/// Fixed directional light (unit vector toward the light), south-west-up
/// so the White side (screen bottom at the default camera) is well lit.
fn light_dir() -> [f32; 3] {
    normalize([-0.35, -0.45, 0.82])
}

/// Shading constants: Lambert ambient + diffuse, Blinn-Phong specular.
const AMBIENT: f32 = 0.30;
const DIFFUSE: f32 = 0.72;
const SPEC_SCALE: f32 = 0.55;

// ---------------------------------------------------------------------------
// Camera
// ---------------------------------------------------------------------------

/// Orbit camera. `azimuth_deg = 0` puts the camera due south (-Y) looking
/// north, i.e. White at the bottom of the screen; increasing azimuth turns
/// the camera counter-clockwise (viewed from above). `elevation_deg` is
/// clamped to [10, 80] and `zoom` to [0.55, 3.0] (1.0 = fitted view) by
/// [`Camera::normalized`]. Zoom is session state: it is never persisted
/// (the app settings have no zoom field, LOT 18).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub azimuth_deg: f32,
    pub elevation_deg: f32,
    pub zoom: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Camera {
            azimuth_deg: 0.0,
            elevation_deg: 38.0,
            zoom: 1.0,
        }
    }
}

impl Camera {
    /// Wrap azimuth into [0, 360), clamp elevation into [10, 80] and
    /// zoom into [0.55, 3.0]; a non-finite zoom resets to 1.0.
    pub fn normalized(self) -> Camera {
        let mut az = self.azimuth_deg % 360.0;
        if az < 0.0 {
            az += 360.0;
        }
        let zoom = if self.zoom.is_finite() {
            self.zoom.clamp(ZOOM_MIN, ZOOM_MAX)
        } else {
            1.0
        };
        Camera {
            azimuth_deg: az,
            elevation_deg: self.elevation_deg.clamp(10.0, 80.0),
            zoom,
        }
    }
}

// ---------------------------------------------------------------------------
// Materials
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct Material {
    /// Base color, sRGB bytes normalized to 0..1.
    color: [f32; 3],
    /// 0 = dielectric, 1 = fully metallic (tints the specular F0).
    metallic: f32,
    /// Surface roughness; drives the Phong exponent (2/r^2 - 2).
    roughness: f32,
}

/// sRGB byte triple normalized to 0..1.
const fn rgb(r: u8, g: u8, b: u8) -> [f32; 3] {
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0]
}

const WHITE_PIECE: [f32; 3] = rgb(240, 226, 196); // #f0e2c4
const BLACK_PIECE: [f32; 3] = rgb(23, 23, 29);    // #17171d
const LIGHT_SQ: [f32; 3] = rgb(233, 211, 163);    // #e9d3a3
const DARK_SQ: [f32; 3] = rgb(124, 74, 36);       // #7c4a24
const BASE_WOOD: [f32; 3] = rgb(61, 36, 19);      // #3d2413
const ARROW_GOLD: [f32; 3] = rgb(242, 193, 78);   // analysis arrows

const WHITE_PIECE_MAT: Material = Material {
    color: WHITE_PIECE,
    metallic: 0.55,
    roughness: 0.22,
};
const BLACK_PIECE_MAT: Material = Material {
    color: BLACK_PIECE,
    metallic: 0.70,
    roughness: 0.16,
};
const ARROW_MAT: Material = Material {
    color: ARROW_GOLD,
    metallic: 0.0,
    roughness: 0.35,
};

/// Blend `over` into `base` with alpha `a` (UI `blend` equivalent).
fn blend(base: [f32; 3], over: [f32; 3], a: f32) -> [f32; 3] {
    [
        base[0] * (1.0 - a) + over[0] * a,
        base[1] * (1.0 - a) + over[1] * a,
        base[2] * (1.0 - a) + over[2] * a,
    ]
}

// ---------------------------------------------------------------------------
// Small vector helpers
// ---------------------------------------------------------------------------

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn scale(a: [f32; 3], s: f32) -> [f32; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn normalize(a: [f32; 3]) -> [f32; 3] {
    let l = (dot(a, a)).sqrt();
    if l > 1e-9 {
        [a[0] / l, a[1] / l, a[2] / l]
    } else {
        [0.0, 0.0, 1.0]
    }
}

/// Center of a square in mm (x, y); square top is at [`BOARD_TOP`].
fn square_center_mm(sq: Square) -> (f32, f32) {
    (
        -HALF_FIELD + SQ / 2.0 + SQ * sq.file() as f32,
        -HALF_FIELD + SQ / 2.0 + SQ * sq.rank() as f32,
    )
}

// ---------------------------------------------------------------------------
// Meshes
// ---------------------------------------------------------------------------

/// Triangle mesh: positions, per-vertex normals, triangle indices.
#[derive(Clone, Default, Debug)]
pub struct Mesh {
    pub verts: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub tris: Vec<[u32; 3]>,
}

impl Mesh {
    /// Append another mesh's geometry (indices offset accordingly).
    pub fn append(&mut self, other: &Mesh) {
        let base = self.verts.len() as u32;
        self.verts.extend_from_slice(&other.verts);
        self.normals.extend_from_slice(&other.normals);
        for [a, b, c] in &other.tris {
            self.tris.push([a + base, b + base, c + base]);
        }
    }

    /// Area-weighted smooth normals from the triangle winding; a zero
    /// accumulated normal (isolated pole) falls back to +Z.
    fn recompute_normals(&mut self) {
        for n in self.normals.iter_mut() {
            *n = [0.0; 3];
        }
        for [i0, i1, i2] in &self.tris {
            let v0 = self.verts[*i0 as usize];
            let v1 = self.verts[*i1 as usize];
            let v2 = self.verts[*i2 as usize];
            let n = cross(sub(v1, v0), sub(v2, v0));
            for &i in &[*i0, *i1, *i2] {
                self.normals[i as usize] = add(self.normals[i as usize], n);
            }
        }
        for n in self.normals.iter_mut() {
            *n = normalize(*n);
        }
    }
}

/// Revolve a profile of (radius, z) points around the Z axis. The profile
/// must run bottom-to-top (non-decreasing z); endpoints with radius 0
/// become poles. `segments` radial subdivisions (clamped to >= 3).
pub fn turned(profile: &[(f32, f32)], segments: u32) -> Mesh {
    let segments = (segments as usize).max(3);
    let mut mesh = Mesh::default();
    // One ring of vertex indices per profile point; a zero-radius point
    // collapses to a single (pole) vertex.
    let mut rings: Vec<Vec<usize>> = Vec::with_capacity(profile.len());
    for &(r, z) in profile {
        if r <= f32::EPSILON {
            let idx = mesh.verts.len();
            mesh.verts.push([0.0, 0.0, z]);
            mesh.normals.push([0.0, 0.0, 1.0]);
            rings.push(vec![idx]);
        } else {
            let mut ring = Vec::with_capacity(segments);
            for j in 0..segments {
                let a = std::f32::consts::TAU * j as f32 / segments as f32;
                let idx = mesh.verts.len();
                mesh.verts.push([r * a.cos(), r * a.sin(), z]);
                mesh.normals.push([0.0, 0.0, 0.0]);
                ring.push(idx);
            }
            rings.push(ring);
        }
    }
    // Stitch consecutive rings into quads (or fan triangles at poles).
    for w in 0..rings.len().saturating_sub(1) {
        let a = &rings[w];
        let b = &rings[w + 1];
        if a.len() == 1 && b.len() == 1 {
            continue;
        }
        for j in 0..segments {
            let jn = (j + 1) % segments;
            match (a.len(), b.len()) {
                (1, _) => mesh.tris.push([a[0] as u32, b[jn] as u32, b[j] as u32]),
                (_, 1) => mesh.tris.push([a[j] as u32, a[jn] as u32, b[0] as u32]),
                _ => {
                    mesh.tris.push([a[j] as u32, a[jn] as u32, b[jn] as u32]);
                    mesh.tris.push([a[j] as u32, b[jn] as u32, b[j] as u32]);
                }
            }
        }
    }
    mesh.recompute_normals();
    mesh
}

/// Axis-aligned box centered at `center` with per-axis half extents
/// `half`; flat face normals (4 vertices per face).
pub fn box_mesh(center: [f32; 3], half: [f32; 3]) -> Mesh {
    let mut mesh = Mesh::default();
    // (normal, 4 corners in CCW order seen from outside)
    let faces: [([f32; 3], [[f32; 3]; 4]); 6] = [
        ([1.0, 0.0, 0.0], [[1.0, -1.0, -1.0], [1.0, 1.0, -1.0], [1.0, 1.0, 1.0], [1.0, -1.0, 1.0]]),
        ([-1.0, 0.0, 0.0], [[-1.0, -1.0, -1.0], [-1.0, -1.0, 1.0], [-1.0, 1.0, 1.0], [-1.0, 1.0, -1.0]]),
        ([0.0, 1.0, 0.0], [[-1.0, 1.0, -1.0], [-1.0, 1.0, 1.0], [1.0, 1.0, 1.0], [1.0, 1.0, -1.0]]),
        ([0.0, -1.0, 0.0], [[-1.0, -1.0, -1.0], [1.0, -1.0, -1.0], [1.0, -1.0, 1.0], [-1.0, -1.0, 1.0]]),
        ([0.0, 0.0, 1.0], [[-1.0, -1.0, 1.0], [1.0, -1.0, 1.0], [1.0, 1.0, 1.0], [-1.0, 1.0, 1.0]]),
        ([0.0, 0.0, -1.0], [[-1.0, -1.0, -1.0], [-1.0, 1.0, -1.0], [1.0, 1.0, -1.0], [1.0, -1.0, -1.0]]),
    ];
    for (n, corners) in faces {
        let base = mesh.verts.len() as u32;
        for c in corners {
            mesh.verts.push([
                center[0] + c[0] * half[0],
                center[1] + c[1] * half[1],
                center[2] + c[2] * half[2],
            ]);
            mesh.normals.push(n);
        }
        mesh.tris.push([base, base + 1, base + 2]);
        mesh.tris.push([base, base + 2, base + 3]);
    }
    mesh
}

/// UV sphere centered at `center` (16 segments x 10 rings, smooth normals)
/// built as a revolved semicircle profile.
pub fn sphere_mesh(center: [f32; 3], radius: f32) -> Mesh {
    const SEGS: u32 = 16;
    const RINGS: usize = 10;
    let mut profile: Vec<(f32, f32)> = Vec::with_capacity(RINGS + 1);
    for i in 0..=RINGS {
        let phi = std::f32::consts::PI * i as f32 / RINGS as f32;
        profile.push((radius * phi.sin(), center[2] - radius * phi.cos()));
    }
    let mut mesh = turned(&profile, SEGS);
    for v in mesh.verts.iter_mut() {
        v[0] += center[0];
        v[1] += center[1];
    }
    // Smooth normals of a sphere are radial; recompute would average
    // fine, but exact radial normals are cheaper and cleaner.
    for (v, n) in mesh.verts.iter().zip(mesh.normals.iter_mut()) {
        *n = normalize(sub(*v, center));
    }
    mesh
}

/// Vertical prism from a 2D polygon (x, y) extruded over z in
/// [-half_z, +half_z]; caps are centroid fans.
pub fn prism_mesh(poly: &[(f32, f32)], half_z: f32) -> Mesh {
    let mut mesh = Mesh::default();
    let n = poly.len();
    if n < 3 {
        return mesh;
    }
    let mut cx = 0.0;
    let mut cy = 0.0;
    for &(x, y) in poly {
        cx += x;
        cy += y;
    }
    cx /= n as f32;
    cy /= n as f32;
    // Bottom cap (fan, normal -Z by construction order).
    let cb = mesh.verts.len() as u32;
    mesh.verts.push([cx, cy, -half_z]);
    mesh.normals.push([0.0, 0.0, -1.0]);
    for &(x, y) in poly {
        mesh.verts.push([x, y, -half_z]);
        mesh.normals.push([0.0, 0.0, -1.0]);
    }
    for j in 0..n {
        let jn = (j + 1) % n;
        mesh.tris.push([cb, cb + 1 + jn as u32, cb + 1 + j as u32]);
    }
    // Top cap (fan, normal +Z).
    let ct = mesh.verts.len() as u32;
    mesh.verts.push([cx, cy, half_z]);
    mesh.normals.push([0.0, 0.0, 1.0]);
    for &(x, y) in poly {
        mesh.verts.push([x, y, half_z]);
        mesh.normals.push([0.0, 0.0, 1.0]);
    }
    for j in 0..n {
        let jn = (j + 1) % n;
        mesh.tris.push([ct, ct + 1 + j as u32, ct + 1 + jn as u32]);
    }
    // Side walls.
    for j in 0..n {
        let jn = (j + 1) % n;
        let b0 = mesh.verts.len() as u32;
        for (p, z) in [
            (poly[j], -half_z),
            (poly[jn], -half_z),
            (poly[jn], half_z),
            (poly[j], half_z),
        ] {
            mesh.verts.push([p.0, p.1, z]);
            mesh.normals.push([0.0, 0.0, 0.0]);
        }
        mesh.tris.push([b0, b0 + 1, b0 + 2]);
        mesh.tris.push([b0, b0 + 2, b0 + 3]);
    }
    mesh.recompute_normals();
    mesh
}

/// Knight head outline in the (forward, up) plane, extruded 16 mm
/// laterally (x in [-8, 8]), head base at local z = 8. `white` selects
/// the facing: White heads toward +Y (opponent), Black toward -Y.
const HEAD_POLY: &[(f32, f32)] = &[
    (-13.0, 0.0),
    (9.0, 0.0),
    (13.0, 14.0),
    (16.0, 20.0),
    (12.0, 27.0),
    (7.0, 34.0),
    (3.0, 42.0),
    (-1.0, 46.0),
    (-6.0, 40.0),
    (-12.0, 30.0),
    (-15.0, 12.0),
];

pub fn knight_head_mesh(white: bool) -> Mesh {
    let dir = if white { 1.0 } else { -1.0 };
    let n = HEAD_POLY.len();
    let mut cx = 0.0;
    let mut cy = 0.0;
    for &(f, u) in HEAD_POLY {
        cx += f;
        cy += u;
    }
    cx /= n as f32;
    cy /= n as f32;
    let mut mesh = Mesh::default();
    // Two caps at x = -8 and x = +8, centroid fans; world mapping:
    // (forward f, up u) -> (x, dir*f, 8 + u).
    for &x in &[-8.0f32, 8.0] {
        let c = mesh.verts.len() as u32;
        mesh.verts.push([x, dir * cx, 8.0 + cy]);
        mesh.normals.push([0.0, 0.0, 0.0]);
        for &(f, u) in HEAD_POLY {
            mesh.verts.push([x, dir * f, 8.0 + u]);
            mesh.normals.push([0.0, 0.0, 0.0]);
        }
        for j in 0..n {
            let jn = (j + 1) % n;
            if x < 0.0 {
                mesh.tris.push([c, c + 1 + jn as u32, c + 1 + j as u32]);
            } else {
                mesh.tris.push([c, c + 1 + j as u32, c + 1 + jn as u32]);
            }
        }
    }
    // Side wall between the caps.
    for j in 0..n {
        let jn = (j + 1) % n;
        let b0 = mesh.verts.len() as u32;
        for &(x, f, u) in &[
            (-8.0f32, HEAD_POLY[j].0, HEAD_POLY[j].1),
            (-8.0, HEAD_POLY[jn].0, HEAD_POLY[jn].1),
            (8.0, HEAD_POLY[jn].0, HEAD_POLY[jn].1),
            (8.0, HEAD_POLY[j].0, HEAD_POLY[j].1),
        ] {
            mesh.verts.push([x, dir * f, 8.0 + u]);
            mesh.normals.push([0.0, 0.0, 0.0]);
        }
        mesh.tris.push([b0, b0 + 1, b0 + 2]);
        mesh.tris.push([b0, b0 + 2, b0 + 3]);
    }
    mesh.recompute_normals();
    mesh
}

// ---------------------------------------------------------------------------
// Piece profiles and assembly (local space: origin at square center,
// piece bottom at z = 0, i.e. placed on the z = 24 square-top plane)
// ---------------------------------------------------------------------------

const PAWN_PROFILE: &[(f32, f32)] = &[
    (0.0, 0.0),
    (17.0, 0.0),
    (17.0, 4.0),
    (13.0, 8.0),
    (10.0, 14.0),
    (9.5, 22.0),
    (12.5, 26.0),
    (12.5, 29.0),
    (8.5, 32.0),
    (10.5, 37.0),
    (9.0, 43.0),
    (4.0, 47.0),
    (0.0, 48.0),
];

const ROOK_PROFILE: &[(f32, f32)] = &[
    (0.0, 0.0),
    (19.0, 0.0),
    (19.0, 5.0),
    (14.0, 9.0),
    (11.0, 16.0),
    (11.0, 30.0),
    (15.0, 34.0),
    (15.0, 56.0),
    (0.0, 56.0),
];

const BISHOP_PROFILE: &[(f32, f32)] = &[
    (0.0, 0.0),
    (20.0, 0.0),
    (20.0, 5.0),
    (15.0, 10.0),
    (11.0, 18.0),
    (10.0, 28.0),
    (14.0, 33.0),
    (14.0, 36.0),
    (9.0, 42.0),
    (12.0, 50.0),
    (10.0, 58.0),
    (5.0, 66.0),
    (4.5, 69.0),
    (0.0, 72.0),
];

const QUEEN_PROFILE: &[(f32, f32)] = &[
    (0.0, 0.0),
    (22.0, 0.0),
    (22.0, 5.0),
    (17.0, 10.0),
    (12.0, 20.0),
    (11.0, 34.0),
    (15.0, 40.0),
    (15.0, 44.0),
    (10.5, 56.0),
    (12.0, 66.0),
    (15.0, 74.0),
    (13.0, 78.0),
    (0.0, 78.0),
];

const KING_PROFILE: &[(f32, f32)] = &[
    (0.0, 0.0),
    (23.0, 0.0),
    (23.0, 5.0),
    (18.0, 11.0),
    (13.0, 22.0),
    (12.0, 36.0),
    (16.0, 42.0),
    (16.0, 46.0),
    (12.0, 58.0),
    (13.0, 68.0),
    (16.0, 76.0),
    (14.0, 80.0),
    (0.0, 80.0),
];

const KNIGHT_BASE_PROFILE: &[(f32, f32)] = &[
    (0.0, 0.0),
    (20.0, 0.0),
    (20.0, 4.0),
    (16.0, 7.0),
    (14.0, 10.0),
    (0.0, 10.0),
];

/// Radial segments for turned piece bodies (spec: 20..28).
const PIECE_SEGMENTS: u32 = 24;

fn kind_index(k: PieceKind) -> usize {
    match k {
        PieceKind::King => 0,
        PieceKind::Queen => 1,
        PieceKind::Rook => 2,
        PieceKind::Knight => 3,
        PieceKind::Bishop => 4,
        PieceKind::Pawn => 5,
    }
}

/// Full piece mesh in local space (bottom at z = 0).
fn piece_mesh(kind: PieceKind, white: bool) -> Mesh {
    let mesh = match kind {
        PieceKind::Pawn => turned(PAWN_PROFILE, PIECE_SEGMENTS),
        PieceKind::Rook => {
            let mut m = turned(ROOK_PROFILE, PIECE_SEGMENTS);
            // 4 merlons (8 x 8 x 12) at local z 48..60 on (±11, 0)/(0, ±11).
            for (dx, dy) in [(11.0f32, 0.0f32), (-11.0, 0.0), (0.0, 11.0), (0.0, -11.0)] {
                m.append(&box_mesh([dx, dy, 54.0], [4.0, 4.0, 6.0]));
            }
            m
        }
        PieceKind::Bishop => {
            let mut m = turned(BISHOP_PROFILE, PIECE_SEGMENTS);
            m.append(&sphere_mesh([0.0, 0.0, 70.0], 4.0));
            m
        }
        PieceKind::Queen => {
            let mut m = turned(QUEEN_PROFILE, PIECE_SEGMENTS);
            // Crown: 6 beads r3.2 at radius 11, z 80, plus top sphere r5
            // at z 82 (bottom at 77, touching the crown top at z 78).
            for k in 0..6 {
                let a = std::f32::consts::TAU * k as f32 / 6.0;
                m.append(&sphere_mesh([11.0 * a.cos(), 11.0 * a.sin(), 80.0], 3.2));
            }
            m.append(&sphere_mesh([0.0, 0.0, 82.0], 5.0));
            m
        }
        PieceKind::King => {
            let mut m = turned(KING_PROFILE, PIECE_SEGMENTS);
            // Cross: vertical bar 7 x 7 x 16 at z ~86, horizontal bar
            // 20 x 7 x 7 at z ~89.
            m.append(&box_mesh([0.0, 0.0, 86.0], [3.5, 3.5, 8.0]));
            m.append(&box_mesh([0.0, 0.0, 89.0], [10.0, 3.5, 3.5]));
            m
        }
        PieceKind::Knight => {
            let mut m = turned(KNIGHT_BASE_PROFILE, PIECE_SEGMENTS);
            m.append(&knight_head_mesh(white));
            m
        }
    };
    mesh
}

// ---------------------------------------------------------------------------
// Viewport / projection / picking
// ---------------------------------------------------------------------------

struct Viewport {
    pos: [f32; 3],
    right: [f32; 3],
    up: [f32; 3],
    fwd: [f32; 3],
    /// Focal length in pixels.
    f: f32,
    w: f32,
    h: f32,
}

fn viewport(camera: Camera, size_px: u32) -> Viewport {
    let cam = camera.normalized();
    let az = cam.azimuth_deg.to_radians();
    let el = cam.elevation_deg.to_radians();
    let pos = [
        TARGET[0] + CAM_DIST * az.sin() * el.cos(),
        TARGET[1] - CAM_DIST * az.cos() * el.cos(),
        TARGET[2] + CAM_DIST * el.sin(),
    ];
    let fwd = normalize(sub(TARGET, pos));
    let right = normalize(cross(fwd, [0.0, 0.0, 1.0]));
    let up = cross(right, fwd);
    let size = size_px as f32;
    // LOT 18 — one fixed focal length for every pose, times the wheel
    // zoom. The base term is calibrated on the worst case (see
    // [`FIT_HALF_WORST`]) and deliberately does NOT depend on azimuth
    // or elevation: the previous per-pose fit zoomed out at diagonal
    // azimuths, which read as the observer distance changing while
    // orbiting. Together with the fixed orbit radius around
    // [`TARGET`], the apparent distance now stays constant while
    // rotating; only the wheel `zoom` changes the focal length. At
    // zoom 1.0 the whole board fits every allowed pose; above 1.0
    // edge cropping is the intended zoom behavior. Rendering,
    // `project_square_center` and `pick_square` all share this
    // viewport, so picking stays coherent at any zoom.
    let f = (size / 2.0) * CAM_DIST / FIT_HALF_WORST * cam.zoom;
    Viewport {
        pos,
        right,
        up,
        fwd,
        f,
        w: size,
        h: size,
    }
}

/// Project a world point to continuous screen coordinates (pixel (i, j)
/// covers [i, i+1) x [j, j+1); its center is (i+0.5, j+0.5)). Returns
/// `None` for points behind the near plane.
// LOT 17B: only reachable from `project_square_center` (test/overlay
// helper), so the binary build reports it dead; kept for the pick/projection API.
#[allow(dead_code)]
fn project(vp: &Viewport, p: [f32; 3]) -> Option<(f32, f32)> {
    let v = sub(p, vp.pos);
    let zc = dot(v, vp.fwd);
    if zc < NEAR {
        return None;
    }
    let xc = dot(v, vp.right);
    let yc = dot(v, vp.up);
    Some((vp.w / 2.0 + vp.f * xc / zc, vp.h / 2.0 - vp.f * yc / zc))
}

/// Screen position of a square's center on the z = 24 plane (test helper
/// and the anchor for future 3D overlays).
// LOT 17B: used by tests and external GUI verification (projecting square
// centers for synthetic clicks), not by the wired UI path yet.
#[allow(dead_code)]
pub fn project_square_center(camera: Camera, size_px: u32, sq: Square) -> Option<(f32, f32)> {
    let vp = viewport(camera, size_px);
    let (cx, cy) = square_center_mm(sq);
    project(&vp, [cx, cy, BOARD_TOP])
}

/// Pixel -> board square: cast the ray through the continuous pixel
/// coordinate (px, py) and intersect the z = 24 square-top plane; returns
/// `None` outside the [-200, 200]^2 field or when the ray misses the
/// plane. Pure math: pieces do not occlude the pick (documented choice —
/// picking a square behind a tall piece still selects that square).
pub fn pick_square(camera: Camera, size_px: u32, px: f32, py: f32) -> Option<Square> {
    let vp = viewport(camera, size_px);
    let a = (px - vp.w / 2.0) / vp.f;
    let b = -(py - vp.h / 2.0) / vp.f;
    let dir = normalize(add(vp.fwd, add(scale(vp.right, a), scale(vp.up, b))));
    if dir[2].abs() < 1e-6 {
        return None;
    }
    let t = (BOARD_TOP - vp.pos[2]) / dir[2];
    if t <= 0.0 {
        return None;
    }
    let x = vp.pos[0] + t * dir[0];
    let y = vp.pos[1] + t * dir[1];
    if !(-HALF_FIELD..HALF_FIELD).contains(&x) || !(-HALF_FIELD..HALF_FIELD).contains(&y) {
        return None;
    }
    let file = ((x + HALF_FIELD) / SQ) as usize;
    let rank = ((y + HALF_FIELD) / SQ) as usize;
    if file > 7 || rank > 7 {
        return None;
    }
    Some(Square::from_coords(file as u8, rank as u8))
}

// ---------------------------------------------------------------------------
// Scene parameters and render entry points
// ---------------------------------------------------------------------------

/// Everything the renderer needs for one frame.
pub struct SceneParams<'a> {
    /// Position to draw (typically the UI display board).
    pub board: &'a Board,
    /// Square image size in pixels (width = height).
    pub size_px: u32,
    pub camera: Camera,
    /// Currently selected square (highlighted).
    pub selected: Option<Square>,
    /// Last move (from, to): both squares tinted.
    pub last_move: Option<(Square, Square)>,
    /// Destination tints, codes 0 = safe, 1 = capturable, 2 = illegal
    /// (matching `analysis::DestTint`); unknown codes are ignored.
    pub dest_tints: &'a [(Square, u8)],
    /// Square of the king in check (red tint).
    pub check_square: Option<Square>,
    /// Analysis arrows (from, to); at most the first 2 are drawn.
    pub arrows: &'a [(Square, Square)],
}

/// One-shot convenience render: allocates the image and returns RGBA
/// bytes (size_px * size_px * 4), transparent background. For repeated
/// frames use [`Renderer`] to reuse the z-buffer and mesh cache.
// LOT 17B: the UI uses the reusable `Renderer::render_into` path; the
// one-shot helper stays for tests and external tooling.
#[allow(dead_code)]
pub fn render(params: &SceneParams<'_>) -> Vec<u8> {
    let n = (params.size_px as usize).saturating_mul(params.size_px as usize) * 4;
    let mut out = vec![0u8; n];
    let mut renderer = Renderer::new(params.size_px);
    renderer.render_into(params, &mut out);
    out
}

// ---------------------------------------------------------------------------
// Renderer (reusable z-buffer + mesh cache)
// ---------------------------------------------------------------------------

pub struct Renderer {
    width: usize,
    zbuf: Vec<f32>,
    /// Board base slab mesh (cached; size-independent).
    board_mesh: Mesh,
    /// Unit square tile centered at the origin (translated per square).
    tile_mesh: Mesh,
    /// Unit arrow shaft (box, half extents 1) and head (prism).
    arrow_shaft: Mesh,
    arrow_head: Mesh,
    /// Piece mesh cache, indexed by `kind_index(kind) * 2 + white`.
    pieces: [Option<Mesh>; 12],
}

impl Renderer {
    pub fn new(size_px: u32) -> Renderer {
        let w = size_px as usize;
        Renderer {
            width: w,
            zbuf: vec![f32::MAX; w * w],
            board_mesh: box_mesh([0.0, 0.0, BASE_H / 2.0], [BASE_HALF, BASE_HALF, BASE_H / 2.0]),
            tile_mesh: box_mesh([0.0, 0.0, 0.0], [TILE_HALF, TILE_HALF, TILE_H / 2.0]),
            arrow_shaft: box_mesh([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]),
            arrow_head: prism_mesh(&[(0.0, -1.0), (0.0, 1.0), (1.0, 0.0)], 1.0),
            pieces: [
                None, None, None, None, None, None, None, None, None, None, None, None,
            ],
        }
    }

    /// Render into `out` (must hold `size_px^2 * 4` RGBA bytes). Reuses
    /// the z-buffer and cached meshes across calls of the same size.
    pub fn render_into(&mut self, params: &SceneParams<'_>, out: &mut [u8]) {
        let w = params.size_px as usize;
        if w == 0 {
            return;
        }
        debug_assert_eq!(out.len(), w * w * 4);
        if self.zbuf.len() != w * w {
            self.zbuf = vec![f32::MAX; w * w];
        } else {
            for z in self.zbuf.iter_mut() {
                *z = f32::MAX;
            }
        }
        for px in out.iter_mut() {
            *px = 0;
        }
        let vp = viewport(params.camera, params.size_px);

        // Board base slab.
        Self::rasterize(
            &mut self.zbuf,
            self.width,
            &self.board_mesh,
            &Material {
                color: BASE_WOOD,
                metallic: 0.0,
                roughness: 0.5,
            },
            [1.0, 1.0, 1.0],
            0.0,
            [0.0, 0.0, 0.0],
            &vp,
            out,
        );

        // 64 square tiles with their overlay tints.
        for rank in 0..8u8 {
            for file in 0..8u8 {
                let sq = Square::from_coords(file, rank);
                let (cx, cy) = square_center_mm(sq);
                let color = tile_color(sq, params);
                Self::rasterize(
                    &mut self.zbuf,
                    self.width,
                    &self.tile_mesh,
                    &Material {
                        color,
                        metallic: 0.0,
                        roughness: 0.5,
                    },
                    [1.0, 1.0, 1.0],
                    0.0,
                    [cx, cy, BASE_H + TILE_H / 2.0],
                    &vp,
                    out,
                );
            }
        }

        // Pieces.
        for (sq, color, kind) in params.board.pieces_iter() {
            let white = color == Color::White;
            let idx = kind_index(kind) * 2 + usize::from(white);
            if self.pieces[idx].is_none() {
                self.pieces[idx] = Some(piece_mesh(kind, white));
            }
            // The cache entry was ensured above; borrowing it here is
            // fine because rasterize only mutates the z-buffer field.
            let mesh = self.pieces[idx].as_ref().expect("piece mesh cached");
            let (cx, cy) = square_center_mm(sq);
            let mat = if white { WHITE_PIECE_MAT } else { BLACK_PIECE_MAT };
            Self::rasterize(
                &mut self.zbuf,
                self.width,
                mesh,
                &mat,
                [1.0, 1.0, 1.0],
                0.0,
                [cx, cy, BOARD_TOP],
                &vp,
                out,
            );
        }

        // Analysis arrows (at most 2).
        for &(from, to) in params.arrows.iter().take(2) {
            if from == to {
                continue;
            }
            let (ax, ay) = square_center_mm(from);
            let (bx, by) = square_center_mm(to);
            let dx = bx - ax;
            let dy = by - ay;
            let len = (dx * dx + dy * dy).sqrt();
            if len < 24.0 {
                continue;
            }
            let rot = dy.atan2(dx);
            let (cos, sin) = (rot.cos(), rot.sin());
            // Shaft: x' in [3, len - 16], 10 wide, 4 tall, z 24.5..28.5.
            let shaft_half = (len - 19.0) / 2.0;
            if shaft_half > 0.5 {
                let shaft_c = (len - 13.0) / 2.0;
                Self::rasterize(
                    &mut self.zbuf,
                    self.width,
                    &self.arrow_shaft,
                    &ARROW_MAT,
                    [shaft_half, 5.0, 2.0],
                    rot,
                    [cos * shaft_c, sin * shaft_c, 26.5],
                    &vp,
                    out,
                );
            }
            // Head: triangular prism x' in [len - 16, len], 22 wide, so
            // the tip lands exactly on the target square center.
            Self::rasterize(
                &mut self.zbuf,
                self.width,
                &self.arrow_head,
                &ARROW_MAT,
                [16.0, 11.0, 2.0],
                rot,
                [cos * (len - 16.0), sin * (len - 16.0), 26.5],
                &vp,
                out,
            );
        }
    }

    /// Rasterize `mesh` transformed by scale -> rotation around Z ->
    /// translation, with Lambert + Blinn-Phong shading and a z-buffer.
    /// No backface culling: normals are flipped toward the viewer. An
    /// associated function (not a method) so callers can borrow the
    /// z-buffer and a cached mesh from the same Renderer without
    /// conflicting borrows.
    fn rasterize(
        zbuf: &mut [f32],
        width: usize,
        mesh: &Mesh,
        mat: &Material,
        scale: [f32; 3],
        rot: f32,
        t: [f32; 3],
        vp: &Viewport,
        out: &mut [u8],
    ) {
        let (cos_r, sin_r) = (rot.cos(), rot.sin());
        let xform = |p: [f32; 3]| -> [f32; 3] {
            let s = [p[0] * scale[0], p[1] * scale[1], p[2] * scale[2]];
            [
                s[0] * cos_r - s[1] * sin_r + t[0],
                s[0] * sin_r + s[1] * cos_r + t[1],
                s[2] + t[2],
            ]
        };
        let xdir = |n: [f32; 3]| -> [f32; 3] {
            normalize([
                n[0] * cos_r - n[1] * sin_r,
                n[0] * sin_r + n[1] * cos_r,
                n[2],
            ])
        };

        let light = light_dir();
        // Specular F0 tints with metallic-ness; Phong exponent from
        // roughness (alpha = r^2, exponent = 2/alpha - 2).
        let f0 = [
            0.04 * (1.0 - mat.metallic) + mat.color[0] * mat.metallic,
            0.04 * (1.0 - mat.metallic) + mat.color[1] * mat.metallic,
            0.04 * (1.0 - mat.metallic) + mat.color[2] * mat.metallic,
        ];
        let shininess = (2.0 / (mat.roughness * mat.roughness) - 2.0).clamp(4.0, 128.0);

        let w = width;
        let h = width; // square images
        for [i0, i1, i2] in &mesh.tris {
            // World-space vertices/normals and camera-space coordinates.
            let mut wv = [[0.0f32; 3]; 3];
            let mut wn = [[0.0f32; 3]; 3];
            let mut sc = [(0.0f32, 0.0f32, 0.0f32); 3]; // (sx, sy, zc)
            let mut behind = false;
            for (k, &idx) in [*i0, *i1, *i2].iter().enumerate() {
                let p = xform(mesh.verts[idx as usize]);
                wv[k] = p;
                wn[k] = xdir(mesh.normals[idx as usize]);
                let v = sub(p, vp.pos);
                let zc = dot(v, vp.fwd);
                if zc < NEAR {
                    behind = true;
                    break;
                }
                sc[k] = (
                    vp.w / 2.0 + vp.f * dot(v, vp.right) / zc,
                    vp.h / 2.0 - vp.f * dot(v, vp.up) / zc,
                    zc,
                );
            }
            if behind {
                continue;
            }
            // Screen-space edge function area; degenerate triangles skip.
            let area = edge(
                sc[0].0, sc[0].1, sc[1].0, sc[1].1, sc[2].0, sc[2].1,
            );
            if area.abs() < 1e-8 {
                continue;
            }
            let min_x = (sc.iter().map(|s| s.0).fold(f32::MAX, f32::min).floor() as i64).max(0);
            let max_x = (sc.iter().map(|s| s.0).fold(f32::MIN, f32::max).ceil() as i64)
                .min(w as i64 - 1);
            let min_y = (sc.iter().map(|s| s.1).fold(f32::MAX, f32::min).floor() as i64).max(0);
            let max_y = (sc.iter().map(|s| s.1).fold(f32::MIN, f32::max).ceil() as i64)
                .min(h as i64 - 1);
            if min_x > max_x || min_y > max_y {
                continue;
            }
            for py in min_y..=max_y {
                for px in min_x..=max_x {
                    let (cx, cy) = (px as f32 + 0.5, py as f32 + 0.5);
                    let w0 = edge(sc[1].0, sc[1].1, sc[2].0, sc[2].1, cx, cy) / area;
                    let w1 = edge(sc[2].0, sc[2].1, sc[0].0, sc[0].1, cx, cy) / area;
                    let w2 = 1.0 - w0 - w1;
                    const EPS: f32 = 0.003;
                    // All three barycentric coordinates must be tested:
                    // skipping w2 rasterizes a parallelogram spilling
                    // past the (v0, v1) edge, which shears tile colors
                    // into their neighbours at diagonal azimuths.
                    if w0 < -EPS || w0 > 1.0 + EPS || w1 < -EPS || w1 > 1.0 + EPS
                        || w2 < -EPS || w2 > 1.0 + EPS {
                        continue;
                    }
                    let zc = w0 * sc[0].2 + w1 * sc[1].2 + w2 * sc[2].2;
                    let zi = (py as usize) * w + px as usize;
                    if zc >= zbuf[zi] {
                        continue;
                    }
                    zbuf[zi] = zc;
                    // Interpolate position and normal, shade the pixel.
                    let p = [
                        w0 * wv[0][0] + w1 * wv[1][0] + w2 * wv[2][0],
                        w0 * wv[0][1] + w1 * wv[1][1] + w2 * wv[2][1],
                        w0 * wv[0][2] + w1 * wv[1][2] + w2 * wv[2][2],
                    ];
                    let mut n = [
                        w0 * wn[0][0] + w1 * wn[1][0] + w2 * wn[2][0],
                        w0 * wn[0][1] + w1 * wn[1][1] + w2 * wn[2][1],
                        w0 * wn[0][2] + w1 * wn[1][2] + w2 * wn[2][2],
                    ];
                    n = normalize(n);
                    let view = normalize(sub(vp.pos, p));
                    if dot(n, view) < 0.0 {
                        n = [-n[0], -n[1], -n[2]]; // two-sided shading
                    }
                    let diff = dot(n, light).max(0.0);
                    let mut col = [
                        mat.color[0] * (AMBIENT + DIFFUSE * diff),
                        mat.color[1] * (AMBIENT + DIFFUSE * diff),
                        mat.color[2] * (AMBIENT + DIFFUSE * diff),
                    ];
                    let half_v = normalize(add(light, view));
                    let sp = SPEC_SCALE * dot(n, half_v).max(0.0f32).powf(shininess);
                    col[0] += f0[0] * sp;
                    col[1] += f0[1] * sp;
                    col[2] += f0[2] * sp;
                    let o = zi * 4;
                    out[o] = (col[0].clamp(0.0, 1.0) * 255.0).round() as u8;
                    out[o + 1] = (col[1].clamp(0.0, 1.0) * 255.0).round() as u8;
                    out[o + 2] = (col[2].clamp(0.0, 1.0) * 255.0).round() as u8;
                    out[o + 3] = 255;
                }
            }
        }
    }
}

/// 2D edge function: positive left of (a -> b), negative right.
fn edge(ax: f32, ay: f32, bx: f32, by: f32, px: f32, py: f32) -> f32 {
    (bx - ax) * (py - ay) - (by - ay) * (px - ax)
}

/// Tile base color plus overlays, following the 2D UI conventions
/// (`slint_ui::square_bg`): a1 (file0 + rank0 even) is a dark square.
fn tile_color(sq: Square, params: &SceneParams<'_>) -> [f32; 3] {
    let dark = (sq.file() + sq.rank()) % 2 == 0;
    let mut c = if dark { DARK_SQ } else { LIGHT_SQ };
    if let Some((from, to)) = params.last_move {
        if sq == from || sq == to {
            c = blend(c, rgb(255, 220, 80), 80.0 / 255.0);
        }
    }
    if params.selected == Some(sq) {
        c = blend(c, [1.0, 1.0, 1.0], 0.22);
    }
    if params.check_square == Some(sq) {
        c = blend(c, rgb(230, 40, 40), 0.55);
    }
    for &(tsq, code) in params.dest_tints {
        if tsq != sq {
            continue;
        }
        c = match code {
            0 => blend(c, rgb(40, 170, 80), 80.0 / 255.0),   // safe
            1 => blend(c, rgb(250, 200, 20), 165.0 / 255.0), // capturable
            2 => blend(c, rgb(230, 40, 40), 1.0),             // illegal
            _ => c,                                           // unknown: ignore
        };
    }
    c
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn sq(u: &str) -> Square {
        Square::from_uci(u).expect("valid square")
    }

    fn default_params<'a>(board: &'a Board) -> SceneParams<'a> {
        SceneParams {
            board,
            size_px: 128,
            camera: Camera::default(),
            selected: None,
            last_move: None,
            dest_tints: &[],
            check_square: None,
            arrows: &[],
        }
    }

    #[test]
    fn camera_clamps_elevation_and_wraps_azimuth() {
        let c = Camera {
            azimuth_deg: -90.0,
            elevation_deg: -20.0,
            zoom: 0.1,
        }
        .normalized();
        assert_eq!(c.elevation_deg, 10.0);
        assert_eq!(c.azimuth_deg, 270.0);
        assert_eq!(c.zoom, 0.55, "zoom clamps at the 0.55 floor");
        let c = Camera {
            azimuth_deg: 450.0,
            elevation_deg: 120.0,
            zoom: 12.0,
        }
        .normalized();
        assert_eq!(c.elevation_deg, 80.0);
        assert_eq!(c.azimuth_deg, 90.0);
        assert_eq!(c.zoom, 3.0, "zoom clamps at the 3.0 ceiling");
        let c = Camera {
            azimuth_deg: 0.0,
            elevation_deg: 38.0,
            zoom: f32::NAN,
        }
        .normalized();
        assert_eq!(c.zoom, 1.0, "non-finite zoom resets to the fitted view");
        let d = Camera::default();
        assert_eq!(d.azimuth_deg, 0.0);
        assert_eq!(d.elevation_deg, 38.0);
        assert_eq!(d.zoom, 1.0);
    }

    #[test]
    fn projection_pick_roundtrip() {
        // Center of e2/e4/d1/h8 projected, then picked at the same pixel,
        // must return the same square for several camera poses.
        let squares = [sq("e2"), sq("e4"), sq("d1"), sq("h8")];
        for &(az, el) in &[(0.0f32, 38.0f32), (90.0, 30.0), (180.0, 60.0)] {
            let cam = Camera {
                azimuth_deg: az,
                elevation_deg: el,
                zoom: 1.0,
            };
            for &s in &squares {
                let (px, py) = project_square_center(cam, 512, s).expect("in front of camera");
                assert_eq!(
                    pick_square(cam, 512, px, py),
                    Some(s),
                    "roundtrip failed at az={az} el={el} square={}",
                    s.to_uci()
                );
            }
        }
    }

    #[test]
    fn pick_outside_field_is_none() {
        let cam = Camera::default();
        assert_eq!(pick_square(cam, 512, 1.0, 1.0), None, "top-left corner");
        assert_eq!(pick_square(cam, 512, 510.5, 1.0), None, "top-right corner");
        assert_eq!(pick_square(cam, 512, 1.0, 510.5), None, "bottom-left corner");
        assert_eq!(pick_square(cam, 512, 510.5, 510.5), None, "bottom-right corner");
        // Center of the canvas must hit some square.
        assert!(pick_square(cam, 512, 256.0, 256.0).is_some());
    }

    #[test]
    fn a1_is_dark_square() {
        // Convention check required by the lot: file0 + rank0 = dark.
        let board = Board::startpos();
        let p = default_params(&board);
        let c = tile_color(sq("a1"), &p);
        assert_eq!(c, DARK_SQ, "a1 must be the dark square color");
        let c = tile_color(sq("b1"), &p);
        assert_eq!(c, LIGHT_SQ, "b1 must be the light square color");
    }

    #[test]
    fn render_smoke_startpos_128_is_deterministic_and_colored() {
        let board = Board::startpos();
        let params = default_params(&board);
        let img1 = render(&params);
        let img2 = render(&params);
        assert_eq!(img1.len(), 128 * 128 * 4);
        assert_eq!(img1, img2, "render must be deterministic");

        // Coverage: a solid fraction of pixels must be non-transparent.
        let opaque = img1
            .chunks(4)
            .filter(|p| p[3] > 0)
            .count();
        assert!(
            opaque > (128 * 128) / 5,
            "expected > 20% opaque pixels, got {opaque}"
        );

        // Colors: pixels near the shaded base colors must exist. The
        // fully lit top faces (normal +Z) carry factor
        // AMBIENT + DIFFUSE * light.z; allow generous tolerance for
        // interpolated/smooth normals and specular contributions.
        let l = light_dir();
        let top = AMBIENT + DIFFUSE * l[2];
        let near = |target: [u8; 3], tol: u8| -> bool {
            img1.chunks(4).any(|p| {
                p[3] > 0
                    && (p[0] as i32 - target[0] as i32).abs() <= tol as i32
                    && (p[1] as i32 - target[1] as i32).abs() <= tol as i32
                    && (p[2] as i32 - target[2] as i32).abs() <= tol as i32
            })
        };
        let shaded = |c: [f32; 3]| -> [u8; 3] {
            [
                (c[0] * top * 255.0) as u8,
                (c[1] * top * 255.0) as u8,
                (c[2] * top * 255.0) as u8,
            ]
        };
        assert!(near(shaded(WHITE_PIECE), 60), "white piece pixels missing");
        assert!(near(shaded(BLACK_PIECE), 40), "black piece pixels missing");
        assert!(near(shaded(LIGHT_SQ), 40), "light square pixels missing");
        assert!(near(shaded(DARK_SQ), 40), "dark square pixels missing");
    }

    #[test]
    fn meshes_have_triangles_and_finite_vertices() {
        let finite = |m: &Mesh| -> bool {
            m.verts.iter().all(|v| v.iter().all(|x| x.is_finite()))
                && m.normals.iter().all(|n| n.iter().all(|x| x.is_finite()))
        };
        let pawn = turned(PAWN_PROFILE, PIECE_SEGMENTS);
        assert!(!pawn.tris.is_empty());
        assert!(finite(&pawn));
        let rook = piece_mesh(PieceKind::Rook, true);
        assert!(!rook.tris.is_empty());
        assert!(finite(&rook));
        let knight = piece_mesh(PieceKind::Knight, false);
        assert!(!knight.tris.is_empty());
        assert!(finite(&knight));
        let head_w = knight_head_mesh(true);
        let head_b = knight_head_mesh(false);
        assert!(!head_w.tris.is_empty() && finite(&head_w));
        assert!(!head_b.tris.is_empty() && finite(&head_b));
        // White knight head faces +Y (toward Black), Black faces -Y:
        // the nose tip (max forward extent, 16 mm) lands on +Y / -Y.
        assert!(head_w.verts.iter().any(|v| v[1] > 15.9));
        assert!(head_b.verts.iter().any(|v| v[1] < -15.9));
        let bx = box_mesh([1.0, 2.0, 3.0], [1.0, 1.0, 1.0]);
        assert_eq!(bx.tris.len(), 12);
        assert!(finite(&bx));
        let sp = sphere_mesh([0.0, 0.0, 5.0], 4.0);
        assert!(!sp.tris.is_empty());
        assert!(finite(&sp));
        // Every piece kind assembles with triangles and finite vertices.
        for kind in [
            PieceKind::King,
            PieceKind::Queen,
            PieceKind::Rook,
            PieceKind::Knight,
            PieceKind::Bishop,
            PieceKind::Pawn,
        ] {
            for white in [true, false] {
                let m = piece_mesh(kind, white);
                assert!(!m.tris.is_empty(), "{kind:?} white={white}");
                assert!(finite(&m), "{kind:?} white={white}");
            }
        }
    }

    #[test]
    fn mesh_triangle_census() {
        // Informational census (run with --nocapture); loose bounds guard
        // against accidental geometry collapse.
        for (name, kind) in [
            ("pawn", PieceKind::Pawn),
            ("rook", PieceKind::Rook),
            ("knight", PieceKind::Knight),
            ("bishop", PieceKind::Bishop),
            ("queen", PieceKind::Queen),
            ("king", PieceKind::King),
        ] {
            let m = piece_mesh(kind, true);
            println!("{name}: {} triangles, {} vertices", m.tris.len(), m.verts.len());
            assert!(m.tris.len() > 100, "{name} suspiciously few triangles");
        }
    }

    #[test]
    fn diagonal_orbit_tiles_stay_inside_canvas_and_on_their_squares() {
        // Regression (owner report 2026-12-30): at diagonal azimuths the
        // rasterizer spilled tile colors past the unchecked barycentric
        // edge (squares sheared into chevron/plank patterns) and the
        // fixed framing clipped board corners at the canvas edges.
        let size = 256u32;
        let kings = Board::from_fen("8/8/8/8/8/8/8/4K2k w - - 0 1").expect("kings FEN");
        let start = Board::startpos();
        let light = light_dir();
        let top = AMBIENT + DIFFUSE * light[2];
        let shade = |c: [f32; 3]| -> [i32; 3] {
            [
                (c[0] * top * 255.0).round() as i32,
                (c[1] * top * 255.0).round() as i32,
                (c[2] * top * 255.0).round() as i32,
            ]
        };
        let offsets = [
            (0.0f32, 0.0f32),
            (19.0, 0.0),
            (-19.0, 0.0),
            (0.0, 19.0),
            (0.0, -19.0),
            (19.0, 19.0),
            (19.0, -19.0),
            (-19.0, 19.0),
            (-19.0, -19.0),
        ];
        for (az, el) in [(45.0f32, 20.0f32), (45.0, 38.0), (45.0, 80.0), (135.0, 38.0)] {
            let cam = Camera {
                azimuth_deg: az,
                elevation_deg: el,
                zoom: 1.0,
            };
            // Canvas fit: no opaque pixel in the outer 2 px frame.
            // LOT 18: the focal length is now the single worst-case
            // constant for every pose, so this still holds (with more
            // margin at most poses, less at az45/el80 by calibration).
            let img = render(&SceneParams {
                board: &start,
                size_px: size,
                camera: cam,
                selected: None,
                last_move: None,
                dest_tints: &[],
                check_square: None,
                arrows: &[],
            });
            let s = size as usize;
            for y in 0..s {
                for x in 0..s {
                    if x < 2 || y < 2 || x >= s - 2 || y >= s - 2 {
                        assert_eq!(
                            img[(y * s + x) * 4 + 3],
                            0,
                            "board clipped at canvas edge az={az} el={el} px=({x},{y})"
                        );
                    }
                }
            }
            if el < 38.0 {
                continue; // at el 20 the kings occlude whole tile strips
            }
            // Tile coverage: sample points inside each tile top (king
            // squares excluded) must carry that tile's top shade.
            let img = render(&SceneParams {
                board: &kings,
                size_px: size,
                camera: cam,
                selected: None,
                last_move: None,
                dest_tints: &[],
                check_square: None,
                arrows: &[],
            });
            let vp = viewport(cam, size);
            let (mut ok, mut total) = (0u32, 0u32);
            for file in 0..8u8 {
                for rank in 0..8u8 {
                    if (file, rank) == (4, 0) || (file, rank) == (7, 0) {
                        continue; // the two kings stand here
                    }
                    let sq = Square::from_coords(file, rank);
                    let dark = (file + rank) % 2 == 0;
                    let expect = shade(if dark { DARK_SQ } else { LIGHT_SQ });
                    let (cx, cy) = square_center_mm(sq);
                    for (dx, dy) in offsets {
                        let Some((px, py)) =
                            project(&vp, [cx + dx, cy + dy, BOARD_TOP])
                        else {
                            continue;
                        };
                        let (xi, yi) = (px.floor() as i32, py.floor() as i32);
                        if xi < 1 || yi < 1 || xi >= size as i32 - 1 || yi >= size as i32 - 1
                        {
                            continue;
                        }
                        total += 1;
                        let o = ((yi as usize) * s + xi as usize) * 4;
                        let got = [
                            img[o] as i32,
                            img[o + 1] as i32,
                            img[o + 2] as i32,
                        ];
                        if img[o + 3] > 0
                            && (0..3).all(|c| (got[c] - expect[c]).abs() <= 30)
                        {
                            ok += 1;
                        }
                    }
                }
            }
            assert!(total > 400, "too few samples at az={az} el={el}: {total}");
            // 90%: the two kings still occlude some samples behind them
            // (the spill bug drops az135 el38 to ~63% in simulation).
            assert!(
                ok * 100 >= total * 90,
                "tile colors spilled at az={az} el={el}: {ok}/{total} samples on their square"
            );
        }
    }

    #[test]
    fn orbit_distance_and_focal_are_constant_across_poses() {
        // LOT 18 (owner request 2026-12-30): orbiting must not change
        // the observer distance. The camera sits on a sphere of radius
        // CAM_DIST around TARGET and the focal length is the single
        // worst-case constant times zoom — identical for every pose.
        let size = 512u32;
        let expected_f = (size as f32 / 2.0) * CAM_DIST / FIT_HALF_WORST;
        for &az in &[0.0f32, 45.0, 90.0, 180.0, 270.0] {
            for &el in &[10.0f32, 38.0, 80.0] {
                let cam = Camera {
                    azimuth_deg: az,
                    elevation_deg: el,
                    zoom: 1.0,
                };
                let vp = viewport(cam, size);
                let d = sub(vp.pos, TARGET);
                let dist = dot(d, d).sqrt();
                assert!(
                    ((dist - CAM_DIST) / CAM_DIST).abs() < 1e-3,
                    "camera-target distance changed at az={az} el={el}: {dist}"
                );
                assert!(
                    ((vp.f - expected_f) / expected_f).abs() < 1e-3,
                    "focal length changed at az={az} el={el}: {} vs {expected_f}",
                    vp.f
                );
            }
        }
    }

    #[test]
    fn fit_at_zoom1_keeps_board_inside_canvas_at_every_pose() {
        // LOT 18: at zoom 1.0 the single worst-case focal length must
        // keep the whole board (base corners, field corners and king
        // tops on the corner squares, 94 mm above the square top)
        // inside the canvas at every allowed pose of the grid.
        let size = 512u32;
        let mut fit_points: Vec<[f32; 3]> = Vec::new();
        for sx in [-1.0, 1.0] {
            for sy in [-1.0, 1.0] {
                for z in [0.0, BASE_H] {
                    fit_points.push([sx * BASE_HALF, sy * BASE_HALF, z]);
                }
                fit_points.push([sx * HALF_FIELD, sy * HALF_FIELD, BOARD_TOP]);
                fit_points.push([
                    sx * (HALF_FIELD - SQ / 2.0),
                    sy * (HALF_FIELD - SQ / 2.0),
                    BOARD_TOP + 94.0,
                ]);
            }
        }
        for &az in &[0.0f32, 45.0, 90.0, 180.0, 270.0] {
            for &el in &[10.0f32, 38.0, 80.0] {
                let cam = Camera {
                    azimuth_deg: az,
                    elevation_deg: el,
                    zoom: 1.0,
                };
                let vp = viewport(cam, size);
                for &p in &fit_points {
                    let (px, py) = project(&vp, p)
                        .unwrap_or_else(|| panic!("fit point behind camera az={az} el={el} {p:?}"));
                    assert!(
                        px >= 0.0 && px <= size as f32 && py >= 0.0 && py <= size as f32,
                        "fit point outside canvas at az={az} el={el}: {p:?} -> ({px},{py})"
                    );
                }
            }
        }
    }

    #[test]
    fn zoom_project_pick_roundtrip_zoomed_out_and_in() {
        // LOT 18: project and pick share `viewport`, so wheel zoom
        // (0.7x and 2.0x at a diagonal pose) must keep the roundtrip
        // exact, and the focal length must scale linearly with zoom.
        let squares = [sq("e2"), sq("e4"), sq("d4"), sq("d5")];
        let base = viewport(
            Camera {
                azimuth_deg: 45.0,
                elevation_deg: 38.0,
                zoom: 1.0,
            },
            512,
        );
        for &zoom in &[0.7f32, 2.0] {
            let cam = Camera {
                zoom,
                ..Camera {
                    azimuth_deg: 45.0,
                    elevation_deg: 38.0,
                    zoom: 1.0,
                }
            };
            let vp = viewport(cam, 512);
            assert!(
                ((vp.f - base.f * zoom) / base.f).abs() < 1e-4,
                "focal does not scale with zoom {zoom}: {} vs {}",
                vp.f,
                base.f * zoom
            );
            for &s in &squares {
                let (px, py) =
                    project_square_center(cam, 512, s).expect("in front of camera");
                assert_eq!(
                    pick_square(cam, 512, px, py),
                    Some(s),
                    "zoom {zoom} roundtrip failed for {}",
                    s.to_uci()
                );
            }
        }
    }

    #[test]
    #[ignore]
    fn bench_render_512_release() {
        // Manual verification only (never asserts a time): run with
        //   cargo test --release -- --ignored --nocapture render3d
        let board = Board::startpos();
        let params = SceneParams {
            board: &board,
            size_px: 512,
            camera: Camera::default(),
            selected: None,
            last_move: None,
            dest_tints: &[],
            check_square: None,
            arrows: &[],
        };
        let _ = render(&params); // warm-up (mesh cache build)
        let mut renderer = Renderer::new(512);
        let mut out = vec![0u8; 512 * 512 * 4];
        let t0 = Instant::now();
        renderer.render_into(&params, &mut out);
        let dt = t0.elapsed();
        println!(
            "render 512px (release, warm cache): {:.1} ms",
            dt.as_secs_f64() * 1000.0
        );
        let t1 = Instant::now();
        let _ = render(&params);
        println!(
            "render 512px (release, cold cache): {:.1} ms",
            t1.elapsed().as_secs_f64() * 1000.0
        );
    }
}