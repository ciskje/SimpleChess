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
//!   segments, plus box merlons (rook), spheres (bishop/queen) and a
//!   beveled extruded Staunton head (knight, LOT 27: classic side
//!   profile, 22 mm thick, ear and mane scallops in the silhouette,
//!   dark eyes/nostrils).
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
//! - analysis arrows (at most 2): the Hint/match arrow in the 2D green
//!   (`#28b450`) and the thinking arrow in the 2D yellow (`#eab308`),
//!   drawn as a shaft box + triangular head prism floating just above
//!   the tiles. They are an unshaded overlay pass (LOT 20A): flat
//!   color, no shadow receiving, no reflections, and no depth test
//!   against the scene, so the tip stays visible over a piece standing
//!   on the target square; the geometry itself stays anchored to the
//!   square centers (tail on the source center, tip on the target
//!   center, both at z 24.5..28.5). Drawn thinking-first, hint-last so
//!   the green arrow stays on top where the two coincide (as in 2D).
//!
//! LOT 19 — dynamic shadows + planar reflections (owner request
//! 2026-12-30):
//! - Shadows: one fixed world directional light (see `light_dir`), one
//!   orthographic shadow map in the light's space at
//!   [`SHADOW_MAP_SIZE`], cached in [`Renderer`] keyed by the board
//!   FEN (regenerated only when the position changes; orbiting at a
//!   fixed position reuses it). Casters are the board base, the tiles
//!   and the pieces (arrows hover ~0.5 mm over the tiles and do not
//!   cast; LOT 20A: arrows also do not receive shadows — the overlay
//!   pass shades them flat, see the arrow note above). Receivers compare their light-space depth against a 3x3
//!   PCF neighborhood with a slope-scaled bias; the shadow factor
//!   multiplies diffuse + specular while the ambient term remains
//!   (a fully shadowed top face keeps AMBIENT/(AMBIENT+DIFFUSE*l.z)
//!   ≈ 0.34 of its lit brightness). Square overlay tints are blended
//!   over the shaded color (see `tile_overlay`), so destination /
//!   selection / check colors stay legible on shadowed squares.
//! - Reflections: planar, on the horizontal top faces of the tiles
//!   and the base slab only. Each frame the pieces alone are rendered
//!   from a camera mirrored across the z = 24 plane (eye z' = 48 - z,
//!   same target) into a half-resolution buffer; top fragments
//!   project into that mirrored camera and sample it (bilinear,
//!   border-clamped, premultiplied alpha), blended with a Schlick
//!   Fresnel weight (F0 = [`REFLECTION_F0`], capped at
//!   [`REFLECTION_MAX`], attenuated by material roughness). The
//!   reflection pass shades Lambert-only with normals oriented
//!   toward the real camera, so reflected pieces keep roughly their
//!   main-pass colors without paying for a second specular/shadow
//!   evaluation. Pieces never receive the reflection blend (the
//!   mask is per draw call: base + tiles only), so a reflected piece
//!   cannot appear on top of a real piece.
//!
//! LOT 20B — wgpu GPU backend (owner request 2026-12-30): the same
//! scene assembly (cached piece meshes, tile overlays, arrow
//! geometry) now has a second backend in the `gpu` submodule
//! (`src/render3d_gpu.rs`, declared below with `#[path]` so it stays
//! a child module that can reuse the private mesh/material helpers
//! above without widening their visibility). The GPU path renders
//! offscreen with wgpu (Vulkan Windows/Linux, Metal macOS, DX12
//! fallback Windows — portable API only, no backend-specific paths;
//! this Windows machine cannot verify Metal, and no macOS claim is
//! made) and reads the texture back into the identical RGBA buffer.
//! Shading, the cached shadow map, planar reflections and the flat
//! arrow overlay mirror the software pass documented above. The
//! software rasterizer in this file remains the fallback: in tests
//! (deterministic CPU pixels), when no adapter/device is available
//! (logged once per Renderer, then permanently software), and when
//! `SIMPLECHESS_3D_SOFTWARE=1` is set. Camera/zoom/picking math is
//! CPU-only and shared by both backends.
//!
//! LOT 27 — classic squared Staunton knight (owner feedback
//! 2026-12-30, superseding the LOT 26 anatomical loft): the head is
//! the verified 25-point Staunton silhouette (follow-up 2026-12-30,
//! redrawn in SolidCraft from the owner's black Staunton reference:
//! long arched neck, mane scallops to the collar, near-horizontal
//! head, squared muzzle with mouth notch, full jaw) extruded with a
//! sculpted bevel and flat faceted shading (see
//! `knight_head_mesh` / `KNIGHT_PROFILE`): three rings along the
//! lateral axis, full profile at the center and lateral faces
//! scaled 0.82 about the profile vertex centroid (1.34, 31.9) at
//! x = +/-11 mm, concave-safe ear-clipped caps
//! ([`triangulate_polygon`]). The silhouette carries the squared
//! muzzle, the ear spike and the mane scallops itself — no
//! separate cone ears or mane spheres; only small dark inset eyes
//! (r1.9) and nostrils (r1.5) are appended. The details carry a
//! per-vertex albedo override (`Mesh::vert_colors`, sentinel
//! [`NO_VERT_COLOR`] = draw material) honored by both backends —
//! the software rasterizer interpolates it per fragment, the wgpu
//! `push_mesh` bakes it per vertex; the piece material
//! (metallic/roughness/rim) still comes from the draw call.
//! Whole-knight budget 400-1200 triangles (measured 578: turned
//! base 192 + head 386; the LOT 26 loft was 2856), footprint
//! |x| <= 17.5 mm (dia.-35 turned base), head forward +21.1 mm
//! (nostril domes; muzzle face fwd 20.5), backward -17 mm, top
//! z 62 (ear spike in the silhouette). Black is the exact
//! y-mirror of White (positions negated per-index, triangle
//! winding swapped, normals recomputed).
//!
//! LOT 22/27 — glossy-glass pieces (owner requests 2026-12-30):
//! the piece materials are near-dielectric glass
//! (`WHITE_PIECE_MAT` / `BLACK_PIECE_MAT` below): very low
//! roughness (0.04 white / 0.035 black, so the unchanged shininess
//! derivation clamps at 128 for narrow highlights), higher
//! metallic (0.30 / 0.35, tinting the specular F0 and activating
//! the env term below), explicit per-material specular scales
//! (2.1 / 2.4 vs the legacy 0.55), a neutral-white Fresnel rim
//! term `rim * (1 - NdotV)^3` (weight 0.65, shadow-multiplied like
//! the specular) and the LOT 27 analytic env reflection: the view
//! vector reflected about the normal samples [`env_reflection`]
//! (sky/ground gradient + soft warm strip), weighted by the
//! Schlick Fresnel (F0 from metallic, as for the specular) times
//! the per-material `env` factor (pieces 1.0, tiles/base/arrows
//! 0.0, so the planar tile reflections never double) and the
//! shadow factor. This is purely a shading look: there is **no
//! real transparency, refraction or transmission** (no transparent
//! pass anywhere, no env texture). Tiles, board base and the flat
//! arrow overlay keep their previous materials; reflected pieces
//! use the albedos through the existing Lambert-only reflection
//! pass (no env term there). The wgpu backend mirrors the same
//! constants/formulas (rim + specular scale + env factor travel
//! as an extra per-vertex attribute, see `render3d_gpu.rs`).

#[path = "render3d_gpu.rs"]
mod gpu;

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
/// LOT 19: the same constant vector now also defines the shadow
/// direction — the light sits south-west above the board, so shadows
/// fall toward the north-east (+x, +y), i.e. behind the pieces from
/// the default camera and never hidden behind them.
fn light_dir() -> [f32; 3] {
    normalize([-0.35, -0.45, 0.82])
}

/// Shading constants: Lambert ambient + diffuse, Blinn-Phong specular.
/// LOT 22/27: `SPEC_SCALE` stays the legacy specular scale for the
/// tiles, the board base and the arrows; the glass pieces carry
/// their own stronger scales (`WHITE_SPEC_SCALE` /
/// `BLACK_SPEC_SCALE`), Fresnel rim weight (`PIECE_RIM`) and the
/// analytic env-reflection factor (`Material::env`, 1.0 on pieces,
/// 0 elsewhere) — see `Material` and `env_reflection`.
const AMBIENT: f32 = 0.30;
const DIFFUSE: f32 = 0.72;
const SPEC_SCALE: f32 = 0.55;
/// LOT 27 glass-piece specular scales and Fresnel rim weight
/// (`rim * (1 - NdotV)^3`, neutral white, shadow-multiplied).
const WHITE_SPEC_SCALE: f32 = 2.1;
const BLACK_SPEC_SCALE: f32 = 2.4;
const PIECE_RIM: f32 = 0.65;
/// LOT 27 analytic environment for the piece env term (identical
/// constants in the wgpu WGSL): sky/ground gradient over the
/// reflected view vector's z, plus a soft warm strip light.
const ENV_SKY: [f32; 3] = [0.45, 0.55, 0.70];
const ENV_GROUND: [f32; 3] = [0.22, 0.16, 0.11];
const ENV_STRIP_DIR: [f32; 3] = [0.6, -0.5, 0.62];
const ENV_STRIP_COLOR: [f32; 3] = [1.0, 0.82, 0.58];

/// LOT 19 shadow-map texels per side. The fitted extent is ~720 mm
/// across (see `build_shadow_map`), so one texel is ~0.7 mm — finer
/// than a piece base radius by an order of magnitude; 512 would
/// still work (1.4 mm texels) but 1024 costs only one cached pass
/// per position change, and the PCF filter hides the texel grid.
const SHADOW_MAP_SIZE: usize = 1024;
/// Depth bias in light-space millimetres: a constant term plus a
/// slope term scaled by (1 - n·l), so grazing receivers (piece
/// flanks) get more bias than flat top faces (which use ~2.2 mm:
/// 1.5 + 4.0 * (1 - 0.82)).
const SHADOW_BIAS_BASE: f32 = 1.5;
const SHADOW_BIAS_SLOPE: f32 = 4.0;
/// Center of the shadow frustum in world mm: the board field
/// x/y ∈ [-240, 240] (base slab) and z ∈ [0, 118] (king cross top on
/// the square-top plane), centered for the light-space fit.
const LIGHT_CENTER: [f32; 3] = [0.0, 0.0, 59.0];

/// LOT 19 Schlick Fresnel for the planar board reflections: F0 of a
/// polished dielectric, a documented cap so grazing views never
/// mirror the pieces at full strength, and a roughness attenuation
/// `1 - REFLECTION_ROUGHNESS_K * roughness` (0.70 for the tile/base
/// materials at roughness 0.5).
const REFLECTION_F0: f32 = 0.04;
const REFLECTION_MAX: f32 = 0.35;
const REFLECTION_ROUGHNESS_K: f32 = 0.6;

// ---------------------------------------------------------------------------
// LOT 19 — shadow map and planar reflection helpers
// ---------------------------------------------------------------------------

/// Orthonormal light-space basis (right, up, forward) where forward
/// points away from the light (the direction light travels), so
/// light-space depth grows behind casters.
fn light_basis() -> ([f32; 3], [f32; 3], [f32; 3]) {
    let fwd = scale(light_dir(), -1.0);
    let right = normalize(cross(fwd, [0.0, 0.0, 1.0]));
    let up = cross(right, fwd);
    (right, up, fwd)
}

/// World point -> light space (right, up, depth) around
/// [`LIGHT_CENTER`].
fn light_space(
    p: [f32; 3],
    right: [f32; 3],
    up: [f32; 3],
    fwd: [f32; 3],
) -> [f32; 3] {
    let d = sub(p, LIGHT_CENTER);
    [dot(d, right), dot(d, up), dot(d, fwd)]
}

/// Orthographic depth map from the light's point of view, cached in
/// the [`Renderer`] per board FEN.
#[derive(Clone)]
struct ShadowMap {
    /// Nearest caster depth per texel (light-space mm); `f32::MAX`
    /// where no caster covers the texel.
    depth: Vec<f32>,
    size: usize,
    /// Half extent (mm) of the square ortho frustum in light space.
    half_extent: f32,
    right: [f32; 3],
    up: [f32; 3],
    fwd: [f32; 3],
}

impl Default for ShadowMap {
    fn default() -> Self {
        ShadowMap {
            depth: Vec::new(),
            size: 0,
            half_extent: 1.0,
            right: [1.0, 0.0, 0.0],
            up: [0.0, 1.0, 0.0],
            fwd: [0.0, 0.0, -1.0],
        }
    }
}

impl ShadowMap {
    /// Lit factor 0..1 for a receiver at world `p` with shading
    /// normal `n`: 3x3 PCF over the texel neighborhood, comparing
    /// the receiver depth against the stored caster depth minus a
    /// slope-scaled bias. Points outside the frustum are fully lit.
    fn sample(&self, p: [f32; 3], n: [f32; 3]) -> f32 {
        if self.size == 0 || self.depth.is_empty() {
            return 1.0;
        }
        let ls = light_space(p, self.right, self.up, self.fwd);
        let size = self.size as f32;
        let sx = (ls[0] / self.half_extent * 0.5 + 0.5) * size;
        let sy = (ls[1] / self.half_extent * 0.5 + 0.5) * size;
        if sx < 0.0 || sy < 0.0 || sx >= size || sy >= size {
            return 1.0;
        }
        let ndotl = dot(n, light_dir()).clamp(0.0, 1.0);
        let bias = SHADOW_BIAS_BASE + SHADOW_BIAS_SLOPE * (1.0 - ndotl);
        let recv = ls[2] - bias;
        let cx = sx.floor() as i64;
        let cy = sy.floor() as i64;
        let max_i = self.size as i64 - 1;
        let mut lit = 0u32;
        for oy in -1i64..=1 {
            for ox in -1i64..=1 {
                let tx = (cx + ox).clamp(0, max_i) as usize;
                let ty = (cy + oy).clamp(0, max_i) as usize;
                let stored = self.depth[ty * self.size + tx];
                if recv <= stored {
                    lit += 1;
                }
            }
        }
        lit as f32 / 9.0
    }
}

/// Half-resolution RGBA buffer with the pieces rendered from the
/// mirrored camera (see module docs). Sampling is bilinear on
/// premultiplied RGBA so transparent texels fade the reflection out
/// instead of darkening it toward black.
#[derive(Clone, Copy)]
struct ReflectionTex<'a> {
    img: &'a [u8],
    size: usize,
}

impl ReflectionTex<'_> {
    /// Sample at continuous projected coordinates (pixel centers at
    /// integer + 0.5, as returned by `project`): returns the
    /// premultiplied-average color and the bilinear coverage
    /// (0..1), or `None` where coverage is negligible. Coordinates
    /// clamp to the border texels.
    fn sample(&self, px: f32, py: f32) -> Option<([f32; 3], f32)> {
        if self.size == 0 || self.img.is_empty() {
            return None;
        }
        let max_c = self.size as f32 - 1.0;
        let tx = (px - 0.5).clamp(0.0, max_c);
        let ty = (py - 0.5).clamp(0.0, max_c);
        let x0 = tx.floor() as usize;
        let y0 = ty.floor() as usize;
        let x1 = (x0 + 1).min(self.size - 1);
        let y1 = (y0 + 1).min(self.size - 1);
        let fx = tx - x0 as f32;
        let fy = ty - y0 as f32;
        let mut rgb = [0.0f32; 3];
        let mut cov = 0.0f32;
        for (x, y, wgt) in [
            (x0, y0, (1.0 - fx) * (1.0 - fy)),
            (x1, y0, fx * (1.0 - fy)),
            (x0, y1, (1.0 - fx) * fy),
            (x1, y1, fx * fy),
        ] {
            let o = (y * self.size + x) * 4;
            let a = self.img[o + 3] as f32 / 255.0;
            let w = wgt * a;
            cov += w;
            for c in 0..3 {
                rgb[c] += w * (self.img[o + c] as f32 / 255.0);
            }
        }
        if cov < 0.05 {
            return None;
        }
        Some((scale(rgb, 1.0 / cov), cov))
    }
}

/// Internal effect switches for `Renderer::render_inner`. The public
/// UI path (`render_into`, LOT 21) derives them from
/// `SceneParams::{shadows, reflections}`; `render_inner` stays the
/// entry point tests use to isolate one effect against an otherwise
/// identical render (reflection presence, geometry regressions) and
/// to prove the public off-switches match it byte for byte.
#[derive(Clone, Copy)]
struct RenderEffects {
    shadows: bool,
    reflections: bool,
}

impl RenderEffects {
    // Tests only since LOT 21 (the public path derives the effects
    // from SceneParams); kept as the named all-on baseline.
    #[allow(dead_code)]
    const ALL: RenderEffects = RenderEffects {
        shadows: true,
        reflections: true,
    };
}

/// Per-draw-call rasterizer options (LOT 19). `shading_view_pos`
/// overrides the eye used to orient normals and build the specular
/// view vector (the reflection pass passes the real camera there);
/// `flat_lambert` skips the Phong specular term (reflection pass).
struct RasterFx<'a> {
    shadow: Option<&'a ShadowMap>,
    reflection: Option<(&'a ReflectionTex<'a>, &'a Viewport)>,
    /// Square overlay tint (color, alpha) blended over the shaded
    /// result; tiles only.
    overlay: Option<([f32; 3], f32)>,
    shading_view_pos: Option<[f32; 3]>,
    flat_lambert: bool,
    /// LOT 20A arrow overlay: emit the material color verbatim (no
    /// Lambert/Phong, and the caller passes no shadow/reflection).
    unshaded: bool,
    /// LOT 20A arrow overlay: skip the scene z-buffer test (and do not
    /// write it), so arrows paint over pieces; painter's order (the
    /// caller draws thinking before hint) resolves arrow overlaps.
    ignore_depth: bool,
}

impl<'a> RasterFx<'a> {
    fn none() -> RasterFx<'a> {
        RasterFx {
            shadow: None,
            reflection: None,
            overlay: None,
            shading_view_pos: None,
            flat_lambert: false,
            unshaded: false,
            ignore_depth: false,
        }
    }
}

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
    /// LOT 22 glass: Fresnel rim weight for the term
    /// `rim * (1 - NdotV)^3` (0 outside the pieces).
    rim: f32,
    /// LOT 22 per-material Blinn-Phong specular scale (pieces
    /// 2.1/2.4, legacy [`SPEC_SCALE`] elsewhere).
    spec_scale: f32,
    /// LOT 27 analytic env-reflection factor: the env term
    /// (`env_reflection` of the reflected view vector) is weighted
    /// by the Schlick Fresnel and multiplied by this factor —
    /// pieces 1.0, tiles/base/arrows 0.0 (their planar reflections
    /// are a separate pass and must not double).
    env: f32,
}

/// sRGB byte triple normalized to 0..1.
const fn rgb(r: u8, g: u8, b: u8) -> [f32; 3] {
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0]
}

/// LOT 22: white pieces slightly brighter (#f0e2c4 -> #f6ecd4);
/// black pieces keep their deep albedo (#17171d) — the sharp
/// specular and the rim term define their shapes against dark
/// squares instead of a raised albedo.
const WHITE_PIECE: [f32; 3] = rgb(246, 236, 212); // #f6ecd4
const BLACK_PIECE: [f32; 3] = rgb(23, 23, 29); // #17171d
const LIGHT_SQ: [f32; 3] = rgb(233, 211, 163);    // #e9d3a3
const DARK_SQ: [f32; 3] = rgb(124, 74, 36);       // #7c4a24
const BASE_WOOD: [f32; 3] = rgb(61, 36, 19);      // #3d2413
/// LOT 20A: arrow colors are the exact 2D strokes from
/// `ui/simplechess.slint` — solid green `#28b450` for the Hint/match
/// arrow, yellow `#eab308` for the thinking arrow (no safe/capturable
/// distinction exists for arrows in 2D; that green/yellow/red code is
/// only for destination tints).
const ARROW_GREEN: [f32; 3] = rgb(40, 180, 80);    // #28b450, 2D hint arrow
const ARROW_YELLOW: [f32; 3] = rgb(234, 179, 8);   // #eab308, 2D thinking arrow

/// LOT 22/27 glass pieces: higher metallic (tints the specular
/// F0 and activates the env reflections), very low roughness (the
/// shininess derivation clamps at 128), explicit specular scale,
/// Fresnel rim and the analytic env term (`env: 1.0`) — see the
/// module doc. No real transparency/refraction is involved.
const WHITE_PIECE_MAT: Material = Material {
    color: WHITE_PIECE,
    metallic: 0.30,
    roughness: 0.04,
    rim: PIECE_RIM,
    spec_scale: WHITE_SPEC_SCALE,
    env: 1.0,
};
const BLACK_PIECE_MAT: Material = Material {
    color: BLACK_PIECE,
    metallic: 0.35,
    roughness: 0.035,
    rim: PIECE_RIM,
    spec_scale: BLACK_SPEC_SCALE,
    env: 1.0,
};
const ARROW_GREEN_MAT: Material = Material {
    color: ARROW_GREEN,
    metallic: 0.0,
    roughness: 0.35,
    rim: 0.0,
    spec_scale: SPEC_SCALE,
    env: 0.0,
};
const ARROW_YELLOW_MAT: Material = Material {
    color: ARROW_YELLOW,
    metallic: 0.0,
    roughness: 0.35,
    rim: 0.0,
    spec_scale: SPEC_SCALE,
    env: 0.0,
};

/// LOT 27 analytic environment color for a reflected view vector
/// `r` (unit): a sky/ground gradient over `r.z` (warm dark ground
/// below, blue-grey sky above) plus a soft warm strip light
/// `pow(max(dot(r, stripDir), 0), 6)`. Identical constants and
/// formula in the wgpu WGSL (`fs_main`); the caller weights the
/// result by the Schlick Fresnel, the material `env` factor and
/// the shadow factor.
fn env_reflection(r: [f32; 3]) -> [f32; 3] {
    let t = (r[2] * 0.5 + 0.5).clamp(0.0, 1.0);
    let strip = dot(r, normalize(ENV_STRIP_DIR)).max(0.0).powi(6);
    [
        ENV_GROUND[0] * (1.0 - t) + ENV_SKY[0] * t + ENV_STRIP_COLOR[0] * strip,
        ENV_GROUND[1] * (1.0 - t) + ENV_SKY[1] * t + ENV_STRIP_COLOR[1] * strip,
        ENV_GROUND[2] * (1.0 - t) + ENV_SKY[2] * t + ENV_STRIP_COLOR[2] * strip,
    ]
}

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

/// LOT 26 sentinel for "no per-vertex color override": a vertex
/// whose `vert_colors` entry is not all-finite takes the draw-call
/// material color. (NaN can never be a real albedo and is trivially
/// testable; mesh-finite checks only cover positions/normals.)
pub const NO_VERT_COLOR: [f32; 3] = [f32::NAN, f32::NAN, f32::NAN];

/// LOT 26 dark-detail albedo for knight eyes and nostrils
/// (#0d0d10, SolidCraft-aligned), a glossy near-black readable on
/// the white glass piece.
const DARK_DETAIL_COLOR: [f32; 3] = rgb(13, 13, 16);

/// Triangle mesh: positions, per-vertex normals, triangle indices.
///
/// LOT 26: `vert_colors` is either empty (no overrides anywhere —
/// the draw-call material color applies to every vertex) or parallel
/// to `verts`, each entry being an albedo override or the
/// [`NO_VERT_COLOR`] sentinel. Only the knight's dark details
/// (eyes, nostrils) use overrides today.
#[derive(Clone, Default, Debug)]
pub struct Mesh {
    pub verts: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub tris: Vec<[u32; 3]>,
    pub vert_colors: Vec<[f32; 3]>,
}

impl Mesh {
    /// Per-vertex albedo override at `idx`, or `fallback` (the
    /// draw-call material color) when the mesh carries no override
    /// for that vertex.
    fn color_or(&self, idx: usize, fallback: [f32; 3]) -> [f32; 3] {
        if self.vert_colors.len() == self.verts.len() && !self.vert_colors.is_empty() {
            let c = self.vert_colors[idx];
            if c.iter().all(|x| x.is_finite()) {
                return c;
            }
        }
        fallback
    }

    /// Whether this mesh carries any per-vertex color override
    /// (LOT 26; the rasterizer skips albedo interpolation entirely
    /// when false, so other meshes keep their exact old shading).
    fn has_vert_colors(&self) -> bool {
        self.vert_colors.len() == self.verts.len()
            && self
                .vert_colors
                .iter()
                .any(|c| c.iter().all(|x| x.is_finite()))
    }

    /// Append another mesh's geometry (indices offset accordingly).
    /// LOT 26 color normalization: if either side carries
    /// `vert_colors`, both sides are expanded to full length with
    /// the [`NO_VERT_COLOR`] sentinel where a vertex had none, so
    /// the result stays parallel to `verts`; if neither side has
    /// colors the field stays empty.
    pub fn append(&mut self, other: &Mesh) {
        let base = self.verts.len() as u32;
        if !self.vert_colors.is_empty() || !other.vert_colors.is_empty() {
            if self.vert_colors.is_empty() {
                self.vert_colors = vec![NO_VERT_COLOR; self.verts.len()];
            }
            if other.vert_colors.is_empty() {
                self.vert_colors
                    .extend(std::iter::repeat(NO_VERT_COLOR).take(other.verts.len()));
            } else {
                debug_assert_eq!(other.vert_colors.len(), other.verts.len());
                self.vert_colors.extend_from_slice(&other.vert_colors);
            }
        }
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
/// [-half_z, +half_z]; caps are centroid fans. Only used for convex
/// profiles (the arrow head); concave profiles go through
/// [`beveled_profile_mesh`], whose caps are ear-clipped.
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

/// Signed area of a 2D polygon (shoelace formula; positive when the
/// vertices run counter-clockwise in the (x, y) plane used here).
fn polygon_signed_area(poly: &[(f32, f32)]) -> f32 {
    let mut area = 0.0;
    for i in 0..poly.len() {
        let (x1, y1) = poly[i];
        let (x2, y2) = poly[(i + 1) % poly.len()];
        area += x1 * y2 - x2 * y1;
    }
    area * 0.5
}

/// Vertex-average centroid of a 2D polygon. LOT 27 alignment: the
/// verified SolidCraft profile scales its bevel rings about the
/// vertex-average centroid (1.34, 31.9) for the final v2 25-point
/// profile — not the area centroid (0.10, 29.53), which differs for
/// this silhouette — so the builder uses this average (documented
/// choice, matching the SolidCraft scaling centre).
fn polygon_vertex_centroid(poly: &[(f32, f32)]) -> [f32; 2] {
    if poly.is_empty() {
        return [0.0, 0.0];
    }
    let (mut sx, mut sy) = (0.0f32, 0.0f32);
    for &(x, y) in poly {
        sx += x;
        sy += y;
    }
    let n = poly.len() as f32;
    [sx / n, sy / n]
}

/// Append one flat-shaded triangle: three duplicated vertices with
/// the geometric face normal (LOT 27 faceted look — the classic
/// knight must read carved/square, never smooth-shaded organic).
fn push_flat_tri(mesh: &mut Mesh, a: [f32; 3], b: [f32; 3], c: [f32; 3]) {
    let n = normalize(cross(sub(b, a), sub(c, a)));
    let base = mesh.verts.len() as u32;
    mesh.verts.extend([a, b, c]);
    mesh.normals.extend([n, n, n]);
    mesh.tris.push([base, base + 1, base + 2]);
}

/// LOT 27 concave-safe polygon triangulation by ear clipping.
/// Returns index triangles into `poly` whose two vertices follow
/// counter-clockwise order in the polygon's (x, y) plane. The classic
/// O(n^2) ear-clipping loop is enough for the small piece profiles
/// here (tens of points): an ear is a convex vertex whose triangle
/// contains no other remaining vertex strictly inside. A centroid
/// fan (as in [`prism_mesh`]) is NOT used for the knight profile: the
/// profile centroid can lie outside the kernel of a concave
/// silhouette (recessed throat), so a fan would over-cover the
/// throat notch and miss the ear spike.
pub fn triangulate_polygon(poly: &[(f32, f32)]) -> Vec<[usize; 3]> {
    let n = poly.len();
    if n < 3 {
        return Vec::new();
    }
    // Remaining vertices in counter-clockwise traversal order.
    let mut remaining: Vec<usize> = (0..n).collect();
    if polygon_signed_area(poly) < 0.0 {
        remaining.reverse();
    }
    let mut tris: Vec<[usize; 3]> = Vec::with_capacity(n - 2);
    let mut guard = 0usize;
    while remaining.len() > 3 && guard < n * n + n {
        guard += 1;
        let mut clipped = false;
        for pos in 0..remaining.len() {
            let prev = remaining[(pos + remaining.len() - 1) % remaining.len()];
            let curr = remaining[pos];
            let next = remaining[(pos + 1) % remaining.len()];
            let ap = poly[prev];
            let bp = poly[curr];
            let cp = poly[next];
            let (a, b, c) = (
                [ap.0, ap.1],
                [bp.0, bp.1],
                [cp.0, cp.1],
            );
            // Convex for a CCW polygon: left turn at `curr`.
            let turn = (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0]);
            if turn < -1e-9 {
                continue;
            }
            if turn <= 1e-9 {
                // Collinear vertex on a straight run (the 25-point
                // knight profile has two: on the forehead and on the
                // jaw underside). Clipping it emits a zero-area ear
                // and keeps the n-2 count; a 180-degree reversal
                // (dot < 0) is not an ear and stays skipped.
                let dot = (b[0] - a[0]) * (c[0] - b[0]) + (b[1] - a[1]) * (c[1] - b[1]);
                if dot < 0.0 {
                    continue;
                }
            }
            // No other remaining vertex strictly inside the ear.
            let mut blocked = false;
            for &idx in &remaining {
                if idx == prev || idx == curr || idx == next {
                    continue;
                }
                let pp = poly[idx];
                let p = [pp.0, pp.1];
                let d1 = (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
                let d2 = (c[0] - b[0]) * (p[1] - b[1]) - (c[1] - b[1]) * (p[0] - b[0]);
                let d3 = (a[0] - c[0]) * (p[1] - c[1]) - (a[1] - c[1]) * (p[0] - c[0]);
                if d1 > 1e-6 && d2 > 1e-6 && d3 > 1e-6 {
                    blocked = true;
                    break;
                }
            }
            if blocked {
                continue;
            }
            tris.push([prev, curr, next]);
            remaining.remove(pos);
            clipped = true;
            break;
        }
        if !clipped {
            break;
        }
    }
    if remaining.len() == 3 {
        tris.push([remaining[0], remaining[1], remaining[2]]);
    } else if remaining.len() > 3 {
        // Last-resort fan; only reachable for a self-intersecting or
        // otherwise degenerate input. The knight profile test asserts
        // the summed triangle area equals the polygon area, which a
        // wrong fan on a concave profile would fail.
        for i in 1..remaining.len() - 1 {
            tris.push([remaining[0], remaining[i], remaining[i + 1]]);
        }
    }
    tris
}

/// LOT 27 beveled extrusion of a 2D profile given as (forward, z)
/// points: three rings along the lateral (world X) axis — the full
/// profile at x = 0 and the profile scaled by `face_scale` about
/// the vertex-average centroid at x = +/-`half_thickness` — joined
/// by bevel bands, with both lateral caps triangulated by
/// [`triangulate_polygon`] (concave-safe). Total thickness is
/// `2 * half_thickness`. Counts for an n-point profile: tris =
/// 2 bands * 2n + 2 caps * (n - 2) = 6n - 4, and verts = 3 * tris
/// because every triangle is emitted faceted ([`push_flat_tri`]:
/// duplicated vertices, per-face normals) so the chamfers read
/// carved, never smooth. (The Black mirror in `knight_head_mesh`
/// recomputes normals afterwards; with one triangle per vertex the
/// faceted look is preserved.)
pub fn beveled_profile_mesh(
    poly: &[(f32, f32)],
    half_thickness: f32,
    face_scale: f32,
) -> Mesh {
    let mut mesh = Mesh::default();
    let n = poly.len();
    if n < 3 || half_thickness <= 0.0 {
        return mesh;
    }
    // Normalize to clockwise order in (forward, z): the band winding
    // below is outward for that order (caps are re-oriented by the
    // triangulator, so they do not depend on it).
    let mut pts: Vec<(f32, f32)> = poly.to_vec();
    if polygon_signed_area(&pts) > 0.0 {
        pts.reverse();
    }
    let centroid = polygon_vertex_centroid(&pts);
    let rings_spec = [
        (-half_thickness, face_scale),
        (0.0, 1.0),
        (half_thickness, face_scale),
    ];
    let mut rings: Vec<Vec<[f32; 3]>> = Vec::with_capacity(3);
    for (x, s) in rings_spec {
        let mut ring = Vec::with_capacity(n);
        for &(f, z) in &pts {
            // The center ring (s == 1.0) takes the profile points
            // verbatim — no centroid arithmetic — so the installed
            // silhouette points are exact in f32.
            let p = if s == 1.0 {
                [x, f, z]
            } else {
                [
                    x,
                    centroid[0] + s * (f - centroid[0]),
                    centroid[1] + s * (z - centroid[1]),
                ]
            };
            ring.push(p);
        }
        rings.push(ring);
    }
    // Bevel bands between consecutive rings (outward winding for a
    // clockwise profile, as derived in the LOT 27 notes).
    for w in 0..rings.len() - 1 {
        let (a, b) = (&rings[w], &rings[w + 1]);
        for j in 0..n {
            let jn = (j + 1) % n;
            push_flat_tri(&mut mesh, a[j], a[jn], b[jn]);
            push_flat_tri(&mut mesh, a[j], b[jn], b[j]);
        }
    }
    // Lateral caps: the triangulator returns CCW triangles in
    // (forward, z), whose 3D normal is +X; the +X cap keeps that
    // order, the -X cap swaps it.
    let cap_tris = triangulate_polygon(&pts);
    for t in &cap_tris {
        push_flat_tri(
            &mut mesh,
            rings[2][t[0]],
            rings[2][t[1]],
            rings[2][t[2]],
        );
        push_flat_tri(
            &mut mesh,
            rings[0][t[0]],
            rings[0][t[2]],
            rings[0][t[1]],
        );
    }
    mesh
}


/// LOT 27 classic Staunton knight side profile v2 (forward, z) in
/// mm, White facing +Y, in perimeter order from the lower back of
/// the neck up the long arched, mane-scalloped back edge (scallop
/// alternation fwd -17/-13.5 from z 12 to z 48), over the contained
/// ear spike (tip (-1.5, 62), the highest point of the head; ear
/// base between (-5, 55) and (2, 54)), down the near-horizontal
/// forehead to the squared muzzle (near-vertical front from fwd
/// 20.5 at z 31 to fwd 20 at z 25, mouth notch (18, 28.5)), along
/// the full jaw underside through (6, 22) to the throat notch
/// (0, 21.5), then down the chest (8, 15) to the base. These are
/// the exact points of the v2 profile (2026-12-30) redrawn and
/// verified in SolidCraft from the owner's black Staunton
/// reference (head bbox forward +20.5, backward -17.5 from the
/// dia.-35 base, top z 62 local, zero real interferences). Their
/// vertex-average centroid is (1.34, 31.9), the bevel scaling
/// center. Head extent: forward +20.5 (muzzle face; nostril domes
/// reach 21.1), backward -17, top z 62.
const KNIGHT_PROFILE: &[(f32, f32)] = &[
    (-12.0, 3.0),
    (-17.0, 12.0),
    (-13.5, 18.0),
    (-17.0, 24.0),
    (-13.5, 30.0),
    (-16.0, 36.0),
    (-12.5, 42.0),
    (-13.0, 48.0),
    (-8.0, 53.0),
    (-5.0, 55.0),
    (-1.5, 62.0),
    (2.0, 54.0),
    (6.0, 52.0),
    (12.0, 50.0),
    (17.0, 44.0),
    (20.0, 38.0),
    (20.5, 31.0),
    (18.0, 28.5),
    (20.0, 25.0),
    (12.0, 22.5),
    (6.0, 22.0),
    (0.0, 21.5),
    (8.0, 15.0),
    (11.0, 8.0),
    (10.0, 3.0),
];


/// Small low-poly sphere for the knight's dark details (eyes,
/// nostrils): 10 segments x 4 rings = 60 triangles, radial normals.
/// `sphere_mesh` (288 triangles) would inflate the knight budget
/// for details that are only a few millimetres across.
fn detail_sphere_mesh(center: [f32; 3], radius: f32) -> Mesh {
    const RINGS: usize = 4;
    const SEGMENTS: u32 = 10;
    let mut profile: Vec<(f32, f32)> = Vec::with_capacity(RINGS + 1);
    for i in 0..=RINGS {
        let phi = std::f32::consts::PI * i as f32 / RINGS as f32;
        profile.push((radius * phi.sin(), -radius * phi.cos()));
    }
    let mut mesh = turned(&profile, SEGMENTS);
    for v in mesh.verts.iter_mut() {
        v[0] += center[0];
        v[1] += center[1];
        v[2] += center[2];
    }
    for (v, norm) in mesh.verts.iter().zip(mesh.normals.iter_mut()) {
        *norm = normalize(sub(*v, center));
    }
    mesh
}

/// Classic Staunton knight head (LOT 27, superseding the LOT 26
/// anatomical loft): the [`KNIGHT_PROFILE`] silhouette extruded to
/// 22 mm total thickness (half-thickness 11) with lateral faces
/// scaled 0.82 about the profile vertex centroid (1.34, 31.9),
/// faceted shading, plus subordinate dark details only. Counts:
/// beveled profile 6*25 - 4 = 146 triangles, eyes 2 spheres
/// (r1.9) x 60, nostrils 2 spheres (r1.5) x 60 — 386 triangles for
/// the head mesh (578 with the turned base, inside the 400-1200
/// whole-knight budget and far below the loft's 2856). Built in
/// White orientation (muzzle toward +Y); Black is the exact
/// per-index y-mirror of White: positions negated, triangle
/// winding swapped, normals recomputed (the mirror flips
/// handedness, so the swap keeps the same normal orientation;
/// faceted body vertices belong to a single triangle each, so
/// recompute preserves per-face normals).
pub fn knight_head_mesh(white: bool) -> Mesh {
    let mut mesh = beveled_profile_mesh(KNIGHT_PROFILE, 11.0, 0.82);

    // Eyes: dark spheres r1.9 inset into the lateral faces at
    // x = +/-10.2 (face planes at +/-11, scaled profile inside),
    // at forward 8, z 43 — high on the forehead sides, doming just
    // proud of the chamfered faces (lateral extent 12.1).
    for sx in [-10.2f32, 10.2] {
        let mut eye = detail_sphere_mesh([sx, 8.0, 43.0], 1.9);
        eye.vert_colors = vec![DARK_DETAIL_COLOR; eye.verts.len()];
        mesh.append(&eye);
    }

    // Nostrils: dark spheres r1.5 on the front-side corners of the
    // squared muzzle (forward extent 21.1; the profile muzzle face
    // itself is at fwd 20.5).
    for sx in [-6.0f32, 6.0] {
        let mut nose = detail_sphere_mesh([sx, 19.6, 28.0], 1.5);
        nose.vert_colors = vec![DARK_DETAIL_COLOR; nose.verts.len()];
        mesh.append(&nose);
    }

    if !white {
        // Exact mirror: negate y per index and swap winding so the
        // recomputed normals stay outward.
        for v in mesh.verts.iter_mut() {
            v[1] = -v[1];
        }
        for t in mesh.tris.iter_mut() {
            t.swap(1, 2);
        }
        mesh.recompute_normals();
    }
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

/// Narrower dia.-35 turned knight base (SolidCraft v2, LOT 27
/// follow-up): radius 17.5, same 192 triangles at 24 segments.
const KNIGHT_BASE_PROFILE: &[(f32, f32)] = &[
    (0.0, 0.0),
    (17.5, 0.0),
    (17.5, 3.5),
    (13.5, 6.5),
    (12.0, 9.0),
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

#[derive(Clone, Copy)]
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

/// LOT 19 mirrored camera for the planar reflection pass: the real
/// eye reflected across the z = [`BOARD_TOP`] plane (z' = 48 - z),
/// looking at the same target (which lies on the plane, so it is
/// invariant). Rendering the *original* pieces from this eye and
/// projecting a board-top fragment into it are the classic unfolding
/// pair: the reflected ray from the fragment to a piece is the
/// straight line from fragment to piece as seen by the mirrored
/// eye, so both project to the same texel of the reflection buffer.
/// The focal length follows the reflection buffer size with the
/// same worst-case fit constant as the main viewport.
fn mirrored_viewport(real: &Viewport, refl_size_px: u32, zoom: f32) -> Viewport {
    let pos = [real.pos[0], real.pos[1], 2.0 * BOARD_TOP - real.pos[2]];
    let fwd = normalize(sub(TARGET, pos));
    let right = normalize(cross(fwd, [0.0, 0.0, 1.0]));
    let up = cross(right, fwd);
    let size = refl_size_px as f32;
    Viewport {
        pos,
        right,
        up,
        fwd,
        f: (size / 2.0) * CAM_DIST / FIT_HALF_WORST * zoom,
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

/// Which 2D arrow a 3D arrow mirrors (LOT 20A): `Hint` is the solid
/// green hint/last-match-move arrow, `Thinking` the yellow thinking
/// arrow. The kind travels with the arrow because the caller may send
/// a thinking arrow with no hint present (coloring by position in the
/// slice would paint it green).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArrowKind {
    Hint,
    Thinking,
}

/// One analysis arrow (source square -> target square) with its kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Arrow {
    pub from: Square,
    pub to: Square,
    pub kind: ArrowKind,
}

/// World geometry of one arrow (LOT 20A fix): the shaft and head
/// translations are anchored at the SOURCE square center — the pre-fix
/// code emitted `dir * offset` from the board origin, displacing every
/// arrow (tip included) by `-from_center`. The tip lands exactly on
/// the target square center and the shaft starts 3 mm past the source
/// center; both float at z 24.5..28.5 over the square-top plane.
// `tip`/`tail` are read by the geometry test (production draws from
// shaft_center/head_base), same diagnostic situation as
// `project_square_center`.
#[allow(dead_code)]
struct ArrowGeom {
    /// Shaft box center (world, z = arrow mid height).
    shaft_center: [f32; 3],
    /// Shaft half-length along the arrow direction.
    shaft_half_len: f32,
    /// Head prism origin (world): prism local x in [0, 16] along dir.
    head_base: [f32; 3],
    /// Direction unit vector (x, y).
    dir: [f32; 2],
    /// Tip point (x, y) — exactly the target square center.
    tip: [f32; 2],
    /// Shaft start point (x, y) = source center + dir * 3.
    tail: [f32; 2],
}

fn arrow_geometry(from: Square, to: Square) -> Option<ArrowGeom> {
    if from == to {
        return None;
    }
    let (ax, ay) = square_center_mm(from);
    let (bx, by) = square_center_mm(to);
    let dx = bx - ax;
    let dy = by - ay;
    let len = (dx * dx + dy * dy).sqrt();
    if len < 24.0 {
        return None;
    }
    let (ux, uy) = (dx / len, dy / len);
    // Shaft: along-dir interval [3, len - 16]; head: [len - 16, len].
    let shaft_half_len = (len - 19.0) / 2.0;
    let shaft_c = (len - 13.0) / 2.0;
    Some(ArrowGeom {
        shaft_center: [ax + ux * shaft_c, ay + uy * shaft_c, 26.5],
        shaft_half_len,
        head_base: [ax + ux * (len - 16.0), ay + uy * (len - 16.0), 26.5],
        dir: [ux, uy],
        tip: [bx, by],
        tail: [ax + ux * 3.0, ay + uy * 3.0],
    })
}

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
    /// Analysis arrows (from, to, kind); at most the first 2 are drawn.
    pub arrows: &'a [Arrow],
    /// LOT 21: dynamic shadows on (default true at every existing
    /// call site). Off means no shadow sampling and no shadow-map
    /// generation on either backend.
    pub shadows: bool,
    /// LOT 21: planar reflections on (default true at every
    /// existing call site). Off means no reflection pass and a
    /// zero reflection blend on either backend.
    pub reflections: bool,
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

/// LOT 20B backend preference for a [`Renderer`], settable by the
/// caller since LOT 21 (`Renderer::set_backend_pref`, driven by the
/// persisted `Board3DRenderer` setting). `Auto` uses wgpu outside
/// tests and the software rasterizer in tests (pixel tests must be
/// deterministic on any CI machine, GPU or not); `Software` forces
/// the CPU path and never attempts wgpu; `Gpu` forces the wgpu
/// attempt. `Auto` and `Gpu` share the latch: after the first GPU
/// init/frame failure the Renderer permanently falls back to
/// software (see `Renderer::gpu_failed`). `SIMPLECHESS_3D_SOFTWARE=1`
/// wins over every preference (checked per frame in `gpu_wanted`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackendPref {
    Auto,
    Software,
    Gpu,
}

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
    /// LOT 19 cached shadow map and the board FEN it was built for;
    /// regenerated only when the FEN changes (orbiting reuses it).
    shadow_map: Option<ShadowMap>,
    shadow_key: Option<String>,
    /// Diagnostic counters (LOT 19): shadow-map generations (cache
    /// misses) and reflection passes rendered. Exposed through
    /// `shadow_map_generations` / `reflection_passes` so tests (and
    /// callers) can verify the cache behavior without timing.
    shadow_generations: u32,
    reflection_generations: u32,
    /// Reusable half-resolution reflection buffers (pieces only),
    /// resized on demand in `generate_reflection`.
    refl_zbuf: Vec<f32>,
    refl_img: Vec<u8>,
    refl_width: usize,
    /// LOT 20B wgpu state: lazily initialized on the first GPU
    /// render; `gpu_failed` latches permanently (per Renderer) after
    /// the first init/readback failure, with `gpu_reason` kept as
    /// the diagnostic. The software path below is untouched.
    gpu_pref: BackendPref,
    gpu: Option<gpu::GpuContext>,
    gpu_key: Option<String>,
    gpu_failed: bool,
    gpu_reason: String,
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
            shadow_map: None,
            shadow_key: None,
            shadow_generations: 0,
            reflection_generations: 0,
            refl_zbuf: Vec::new(),
            refl_img: Vec::new(),
            refl_width: 0,
            gpu_pref: BackendPref::Auto,
            gpu: None,
            gpu_key: None,
            gpu_failed: false,
            gpu_reason: String::new(),
        }
    }

    /// LOT 19 diagnostic: how many shadow maps this Renderer has
    /// generated (one per distinct board FEN rendered at `self`).
    /// A cache hit (same FEN, any camera) does not increment it.
    // In the binary build only the tests (and external tooling)
    // read the counters; same dead-code situation as
    // project_square_center.
    #[allow(dead_code)]
    pub fn shadow_map_generations(&self) -> u32 {
        self.shadow_generations
    }

    /// LOT 19 diagnostic: how many reflection passes this Renderer
    /// has rendered (one per `render_into` with reflections on —
    /// the pass is deliberately not cached across frames, since it
    /// depends on the camera).
    #[allow(dead_code)]
    pub fn reflection_passes(&self) -> u32 {
        self.reflection_generations
    }

    /// LOT 20B diagnostic: `"wgpu <backend> <adapter>"` once the GPU
    /// backend is live, else `"software"`. Used by the GUI log line,
    /// the bench print and the GPU smoke test's skip check.
    #[allow(dead_code)]
    pub fn backend_name(&self) -> String {
        match &self.gpu {
            Some(g) => format!("wgpu {}", g.info),
            None => "software".to_string(),
        }
    }

    /// LOT 20B diagnostic: whether the wgpu backend is live.
    #[allow(dead_code)]
    pub fn using_gpu(&self) -> bool {
        self.gpu.is_some()
    }

    /// LOT 21: publish the caller's backend preference (the View →
    /// 3D renderer submenu, persisted as `Board3DRenderer`). Takes
    /// effect on the next frame; a Renderer whose GPU attempt has
    /// already failed stays latched to software (see `gpu_failed`)
    /// until it is recreated — the documented LOT 20B latch.
    pub fn set_backend_pref(&mut self, pref: BackendPref) {
        self.gpu_pref = pref;
    }

    /// LOT 21: the current backend preference.
    #[allow(dead_code)] // read by tests; production only sets it
    pub fn backend_pref(&self) -> BackendPref {
        self.gpu_pref
    }

    /// LOT 20B diagnostic: why the wgpu backend is off (adapter
    /// missing, readback failure, ...), empty while usable.
    #[allow(dead_code)]
    pub fn gpu_diagnostic(&self) -> &str {
        &self.gpu_reason
    }

    /// Ensure the piece mesh cache holds `kind`/`white`; returns its
    /// cache index.
    fn ensure_piece(&mut self, kind: PieceKind, white: bool) -> usize {
        let idx = kind_index(kind) * 2 + usize::from(white);
        if self.pieces[idx].is_none() {
            self.pieces[idx] = Some(piece_mesh(kind, white));
        }
        idx
    }

    /// LOT 19 build the orthographic shadow map for `board`: fit the
    /// frustum to the bounding box of the base slab plus piece
    /// heights (x/y ±260 mm with margin, z -20..140 mm), then
    /// depth-rasterize base, tiles and pieces as casters. Arrows are
    /// not casters (they hover ~0.5 mm above the tiles).
    fn build_shadow_map(&mut self, board: &Board) -> ShadowMap {
        let (right, up, fwd) = light_basis();
        let mut half_extent = 1.0f32;
        for sx in [-260.0, 260.0] {
            for sy in [-260.0, 260.0] {
                for sz in [-20.0, 140.0] {
                    let ls = light_space([sx, sy, sz], right, up, fwd);
                    half_extent = half_extent.max(ls[0].abs()).max(ls[1].abs());
                }
            }
        }
        half_extent *= 1.02;
        let size = SHADOW_MAP_SIZE;
        let mut map = ShadowMap {
            depth: vec![f32::MAX; size * size],
            size,
            half_extent,
            right,
            up,
            fwd,
        };
        Self::rasterize_depth(
            &mut map.depth,
            size,
            &self.board_mesh,
            [1.0, 1.0, 1.0],
            0.0,
            [0.0, 0.0, 0.0],
            right,
            up,
            fwd,
            half_extent,
        );
        for rank in 0..8u8 {
            for file in 0..8u8 {
                let sq = Square::from_coords(file, rank);
                let (cx, cy) = square_center_mm(sq);
                Self::rasterize_depth(
                    &mut map.depth,
                    size,
                    &self.tile_mesh,
                    [1.0, 1.0, 1.0],
                    0.0,
                    [cx, cy, BASE_H + TILE_H / 2.0],
                    right,
                    up,
                    fwd,
                    half_extent,
                );
            }
        }
        let pieces: Vec<(Square, Color, PieceKind)> = board.pieces_iter().collect();
        for (sq, color, kind) in pieces {
            let white = color == Color::White;
            let idx = self.ensure_piece(kind, white);
            let mesh = self.pieces[idx].as_ref().expect("piece mesh cached");
            let (cx, cy) = square_center_mm(sq);
            Self::rasterize_depth(
                &mut map.depth,
                size,
                mesh,
                [1.0, 1.0, 1.0],
                0.0,
                [cx, cy, BOARD_TOP],
                right,
                up,
                fwd,
                half_extent,
            );
        }
        map
    }

    /// LOT 19 render the pieces alone from the mirrored camera into
    /// the reusable reflection buffers at half the main resolution
    /// (size/4 would be the documented fallback if the measured
    /// frame cost ever forced it; half res measured acceptable).
    /// Shading is Lambert-only with normals oriented toward the
    /// real eye, so reflected pieces keep their main-pass colors.
    fn generate_reflection(&mut self, board: &Board, real_vp: &Viewport, camera: Camera) {
        let main_w = real_vp.w as usize;
        let refl_w = (main_w / 2).max(1);
        if self.refl_width != refl_w || self.refl_zbuf.len() != refl_w * refl_w {
            self.refl_width = refl_w;
            self.refl_zbuf = vec![f32::MAX; refl_w * refl_w];
            self.refl_img = vec![0u8; refl_w * refl_w * 4];
        } else {
            for z in self.refl_zbuf.iter_mut() {
                *z = f32::MAX;
            }
            for px in self.refl_img.iter_mut() {
                *px = 0;
            }
        }
        let zoom = camera.normalized().zoom;
        let vp = mirrored_viewport(real_vp, refl_w as u32, zoom);
        let fx = RasterFx {
            shading_view_pos: Some(real_vp.pos),
            flat_lambert: true,
            ..RasterFx::none()
        };
        let pieces: Vec<(Square, Color, PieceKind)> = board.pieces_iter().collect();
        for (sq, color, kind) in pieces {
            let white = color == Color::White;
            let idx = self.ensure_piece(kind, white);
            let mesh = self.pieces[idx].as_ref().expect("piece mesh cached");
            let mat = if white { WHITE_PIECE_MAT } else { BLACK_PIECE_MAT };
            let (cx, cy) = square_center_mm(sq);
            Self::rasterize(
                &mut self.refl_zbuf,
                refl_w,
                mesh,
                &mat,
                [1.0, 1.0, 1.0],
                0.0,
                [cx, cy, BOARD_TOP],
                &vp,
                &fx,
                &mut self.refl_img,
            );
        }
        self.reflection_generations += 1;
    }

    /// Render into `out` (must hold `size_px^2 * 4` RGBA bytes). Reuses
    /// the z-buffer and cached meshes across calls of the same size.
    /// Since LOT 21 the effect switches come from `params` (the
    /// persisted View → Shadows / Reflections toggles): shadows off
    /// skips shadow sampling and shadow-map generation, reflections
    /// off skips the reflection pass and its blend, on both the
    /// software and wgpu paths. `render_inner` remains the internal
    /// entry point tests use to isolate effects.
    pub fn render_into(&mut self, params: &SceneParams<'_>, out: &mut [u8]) {
        // LOT 20B: wgpu first (unless tests/software-forced, see
        // `gpu_wanted`); any GPU failure falls through to the
        // software rasterizer below, which fully rewrites `out`, so
        // a failed GPU frame can never leak partial pixels.
        if self.gpu_wanted() && gpu::try_render(self, params, out) {
            return;
        }
        self.render_inner(
            params,
            out,
            RenderEffects {
                shadows: params.shadows,
                reflections: params.reflections,
            },
        );
    }

    /// LOT 20B backend decision (evaluated per frame; the env var is
    /// read here so a Renderer created before it was set still
    /// honors it at first use): `SIMPLECHESS_3D_SOFTWARE=1` always
    /// wins; under `cfg(test)` only an explicit `Gpu` preference
    /// attempts wgpu (the pixel suite stays on the CPU path and
    /// never depends on a local adapter); `Auto` attempts wgpu in
    /// production builds.
    fn gpu_wanted(&self) -> bool {
        if self.gpu_failed || self.gpu_pref == BackendPref::Software {
            return false;
        }
        if std::env::var("SIMPLECHESS_3D_SOFTWARE").ok().as_deref() == Some("1") {
            return false;
        }
        match self.gpu_pref {
            BackendPref::Gpu => true,
            BackendPref::Auto => !cfg!(test),
            BackendPref::Software => false,
        }
    }

    fn render_inner(
        &mut self,
        params: &SceneParams<'_>,
        out: &mut [u8],
        effects: RenderEffects,
    ) {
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
        // Keep the stride in sync with the requested size (the UI
        // keys Renderers by size, but a plain `render_into` at a new
        // size must not stride by the construction size).
        self.width = w;

        // LOT 19 shadow map: regenerate only when the displayed
        // position (FEN) changes; camera moves reuse the cache.
        if effects.shadows {
            let fen = params.board.to_fen();
            if self.shadow_key.as_ref() != Some(&fen) || self.shadow_map.is_none() {
                self.shadow_map = Some(self.build_shadow_map(params.board));
                self.shadow_key = Some(fen);
                self.shadow_generations += 1;
            }
        }
        // LOT 19 reflection pass: pieces from the mirrored camera,
        // regenerated every frame (it depends on the camera).
        let refl_vp = if effects.reflections {
            self.generate_reflection(params.board, &vp, params.camera);
            mirrored_viewport(&vp, (w / 2).max(1) as u32, params.camera.normalized().zoom)
        } else {
            vp
        };
        // Take the shadow map out so draw calls can borrow it (with
        // the mesh cache and the z-buffer) by disjoint fields; it is
        // put back before returning.
        let shadow_owned: Option<ShadowMap> = if effects.shadows {
            self.shadow_map.take()
        } else {
            None
        };
        let refl_tex = ReflectionTex {
            img: &self.refl_img,
            size: self.refl_width,
        };
        let board_fx = RasterFx {
            shadow: shadow_owned.as_ref(),
            reflection: if effects.reflections {
                Some((&refl_tex, &refl_vp))
            } else {
                None
            },
            ..RasterFx::none()
        };
        let piece_fx = RasterFx {
            shadow: shadow_owned.as_ref(),
            ..RasterFx::none()
        };

        // Board base slab.
        Self::rasterize(
            &mut self.zbuf,
            self.width,
            &self.board_mesh,
            &Material {
                color: BASE_WOOD,
                metallic: 0.0,
                roughness: 0.5,
                rim: 0.0,
                spec_scale: SPEC_SCALE,
                env: 0.0,
            },
            [1.0, 1.0, 1.0],
            0.0,
            [0.0, 0.0, 0.0],
            &vp,
            &board_fx,
            out,
        );

        // 64 square tiles with their overlay tints.
        for rank in 0..8u8 {
            for file in 0..8u8 {
                let sq = Square::from_coords(file, rank);
                let (cx, cy) = square_center_mm(sq);
                let color = tile_base_color(sq);
                let tile_fx = RasterFx {
                    shadow: board_fx.shadow,
                    reflection: board_fx.reflection,
                    overlay: tile_overlay(sq, params),
                    ..RasterFx::none()
                };
                Self::rasterize(
                    &mut self.zbuf,
                    self.width,
                    &self.tile_mesh,
                    &Material {
                        color,
                        metallic: 0.0,
                        roughness: 0.5,
                        rim: 0.0,
                        spec_scale: SPEC_SCALE,
                        env: 0.0,
                    },
                    [1.0, 1.0, 1.0],
                    0.0,
                    [cx, cy, BASE_H + TILE_H / 2.0],
                    &vp,
                    &tile_fx,
                    out,
                );
            }
        }

        // Pieces (receivers of shadows, never of reflections: the
        // reflection mask is the board/base draw calls only).
        for (sq, color, kind) in params.board.pieces_iter() {
            let white = color == Color::White;
            let idx = self.ensure_piece(kind, white);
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
                &piece_fx,
                out,
            );
        }

        // Analysis arrows (at most 2) — LOT 20A overlay pass: flat
        // 2D colors (green hint / yellow thinking), no shadow, no
        // reflection, no scene depth test, so the arrow paints over
        // the pieces standing on its end squares; geometry stays
        // anchored at the square centers (see `arrow_geometry`).
        // Drawn in reverse slice order (thinking first, hint last) so
        // the green hint arrow wins where both coincide, as in 2D.
        let arrow_fx = RasterFx {
            unshaded: true,
            ignore_depth: true,
            ..RasterFx::none()
        };
        let n_arrows = params.arrows.len().min(2);
        for idx in (0..n_arrows).rev() {
            let arrow = params.arrows[idx];
            let Some(geom) = arrow_geometry(arrow.from, arrow.to) else {
                continue;
            };
            let mat = match arrow.kind {
                ArrowKind::Hint => &ARROW_GREEN_MAT,
                ArrowKind::Thinking => &ARROW_YELLOW_MAT,
            };
            let rot = geom.dir[1].atan2(geom.dir[0]);
            // Shaft: x' in [3, len - 16], 10 wide, 4 tall, z 24.5..28.5.
            if geom.shaft_half_len > 0.5 {
                Self::rasterize(
                    &mut self.zbuf,
                    self.width,
                    &self.arrow_shaft,
                    mat,
                    [geom.shaft_half_len, 5.0, 2.0],
                    rot,
                    geom.shaft_center,
                    &vp,
                    &arrow_fx,
                    out,
                );
            }
            // Head: triangular prism x' in [len - 16, len], 22 wide, so
            // the tip lands exactly on the target square center.
            Self::rasterize(
                &mut self.zbuf,
                self.width,
                &self.arrow_head,
                mat,
                [16.0, 11.0, 2.0],
                rot,
                geom.head_base,
                &vp,
                &arrow_fx,
                out,
            );
        }

        if effects.shadows {
            self.shadow_map = shadow_owned;
        }
    }

    /// Depth-only rasterization into the shadow map: same transform
    /// and full barycentric test as `rasterize`, but orthographic in
    /// light space and linear depth interpolation (exact under an
    /// orthographic projection). No shading, no normals.
    fn rasterize_depth(
        depth: &mut [f32],
        size: usize,
        mesh: &Mesh,
        scale: [f32; 3],
        rot: f32,
        t: [f32; 3],
        right: [f32; 3],
        up: [f32; 3],
        fwd: [f32; 3],
        half_extent: f32,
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
        let proj = |p: [f32; 3]| -> (f32, f32, f32) {
            let ls = light_space(p, right, up, fwd);
            let s = size as f32;
            (
                (ls[0] / half_extent * 0.5 + 0.5) * s,
                (ls[1] / half_extent * 0.5 + 0.5) * s,
                ls[2],
            )
        };
        for [i0, i1, i2] in &mesh.tris {
            let mut sc = [(0.0f32, 0.0f32, 0.0f32); 3];
            for (k, &idx) in [*i0, *i1, *i2].iter().enumerate() {
                sc[k] = proj(xform(mesh.verts[idx as usize]));
            }
            let area = edge(sc[0].0, sc[0].1, sc[1].0, sc[1].1, sc[2].0, sc[2].1);
            if area.abs() < 1e-8 {
                continue;
            }
            let min_x = (sc.iter().map(|s| s.0).fold(f32::MAX, f32::min).floor() as i64).max(0);
            let max_x = (sc.iter().map(|s| s.0).fold(f32::MIN, f32::max).ceil() as i64)
                .min(size as i64 - 1);
            let min_y = (sc.iter().map(|s| s.1).fold(f32::MAX, f32::min).floor() as i64).max(0);
            let max_y = (sc.iter().map(|s| s.1).fold(f32::MIN, f32::max).ceil() as i64)
                .min(size as i64 - 1);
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
                    if w0 < -EPS || w0 > 1.0 + EPS || w1 < -EPS || w1 > 1.0 + EPS
                        || w2 < -EPS || w2 > 1.0 + EPS
                    {
                        continue;
                    }
                    let d = w0 * sc[0].2 + w1 * sc[1].2 + w2 * sc[2].2;
                    let zi = (py as usize) * size + px as usize;
                    if d < depth[zi] {
                        depth[zi] = d;
                    }
                }
            }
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
        fx: &RasterFx<'_>,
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
        // LOT 26: per-vertex albedo overrides (knight dark details).
        // When absent this is false and every use below collapses to
        // the constant material color — shading is byte-identical to
        // the pre-LOT-26 path for all other meshes.
        let has_vc = mesh.has_vert_colors();
        let shininess = (2.0 / (mat.roughness * mat.roughness) - 2.0).clamp(4.0, 128.0);

        let w = width;
        let h = width; // square images
        for [i0, i1, i2] in &mesh.tris {
            // World-space vertices/normals and camera-space coordinates.
            let mut wv = [[0.0f32; 3]; 3];
            let mut wn = [[0.0f32; 3]; 3];
            // LOT 26 vertex albedos (material color where no override).
            let mut wc = [mat.color; 3];
            let mut sc = [(0.0f32, 0.0f32, 0.0f32); 3]; // (sx, sy, zc)
            let mut behind = false;
            for (k, &idx) in [*i0, *i1, *i2].iter().enumerate() {
                let p = xform(mesh.verts[idx as usize]);
                wv[k] = p;
                wn[k] = xdir(mesh.normals[idx as usize]);
                if has_vc {
                    wc[k] = mesh.color_or(idx as usize, mat.color);
                }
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
                    if !fx.ignore_depth {
                        if zc >= zbuf[zi] {
                            continue;
                        }
                        zbuf[zi] = zc;
                    }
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
                    let n_geom = n;
                    // The shading eye is the projection eye in the
                    // main pass; the reflection pass overrides it
                    // with the real camera (see generate_reflection).
                    let shading_eye = fx.shading_view_pos.unwrap_or(vp.pos);
                    let view = normalize(sub(shading_eye, p));
                    if dot(n, view) < 0.0 {
                        n = [-n[0], -n[1], -n[2]]; // two-sided shading
                    }
                    let diff = dot(n, light).max(0.0);
                    // LOT 19 shadow factor: multiplies diffuse and
                    // specular; the ambient term below is what stays
                    // visible in shadow (≈0.34 of a lit top face).
                    let shadow = fx
                        .shadow
                        .map(|sm| sm.sample(p, n))
                        .unwrap_or(1.0);
                    // LOT 26 albedo: interpolated per-vertex override
                    // when the mesh carries one, else the material.
                    let alb = if has_vc {
                        [
                            w0 * wc[0][0] + w1 * wc[1][0] + w2 * wc[2][0],
                            w0 * wc[0][1] + w1 * wc[1][1] + w2 * wc[2][1],
                            w0 * wc[0][2] + w1 * wc[1][2] + w2 * wc[2][2],
                        ]
                    } else {
                        mat.color
                    };
                    let mut col = [
                        alb[0] * (AMBIENT + DIFFUSE * diff * shadow),
                        alb[1] * (AMBIENT + DIFFUSE * diff * shadow),
                        alb[2] * (AMBIENT + DIFFUSE * diff * shadow),
                    ];
                    if !fx.flat_lambert {
                        let half_v = normalize(add(light, view));
                        let sp = mat.spec_scale
                            * dot(n, half_v).max(0.0f32).powf(shininess);
                        // With overrides the F0 tint follows the
                        // interpolated albedo (dark eyes stay dark in
                        // specular too); without, it is the constant.
                        let f0c = if has_vc {
                            [
                                0.04 * (1.0 - mat.metallic) + alb[0] * mat.metallic,
                                0.04 * (1.0 - mat.metallic) + alb[1] * mat.metallic,
                                0.04 * (1.0 - mat.metallic) + alb[2] * mat.metallic,
                            ]
                        } else {
                            f0
                        };
                        col[0] += f0c[0] * sp * shadow;
                        col[1] += f0c[1] * sp * shadow;
                        col[2] += f0c[2] * sp * shadow;
                        // LOT 22 glass Fresnel rim: neutral white,
                        // strongest at the silhouettes (NdotV -> 0),
                        // multiplied by the shadow factor like the
                        // specular term. Zero on tiles/base/arrows.
                        // (n was flipped toward the viewer above, so
                        // NdotV is already in [0, 1].)
                        let rim = mat.rim
                            * (1.0 - dot(n, view).max(0.0f32)).powi(3)
                            * shadow;
                        col[0] += rim;
                        col[1] += rim;
                        col[2] += rim;
                        // LOT 27 analytic env reflection: the view
                        // reflected about the normal samples the
                        // sky/ground gradient + warm strip
                        // (`env_reflection`), weighted by the
                        // Schlick Fresnel (F0 = f0c, the same tint
                        // as the specular term), the per-material
                        // env factor (0 on tiles/base/arrows) and
                        // the shadow factor like spec/rim. Skipped
                        // in the flat_lambert reflection pass, so
                        // reflected pieces keep their Lambert-only
                        // look and tiles never double-reflect.
                        if mat.env > 0.0 {
                            let ndv = dot(n, view).max(0.0f32);
                            let r = normalize([
                                2.0 * ndv * n[0] - view[0],
                                2.0 * ndv * n[1] - view[1],
                                2.0 * ndv * n[2] - view[2],
                            ]);
                            let env_col = env_reflection(r);
                            let fres5 = (1.0 - ndv).powi(5);
                            for c in 0..3 {
                                let fres = f0c[c] + (1.0 - f0c[c]) * fres5;
                                col[c] += env_col[c] * fres * mat.env * shadow;
                            }
                        }
                    }
                    // LOT 20A arrow overlay: flat material color (the
                    // arrow draw call passes no shadow/reflection, so
                    // nothing shades or darkens it).
                    if fx.unshaded {
                        col = mat.color;
                    }
                    // LOT 19 planar reflection: horizontal top faces
                    // only (geometric up normal; the caller decides
                    // per draw call whether reflections apply at
                    // all, so pieces never receive this blend).
                    if let Some((refl_tex, refl_vp)) = fx.reflection {
                        if n_geom[2] > 0.9 {
                            if let Some((px, py)) = project(refl_vp, p) {
                                if let Some((refl_rgb, coverage)) = refl_tex.sample(px, py) {
                                    let cos_theta = dot(n, view).max(0.0);
                                    let fres = REFLECTION_F0
                                        + (1.0 - REFLECTION_F0)
                                            * (1.0 - cos_theta).powi(5);
                                    let weight = fres.min(REFLECTION_MAX)
                                        * (1.0 - REFLECTION_ROUGHNESS_K * mat.roughness)
                                        * coverage;
                                    col = blend(col, refl_rgb, weight);
                                }
                            }
                        }
                    }
                    // Square overlay tints go over shading and
                    // reflections so they stay legible (LOT 19).
                    if let Some((tint, alpha)) = fx.overlay {
                        col = blend(col, tint, alpha);
                    }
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

/// Tile base color, following the 2D UI conventions
/// (`slint_ui::square_bg`): a1 (file0 + rank0 even) is a dark square.
fn tile_base_color(sq: Square) -> [f32; 3] {
    let dark = (sq.file() + sq.rank()) % 2 == 0;
    if dark { DARK_SQ } else { LIGHT_SQ }
}

/// Tile overlay tint as a single (color, alpha) equivalent of the
/// successive 2D blends (last move, selection, check, destination
/// colors, in that order). LOT 19: the rasterizer blends this over
/// the shaded/reflected tile color instead of baking it into the
/// albedo, so a destination tint on a shadowed square keeps its
/// full-strength hue. The accumulation is the exact composite of
/// the sequential `blend` calls: result = (1-A)*under + A*T.
fn tile_overlay(sq: Square, params: &SceneParams<'_>) -> Option<([f32; 3], f32)> {
    let mut tint = [0.0f32; 3];
    let mut alpha = 0.0f32;
    let mut layer = |over: [f32; 3], a: f32| {
        if a <= 0.0 {
            return;
        }
        let new_alpha = 1.0 - (1.0 - alpha) * (1.0 - a);
        if new_alpha > 0.0 {
            for c in 0..3 {
                tint[c] = (tint[c] * alpha * (1.0 - a) + over[c] * a) / new_alpha;
            }
        }
        alpha = new_alpha;
    };
    if let Some((from, to)) = params.last_move {
        if sq == from || sq == to {
            layer(rgb(255, 220, 80), 80.0 / 255.0);
        }
    }
    if params.selected == Some(sq) {
        layer([1.0, 1.0, 1.0], 0.22);
    }
    if params.check_square == Some(sq) {
        layer(rgb(230, 40, 40), 0.55);
    }
    for &(tsq, code) in params.dest_tints {
        if tsq != sq {
            continue;
        }
        match code {
            0 => layer(rgb(40, 170, 80), 80.0 / 255.0),   // safe
            1 => layer(rgb(250, 200, 20), 165.0 / 255.0), // capturable
            2 => layer(rgb(230, 40, 40), 1.0),             // illegal
            _ => {}                                        // unknown: ignore
        }
    }
    if alpha > 0.0 {
        Some((tint, alpha))
    } else {
        None
    }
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
            shadows: true,
            reflections: true,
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
        // LOT 19 split the old tile_color into tile_base_color plus
        // tile_overlay (tints now blend over the shading); the base
        // convention itself is unchanged, and a bare board has no
        // overlay on a1/b1.
        let board = Board::startpos();
        let p = default_params(&board);
        let c = tile_base_color(sq("a1"));
        assert_eq!(c, DARK_SQ, "a1 must be the dark square color");
        let c = tile_base_color(sq("b1"));
        assert_eq!(c, LIGHT_SQ, "b1 must be the light square color");
        assert_eq!(tile_overlay(sq("a1"), &p), None);
        assert_eq!(tile_overlay(sq("b1"), &p), None);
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
        // White knight head faces +Y (toward Black), Black faces -Y.
        // LOT 27 v2 assertion change: the squared muzzle front
        // sits at forward 20.5 mm (nostril domes reach 21.1) and
        // the silhouette ear spike tops out at z 62 (the LOT 26
        // loft had its muzzle in (18, 20.5] and cone ear tips at
        // z ~= 51.1).
        let fwd_max = head_w
            .verts
            .iter()
            .map(|v| v[1])
            .fold(f32::MIN, f32::max);
        assert!(
            fwd_max >= 20.5 && fwd_max <= 22.0,
            "muzzle front should be in [20.5, 22], got {fwd_max}"
        );
        assert!(head_b.verts.iter().any(|v| v[1] < -15.0));
        let z_max = head_w
            .verts
            .iter()
            .map(|v| v[2])
            .fold(f32::MIN, f32::max);
        assert!(
            z_max > 61.9 && z_max <= 62.1,
            "ear spike should top out at z 62, got {z_max}"
        );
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
    fn earclip_triangulates_concave_polygons_with_correct_area() {
        // LOT 27: the ear-clipping triangulator must be exact on
        // concave profiles (a centroid fan is not: its centre can
        // fall outside the kernel). Documented tolerance: summed
        // triangle area equals the shoelace polygon area within a
        // relative 1e-3 (0.1%) — in practice the agreement is at
        // f32 rounding level for these small polygons.
        let tri_area_sum = |poly: &[(f32, f32)], tris: &[[usize; 3]]| -> f32 {
            tris.iter()
                .map(|&[a, b, c]| {
                    let (p, q, r) = (poly[a], poly[b], poly[c]);
                    0.5 * ((q.0 - p.0) * (r.1 - p.1) - (q.1 - p.1) * (r.0 - p.0)).abs()
                })
                .sum()
        };
        // Concave L-shape: 6x6 square minus a 4x4 notch = area 20.
        let l_shape: &[(f32, f32)] = &[
            (0.0, 0.0),
            (6.0, 0.0),
            (6.0, 2.0),
            (2.0, 2.0),
            (2.0, 6.0),
            (0.0, 6.0),
        ];
        assert!((polygon_signed_area(l_shape).abs() - 20.0).abs() < 1e-4);
        let tris = triangulate_polygon(l_shape);
        assert_eq!(tris.len(), l_shape.len() - 2);
        let sum = tri_area_sum(l_shape, &tris);
        assert!(
            (sum - 20.0).abs() <= 1e-3 * 20.0,
            "L-shape earclip area {sum} != 20 within 0.1%"
        );
        // The knight profile itself (concave: mane notches, ear
        // spike bases, recessed throat).
        let area = polygon_signed_area(KNIGHT_PROFILE).abs();
        let tris = triangulate_polygon(KNIGHT_PROFILE);
        assert_eq!(tris.len(), KNIGHT_PROFILE.len() - 2);
        let sum = tri_area_sum(KNIGHT_PROFILE, &tris);
        assert!(
            (sum - area).abs() <= 1e-3 * area,
            "knight profile earclip area {sum} != polygon area {area} within 0.1%"
        );
        // Reversed (counter-clockwise) input gives the same area.
        let mut rev: Vec<(f32, f32)> = KNIGHT_PROFILE.to_vec();
        rev.reverse();
        let tris = triangulate_polygon(&rev);
        let sum = tri_area_sum(&rev, &tris);
        assert!(
            (sum - area).abs() <= 1e-3 * area,
            "reversed knight profile earclip area {sum} != {area} within 0.1%"
        );
        // Degenerate inputs yield no triangles (documented).
        assert!(triangulate_polygon(&[]).is_empty());
        assert!(triangulate_polygon(&[(0.0, 0.0), (1.0, 0.0)]).is_empty());
    }

    #[test]
    fn beveled_profile_mesh_counts_rings_and_degenerate_inputs() {
        // LOT 27 builder: documented counts for an n-point profile
        // are tris = 6n - 4 (two bevel bands of 2n plus two
        // ear-clipped caps of n - 2) and verts = 3 * tris (faceted
        // emission: one duplicated vertex triple per triangle).
        let m = beveled_profile_mesh(KNIGHT_PROFILE, 11.0, 0.82);
        let n = KNIGHT_PROFILE.len();
        assert_eq!(m.tris.len(), 6 * n - 4);
        assert_eq!(m.verts.len(), 3 * m.tris.len());
        assert!(
            m.verts
                .iter()
                .chain(m.normals.iter())
                .all(|v| v.iter().all(|x| x.is_finite()))
        );
        for [a, b, c] in &m.tris {
            assert!((*a as usize) < m.verts.len());
            assert!((*b as usize) < m.verts.len());
            assert!((*c as usize) < m.verts.len());
            assert!(a != b && b != c && a != c);
        }
        // Ring planes at x = -11, 0, +11 only.
        for v in &m.verts {
            assert!(
                v[0].abs() < 1e-6 || (v[0].abs() - 11.0).abs() < 1e-6,
                "ring vertex off the three lateral planes: {v:?}"
            );
        }
        // Degenerate inputs yield an empty mesh (documented).
        assert!(beveled_profile_mesh(&[(0.0, 0.0), (1.0, 0.0)], 11.0, 0.8)
            .tris
            .is_empty());
        assert!(beveled_profile_mesh(KNIGHT_PROFILE, 0.0, 0.8).tris.is_empty());
    }

    #[test]
    fn knight_head_classic_profile_bbox_mirror_and_dark_details() {
        // LOT 27 classic Staunton knight: silhouette, budget,
        // footprint, exact mirror, dark eyes/nostrils. Whole piece
        // incl. turned base.
        let head_w = knight_head_mesh(true);
        let head_b = knight_head_mesh(false);
        let piece_w = piece_mesh(PieceKind::Knight, true);
        let piece_b = piece_mesh(PieceKind::Knight, false);

        // Triangle budget 400-1200 per knight (documented design
        // count: base 192 + head 386 = 578; head = beveled profile
        // 146 + eyes 2x60 + nostrils 2x60).
        for (name, m) in [
            ("head_w", &head_w),
            ("head_b", &head_b),
            ("piece_w", &piece_w),
            ("piece_b", &piece_b),
        ] {
            let lo = if name.starts_with("head") { 300 } else { 400 };
            assert!(
                m.tris.len() >= lo && m.tris.len() <= 1200,
                "{name}: {} triangles outside the LOT 27 budget",
                m.tris.len()
            );
            assert!(
                m.verts
                    .iter()
                    .chain(m.normals.iter())
                    .all(|v| v.iter().all(|x| x.is_finite())),
                "{name}: non-finite vertex/normal"
            );
        }
        assert_eq!(head_w.tris.len(), 386);
        assert_eq!(piece_w.tris.len(), head_w.tris.len() + 192);
        assert_eq!(piece_w.tris.len(), 578);

        // Silhouette: the highest head vertex is the ear spike in
        // the profile (forward -1.5, z 62, on the center ring
        // x = 0), unique at that height, and the squared muzzle
        // front carries vertices at forward >= 20 between z 25
        // and 38 (the center-ring muzzle face points (fwd 20.5,
        // z 31) and (fwd 20, z 25) plus the nostril domes reaching
        // forward 21.1).
        let z_max = head_w
            .verts
            .iter()
            .map(|v| v[2])
            .fold(f32::MIN, f32::max);
        assert!(
            z_max > 61.9 && z_max <= 62.1,
            "ear spike height {z_max} outside [61.9, 62.1]"
        );
        assert!(
            head_w
                .verts
                .iter()
                .any(|v| v[0] == 0.0 && (v[1] + 1.5).abs() < 1e-4 && v[2] == z_max),
            "highest vertex is not the silhouette ear spike"
        );
        let top_fwd: Vec<[f32; 3]> = head_w
            .verts
            .iter()
            .filter(|v| (v[2] - z_max).abs() < 1e-6)
            .map(|v| [v[1], v[2], v[0]])
            .collect();
        assert!(
            top_fwd.iter().all(|v| (v[0] + 1.5).abs() < 1e-4),
            "ear tip is not the unique highest profile point"
        );
        // Distinct positions (faceted emission duplicates verts).
        let mut frontal_keys: Vec<(i32, i32)> = Vec::new();
        for v in &head_w.verts {
            if v[1] >= 20.0 && (25.0..=38.0).contains(&v[2]) {
                frontal_keys.push(((v[1] * 10.0) as i32, (v[2] * 10.0) as i32));
            }
        }
        frontal_keys.sort();
        frontal_keys.dedup();
        assert!(
            frontal_keys.len() >= 2,
            "squared muzzle front missing: {} distinct frontal positions",
            frontal_keys.len()
        );
        assert!(
            head_w
                .verts
                .iter()
                .any(|v| v[0].abs() < 1e-6 && (v[1] - 20.5).abs() < 1e-4 && (v[2] - 31.0).abs() < 1e-4),
            "muzzle face point at (fwd 20.5, z 31) missing"
        );

        // Footprint/height vs the 50 mm square, per color with the
        // forward axis applied: head (dark details included)
        // forward in [20.5, 22] (muzzle face 20.5 + nostril domes
        // 21.1), backward >= -18 (profile mane back -17), top z 62;
        // whole piece |x| = 17.5 (dia.-35 base), forward in
        // [20.5, 22] (the head dominates the base forward 17.5),
        // backward -17.5 (dia.-35 base radius; the >= -20.5 bound
        // is the documented limit, the measured value -17.5 is
        // asserted tighter below), top z 62. No startpos neighbour
        // overlap: the closest opposing piece centre is 50 mm away
        // and the head reaches at most 21.1 mm forward.
        for (head, piece, fwd) in [
            (&head_w, &piece_w, 1.0f32),
            (&head_b, &piece_b, -1.0),
        ] {
            let bounds = |m: &Mesh| {
                let (mut f_max, mut b_min, mut z_top) =
                    (f32::MIN, f32::MAX, f32::MIN);
                for v in &m.verts {
                    f_max = f_max.max(v[1] * fwd);
                    b_min = b_min.min(v[1] * fwd);
                    z_top = z_top.max(v[2]);
                }
                (f_max, b_min, z_top)
            };
            let (hf, hb, hz) = bounds(head);
            assert!(hf <= 22.0, "head forward {hf} > 22");
            assert!(hf >= 20.5, "head muzzle missing: forward {hf}");
            assert!(hb >= -18.0, "head backward {hb} < -18");
            assert!(hb <= -16.9, "head mane back missing: backward {hb}");
            assert!(hz <= 62.1 && hz > 61.9, "head height {hz} outside [61.9, 62.1]");
            let (mut x_max, pf, pb, pz) = {
                let (f, b, z) = bounds(piece);
                (piece.verts.iter().map(|v| v[0].abs()).fold(0.0f32, f32::max), f, b, z)
            };
            assert!(x_max <= 20.0, "piece |x| {x_max} > 20");
            assert!(
                (x_max - 17.5).abs() < 1e-3,
                "piece |x| {x_max} should be the dia.-35 base radius 17.5"
            );
            assert!(pf <= 22.0 && pf >= 20.5, "piece forward {pf} outside [20.5, 22]");
            assert!(pb >= -20.5, "piece backward {pb} < -20.5");
            assert!(
                pb >= -17.6 && pb <= -17.0,
                "piece backward {pb} should be the dia.-35 base -17.5"
            );
            assert!(pz <= 62.1 && pz > 61.9, "piece height {pz} outside [61.9, 62.1]");
            // No overlap at startpos: forward 21.1 < 50 mm square
            // step is already covered by pf <= 22 above.
            assert!(hf < 25.0, "head must stay within its own square half");
            let _ = &mut x_max;
        }
        // Head lateral extent: the beveled profile itself stays
        // within +/-11 (its ring planes); only the dark eye domes
        // protrude past the lateral faces (to 12.1), still well
        // inside the dia.-35 base footprint (radius 17.5).
        let is_dark = |c: &[f32; 3]| c.iter().all(|x| x.is_finite());
        let mut profile_x_max = 0.0f32;
        let mut head_x_max = 0.0f32;
        for (v, c) in head_w.verts.iter().zip(head_w.vert_colors.iter()) {
            head_x_max = head_x_max.max(v[0].abs());
            if !is_dark(c) {
                profile_x_max = profile_x_max.max(v[0].abs());
            }
        }
        assert!(
            (profile_x_max - 11.0).abs() < 1e-6,
            "profile half-thickness {profile_x_max} != 11"
        );
        assert!(
            head_x_max > 11.0 && head_x_max <= 12.2,
            "eye domes should protrude slightly past the faces, got {head_x_max}"
        );

        // Exact mirror: black head = white head with y negated per
        // index (f32 negation is exact; tolerance 0 documented by
        // equality), triangle winding swapped, colors identical.
        assert_eq!(head_b.verts.len(), head_w.verts.len());
        assert_eq!(head_b.tris.len(), head_w.tris.len());
        assert_eq!(head_b.vert_colors.len(), head_w.vert_colors.len());
        for (vb, vw) in head_b.verts.iter().zip(head_w.verts.iter()) {
            assert_eq!(*vb, [vw[0], -vw[1], vw[2]]);
        }
        for (tb, tw) in head_b.tris.iter().zip(head_w.tris.iter()) {
            assert_eq!(*tb, [tw[0], tw[2], tw[1]]);
        }
        for (cb, cw) in head_b.vert_colors.iter().zip(head_w.vert_colors.iter()) {
            // NaN sentinel entries compare unequal with ==; treat
            // "both are the sentinel" as equality.
            let both_none = cb.iter().all(|x| x.is_nan()) && cw.iter().all(|x| x.is_nan());
            assert!(both_none || cb == cw, "mirrored color mismatch");
        }

        // Dark details: eye-albedo vertices on both lateral faces
        // (eyes at forward 8, z 43, r1.9) and on the muzzle front
        // (nostrils at forward 19.6, z 28, r1.5; forward > 18 as
        // White) — both details present on both sides.
        let dark = |v: &[f32; 3], c: &[f32; 3]| {
            c.iter().all(|x| x.is_finite())
                && (0..3).all(|k| (c[k] - DARK_DETAIL_COLOR[k]).abs() < 0.02)
                && (v[2] > 0.0)
        };
        let mut eye_l = false;
        let mut eye_r = false;
        let mut nose_l = false;
        let mut nose_r = false;
        for (v, c) in head_w.verts.iter().zip(head_w.vert_colors.iter()) {
            if !dark(v, c) {
                continue;
            }
            if v[0].abs() > 8.0 && v[2] > 32.0 {
                if v[0] < 0.0 {
                    eye_l = true;
                } else {
                    eye_r = true;
                }
            }
            if v[1] > 18.0 {
                if v[0] < -1.0 {
                    nose_l = true;
                } else if v[0] > 1.0 {
                    nose_r = true;
                }
            }
        }
        assert!(eye_l && eye_r, "dark eye vertices missing on a side");
        assert!(nose_l && nose_r, "dark nostril vertices missing on a side");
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
                shadows: true,
                reflections: true,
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
                shadows: true,
                reflections: true,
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

    // ---- LOT 19 helpers: render with explicit effects and sample
    // world points on the square-top plane from the image.

    fn params_for<'a>(
        board: &'a Board,
        camera: Camera,
        size_px: u32,
    ) -> SceneParams<'a> {
        SceneParams {
            board,
            size_px,
            camera,
            selected: None,
            last_move: None,
            dest_tints: &[],
            check_square: None,
            arrows: &[],
            shadows: true,
            reflections: true,
        }
    }

    fn render_with_effects(
        board: &Board,
        camera: Camera,
        size_px: u32,
        effects: RenderEffects,
    ) -> Vec<u8> {
        let params = params_for(board, camera, size_px);
        let mut renderer = Renderer::new(size_px);
        let mut out = vec![0u8; (size_px as usize) * (size_px as usize) * 4];
        renderer.render_inner(&params, &mut out, effects);
        out
    }

    /// Mean (red, luminance) over the pixels projecting from world
    /// `points` (all on z = BOARD_TOP in these tests); returns the
    /// means and the number of opaque samples used.
    fn mean_at_points(
        img: &[u8],
        camera: Camera,
        size_px: u32,
        points: &[[f32; 3]],
    ) -> (f64, f64, usize) {
        let vp = viewport(camera, size_px);
        let s = size_px as usize;
        let (mut red, mut lum, mut n) = (0.0f64, 0.0f64, 0usize);
        for &p in points {
            let Some((px, py)) = project(&vp, p) else {
                continue;
            };
            let (xi, yi) = (px.floor() as i64, py.floor() as i64);
            if xi < 0 || yi < 0 || xi >= size_px as i64 || yi >= size_px as i64 {
                continue;
            }
            let o = ((yi as usize) * s + xi as usize) * 4;
            if img[o + 3] == 0 {
                continue;
            }
            red += img[o] as f64;
            lum += (img[o] as f64 + img[o + 1] as f64 + img[o + 2] as f64) / 3.0;
            n += 1;
        }
        if n == 0 {
            (0.0, 0.0, 0)
        } else {
            (red / n as f64, lum / n as f64, n)
        }
    }

    #[test]
    fn pawn_casts_shadow_on_tiles_behind_it_along_light_dir() {
        // LOT 19 shadow presence: a lone white pawn on e4 (kings in
        // the far corners). The world light comes from the
        // south-west, so the pawn's shadow falls north-east of it —
        // samples on the tiles immediately behind the pawn along
        // the light direction (east of the pawn silhouette, so the
        // pawn itself does not occlude them from the default
        // camera) must be clearly darker with the pawn than without
        // it, while a far control square stays ~unchanged (same
        // reflections/shading in both renders, only the caster
        // differs). Pawn e4 center is (25, -25) mm.
        let with_pawn =
            Board::from_fen("7k/8/8/8/4P3/8/8/K7 w - - 0 1").expect("pawn FEN");
        let without =
            Board::from_fen("7k/8/8/8/8/8/8/K7 w - - 0 1").expect("empty FEN");
        let cam = Camera::default();
        let size = 256u32;
        let img_with = render_with_effects(&with_pawn, cam, size, RenderEffects::ALL);
        let img_without = render_with_effects(&without, cam, size, RenderEffects::ALL);
        let mut shadow_pts: Vec<[f32; 3]> = Vec::new();
        for &dx in &[18.0f32, 24.0, 30.0, 36.0] {
            for &dy in &[12.0f32, 18.0, 24.0, 30.0, 36.0] {
                shadow_pts.push([25.0 + dx, -25.0 + dy, BOARD_TOP]);
            }
        }
        let mut control_pts: Vec<[f32; 3]> = Vec::new();
        for &dx in &[-12.0f32, 0.0, 12.0] {
            for &dy in &[-12.0f32, 0.0, 12.0] {
                // c2 center (-75, -125), far from every caster's shadow.
                control_pts.push([-75.0 + dx, -125.0 + dy, BOARD_TOP]);
            }
        }
        let (_, lum_with, n_with) = mean_at_points(&img_with, cam, size, &shadow_pts);
        let (_, lum_without, n_without) =
            mean_at_points(&img_without, cam, size, &shadow_pts);
        assert!(n_with >= 15 && n_without >= 15, "too few shadow samples");
        let ratio = lum_with / lum_without;
        println!("shadow ROI luminance with={lum_with:.1} without={lum_without:.1} ratio={ratio:.3} n={n_with}");
        // Fully shadowed top faces keep ~0.34 of lit brightness;
        // the ROI mixes fully/partially shadowed points, so 0.80 is
        // a conservative presence threshold.
        assert!(ratio < 0.80, "pawn shadow too weak: ratio {ratio:.3}");
        let (_, ctrl_with, nc_with) = mean_at_points(&img_with, cam, size, &control_pts);
        let (_, ctrl_without, nc_without) =
            mean_at_points(&img_without, cam, size, &control_pts);
        assert!(nc_with >= 7 && nc_without >= 7, "too few control samples");
        let ctrl_ratio = ctrl_with / ctrl_without;
        println!("control ROI luminance with={ctrl_with:.1} without={ctrl_without:.1} ratio={ctrl_ratio:.3}");
        assert!(
            (0.85..=1.15).contains(&ctrl_ratio),
            "control square changed unexpectedly: ratio {ctrl_ratio:.3}"
        );
        // The empty scene must have no shadow at all in the ROI:
        // it is the lit baseline the ratio above is measured
        // against (a lit light-square top is ~190 luminance).
        assert!(lum_without > 120.0, "baseline ROI unexpectedly dark: {lum_without:.1}");
    }

    #[test]
    fn planar_reflection_brightens_tile_in_front_of_white_pawn() {
        // LOT 19 reflection presence at low elevation (20 deg): the
        // dark e3 tile between the camera and a white pawn on e4
        // catches the pawn's planar reflection in its north half.
        // Shadows are identical in both renders (same board, same
        // shadow map); only the reflection pass differs, so any
        // brightening of the dark tile is the reflected pawn.
        let board = Board::from_fen("7k/8/8/8/4P3/8/8/K7 w - - 0 1").expect("pawn FEN");
        let cam = Camera {
            azimuth_deg: 0.0,
            elevation_deg: 20.0,
            zoom: 1.0,
        };
        let size = 256u32;
        let on = render_with_effects(
            &board,
            cam,
            size,
            RenderEffects {
                shadows: true,
                reflections: true,
            },
        );
        let off = render_with_effects(
            &board,
            cam,
            size,
            RenderEffects {
                shadows: true,
                reflections: false,
            },
        );
        let mut pts: Vec<[f32; 3]> = Vec::new();
        for &dx in &[-12.0f32, -6.0, 0.0, 6.0, 12.0] {
            for &dy in &[6.0f32, 12.0, 18.0] {
                // e3 center (25, -75); north half faces the pawn.
                pts.push([25.0 + dx, -75.0 + dy, BOARD_TOP]);
            }
        }
        let (red_on, lum_on, n_on) = mean_at_points(&on, cam, size, &pts);
        let (red_off, lum_off, n_off) = mean_at_points(&off, cam, size, &pts);
        assert!(n_on >= 12 && n_off >= 12, "too few reflection samples");
        println!(
            "reflection ROI red on={red_on:.1} off={red_off:.1} lum on={lum_on:.1} off={lum_off:.1} n={n_on}"
        );
        // Fresnel at el20 over a dark tile blends ~10% of the bright
        // pawn color in: a few red units on the mean. The piece
        // color component must measurably increase.
        assert!(
            red_on > red_off + 2.0,
            "no reflection brightening on e3: red {red_off:.1} -> {red_on:.1}"
        );
        assert!(lum_on > lum_off + 1.0, "reflection luminance not up");
    }

    #[test]
    fn shadow_map_cache_regenerates_only_on_fen_change() {
        // LOT 19 cache contract: same FEN at a different camera
        // reuses the shadow map (no regeneration); a different FEN
        // regenerates. The reflection pass, by contrast, runs on
        // every frame (it depends on the camera).
        let pawn_e4 =
            Board::from_fen("7k/8/8/8/4P3/8/8/K7 w - - 0 1").expect("pawn e4 FEN");
        let pawn_e5 =
            Board::from_fen("7k/8/8/4P3/8/8/8/K7 w - - 0 1").expect("pawn e5 FEN");
        let size = 128u32;
        let mut renderer = Renderer::new(size);
        let mut out = vec![0u8; (size as usize) * (size as usize) * 4];
        let cam_default = Camera::default();
        let cam_moved = Camera {
            azimuth_deg: 90.0,
            elevation_deg: 30.0,
            zoom: 1.0,
        };
        renderer.render_into(&params_for(&pawn_e4, cam_default, size), &mut out);
        assert_eq!(renderer.shadow_map_generations(), 1);
        assert_eq!(renderer.reflection_passes(), 1);
        renderer.render_into(&params_for(&pawn_e4, cam_moved, size), &mut out);
        assert_eq!(
            renderer.shadow_map_generations(),
            1,
            "camera move regenerated the shadow map"
        );
        assert_eq!(renderer.reflection_passes(), 2);
        renderer.render_into(&params_for(&pawn_e5, cam_moved, size), &mut out);
        assert_eq!(
            renderer.shadow_map_generations(),
            2,
            "FEN change did not regenerate the shadow map"
        );
        assert_eq!(renderer.reflection_passes(), 3);
    }

    // LOT 21: the public SceneParams effect flags must reproduce
    // the internal RenderEffects paths byte for byte (software
    // backend), and a frame with shadows off must not generate a
    // shadow map (counter frozen) even at a new position, while a
    // frame with reflections off must not run a reflection pass.
    #[test]
    fn public_effect_flags_match_render_inner_and_skip_passes() {
        let pawn_e4 =
            Board::from_fen("7k/8/8/8/4P3/8/8/K7 w - - 0 1").expect("pawn e4 FEN");
        let pawn_e5 =
            Board::from_fen("7k/8/8/4P3/8/8/8/K7 w - - 0 1").expect("pawn e5 FEN");
        let cam = Camera::default();
        let size = 128u32;
        let render_public = |board: &Board, shadows: bool, reflections: bool| -> Vec<u8> {
            let params = SceneParams {
                shadows,
                reflections,
                ..params_for(board, cam, size)
            };
            let mut renderer = Renderer::new(size);
            renderer.set_backend_pref(BackendPref::Software);
            assert_eq!(renderer.backend_pref(), BackendPref::Software);
            let mut out = vec![0u8; (size as usize) * (size as usize) * 4];
            renderer.render_into(&params, &mut out);
            out
        };
        for (shadows, reflections) in [(false, true), (true, false), (false, false), (true, true)]
        {
            let public = render_public(&pawn_e4, shadows, reflections);
            let inner = render_with_effects(
                &pawn_e4,
                cam,
                size,
                RenderEffects {
                    shadows,
                    reflections,
                },
            );
            assert_eq!(
                public, inner,
                "public flags shadows={shadows} reflections={reflections} != render_inner"
            );
        }
        // Counter semantics on one reused Renderer (software path).
        let mut renderer = Renderer::new(size);
        renderer.set_backend_pref(BackendPref::Software);
        let mut out = vec![0u8; (size as usize) * (size as usize) * 4];
        renderer.render_into(&params_for(&pawn_e4, cam, size), &mut out);
        assert_eq!(renderer.shadow_map_generations(), 1);
        assert_eq!(renderer.reflection_passes(), 1);
        // Shadows off at a NEW position: no generation; the
        // reflection pass (still on) runs.
        renderer.render_into(
            &SceneParams {
                shadows: false,
                ..params_for(&pawn_e5, cam, size)
            },
            &mut out,
        );
        assert_eq!(
            renderer.shadow_map_generations(),
            1,
            "shadows-off frame generated a shadow map"
        );
        assert_eq!(renderer.reflection_passes(), 2);
        // Reflections off, shadows on, at that new position: the
        // pending shadow generation happens now, no reflection pass.
        renderer.render_into(
            &SceneParams {
                reflections: false,
                ..params_for(&pawn_e5, cam, size)
            },
            &mut out,
        );
        assert_eq!(renderer.shadow_map_generations(), 2);
        assert_eq!(
            renderer.reflection_passes(),
            2,
            "reflections-off frame ran a reflection pass"
        );
    }

    // LOT 21 (GPU twin of the counter contract above): with an
    // adapter present, shadows off must not regenerate the GPU
    // shadow map and reflections off must not run a reflection
    // pass. Skips cleanly without an adapter, like the smoke test.
    #[test]
    fn gpu_effect_flags_skip_passes_when_adapter_present() {
        let pawn_e4 =
            Board::from_fen("7k/8/8/8/4P3/8/8/K7 w - - 0 1").expect("pawn e4 FEN");
        let pawn_e5 =
            Board::from_fen("7k/8/8/4P3/8/8/8/K7 w - - 0 1").expect("pawn e5 FEN");
        let size = 256u32;
        let mut renderer = Renderer::new(size);
        renderer.set_backend_pref(BackendPref::Gpu);
        let mut out = vec![0u8; (size as usize) * (size as usize) * 4];
        renderer.render_into(&params_for(&pawn_e4, Camera::default(), size), &mut out);
        if !renderer.using_gpu() {
            println!(
                "gpu effect-flags test skipped (software fallback): {}",
                renderer.gpu_diagnostic()
            );
            return;
        }
        assert_eq!(renderer.shadow_map_generations(), 1);
        assert_eq!(renderer.reflection_passes(), 1);
        renderer.render_into(
            &SceneParams {
                shadows: false,
                ..params_for(&pawn_e5, Camera::default(), size)
            },
            &mut out,
        );
        assert_eq!(
            renderer.shadow_map_generations(),
            1,
            "GPU shadows-off frame regenerated the shadow map"
        );
        assert_eq!(renderer.reflection_passes(), 2);
        renderer.render_into(
            &SceneParams {
                reflections: false,
                ..params_for(&pawn_e5, Camera::default(), size)
            },
            &mut out,
        );
        assert_eq!(renderer.shadow_map_generations(), 2);
        assert_eq!(
            renderer.reflection_passes(),
            2,
            "GPU reflections-off frame ran a reflection pass"
        );
    }

    // LOT 20A: arrow geometry is anchored at the square centers (the
    // pre-fix translations omitted the source center, displacing the
    // whole arrow by -from_center from the board origin).
    #[test]
    fn arrow_geometry_anchors_tail_and_tip_on_square_centers() {
        for (f, t) in [("e2", "e4"), ("b1", "c3"), ("a1", "h8"), ("g8", "f6")] {
            let geom = arrow_geometry(sq(f), sq(t)).expect("non-trivial arrow");
            let (ax, ay) = square_center_mm(sq(f));
            let (bx, by) = square_center_mm(sq(t));
            assert!(
                (geom.tip[0] - bx).abs() < 0.01 && (geom.tip[1] - by).abs() < 0.01,
                "{f}->{t} tip {:?} != target center ({bx}, {by})",
                geom.tip
            );
            assert!(
                (geom.tail[0] - (ax + geom.dir[0] * 3.0)).abs() < 0.01
                    && (geom.tail[1] - (ay + geom.dir[1] * 3.0)).abs() < 0.01,
                "{f}->{t} tail {:?} != source center + dir*3",
                geom.tail
            );
            // Shaft spans tail..head_base; head spans head_base..tip.
            let shaft_end = [
                geom.shaft_center[0] + geom.dir[0] * geom.shaft_half_len,
                geom.shaft_center[1] + geom.dir[1] * geom.shaft_half_len,
            ];
            assert!(
                (shaft_end[0] - geom.head_base[0]).abs() < 0.01
                    && (shaft_end[1] - geom.head_base[1]).abs() < 0.01,
                "{f}->{t} shaft end != head base"
            );
            let head_tip = [
                geom.head_base[0] + geom.dir[0] * 16.0,
                geom.head_base[1] + geom.dir[1] * 16.0,
            ];
            assert!(
                (head_tip[0] - bx).abs() < 0.01 && (head_tip[1] - by).abs() < 0.01,
                "{f}->{t} head tip != target center"
            );
        }
        assert!(arrow_geometry(sq("e2"), sq("e2")).is_none());
    }

    fn arrow_axis_hits(
        img: &[u8],
        size: u32,
        from: Square,
        to: Square,
        yellow: bool,
    ) -> (usize, usize) {
        // Sample the projected (z = 26.5) arrow axis; a sample hits
        // when a matching pixel lies within 2 px of it.
        let vp = viewport(Camera::default(), size);
        let (ax, ay) = square_center_mm(from);
        let (bx, by) = square_center_mm(to);
        let (px0, py0) = project(&vp, [ax, ay, 26.5]).expect("from in front");
        let (px1, py1) = project(&vp, [bx, by, 26.5]).expect("to in front");
        let pred = |r: i32, g: i32, b: i32| {
            if yellow {
                r > 150 && g > 110 && r > b + 60 && g > b + 50
            } else {
                g > 100 && g > r + 25 && g > b + 10
            }
        };
        let mut hits = 0usize;
        let n = 41;
        for i in 0..n {
            let t = 0.08 + 0.84 * i as f32 / (n - 1) as f32;
            let cx = (px0 + (px1 - px0) * t).round() as i64;
            let cy = (py0 + (py1 - py0) * t).round() as i64;
            let mut found = false;
            for dy in -2i64..=2 {
                for dx in -2i64..=2 {
                    let (x, y) = (cx + dx, cy + dy);
                    if x < 0 || y < 0 || x >= size as i64 || y >= size as i64 {
                        continue;
                    }
                    let o = ((y as u32 * size + x as u32) * 4) as usize;
                    if pred(
                        img[o] as i32,
                        img[o + 1] as i32,
                        img[o + 2] as i32,
                    ) {
                        found = true;
                    }
                }
            }
            hits += found as usize;
        }
        (hits, n)
    }

    // LOT 20A: the hint arrow paints green over the pieces standing on
    // both end squares (overlay pass, no scene depth test), and wins
    // over a coinciding thinking arrow (2D layering).
    #[test]
    fn hint_arrow_is_green_overlay_over_occupied_squares() {
        let board = Board::from_fen("7k/8/8/8/4P3/8/4P3/K7 w - - 0 1")
            .expect("pawns on e2 and e4");
        let size = 512u32;
        let params = SceneParams {
            board: &board,
            size_px: size,
            arrows: &[Arrow {
                from: sq("e2"),
                to: sq("e4"),
                kind: ArrowKind::Hint,
            }],
            ..default_params(&board)
        };
        let img = render(&params);
        let (hits, n) = arrow_axis_hits(&img, size, sq("e2"), sq("e4"), false);
        assert!(
            hits >= 38,
            "green hint hits {hits}/{n} along e2->e4 (want >= 38)"
        );
        // Tip ROI: green pixels within 4 px of the projected tip,
        // with the white pawn standing on e4.
        let vp = viewport(Camera::default(), size);
        let (bx, by) = square_center_mm(sq("e4"));
        let (tx, ty) = project(&vp, [bx, by, 26.5]).expect("tip in front");
        let mut tip_green = 0usize;
        for y in (ty as i64 - 4)..=(ty as i64 + 4) {
            for x in (tx as i64 - 4)..=(tx as i64 + 4) {
                if (x as f32 + 0.5 - tx).powi(2) + (y as f32 + 0.5 - ty).powi(2)
                    > 16.0
                {
                    continue;
                }
                let o = ((y as u32 * size + x as u32) * 4) as usize;
                let (r, g, b) = (
                    img[o] as i32,
                    img[o + 1] as i32,
                    img[o + 2] as i32,
                );
                if g > 100 && g > r + 25 && g > b + 10 {
                    tip_green += 1;
                }
            }
        }
        assert!(tip_green >= 3, "tip ROI green px = {tip_green} (want >= 3)");
        // Coinciding thinking arrow stays under the green hint.
        let both = SceneParams {
            arrows: &[
                Arrow {
                    from: sq("e2"),
                    to: sq("e4"),
                    kind: ArrowKind::Hint,
                },
                Arrow {
                    from: sq("e2"),
                    to: sq("e4"),
                    kind: ArrowKind::Thinking,
                },
            ],
            ..params
        };
        let img2 = render(&both);
        let (ghits, _) = arrow_axis_hits(&img2, size, sq("e2"), sq("e4"), false);
        let (yhits, _) = arrow_axis_hits(&img2, size, sq("e2"), sq("e4"), true);
        assert!(
            ghits >= 38 && yhits == 0,
            "overlap: green {ghits}, yellow {yhits} (want green on top)"
        );
    }

    // LOT 20A: a thinking arrow with no hint present stays yellow
    // (kind travels with the arrow, not with its slice position).
    #[test]
    fn thinking_arrow_alone_is_yellow_not_green() {
        let board = Board::startpos();
        let size = 512u32;
        let params = SceneParams {
            board: &board,
            size_px: size,
            arrows: &[Arrow {
                from: sq("b8"),
                to: sq("c6"),
                kind: ArrowKind::Thinking,
            }],
            ..default_params(&board)
        };
        let img = render(&params);
        let (yhits, n) = arrow_axis_hits(&img, size, sq("b8"), sq("c6"), true);
        let (ghits, _) = arrow_axis_hits(&img, size, sq("b8"), sq("c6"), false);
        assert!(
            yhits >= 38,
            "yellow thinking hits {yhits}/{n} along b8->c6 (want >= 38)"
        );
        assert_eq!(ghits, 0, "thinking arrow must not paint green");
    }

    // LOT 20B: the software preference must reproduce the one-shot
    // software render byte for byte (the pixel suite's safety net:
    // forcing software can never change the CPU image).
    #[test]
    fn software_pref_matches_render_helper() {
        let board = Board::startpos();
        let size = 128u32;
        let params = params_for(&board, Camera::default(), size);
        let mut renderer = Renderer::new(size);
        renderer.gpu_pref = BackendPref::Software;
        let mut out = vec![0u8; (size as usize) * (size as usize) * 4];
        renderer.render_into(&params, &mut out);
        assert!(!renderer.using_gpu(), "software pref must stay on CPU");
        assert_eq!(out, render(&params), "software pref != helper render");
    }

    // LOT 20B GPU smoke: without a usable adapter this passes by
    // falling back (prints the reason); with one it must produce a
    // real board frame (coverage, counters like the software path,
    // green hint arrow anchored on its squares). Never fails the
    // suite on adapter-less CI machines.
    #[test]
    fn gpu_smoke_when_adapter_present() {
        let board = Board::startpos();
        let size = 256u32;
        let params = params_for(&board, Camera::default(), size);
        let mut renderer = Renderer::new(size);
        renderer.gpu_pref = BackendPref::Gpu;
        let mut out = vec![0u8; (size as usize) * (size as usize) * 4];
        renderer.render_into(&params, &mut out);
        if !renderer.using_gpu() {
            println!(
                "gpu smoke skipped (software fallback): {}",
                renderer.gpu_diagnostic()
            );
            return;
        }
        println!("gpu backend: {}", renderer.backend_name());
        let opaque = out.chunks(4).filter(|p| p[3] > 0).count();
        assert!(
            opaque > (size as usize * size as usize) / 5,
            "GPU frame suspiciously empty: {opaque} opaque px"
        );
        assert_eq!(renderer.shadow_map_generations(), 1);
        assert_eq!(renderer.reflection_passes(), 1);
        renderer.render_into(&params, &mut out);
        assert_eq!(
            renderer.shadow_map_generations(),
            1,
            "same-FEN GPU frame regenerated the shadow map"
        );
        assert_eq!(renderer.reflection_passes(), 2);
        // Hint arrow b1c3 in exact flat green, anchored as in 2D.
        let with_arrow = SceneParams {
            arrows: &[Arrow {
                from: sq("b1"),
                to: sq("c3"),
                kind: ArrowKind::Hint,
            }],
            ..params_for(&board, Camera::default(), size)
        };
        renderer.render_into(&with_arrow, &mut out);
        let (hits, n) = arrow_axis_hits(&out, size, sq("b1"), sq("c3"), false);
        assert!(hits >= 30, "GPU green arrow hits {hits}/{n} (want >= 30)");
    }

    #[test]
    fn glass_pieces_have_sharp_highlight_and_rim() {
        // LOT 22: the piece materials are glossy glass — near-
        // dielectric metallic, very low roughness (shininess clamps
        // at 128), explicit specular scale above the legacy 0.55 and
        // a Fresnel rim weight — on BOTH piece colors (the rim/spec
        // shading path is shared, so the white-pawn pixel count below
        // proves the look; the black material constants are asserted
        // directly because its albedo is too dark for a global pixel
        // threshold against the bright tiles).
        // LOT 27 final glass constants (owner extension
        // 2026-12-30): roughness 0.04/0.035, metallic 0.30/0.35,
        // rim 0.65, spec scales 2.1/2.4, env factor 1.0 on pieces.
        for (name, mat, metallic, spec) in [
            ("white", &WHITE_PIECE_MAT, 0.30, WHITE_SPEC_SCALE),
            ("black", &BLACK_PIECE_MAT, 0.35, BLACK_SPEC_SCALE),
        ] {
            assert!(
                mat.roughness < 0.05,
                "{name} roughness {} must stay below 0.05",
                mat.roughness
            );
            assert!(
                (mat.metallic - metallic).abs() < 1e-6,
                "{name} metallic {} != {metallic}",
                mat.metallic
            );
            assert!(
                mat.rim >= 0.60,
                "{name} rim {} must carry the Fresnel edge term",
                mat.rim
            );
            assert!(
                (mat.spec_scale - spec).abs() < 1e-6 && mat.spec_scale > SPEC_SCALE,
                "{name} spec_scale {} must be {spec} (above legacy {SPEC_SCALE})",
                mat.spec_scale
            );
            assert!(
                (mat.env - 1.0).abs() < 1e-6,
                "{name} env factor {} must be 1.0 on pieces",
                mat.env
            );
        }
        // Tiles/base/arrows carry env 0.0 (the arrow constants are
        // the accessible representatives; the tile/base literals in
        // the assembly paths set env: 0.0 likewise).
        assert_eq!(ARROW_GREEN_MAT.env, 0.0);
        assert_eq!(ARROW_YELLOW_MAT.env, 0.0);
        // Pixel evidence: an isolated white pawn (plus the corner
        // kings) at the default pose. The white diffuse maximum is
        // albedo * (AMBIENT + DIFFUSE * l.z) ~= (219, 210, 189), and
        // no tile/base fragment exceeds ~(214, 193, 150) diffuse +
        // legacy specular, so pixels at/above (232, 224, 205) — above
        // every diffuse-only fragment in the scene — can only come
        // from the glass specular + rim + env terms. LOT 27
        // measured counts with the final constants: 233 highlight
        // pixels and 171 core pixels at the stricter
        // (245, 240, 225) cut (LOT 22 measured 44/5 with spec 1.30
        // and no env term); thresholds below keep a documented
        // margin under the measured values.
        let board =
            Board::from_fen("7k/8/8/8/4P3/8/8/K7 w - - 0 1").expect("pawn FEN");
        let img = render_with_effects(&board, Camera::default(), 256, RenderEffects::ALL);
        let highlights = img
            .chunks(4)
            .filter(|p| p[3] > 0 && p[0] >= 232 && p[1] >= 224 && p[2] >= 205)
            .count();
        let core = img
            .chunks(4)
            .filter(|p| p[3] > 0 && p[0] >= 245 && p[1] >= 240 && p[2] >= 225)
            .count();
        println!(
            "glass white-pawn highlight pixels (256px): {highlights} (core >=245/240/225: {core})"
        );
        assert!(
            highlights >= 150,
            "glass highlight pixels too few: {highlights} (measured 233)"
        );
        assert!(
            core >= 80,
            "glass highlight core missing: {core} (measured 171)"
        );
    }

    #[test]
    fn env_reflection_gradient_strip_and_material_factors() {
        // LOT 27: the analytic env term `env_reflection(r)` —
        // sky/ground gradient over r.z plus a soft warm strip —
        // with the documented constants (identical in WGSL).
        // Straight up: pure sky plus the small strip contribution
        // (dot((0,0,1), stripDir) ~= 0.622, ^6 ~= 0.058).
        let up = env_reflection([0.0, 0.0, 1.0]);
        assert!(
            (up[0] - 0.508).abs() < 0.02 && (up[1] - 0.597).abs() < 0.02 && (up[2] - 0.734).abs() < 0.02,
            "env straight up {up:?} != sky+strip ~(0.508, 0.597, 0.734)"
        );
        // Straight down: pure warm-dark ground, no strip (dot < 0).
        let down = env_reflection([0.0, 0.0, -1.0]);
        assert!(
            (down[0] - 0.22).abs() < 1e-6 && (down[1] - 0.16).abs() < 1e-6 && (down[2] - 0.11).abs() < 1e-6,
            "env straight down {down:?} != ground (0.22, 0.16, 0.11)"
        );
        // Along the strip direction: gradient plus the full warm
        // strip (dot == 1); opposite it: gradient only. The strip
        // contribution must be large and warm (red-dominant boost).
        let dir = normalize(ENV_STRIP_DIR);
        let on_strip = env_reflection(dir);
        let off_strip = env_reflection([-dir[0], -dir[1], -dir[2]]);
        assert!(
            on_strip[0] > 1.30 && on_strip[0] - off_strip[0] > 0.8,
            "env strip boost missing: on {on_strip:?} vs off {off_strip:?}"
        );
        assert!(
            on_strip[0] > on_strip[2],
            "env strip must be warm (red > blue): {on_strip:?}"
        );
        // Sky must read blue-grey (blue > red) away from the strip.
        assert!(up[2] > up[0], "env sky must be blue-grey: {up:?}");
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
            shadows: true,
            reflections: true,
        };
        let _ = render(&params); // warm-up (mesh cache build)
        let mut renderer = Renderer::new(512);
        let mut out = vec![0u8; 512 * 512 * 4];
        // Cold: mesh cache empty, shadow map miss (LOT 19).
        let t0 = Instant::now();
        renderer.render_into(&params, &mut out);
        println!(
            "render 512px (release, cold: meshes+shadow miss+reflection): {:.1} ms (shadow_generations={})",
            t0.elapsed().as_secs_f64() * 1000.0,
            renderer.shadow_map_generations()
        );
        // Warm: same FEN/camera — shadow cache hit, reflection pass
        // still regenerated (it depends on the camera).
        let t1 = Instant::now();
        renderer.render_into(&params, &mut out);
        println!(
            "render 512px (release, warm: shadow hit+reflection): {:.1} ms (shadow_generations={}, reflection_passes={})",
            t1.elapsed().as_secs_f64() * 1000.0,
            renderer.shadow_map_generations(),
            renderer.reflection_passes()
        );
        // Orbit step: new camera, same FEN — shadow hit, new
        // reflection pose (the steady-state drag cost).
        let moved = SceneParams {
            camera: Camera {
                azimuth_deg: 37.0,
                elevation_deg: 29.0,
                zoom: 1.0,
            },
            ..params
        };
        let t2 = Instant::now();
        renderer.render_into(&moved, &mut out);
        println!(
            "render 512px (release, orbit step: shadow hit+new reflection): {:.1} ms (shadow_generations={})",
            t2.elapsed().as_secs_f64() * 1000.0,
            renderer.shadow_map_generations()
        );
        // Effect isolation at the warm pose (internal flags, test
        // only): reflections-off isolates the reflection pass cost.
        let t2b = Instant::now();
        renderer.render_inner(
            &params,
            &mut out,
            RenderEffects {
                shadows: true,
                reflections: false,
            },
        );
        println!(
            "render 512px (release, warm pose, shadows only): {:.1} ms",
            t2b.elapsed().as_secs_f64() * 1000.0
        );
        let t2c = Instant::now();
        renderer.render_inner(
            &params,
            &mut out,
            RenderEffects {
                shadows: false,
                reflections: false,
            },
        );
        println!(
            "render 512px (release, warm pose, no effects): {:.1} ms",
            t2c.elapsed().as_secs_f64() * 1000.0
        );
        // FEN change: shadow miss again.
        let board2 = Board::from_fen(
            "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1",
        )
        .expect("e4 FEN");
        let moved_fen = SceneParams {
            board: &board2,
            ..moved
        };
        let t3 = Instant::now();
        renderer.render_into(&moved_fen, &mut out);
        println!(
            "render 512px (release, fen change: shadow miss): {:.1} ms (shadow_generations={})",
            t3.elapsed().as_secs_f64() * 1000.0,
            renderer.shadow_map_generations()
        );
        let t4 = Instant::now();
        let _ = render(&moved_fen);
        println!(
            "render 512px (release, cold one-shot): {:.1} ms",
            t4.elapsed().as_secs_f64() * 1000.0
        );
        // LOT 20B wgpu path, same warm/cold shape as above (prints
        // only — no timing asserts; the comparison against the
        // software numbers is part of the lot report, and on an
        // adapter-less machine this prints the fallback reason).
        let mut gr = Renderer::new(512);
        gr.gpu_pref = BackendPref::Gpu;
        let tg0 = Instant::now();
        gr.render_into(&params, &mut out);
        println!(
            "render 512px (release, wgpu first frame incl. init): {:.1} ms (backend={}, shadow_generations={})",
            tg0.elapsed().as_secs_f64() * 1000.0,
            gr.backend_name(),
            gr.shadow_map_generations()
        );
        if gr.using_gpu() {
            let tg1 = Instant::now();
            gr.render_into(&params, &mut out);
            println!(
                "render 512px (release, wgpu warm: shadow hit+reflection): {:.1} ms (shadow_generations={}, reflection_passes={})",
                tg1.elapsed().as_secs_f64() * 1000.0,
                gr.shadow_map_generations(),
                gr.reflection_passes()
            );
            let tg2 = Instant::now();
            gr.render_into(&moved, &mut out);
            println!(
                "render 512px (release, wgpu orbit step: shadow hit+new reflection): {:.1} ms",
                tg2.elapsed().as_secs_f64() * 1000.0
            );
            let tg3 = Instant::now();
            gr.render_into(&moved_fen, &mut out);
            println!(
                "render 512px (release, wgpu fen change: shadow regen): {:.1} ms (shadow_generations={})",
                tg3.elapsed().as_secs_f64() * 1000.0,
                gr.shadow_map_generations()
            );
        } else {
            println!(
                "render 512px (release, wgpu unavailable): {}",
                gr.gpu_diagnostic()
            );
        }
        // LOT 20B parity measurement (prints only): same frame on
        // both backends, share of pixels equal within ±8 per channel
        // (CPU/GPU rounding and rasterization edges are expected to
        // keep this below 100%).
        if gr.using_gpu() {
            let mut sw = Renderer::new(512);
            sw.gpu_pref = BackendPref::Software;
            let mut sw_out = vec![0u8; 512 * 512 * 4];
            sw.render_into(&params, &mut sw_out);
            let mut gpu_out = vec![0u8; 512 * 512 * 4];
            gr.render_into(&params, &mut gpu_out);
            let (mut ok, mut total, mut maxdiff) = (0usize, 0usize, 0i32);
            for (a, b) in gpu_out.chunks(4).zip(sw_out.chunks(4)) {
                total += 1;
                let mut all = true;
                for c in 0..4 {
                    let d = (a[c] as i32 - b[c] as i32).abs();
                    maxdiff = maxdiff.max(d);
                    if d > 8 {
                        all = false;
                    }
                }
                ok += usize::from(all);
            }
            println!(
                "parity 512px startpos: {:.2}% of pixels within +/-8 per channel (max diff {maxdiff})",
                ok as f64 * 100.0 / total as f64
            );
            // Same comparison at el20 with a lone pawn: the pose
            // where the planar reflection is strongest (isolated
            // software test: `planar_reflection_brightens_...`).
            let pawn = Board::from_fen("7k/8/8/8/4P3/8/8/K7 w - - 0 1").expect("pawn FEN");
            let low = SceneParams {
                board: &pawn,
                camera: Camera {
                    azimuth_deg: 0.0,
                    elevation_deg: 20.0,
                    zoom: 1.0,
                },
                ..params
            };
            sw.render_into(&low, &mut sw_out);
            gr.render_into(&low, &mut gpu_out);
            let (mut ok2, mut total2) = (0usize, 0usize);
            for (a, b) in gpu_out.chunks(4).zip(sw_out.chunks(4)) {
                total2 += 1;
                ok2 += usize::from((0..4).all(|c| (a[c] as i32 - b[c] as i32).abs() <= 8));
            }
            println!(
                "parity 512px el20 pawn (reflection pose): {:.2}% of pixels within +/-8 per channel",
                ok2 as f64 * 100.0 / total2 as f64
            );
            // Isolated reflection presence on the GPU path: mean red
            // over the el20 e3 ROI (same points as the software
            // reflection test), GPU vs software reflections-on/off.
            let cam20 = low.camera;
            let mut roi: Vec<[f32; 3]> = Vec::new();
            for &dx in &[-12.0f32, -6.0, 0.0, 6.0, 12.0] {
                for &dy in &[6.0f32, 12.0, 18.0] {
                    roi.push([25.0 + dx, -75.0 + dy, BOARD_TOP]);
                }
            }
            let (gpu_red, _, _) = mean_at_points(&gpu_out, cam20, 512, &roi);
            let sw_on = render_with_effects(
                &pawn,
                cam20,
                512,
                RenderEffects {
                    shadows: true,
                    reflections: true,
                },
            );
            let sw_off = render_with_effects(
                &pawn,
                cam20,
                512,
                RenderEffects {
                    shadows: true,
                    reflections: false,
                },
            );
            let (on_red, _, _) = mean_at_points(&sw_on, cam20, 512, &roi);
            let (off_red, _, _) = mean_at_points(&sw_off, cam20, 512, &roi);
            println!(
                "reflection ROI red (el20, 512px): gpu={gpu_red:.1} software-on={on_red:.1} software-off={off_red:.1}"
            );
        }
    }
}