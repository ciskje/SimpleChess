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
//!   (`#28b450`), drawn solid, and the thinking arrow in the 2D yellow
//!   (`#eab308`), drawn dashed like the 2D thinking arrow (LOT 28:
//!   solid dashes alternating with gaps along the shaft, head solid),
//!   as a shaft box + triangular head prism floating just above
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
//! 2026-12-30, superseding the LOT 26 anatomical loft): the head
//! is a loft along the neck spine (follow-up 2026-12-30: two
//! distinct ears and a thinner muzzle required; redrawn in
//! SolidCraft from the owner's black Staunton reference) of
//! chamfered-rectangle rings swept with flat faceted shading (see
//! `knight_head_mesh` / `KNIGHT_SPINE` / [`rect_loft`]): eleven
//! stations from the neck base over the poll to the muzzle tip,
//! each ring a rectangle with 2.0 mm corner cuts in the frame
//! (world X lateral, in-plane perpendicular B of the spine
//! tangent). Two cone ears stand on the poll, four mane spheres
//! sit inset along the crest at S0..S3, and only small dark inset
//! eyes (r1.9 spheres) and nostrils (r1.3 flush discs since
//! LOT 29, replacing spheres that floated off the muzzle) are
//! appended beyond those. The
//! details carry a per-vertex albedo override
//! (`Mesh::vert_colors`, sentinel [`NO_VERT_COLOR`] = draw
//! material) honored by both backends — the software rasterizer
//! interpolates it per fragment, the wgpu `push_mesh` bakes it
//! per vertex; the piece material (metallic/roughness/rim) still
//! comes from the draw call. Whole-knight budget 400-1200
//! triangles (measured 844: dia.-32 turned base 192 + head 652;
//! the LOT 26 loft was 2856), footprint |x| <= 16 mm (dia.-32
//! turned base), head forward ~+23 mm (diagonal ring corners at
//! S8/S9; station tips reach fwd 20.5), backward ~-21 mm (lowest
//! inset mane sphere), top z ~53 (cone ear tips). Black is the
//! exact
//! y-mirror of White (positions negated per-index, triangle
//! winding swapped, normals recomputed).
//!
//! LOT 22/27/29 — glossy-glass pieces (owner requests
//! 2026-12-30): the piece materials are near-dielectric glass
//! (`WHITE_PIECE_MAT` / `BLACK_PIECE_MAT` below): very low
//! roughness (0.04 white / 0.035 black, so the unchanged shininess
//! derivation clamps at 128 for narrow highlights), higher
//! metallic (0.30 / 0.35, tinting the specular F0 and activating
//! the env term below), explicit per-material specular scales
//! (2.1 / 2.4 vs the legacy 0.55), a neutral-white Fresnel rim
//! term `rim * (1 - NdotV)^3` (weights 0.45 white / 0.40 black
//! since LOT 29, shadow-multiplied like the specular) and the
//! LOT 27 analytic
//! env reflection: the view vector reflected about the normal
//! samples [`env_reflection`] (sky/ground gradient + soft warm
//! strip, darkened in LOT 29), weighted by the Schlick Fresnel
//! (F0 from metallic, as for the specular), the per-material
//! `env` factor (0.55 white / 0.45 black pieces, tiles/base/
//! arrows 0.0, so the planar tile reflections never double), an
//! albedo tint `(0.35 + 0.65 * albedo)` per channel (LOT 29, so
//! env reflections darken with dark bases instead of staying
//! white) and the shadow factor. The LOT 29 retune targets the
//! white halo the LOT 27 env+rim sewed onto every silhouette
//! (Fresnel → 1 at grazing pixels, background-independent).
//! This is purely a shading look: there is **no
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
/// LOT 22/27/29: `SPEC_SCALE` stays the legacy specular scale for
/// the tiles, the board base and the arrows; the glass pieces
/// carry their own stronger scales (`WHITE_SPEC_SCALE` /
/// `BLACK_SPEC_SCALE`), Fresnel rim weights (`WHITE_RIM` /
/// `BLACK_RIM`) and the
/// analytic env-reflection factor (`Material::env`, 0.55 white /
/// 0.45 black since LOT 29, 0 elsewhere) — see `Material` and
/// `env_reflection`.
const AMBIENT: f32 = 0.30;
const DIFFUSE: f32 = 0.72;
const SPEC_SCALE: f32 = 0.55;
/// LOT 27 glass-piece specular scales and Fresnel rim weight
/// (`rim * (1 - NdotV)^3`, neutral white, shadow-multiplied).
/// LOT 29: rim 0.65 -> 0.45 white / 0.40 black (the LOT 27 value
/// sewed a bright halo onto every silhouette; see the module
/// doc). The split is measurement-driven: at a shared 0.45 the
/// black contour-band excess over the interior fell only 40%
/// (target >= 45%), while a shared 0.40 dropped the white
/// specular highlight count to 102 px (43.8% of the LOT 27
/// measured 233, below the >= 50% retention target); the rim
/// field is already per-material on both backends, so the
/// black pieces take the extra trim and the whites keep 0.45.
const WHITE_SPEC_SCALE: f32 = 2.1;
const BLACK_SPEC_SCALE: f32 = 2.4;
const WHITE_RIM: f32 = 0.45;
const BLACK_RIM: f32 = 0.40;
/// LOT 27 analytic environment for the piece env term (identical
/// constants in the wgpu WGSL): sky/ground gradient over the
/// reflected view vector's z, plus a soft warm strip light.
/// LOT 29: all values darkened (sky [0.20, 0.25, 0.34], ground
/// [0.10, 0.08, 0.06], strip color x0.55) so the env term stops
/// reading as a white studio backdrop around the pieces.
const ENV_SKY: [f32; 3] = [0.20, 0.25, 0.34];
const ENV_GROUND: [f32; 3] = [0.10, 0.08, 0.06];
const ENV_STRIP_DIR: [f32; 3] = [0.6, -0.5, 0.62];
const ENV_STRIP_COLOR: [f32; 3] = [0.55, 0.451, 0.319];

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
    /// slope-scaled bias (LOT 27 preview: `one_tap` reads only the
    /// centre texel). Points outside the frustum are fully lit.
    fn sample(&self, p: [f32; 3], n: [f32; 3], one_tap: bool) -> f32 {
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
        if one_tap {
            // LOT 27 preview quality: single centre tap, no PCF.
            let tx = cx.clamp(0, max_i) as usize;
            let ty = cy.clamp(0, max_i) as usize;
            return if recv <= self.depth[ty * self.size + tx] {
                1.0
            } else {
                0.0
            };
        }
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
    /// LOT 27 perf: preview quality (no reflection pass — the
    /// caller already folds that into `reflections` — and
    /// single-tap shadow sampling). See `SceneParams::preview`.
    preview: bool,
}

impl RenderEffects {
    // Tests only since LOT 21 (the public path derives the effects
    // from SceneParams); kept as the named all-on baseline.
    #[allow(dead_code)]
    const ALL: RenderEffects = RenderEffects {
        shadows: true,
        reflections: true,
        preview: false,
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
    /// LOT 27 preview quality: single-tap shadow sampling (no PCF).
    shadow_1tap: bool,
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
            shadow_1tap: false,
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
    /// LOT 27/29 analytic env-reflection factor: the env term
    /// (`env_reflection` of the reflected view vector) is weighted
    /// by the Schlick Fresnel, the albedo tint
    /// `(0.35 + 0.65 * albedo)` and this factor — white pieces
    /// 0.55, black pieces 0.45, tiles/base/arrows 0.0 (their
    /// planar reflections are a separate pass and must not
    /// double).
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

/// LOT 22/27/29 glass pieces: higher metallic (tints the specular
/// F0 and activates the env reflections), very low roughness (the
/// shininess derivation clamps at 128), explicit specular scale,
/// Fresnel rim and the analytic env term (LOT 29 factors: white
/// 0.55, black 0.45 — the LOT 27 1.0 haloed the silhouettes) —
/// see the module doc. No real transparency/refraction involved.
const WHITE_PIECE_MAT: Material = Material {
    color: WHITE_PIECE,
    metallic: 0.30,
    roughness: 0.04,
    rim: WHITE_RIM,
    spec_scale: WHITE_SPEC_SCALE,
    env: 0.55,
};
const BLACK_PIECE_MAT: Material = Material {
    color: BLACK_PIECE,
    metallic: 0.35,
    roughness: 0.035,
    rim: BLACK_RIM,
    spec_scale: BLACK_SPEC_SCALE,
    env: 0.45,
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

/// LOT 27/29 analytic environment color for a reflected view
/// vector `r` (unit): a sky/ground gradient over `r.z` (warm dark
/// ground below, blue-grey sky above) plus a soft warm strip
/// light `pow(max(dot(r, stripDir), 0), 6)`. Identical constants
/// and formula in the wgpu WGSL (`fs_main`); the caller weights
/// the result by the Schlick Fresnel, the albedo tint
/// `(0.35 + 0.65 * albedo)` (LOT 29), the material `env` factor
/// and the shadow factor.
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
/// [-half_z, +half_z]; caps are centroid fans. Only used for the
/// convex arrow-head profile.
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

/// Append one flat-shaded triangle: three duplicated vertices with
/// the geometric face normal (LOT 27 faceted look — the classic
/// knight must read carved/square, never smooth-shaded organic).
/// Zero-area facets (coincident vertices, e.g. the duplicate ring
/// points where a loft station's semi-axis is smaller than the
/// chamfer) are skipped instead of emitting a degenerate triangle.
fn push_flat_tri(mesh: &mut Mesh, a: [f32; 3], b: [f32; 3], c: [f32; 3]) {
    let cr = cross(sub(b, a), sub(c, a));
    if cr[0] * cr[0] + cr[1] * cr[1] + cr[2] * cr[2] < 1e-12 {
        return;
    }
    let n = normalize(cr);
    let base = mesh.verts.len() as u32;
    mesh.verts.extend([a, b, c]);
    mesh.normals.extend([n, n, n]);
    mesh.tris.push([base, base + 1, base + 2]);
}

/// LOT 27 knight spine stations (follow-up 2026-12-30): centreline
/// (forward, z) with semi-axes (a lateral, b along the in-plane
/// perpendicular B = (-tz, tf) of the neighbouring-station
/// tangent), in mm, White facing +Y. Redrawn and verified in
/// SolidCraft from the owner's black Staunton reference (zero real
/// interferences; head forward advance +21 at the station tips,
/// top at the cone ear tips). The muzzle thins steadily from S5
/// (a=8) to S10 (a=1.5).
const KNIGHT_SPINE: &[(f32, f32, f32, f32)] = &[
    // (forward, z, a lateral, b longitudinal)
    (-9.0, 4.0, 9.5, 10.0),  // S0 neck base (inside the turned base)
    (-8.0, 14.0, 9.0, 9.5),  // S1
    (-5.0, 24.0, 8.0, 9.0),  // S2
    (-1.0, 32.0, 9.5, 9.5),  // S3 jaw/cheek widest
    (2.0, 39.0, 8.5, 9.0),   // S4 poll rising
    (6.0, 43.0, 8.0, 8.5),   // S5 poll/forehead top
    (11.0, 41.0, 7.0, 8.0),  // S6 forehead
    (15.0, 37.0, 6.0, 7.0),  // S7 nasal bone
    (18.0, 33.0, 5.2, 6.0),  // S8 thin muzzle (lateral width 10.4)
    (19.5, 31.0, 3.5, 4.5),  // S9 muzzle front
    (20.5, 30.0, 1.5, 2.0),  // S10 muzzle tip cap ring
];

/// Spine tangent (unit, in the (fwd, z) plane) at station `i`:
/// central difference of the neighbouring stations, one-sided at
/// the ends (SolidCraft frame definition).
fn knight_spine_tangent(stations: &[(f32, f32, f32, f32)], i: usize) -> [f32; 2] {
    let n = stations.len();
    let (a, b) = if i == 0 {
        (0, 1)
    } else if i + 1 >= n {
        (n - 2, n - 1)
    } else {
        (i - 1, i + 1)
    };
    let d = [
        stations[b].0 - stations[a].0,
        stations[b].1 - stations[a].1,
    ];
    let l = (d[0] * d[0] + d[1] * d[1]).sqrt().max(1e-6);
    [d[0] / l, d[1] / l]
}

/// LOT 27 chamfered-rectangle loft along a spine: each station
/// (fwd, z, a, b) becomes an 8-point chamfered rectangle in the
/// frame (world X lateral, B = (-tz, tf) in the (fwd, z) plane),
/// corner cut `chamfer` mm: points (+-a, +-(b-c)) and
/// (+-(a-c), +-b) in (lateral, along-B) order around the ring.
/// Consecutive rings are stitched with faceted quad strips
/// ([`push_flat_tri`], so the head reads carved/square, never
/// organic); both ends are closed with centroid-fan caps (the
/// last station is tiny, so its fan reads as the muzzle tip).
/// Counts for R stations: strip tris 16*(R-1), cap tris 16,
/// total 16R tris (176 for the 11 knight stations, minus the
/// 4 zero-area facets skipped by [`push_flat_tri`] at S10,
/// where a=1.5 < c makes the (+-(a-c), +-b) ring points
/// coincide at lat 0 — 172 for the knight), verts 3*tris.
/// Fewer than 2 stations
/// yields an empty mesh.
pub fn rect_loft(stations: &[(f32, f32, f32, f32)], chamfer: f32) -> Mesh {
    let mut mesh = Mesh::default();
    let r_count = stations.len();
    if r_count < 2 {
        return mesh;
    }
    let mut rings: Vec<Vec<[f32; 3]>> = Vec::with_capacity(r_count);
    for i in 0..r_count {
        let (f, z, a, b) = (
            stations[i].0,
            stations[i].1,
            stations[i].2,
            stations[i].3,
        );
        let t = knight_spine_tangent(stations, i);
        // B in 3D: (0, -tz, tf) — in the (fwd, z) plane.
        let b_axis = [0.0, -t[1], t[0]];
        let c = chamfer.min(a).min(b);
        let ring2d: [(f32, f32); 8] = [
            (a, b - c),
            (a - c, b),
            (-(a - c), b),
            (-a, b - c),
            (-a, -(b - c)),
            (-(a - c), -b),
            (a - c, -b),
            (a, -(b - c)),
        ];
        let mut ring = Vec::with_capacity(8);
        for (lat, along) in ring2d {
            ring.push([
                lat,
                f + b_axis[1] * along,
                z + b_axis[2] * along,
            ]);
        }
        rings.push(ring);
    }
    // Faceted strips between consecutive rings.
    for w in 0..r_count - 1 {
        let (ra, rb) = (&rings[w], &rings[w + 1]);
        for j in 0..8 {
            let jn = (j + 1) % 8;
            push_flat_tri(&mut mesh, ra[j], rb[j], rb[jn]);
            push_flat_tri(&mut mesh, ra[j], rb[jn], ra[jn]);
        }
    }
    // End caps: fan from the station centre (convex rings).
    for (w, flip) in [(0usize, false), (r_count - 1, true)] {
        let s = stations[w];
        let center = [0.0, s.0, s.1];
        let ring = &rings[w];
        for j in 0..8 {
            let jn = (j + 1) % 8;
            if flip {
                push_flat_tri(&mut mesh, center, ring[jn], ring[j]);
            } else {
                push_flat_tri(&mut mesh, center, ring[j], ring[jn]);
            }
        }
    }
    mesh
}

/// LOT 26 cone, reintroduced faceted for the LOT 27 loft ears:
/// pointed spike from a base disc at `base_center` (radius
/// `radius`, in the plane perpendicular to the unit `dir`) to the
/// apex `base_center + dir * height`. Flat-shaded via
/// [`push_flat_tri`]; counts per cone: `2 * segments` triangles
/// (side fan + base fan).
pub fn cone_mesh(
    base_center: [f32; 3],
    dir: [f32; 3],
    radius: f32,
    height: f32,
    segments: u32,
) -> Mesh {
    let segments = (segments as usize).max(3);
    let dir = normalize(dir);
    let helper = if dir[0].abs() < 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let u = normalize(cross(dir, helper));
    let w = cross(u, dir);
    let apex = add(base_center, scale(dir, height));
    let mut ring: Vec<[f32; 3]> = Vec::with_capacity(segments);
    for j in 0..segments {
        let a = std::f32::consts::TAU * j as f32 / segments as f32;
        ring.push(add(
            base_center,
            add(scale(u, radius * a.cos()), scale(w, radius * a.sin())),
        ));
    }
    let mut mesh = Mesh::default();
    for j in 0..segments {
        let jn = (j + 1) % segments;
        push_flat_tri(&mut mesh, ring[j], ring[jn], apex);
        push_flat_tri(&mut mesh, base_center, ring[jn], ring[j]);
    }
    mesh
}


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

/// LOT 29: one point of loft station `i`'s chamfered ring at
/// (lateral, along-B) coordinates, using the same frame as
/// [`rect_loft`] (tangent from neighbouring stations, B =
/// (-tz, tf) in the (fwd, z) plane). Shared by the nostril
/// placement below and its test so both read the shipped loft
/// geometry, never hand-copied numbers.
fn knight_ring_point(station: usize, lat: f32, along: f32) -> [f32; 3] {
    let (f, z, _a, _b) = KNIGHT_SPINE[station];
    let t = knight_spine_tangent(KNIGHT_SPINE, station);
    let b_axis = [0.0, -t[1], t[0]];
    [
        lat,
        f + b_axis[1] * along,
        z + b_axis[2] * along,
    ]
}

/// LOT 29 flush nostril placement (owner report 2026-12-30: two
/// black balls detached from the knight's body): the old r1.4
/// spheres at (±5, fwd 18.3, z 28) floated in air — their centres
/// sit 2.17 mm from the nearest loft surface (S9 ring corner
/// (±3.5, 17.58, 29.4)), a 0.77 mm gap past the sphere surface,
/// because the loft has no surface at (±5, z 28) (S8 at x=±5.2
/// spans z 30.6..35.4; S9 narrows to a=3.5). The discs instead
/// lie on the real muzzle surface: the S9->S10 lateral quad
/// (ring points 7/0 of both stations, chamfer 2.0 as built),
/// centred at its bilinear centre — exactly (±2.5, 20.0, 30.5)
/// for the shipped spine — with the axis along the quad's
/// outward normal (±0.576, 0.533, -0.620). Returns
/// (centre, outward normal) for the given side sign.
fn knight_nostril_placement(side: f32) -> ([f32; 3], [f32; 3]) {
    let s = if side < 0.0 { -1.0 } else { 1.0 };
    // Ring points 7 = (a, -(b-c)) and 0 = (a, b-c) of S9/S10, with
    // the builder's chamfer rule c = min(2.0, a, b).
    let pt = |station: usize, plus: bool| {
        let (_f, _z, a, b) = KNIGHT_SPINE[station];
        let c = 2.0f32.min(a).min(b);
        knight_ring_point(station, s * a, if plus { b - c } else { -(b - c) })
    };
    let a9 = pt(9, false);
    let b9 = pt(9, true);
    let b10 = pt(10, true);
    let a10 = pt(10, false);
    let centre = [
        (a9[0] + b9[0] + b10[0] + a10[0]) / 4.0,
        (a9[1] + b9[1] + b10[1] + a10[1]) / 4.0,
        (a9[2] + b9[2] + b10[2] + a10[2]) / 4.0,
    ];
    // Quad diagonals crossed give the face normal; orient it to
    // the placement side (+x for the right disc).
    let d1 = sub(b10, a9);
    let d2 = sub(a10, b9);
    let mut n = cross(d1, d2);
    if n[0] * s < 0.0 {
        n = scale(n, -1.0);
    }
    (centre, normalize(n))
}

/// LOT 29 minimal orientable cylinder/disc for the flush
/// nostrils: a flat disc of `radius` centred on `centre` (a point
/// on the host surface), axis along `normal`, front face
/// `front` mm proud of the surface along the normal, back face
/// `back` mm embedded behind it. Faceted via [`push_flat_tri`]
/// with outward windings (front fan normal = `normal`); counts
/// per disc: `segments` front + `segments` back + `2*segments`
/// side triangles (40 at 10 segments).
fn disc_mesh(
    centre: [f32; 3],
    normal: [f32; 3],
    radius: f32,
    front: f32,
    back: f32,
    segments: u32,
) -> Mesh {
    let segments = (segments as usize).max(3);
    let dir = normalize(normal);
    let helper = if dir[2].abs() < 0.9 {
        [0.0, 0.0, 1.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let u = normalize(cross(dir, helper));
    let w = cross(u, dir);
    let cf = add(centre, scale(dir, front));
    let cb = add(centre, scale(dir, -back));
    let rim = |depth: f32, j: usize| {
        let a = std::f32::consts::TAU * j as f32 / segments as f32;
        add(
            centre,
            add(
                scale(dir, depth),
                add(scale(u, radius * a.cos()), scale(w, radius * a.sin())),
            ),
        )
    };
    let mut mesh = Mesh::default();
    for j in 0..segments {
        let jn = (j + 1) % segments;
        // Front fan (outward +dir), back fan (outward -dir) and
        // the side strip (outward radial) — windings checked
        // against (u, w, dir) with u x w = -dir.
        push_flat_tri(&mut mesh, cf, rim(front, jn), rim(front, j));
        push_flat_tri(&mut mesh, cb, rim(-back, j), rim(-back, jn));
        push_flat_tri(&mut mesh, rim(front, j), rim(-back, jn), rim(-back, j));
        push_flat_tri(&mut mesh, rim(front, j), rim(front, jn), rim(-back, jn));
    }
    mesh
}

/// Classic Staunton knight head (LOT 27 follow-up, loft design):
/// [`KNIGHT_SPINE`] swept as chamfered-rectangle rings
/// ([`rect_loft`], chamfer 2.0) plus two cone ears, four inset
/// mane spheres and the dark eye/nostril details, in White
/// orientation (muzzle toward +Y). Counts: loft 172 triangles
/// (176 minus 4 zero-area facets at S10), ears 2 cones x 20
/// (10 segments), mane 4 spheres (r3.6) x 60, eyes 2 spheres
/// (r1.9) x 60, nostrils 2 flush discs (r1.3) x 40 (LOT 29) —
/// 652 triangles for the head mesh (844 with the dia.-32 turned
/// base). Black
/// is the exact per-index y-mirror of White:
/// positions negated, triangle winding swapped, normals
/// recomputed (faceted body vertices belong to a single triangle
/// each, so recompute preserves the per-face look).
pub fn knight_head_mesh(white: bool) -> Mesh {
    let mut mesh = rect_loft(KNIGHT_SPINE, 2.0);

    // Ears: two distinct cones r3.6 x h9.5 on the poll, bases at
    // (+-5.5, fwd -1, z 44), axis tilted back and outward
    // (dir (+-0.18, -0.30, +1) normalized by cone_mesh); tips at
    // z ~= 53.0 — the topmost points of the piece.
    for sx in [-5.5f32, 5.5] {
        let dir = normalize([if sx < 0.0 { -0.18 } else { 0.18 }, -0.30, 1.0]);
        mesh.append(&cone_mesh([sx, -1.0, 44.0], dir, 3.6, 9.5, 10));
    }

    // Mane: r3.6 (non-dark detail) spheres centred on x = 0 along
    // the crest at S0..S3, offset back by (b - 1.5) from each
    // station centre so they sit inset in the dorsal surface —
    // bumps in the crest line, not protruding beads. The lowest
    // sphere reaches fwd -21.1, the backward extreme of the head.
    for &(f, z, _a, b) in &KNIGHT_SPINE[..4] {
        mesh.append(&detail_sphere_mesh([0.0, f - b + 1.5, z + 1.0], 3.6));
    }

    // Eyes: dark spheres r1.9 at x = +/-7.9 (LOT 29: sunk 0.5 mm
    // from the LOT 27 +/-8.4 — the loft head at S5 has lateral
    // semi-axis a=8, so the old centres sat 0.4 mm OUTSIDE the
    // side plane and the spheres domed 2.3 mm proud, more than a
    // hemisphere, reading as balls stuck on the head; centred
    // 0.1 mm inside the plane they now protrude 1.8 mm as proper
    // domes; lateral extent 9.8).
    for sx in [-7.9f32, 7.9] {
        let mut eye = detail_sphere_mesh([sx, 8.0, 43.0], 1.9);
        eye.vert_colors = vec![DARK_DETAIL_COLOR; eye.verts.len()];
        mesh.append(&eye);
    }

    // Nostrils (LOT 29): flush dark discs r1.3 on the S9->S10
    // lateral muzzle quad — front face 0.3 mm proud of the
    // surface along its normal (0.56 mm in pure forward
    // components), back embedded 0.8 mm — replacing the r1.4
    // spheres that floated 0.77 mm clear of the muzzle (see
    // `knight_nostril_placement`). They read as dark spots on
    // the muzzle's front-side corners, never as detached balls.
    for sx in [-1.0f32, 1.0] {
        let (centre, normal) = knight_nostril_placement(sx);
        let mut nose = disc_mesh(centre, normal, 1.3, 0.3, 0.8, 10);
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

/// Slimmer dia.-32 turned knight base (SolidCraft v3, LOT 27
/// follow-up): radius 16, same 192 triangles at 24 segments.
const KNIGHT_BASE_PROFILE: &[(f32, f32)] = &[
    (0.0, 0.0),
    (16.0, 0.0),
    (16.0, 3.5),
    (12.5, 6.5),
    (11.0, 9.0),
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
/// arrow with a dashed shaft and a solid head (LOT 28, as in 2D).
/// The kind travels with the arrow because the caller may send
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

/// LOT 28 dashed thinking-arrow pattern, in world millimetres along
/// the shaft (anchored to the board plane: it neither grows with zoom
/// nor rotates with the camera). Derived from the 2D pattern in
/// `src/ui/simplechess.slint` (`stroke-dash-array: [9px, 6px]`,
/// literal screen pixels): over the 400 mm field that is
/// 9/board_px*400 mm of dash and 6/board_px*400 mm of gap — about
/// 7-11 mm / 5-8 mm across the usual board sizes (318 px at the
/// minimum window to ~500 px at a 1240 px window). The round world
/// values 10 mm / 7 mm (the top of that range) stay legible in 3D,
/// where perspective foreshortening shrinks dashes pointing along
/// the view direction.
const ARROW_DASH_MM: f32 = 10.0;
const ARROW_GAP_MM: f32 = 7.0;
/// Shaft start offset past the source square center (mm along dir).
const ARROW_SHAFT_START_MM: f32 = 3.0;
/// Head length along dir (mm): the shaft ends this far before the tip.
const ARROW_HEAD_LEN_MM: f32 = 16.0;

/// Shaft segments of one arrow (LOT 28): along-dir intervals
/// `[start, end]` in mm from the source square center. A solid Hint
/// shaft is a single segment `[3, len - 16]`; a dashed Thinking shaft
/// is a run of [`ARROW_DASH_MM`] dashes (the last one truncated at
/// `len - 16`) separated by [`ARROW_GAP_MM`] gaps, starting with a
/// dash at the tail — the gaps are simply not drawn, so the head
/// stays solid and the pattern ends cleanly at the head base.
/// Degenerate/non-finite lengths yield no segments (never a panic),
/// and any positive shaft length yields at least one (truncated)
/// dash, so even the shortest arrow keeps a visible shaft piece.
fn arrow_shaft_segments(len: f32, kind: ArrowKind) -> Vec<(f32, f32)> {
    if !len.is_finite() {
        return Vec::new();
    }
    let start = ARROW_SHAFT_START_MM;
    let end = len - ARROW_HEAD_LEN_MM;
    if end <= start {
        return Vec::new();
    }
    if kind == ArrowKind::Hint {
        return vec![(start, end)];
    }
    let mut segments = Vec::new();
    let mut s = start;
    while s < end {
        let e = (s + ARROW_DASH_MM).min(end);
        segments.push((s, e));
        if e >= end {
            break;
        }
        s = e + ARROW_GAP_MM;
    }
    segments
}

/// World geometry of one arrow (LOT 20A fix): the shaft and head
/// translations are anchored at the SOURCE square center — the pre-fix
/// code emitted `dir * offset` from the board origin, displacing every
/// arrow (tip included) by `-from_center`. The tip lands exactly on
/// the target square center and the shaft starts 3 mm past the source
/// center; both float at z 24.5..28.5 over the square-top plane.
/// LOT 28: the shaft is exposed as `shaft_segments` (see
/// [`arrow_shaft_segments`]); both backends (software rasterizer and
/// wgpu `push_mesh`) draw exactly those segments with the shared
/// `arrow_shaft` box mesh, so CPU and GPU arrows can never differ.
/// `tip`/`tail` are read by the geometry test (production draws from
// the segment poses/head_base), same diagnostic situation as
// `project_square_center`.
#[allow(dead_code)]
struct ArrowGeom {
    /// Source square center (x, y): segment offsets are measured
    /// from here along `dir`.
    from_center: [f32; 2],
    /// Shaft dash intervals `[start, end]` in mm along `dir` from
    /// `from_center` (one continuous interval for a Hint arrow).
    shaft_segments: Vec<(f32, f32)>,
    /// Head prism origin (world): prism local x in [0, 16] along dir.
    head_base: [f32; 3],
    /// Direction unit vector (x, y).
    dir: [f32; 2],
    /// Tip point (x, y) — exactly the target square center.
    tip: [f32; 2],
    /// Shaft start point (x, y) = source center + dir * 3.
    tail: [f32; 2],
}

impl ArrowGeom {
    /// World pose of one shaft segment: box center (z = arrow mid
    /// height) and half-length along `dir`. Shared by both backends
    /// so their shaft placement is identical by construction.
    fn shaft_segment_pose(&self, segment: (f32, f32)) -> ([f32; 3], f32) {
        let mid = (segment.0 + segment.1) * 0.5;
        let half_len = ((segment.1 - segment.0) * 0.5).max(0.0);
        (
            [
                self.from_center[0] + self.dir[0] * mid,
                self.from_center[1] + self.dir[1] * mid,
                26.5,
            ],
            half_len,
        )
    }
}

fn arrow_geometry(from: Square, to: Square, kind: ArrowKind) -> Option<ArrowGeom> {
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
    Some(ArrowGeom {
        from_center: [ax, ay],
        shaft_segments: arrow_shaft_segments(len, kind),
        head_base: [
            ax + ux * (len - ARROW_HEAD_LEN_MM),
            ay + uy * (len - ARROW_HEAD_LEN_MM),
            26.5,
        ],
        dir: [ux, uy],
        tip: [bx, by],
        tail: [ax + ux * ARROW_SHAFT_START_MM, ay + uy * ARROW_SHAFT_START_MM],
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
    /// LOT 27 perf: preview quality while an orbit drag is in
    /// flight (default false at every existing call site). On
    /// means no planar-reflection pass and single-tap shadow
    /// sampling on either backend; geometry, picking and
    /// projection are unchanged. The UI sets it only while the
    /// pointer is pressed and travelling; the settled frame
    /// after release always renders at full quality.
    pub preview: bool,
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
                // LOT 27 preview: no reflection pass while dragging.
                reflections: params.reflections && !params.preview,
                preview: params.preview,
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
            shadow_1tap: effects.preview,
            ..RasterFx::none()
        };
        let piece_fx = RasterFx {
            shadow: shadow_owned.as_ref(),
            shadow_1tap: effects.preview,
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
                    shadow_1tap: board_fx.shadow_1tap,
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
            let Some(geom) = arrow_geometry(arrow.from, arrow.to, arrow.kind) else {
                continue;
            };
            let mat = match arrow.kind {
                ArrowKind::Hint => &ARROW_GREEN_MAT,
                ArrowKind::Thinking => &ARROW_YELLOW_MAT,
            };
            let rot = geom.dir[1].atan2(geom.dir[0]);
            // Shaft: x' in [3, len - 16], 10 wide, 4 tall, z 24.5..28.5.
            // LOT 28: a Hint shaft is one continuous segment; a
            // Thinking shaft is its dashed segments (gaps skipped),
            // all anchored on the board plane via `shaft_segment_pose`.
            for &segment in &geom.shaft_segments {
                let (center, half_len) = geom.shaft_segment_pose(segment);
                if half_len <= 0.05 {
                    continue;
                }
                Self::rasterize(
                    &mut self.zbuf,
                    self.width,
                    &self.arrow_shaft,
                    mat,
                    [half_len, 5.0, 2.0],
                    rot,
                    center,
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
                        .map(|sm| sm.sample(p, n, fx.shadow_1tap))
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
                        // LOT 27/29 analytic env reflection: the
                        // view reflected about the normal samples
                        // the sky/ground gradient + warm strip
                        // (`env_reflection`), weighted by the
                        // Schlick Fresnel (F0 = f0c, the same tint
                        // as the specular term), the LOT 29 albedo
                        // tint `(0.35 + 0.65 * alb[c])` per channel
                        // (reflections darken with dark bases
                        // instead of staying white), the
                        // per-material env factor (0 on
                        // tiles/base/arrows) and the shadow factor
                        // like spec/rim. Skipped in the
                        // flat_lambert reflection pass, so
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
                                col[c] += env_col[c]
                                    * (0.35 + 0.65 * alb[c])
                                    * fres
                                    * mat.env
                                    * shadow;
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
            preview: false,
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
        // LOT 27 loft assertion change: the lofted muzzle ring
        // corners reach forward ~23.0 mm (diagonal b-axis at
        // S8/S9; station tips reach fwd 20.5; LOT 29 nostril
        // discs sit on the S9->S10 quad at fwd <= 21.3)
        // and the two cone ear tips top out at z ~53.0 (the LOT 26
        // loft had its muzzle in (18, 20.5] and cone ear tips at
        // z ~= 51.1).
        let fwd_max = head_w
            .verts
            .iter()
            .map(|v| v[1])
            .fold(f32::MIN, f32::max);
        assert!(
            fwd_max > 22.5 && fwd_max <= 23.2,
            "loft muzzle ring corners should reach (22.5, 23.2], got {fwd_max}"
        );
        assert!(head_b.verts.iter().any(|v| v[1] < -15.0));
        let z_max = head_w
            .verts
            .iter()
            .map(|v| v[2])
            .fold(f32::MIN, f32::max);
        assert!(
            z_max > 52.8 && z_max <= 53.2,
            "cone ear tips should top out at z ~53, got {z_max}"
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
    fn rect_loft_builder_counts_caps_and_facets() {
        // LOT 27 loft follow-up: chamfered-rectangle rings swept
        // along the spine. Documented counts for R=11 stations:
        // strip tris 2*8*(R-1) = 160 + cap fans 16 = 176, minus
        // 4 zero-area facets at S10 (a=1.5 < chamfer 2.0 makes
        // the (+-(a-c), +-b) points coincide at lat 0; skipped by
        // push_flat_tri) = 172 tris, faceted verts = 3 * tris.
        // Both end caps are closed (S10 cap centre present, no
        // degenerate facets emitted).
        let m = rect_loft(KNIGHT_SPINE, 2.0);
        assert_eq!(m.tris.len(), 172);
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
            let (p, q, r) = (m.verts[*a as usize], m.verts[*b as usize], m.verts[*c as usize]);
            let n = cross(sub(q, p), sub(r, p));
            let area2 = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            assert!(area2 > 1e-4, "degenerate loft facet at {p:?} {q:?} {r:?}");
        }
        // S10 cap centre (station centre verbatim) is present.
        assert!(
            m.verts
                .iter()
                .any(|v| v[0].abs() < 1e-6 && (v[1] - 20.5).abs() < 1e-4 && (v[2] - 30.0).abs() < 1e-4),
            "S10 cap centre missing"
        );
        // Loft-only extremes: top corner at S5 (z ~51.3) and the
        // diagonal ring corners reaching fwd ~23.0 at S9.
        let z_max = m.verts.iter().map(|v| v[2]).fold(f32::MIN, f32::max);
        assert!(z_max > 51.1 && z_max < 51.5, "loft top {z_max} != ~51.3 (S5 corner)");
        let f_max = m.verts.iter().map(|v| v[1]).fold(f32::MIN, f32::max);
        assert!(f_max > 22.7 && f_max < 23.2, "loft forward {f_max} != ~23.0 (S9 corner)");
        // Degenerate input yields an empty mesh (documented).
        assert!(rect_loft(&KNIGHT_SPINE[..1], 2.0).tris.is_empty());
    }

    #[test]
    fn knight_head_loft_bbox_ears_mirror_and_dark_details() {
        // LOT 27 loft knight: budget, ears, thin muzzle, exact
        // mirror, dark eyes/nostrils. Whole piece incl. dia.-32
        // turned base.
        let head_w = knight_head_mesh(true);
        let head_b = knight_head_mesh(false);
        let piece_w = piece_mesh(PieceKind::Knight, true);
        let piece_b = piece_mesh(PieceKind::Knight, false);

        // Triangle budget (documented design count: base 192 +
        // head 652 = 844; head = loft 172 + cones 2x20 + mane
        // 4x60 + eyes 2x60 + nostrils 2x40 flush discs, LOT 29).
        for (name, m) in [
            ("head_w", &head_w),
            ("head_b", &head_b),
            ("piece_w", &piece_w),
            ("piece_b", &piece_b),
        ] {
            let lo = if name.starts_with("head") { 500 } else { 700 };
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
        assert_eq!(head_w.tris.len(), 652);
        assert_eq!(piece_w.tris.len(), head_w.tris.len() + 192);
        assert_eq!(piece_w.tris.len(), 844);

        // Two distinct cone ears: apex-region vertices above the
        // poll on BOTH sides (apex at (+-7.11, fwd -3.69, z 52.97)),
        // and they are the topmost points of the head.
        let z_max = head_w
            .verts
            .iter()
            .map(|v| v[2])
            .fold(f32::MIN, f32::max);
        assert!(
            z_max > 52.8 && z_max <= 53.2,
            "ear tips should top out at z ~53.0, got {z_max}"
        );
        for sign in [-1.0f32, 1.0] {
            assert!(
                head_w
                    .verts
                    .iter()
                    .any(|v| v[2] > 52.0 && v[0] * sign >= 4.0),
                "cone ear apex missing on side {sign}"
            );
        }

        // Thin muzzle: every S8 ring point (recomputed with the
        // builder's frame) is present in the head mesh, and the
        // S8 lateral width 2*a = 10.4 <= 11 mm.
        let (sf, sz, sa, sb) = KNIGHT_SPINE[8];
        assert!(2.0 * sa <= 11.0, "S8 width {} > 11", 2.0 * sa);
        let t = knight_spine_tangent(KNIGHT_SPINE, 8);
        let (bf, bz) = (-t[1], t[0]);
        let c = 2.0f32;
        for (lat, along) in [
            (sa, sb - c),
            (sa - c, sb),
            (-(sa - c), sb),
            (-sa, sb - c),
            (-sa, -(sb - c)),
            (-(sa - c), -sb),
            (sa - c, -sb),
            (sa, -(sb - c)),
        ] {
            let want = [lat, sf + bf * along, sz + bz * along];
            assert!(
                head_w.verts.iter().any(|v| (0..3).all(|k| (v[k] - want[k]).abs() < 1e-3)),
                "S8 ring point {want:?} missing from the loft head"
            );
        }

        // Footprint/height vs the 50 mm square, per color with the
        // forward axis applied. Bounds are the measured vertex
        // extremes (documented deviations from the headline
        // SolidCraft numbers in the comments):
        // - forward head max ~22.96: the diagonal b-axis ring
        //   CORNERS at S8/S9 (station tips reach fwd 20.5, ring
        //   corners overshoot along B); bound asserted <=23.2.
        // - backward head min ~-21.1: the lowest inset mane
        //   sphere at S0 (centre fwd -17.5, r3.6); bound >= -22.
        // - whole piece |x| = 16 (dia.-32 base radius).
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
            assert!(hf <= 23.2 && hf > 22.5, "head forward {hf} outside (22.5, 23.2]");
            assert!(hb >= -22.0 && hb <= -20.5, "head backward {hb} outside [-22, -20.5]");
            assert!(hz <= 53.2 && hz > 52.8, "head height {hz} outside [52.8, 53.2]");
            let (x_max, pf, pb, pz) = {
                let (f, b, z) = bounds(piece);
                (piece.verts.iter().map(|v| v[0].abs()).fold(0.0f32, f32::max), f, b, z)
            };
            assert!(x_max <= 16.5, "piece |x| {x_max} > 16.5");
            assert!(
                (x_max - 16.0).abs() < 1e-3,
                "piece |x| {x_max} should be the dia.-32 base radius 16"
            );
            assert!(pf <= 23.2 && pf > 22.5, "piece forward {pf} outside (22.5, 23.2]");
            assert!(pb >= -22.0 && pb <= -20.5, "piece backward {pb} outside [-22, -20.5]");
            assert!(pz <= 53.2 && pz > 52.8, "piece height {pz} outside [52.8, 53.2]");
            // No overlap at startpos: muzzle advance ~21-23 mm is
            // well below the 50 mm square step to the pawn ahead.
            assert!(hf < 25.0, "head must stay within its own square half");
        }
        // Head lateral extent: loft rings reach a=9.5 (S0/S3);
        // the dark eye domes protrude to 9.8 (|x| = 7.9 + r1.9,
        // LOT 29 sunk centres), still inside the dia.-32 base
        // footprint.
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
            (profile_x_max - 9.5).abs() < 1e-3,
            "loft max semi-axis {profile_x_max} != 9.5 (S0/S3)"
        );
        assert!(
            head_x_max > 9.5 && head_x_max <= 10.5,
            "eye domes should protrude slightly past the rings, got {head_x_max}"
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

        // Dark details at the LOT 29 positions: eyes (r1.9 at
        // |x| 7.9, fwd 8, z 43 — sunk 0.5 mm so they dome 1.8 mm,
        // not more than a hemisphere, past the S5 side plane) and
        // nostrils (flush r1.3 discs on the S9->S10 muzzle quad,
        // replacing the r1.4 spheres at (±5, 18.3, 28) that
        // floated 0.77 mm clear of the loft), both sides, read
        // off the dark albedo.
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
            if v[0].abs() > 6.5 && v[2] > 40.0 {
                if v[0] < 0.0 {
                    eye_l = true;
                } else {
                    eye_r = true;
                }
            }
            if v[1] > 17.5 {
                if v[0] < -1.0 {
                    nose_l = true;
                } else if v[0] > 1.0 {
                    nose_r = true;
                }
            }
        }
        assert!(eye_l && eye_r, "dark eye vertices missing on a side");
        assert!(nose_l && nose_r, "dark nostril vertices missing on a side");

        // LOT 29 flush nostrils (owner report: two black balls
        // detached from the body): the discs lie on the S9->S10
        // lateral quad — centre (±2.5, 20.0, 30.5), outward
        // normal (±0.576, 0.533, -0.620) — front face 0.3 mm
        // proud along the normal (0.56 mm in pure forward
        // components, inside the +0.6 mm forward tolerance
        // against the quad plane), back embedded 0.8 mm. Every
        // dark nostril vertex must sit within that slab and the
        // r1.3 disc radius, and no dark vertex may remain near
        // the old floating sphere centres (±5, 18.3, 28) (their
        // centres were 2.17 mm from the loft surface, sphere
        // radius 1.4: a 0.77 mm air gap).
        for s in [-1.0f32, 1.0] {
            let (centre, normal) = knight_nostril_placement(s);
            assert!(
                (centre[0] - 2.5 * s).abs() < 0.05
                    && (centre[1] - 20.0).abs() < 0.05
                    && (centre[2] - 30.5).abs() < 0.05,
                "nostril centre {centre:?} != ({}, 20.0, 30.5)",
                2.5 * s
            );
            assert!(
                (normal[0] - 0.576 * s).abs() < 0.01
                    && (normal[1] - 0.533).abs() < 0.01
                    && (normal[2] + 0.620).abs() < 0.01,
                "nostril normal {normal:?} != ({}, 0.533, -0.620)",
                0.576 * s
            );
            let mut nostril_verts = 0usize;
            for (v, c) in head_w.verts.iter().zip(head_w.vert_colors.iter()) {
                if !dark(v, c) || v[1] <= 17.5 || v[2] > 40.0 || v[0] * s <= 0.0 {
                    continue;
                }
                nostril_verts += 1;
                let rel = sub(*v, centre);
                let offset = dot(rel, normal);
                assert!(
                    (-0.85..=0.35).contains(&offset),
                    "nostril vertex {v:?} offset {offset} outside [-0.85, 0.35] slab"
                );
                let radial = sub(rel, scale(normal, offset));
                let radial_len = dot(radial, radial).sqrt();
                assert!(
                    radial_len <= 1.35,
                    "nostril vertex {v:?} radial {radial_len} beyond disc r1.3"
                );
                let plane_y = centre[1]
                    - (normal[0] * (v[0] - centre[0]) + normal[2] * (v[2] - centre[2]))
                        / normal[1];
                assert!(
                    v[1] <= plane_y + 0.6 + 1e-4,
                    "nostril vertex {v:?} fwd {} beyond quad plane {} + 0.6",
                    v[1],
                    plane_y
                );
            }
            assert!(
                nostril_verts >= 12,
                "side {s}: only {nostril_verts} dark nostril vertices found"
            );
        }
        for sx in [-5.0f32, 5.0] {
            let old_centre = [sx, 18.3, 28.0];
            assert!(
                head_w
                    .verts
                    .iter()
                    .zip(head_w.vert_colors.iter())
                    .all(|(v, c)| !dark(v, c) || dot(sub(*v, old_centre), sub(*v, old_centre)) >= 1.4 * 1.4),
                "dark vertices still sit at the old floating nostril sphere ({old_centre:?})"
            );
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
                shadows: true,
                reflections: true,
                preview: false,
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
                preview: false,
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
            preview: false,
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
                preview: false,
            },
        );
        let off = render_with_effects(
            &board,
            cam,
            size,
            RenderEffects {
                shadows: true,
                reflections: false,
                preview: false,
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
                preview: false,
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
                    preview: false,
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
                preview: false,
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
                preview: false,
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
            // LOT 28: the kind changes only the shaft segmentation —
            // tail/tip/head/dir anchoring is kind-independent.
            for kind in [ArrowKind::Hint, ArrowKind::Thinking] {
                let geom = arrow_geometry(sq(f), sq(t), kind).expect("non-trivial arrow");
                let (ax, ay) = square_center_mm(sq(f));
                let (bx, by) = square_center_mm(sq(t));
                assert!(
                    (geom.from_center[0] - ax).abs() < 0.01
                        && (geom.from_center[1] - ay).abs() < 0.01,
                    "{f}->{t} from_center {:?} != source center ({ax}, {ay})",
                    geom.from_center
                );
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
                assert!(
                    (geom.shaft_segments[0].0 - 3.0).abs() < 0.01,
                    "{f}->{t} first shaft segment must start at the tail (offset 3)"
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
            // A solid Hint shaft reaches the head base exactly.
            let hint = arrow_geometry(sq(f), sq(t), ArrowKind::Hint).expect("hint arrow");
            assert_eq!(
                hint.shaft_segments.len(),
                1,
                "{f}->{t} hint shaft must be one continuous segment"
            );
            let (center, half_len) = hint.shaft_segment_pose(hint.shaft_segments[0]);
            let shaft_end = [
                center[0] + hint.dir[0] * half_len,
                center[1] + hint.dir[1] * half_len,
            ];
            assert!(
                (shaft_end[0] - hint.head_base[0]).abs() < 0.01
                    && (shaft_end[1] - hint.head_base[1]).abs() < 0.01,
                "{f}->{t} hint shaft end != head base"
            );
        }
        assert!(arrow_geometry(sq("e2"), sq("e2"), ArrowKind::Hint).is_none());
        assert!(arrow_geometry(sq("e2"), sq("e2"), ArrowKind::Thinking).is_none());
    }

    // LOT 28 (a): segmentation. A Thinking shaft alternates
    // ARROW_DASH_MM dashes with ARROW_GAP_MM gaps from the tail
    // (offset 3) to the head base (offset len - 16), with no overlap
    // and a dash first and last; the same from/to as a Hint is one
    // continuous segment. The head itself is never segmented.
    #[test]
    fn thinking_shaft_is_dashed_hint_shaft_is_continuous() {
        for (f, t) in [("e2", "e4"), ("a1", "h8"), ("b1", "c3"), ("e2", "e3")] {
            let (ax, ay) = square_center_mm(sq(f));
            let (bx, by) = square_center_mm(sq(t));
            let len = ((bx - ax).powi(2) + (by - ay).powi(2)).sqrt();
            let shaft_end = len - ARROW_HEAD_LEN_MM;
            let hint = arrow_geometry(sq(f), sq(t), ArrowKind::Hint).expect("hint arrow");
            assert_eq!(hint.shaft_segments.len(), 1, "{f}->{t} hint segments");
            assert!(
                (hint.shaft_segments[0].0 - ARROW_SHAFT_START_MM).abs() < 0.01
                    && (hint.shaft_segments[0].1 - shaft_end).abs() < 0.01,
                "{f}->{t} hint segment {:?} != [{ARROW_SHAFT_START_MM}, {shaft_end}]",
                hint.shaft_segments[0]
            );
            let think =
                arrow_geometry(sq(f), sq(t), ArrowKind::Thinking).expect("thinking arrow");
            // Same anchoring/head as the hint (only the shaft differs).
            assert_eq!(think.head_base, hint.head_base, "{f}->{t} head base");
            assert_eq!(think.tip, hint.tip, "{f}->{t} tip");
            assert_eq!(think.tail, hint.tail, "{f}->{t} tail");
            let segs = &think.shaft_segments;
            assert!(
                segs.len() >= 2,
                "{f}->{t} thinking shaft must be segmented, got {segs:?}"
            );
            assert!(
                (segs[0].0 - ARROW_SHAFT_START_MM).abs() < 0.01,
                "{f}->{t} first segment must be a dash starting at the tail"
            );
            for (i, &(s, e)) in segs.iter().enumerate() {
                let dash_len = e - s;
                assert!(
                    dash_len > 0.0 && dash_len <= ARROW_DASH_MM + 0.01 && e <= shaft_end + 0.01,
                    "{f}->{t} segment {i} [{s}, {e}] out of shaft bounds"
                );
                if i + 1 < segs.len() {
                    // Interior dashes are full-length, never truncated.
                    assert!(
                        (dash_len - ARROW_DASH_MM).abs() < 0.01,
                        "{f}->{t} interior dash {i} length {dash_len} != {ARROW_DASH_MM}"
                    );
                    let gap = segs[i + 1].0 - e;
                    assert!(
                        (gap - ARROW_GAP_MM).abs() < 0.01,
                        "{f}->{t} gap after dash {i} is {gap} != {ARROW_GAP_MM} \
                         (segments must not overlap)"
                    );
                }
            }
            // The last segment is a dash too: it either ends exactly
            // at the head base (truncated) or the next dash would
            // only start past the head base (then the trailing gap
            // runs into the solid head).
            let last_end = segs[segs.len() - 1].1;
            assert!(
                (last_end - shaft_end).abs() < 0.01
                    || last_end + ARROW_GAP_MM > shaft_end,
                "{f}->{t} last dash ends at {last_end}, before the head base \
                 {shaft_end} with room for another dash"
            );
        }
        // Exact pattern on the two reference arrows.
        let e2e4 = arrow_geometry(sq("e2"), sq("e4"), ArrowKind::Thinking).expect("e2e4");
        assert_eq!(
            e2e4.shaft_segments,
            vec![
                (3.0, 13.0),
                (20.0, 30.0),
                (37.0, 47.0),
                (54.0, 64.0),
                (71.0, 81.0),
            ],
            "e2e4 thinking dashes (len 100, shaft [3, 84])"
        );
        let a1h8 = arrow_geometry(sq("a1"), sq("h8"), ArrowKind::Thinking).expect("a1h8");
        assert_eq!(
            a1h8.shaft_segments.len(),
            28,
            "a1h8 thinking dashes (len ~495, shaft [3, ~479])"
        );
        assert_eq!(a1h8.shaft_segments[0], (3.0, 13.0));
        assert_eq!(a1h8.shaft_segments[27], (462.0, 472.0));
    }

    // LOT 28 (c): short arrows. Below one dash+gap period the shaft
    // is still one visible (truncated) dash; degenerate lengths
    // yield no segments and never panic or produce NaN.
    #[test]
    fn short_thinking_arrow_still_has_one_dash() {
        for len in [24.0f32, 26.0, 33.0, 36.0] {
            let segs = arrow_shaft_segments(len, ArrowKind::Thinking);
            assert_eq!(
                segs.len(),
                1,
                "len {len}: shaft {} mm is below one dash+gap period, want one dash",
                len - ARROW_HEAD_LEN_MM - ARROW_SHAFT_START_MM
            );
            assert!(
                (segs[0].0 - ARROW_SHAFT_START_MM).abs() < 0.01
                    && segs[0].1 > segs[0].0
                    && segs[0].0.is_finite()
                    && segs[0].1.is_finite(),
                "len {len}: segment {:?} must be a finite visible dash",
                segs[0]
            );
        }
        // The shortest real move distance (one square orthogonal):
        // e2e3 has a 31 mm shaft -> two dashes.
        let geom = arrow_geometry(sq("e2"), sq("e3"), ArrowKind::Thinking).expect("e2e3");
        assert_eq!(geom.shaft_segments, vec![(3.0, 13.0), (20.0, 30.0)]);
        for len in [f32::NAN, f32::INFINITY, 19.0, 10.0, 0.0, -5.0] {
            assert!(
                arrow_shaft_segments(len, ArrowKind::Thinking).is_empty(),
                "len {len} must yield no segments"
            );
            assert!(
                arrow_shaft_segments(len, ArrowKind::Hint).is_empty(),
                "len {len} must yield no hint segments"
            );
        }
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
    // LOT 28: the shaft is dashed now, but this coarse axis sampler
    // (2 px tolerance on a short knight move, where a gap center is
    // within tolerance of a dash edge) still expects yellow near
    // every sample; the exact dash/gap pixel discrimination is
    // asserted by `thinking_arrow_is_dashed_at_pixels_hint_stays_solid`.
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

    // LOT 28 (b): pixel-level dashing at 256 px. With pawns standing
    // on both end squares, the yellow thinking arrow is present at
    // every dash center and absent at every gap center along the
    // projected shaft axis, while a green hint arrow over the same
    // from/to is present at both sets of samples (solid shaft).
    // Sample points are derived from the geometry segments of test
    // (a), so the pixels must follow the shared segmentation.
    #[test]
    fn thinking_arrow_is_dashed_at_pixels_hint_stays_solid() {
        let board = Board::from_fen("7k/8/8/8/4P3/8/4P3/K7 w - - 0 1")
            .expect("pawns on e2 and e4");
        let size = 256u32;
        let geom = arrow_geometry(sq("e2"), sq("e4"), ArrowKind::Thinking)
            .expect("thinking geometry");
        let dash_centers: Vec<f32> = geom
            .shaft_segments
            .iter()
            .map(|&(s, e)| (s + e) * 0.5)
            .collect();
        let gap_centers: Vec<f32> = geom
            .shaft_segments
            .windows(2)
            .map(|w| (w[0].1 + w[1].0) * 0.5)
            .collect();
        assert_eq!(dash_centers.len(), 5, "e2e4 dash count");
        assert_eq!(gap_centers.len(), 4, "e2e4 gap count");
        let sample = |img: &[u8], offset: f32, yellow: bool| -> bool {
            let vp = viewport(Camera::default(), size);
            let (ax, ay) = square_center_mm(sq("e2"));
            // e2 -> e4 is +Y: the along-dir offset is a Y displacement.
            let (px, py) = project(&vp, [ax, ay + offset, 26.5]).expect("sample in front");
            let pred = |r: i32, g: i32, b: i32| {
                if yellow {
                    r > 150 && g > 110 && r > b + 60 && g > b + 50
                } else {
                    g > 100 && g > r + 25 && g > b + 10
                }
            };
            // Exact projected center pixel only (floor: pixel
            // (x, y) covers [x, x+1) x [y, y+1)): at 256 px a gap
            // projects to ~2 px along the view-compressed axis, so
            // any neighborhood search would hit the adjacent dash.
            for dy in 0i64..=0 {
                for dx in 0i64..=0 {
                    let (x, y) = (px.floor() as i64 + dx, py.floor() as i64 + dy);
                    if x < 0 || y < 0 || x >= size as i64 || y >= size as i64 {
                        continue;
                    }
                    let o = ((y as u32 * size + x as u32) * 4) as usize;
                    if pred(img[o] as i32, img[o + 1] as i32, img[o + 2] as i32) {
                        return true;
                    }
                }
            }
            false
        };
        let thinking = SceneParams {
            board: &board,
            size_px: size,
            arrows: &[Arrow {
                from: sq("e2"),
                to: sq("e4"),
                kind: ArrowKind::Thinking,
            }],
            ..default_params(&board)
        };
        let img = render(&thinking);
        for &off in &dash_centers {
            assert!(
                sample(&img, off, true),
                "thinking dash center at offset {off} mm must be yellow"
            );
        }
        for &off in &gap_centers {
            assert!(
                !sample(&img, off, true),
                "thinking gap center at offset {off} mm must NOT be yellow"
            );
        }
        let hint = SceneParams {
            arrows: &[Arrow {
                from: sq("e2"),
                to: sq("e4"),
                kind: ArrowKind::Hint,
            }],
            ..thinking
        };
        let img = render(&hint);
        for &off in dash_centers.iter().chain(gap_centers.iter()) {
            assert!(
                sample(&img, off, false),
                "hint shaft at offset {off} mm must be solid green"
            );
        }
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
        // LOT 29 final glass constants (owner reports
        // 2026-12-30): roughness 0.04/0.035 and metallic
        // 0.30/0.35 unchanged from LOT 27, specular scales
        // 2.1/2.4 unchanged, but rim 0.65 -> 0.45 (white) / 0.40
        // (black) and env factor 1.0 -> 0.55 (white) / 0.45
        // (black) to remove the white halo sewn onto the
        // silhouettes (PLAN §6.3; black rim trimmed a further
        // 0.05 because a shared 0.45 left the black contour
        // excess at -40%, short of the >= 45% target, while a
        // shared 0.40 cost the white highlights their >= 50%
        // retention — see the pixel-count comment below).
        for (name, mat, metallic, spec, env, rim) in [
            ("white", &WHITE_PIECE_MAT, 0.30, WHITE_SPEC_SCALE, 0.55, WHITE_RIM),
            ("black", &BLACK_PIECE_MAT, 0.35, BLACK_SPEC_SCALE, 0.45, BLACK_RIM),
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
                (mat.rim - rim).abs() < 1e-6,
                "{name} rim {} must be the LOT 29 value {rim}",
                mat.rim
            );
            assert!(
                (mat.spec_scale - spec).abs() < 1e-6 && mat.spec_scale > SPEC_SCALE,
                "{name} spec_scale {} must be {spec} (above legacy {SPEC_SCALE})",
                mat.spec_scale
            );
            assert!(
                (mat.env - env).abs() < 1e-6,
                "{name} env factor {} must be {env} (LOT 29)",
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
        // and no env term). LOT 29 (white rim 0.45, env 0.55 with
        // the albedo tint, darker sky/ground/strip) re-measured
        // on this machine with the final constants: 118
        // highlight / 21 core — the highlight count keeps 50.6%
        // of the LOT 27 value (the >=50% retention target),
        // while the near-white core falls to 12% because it was
        // rim+env stacking, i.e. the halo mechanism itself; the
        // specular-only highlights (spec scales/roughness
        // unchanged) remain, still well above the LOT 22 pre-env
        // 44/5. (A shared rim 0.40 was measured too: 102/16 —
        // 43.8% retention, below target — hence the black-only
        // rim trim documented above; the white material is
        // untouched by it.) Thresholds re-banded below keep the
        // same documented margin ratio under the new measured
        // values (never lowered silently).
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
            highlights >= 80,
            "glass highlight pixels too few: {highlights} (measured 118, LOT 27: 233)"
        );
        assert!(
            core >= 12,
            "glass highlight core missing: {core} (measured 21, LOT 27: 171)"
        );
    }

    #[test]
    fn env_reflection_gradient_strip_and_material_factors() {
        // LOT 27/29: the analytic env term `env_reflection(r)` —
        // sky/ground gradient over r.z plus a soft warm strip —
        // with the documented constants (identical in WGSL).
        // LOT 29 darkened them (sky [0.20, 0.25, 0.34], ground
        // [0.10, 0.08, 0.06], strip color x0.55) to kill the white
        // halo; the per-material factors (white 0.55 / black 0.45)
        // and the albedo tint live in the shading loop and are
        // asserted in `glass_pieces_have_sharp_highlight_and_rim`.
        // Straight up: pure sky plus the small strip contribution
        // (dot((0,0,1), stripDir) ~= 0.622, ^6 ~= 0.058, times the
        // LOT 29 strip color (0.55, 0.451, 0.319)).
        let up = env_reflection([0.0, 0.0, 1.0]);
        assert!(
            (up[0] - 0.232).abs() < 0.02 && (up[1] - 0.276).abs() < 0.02 && (up[2] - 0.358).abs() < 0.02,
            "env straight up {up:?} != sky+strip ~(0.232, 0.276, 0.358)"
        );
        // Straight down: pure warm-dark ground, no strip (dot < 0).
        let down = env_reflection([0.0, 0.0, -1.0]);
        assert!(
            (down[0] - 0.10).abs() < 1e-6 && (down[1] - 0.08).abs() < 1e-6 && (down[2] - 0.06).abs() < 1e-6,
            "env straight down {down:?} != ground (0.10, 0.08, 0.06)"
        );
        // Along the strip direction: gradient plus the full warm
        // strip (dot == 1); opposite it: gradient only. The strip
        // contribution must be clear and warm (red-dominant
        // boost, LOT 29 scaled: on ~= 0.73 red, boost ~= 0.61).
        let dir = normalize(ENV_STRIP_DIR);
        let on_strip = env_reflection(dir);
        let off_strip = env_reflection([-dir[0], -dir[1], -dir[2]]);
        assert!(
            on_strip[0] > 0.65 && on_strip[0] - off_strip[0] > 0.45,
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
    fn preview_render_skips_reflection_pass_and_keeps_picking() {
        // LOT 27 perf: preview quality (drag frames) runs no
        // reflection pass and keeps picking/projection identical
        // (same camera + size); geometry is untouched.
        let board = Board::startpos();
        let cam = Camera::default();
        let params = SceneParams {
            board: &board,
            size_px: 256,
            camera: cam,
            selected: None,
            last_move: None,
            dest_tints: &[],
            check_square: None,
            arrows: &[],
            shadows: true,
            reflections: true,
            preview: false,
        };
        let mut renderer = Renderer::new(256);
        let mut out = vec![0u8; 256 * 256 * 4];
        renderer.render_into(&params, &mut out);
        let passes_full = renderer.reflection_passes();
        assert_eq!(passes_full, 1, "full-quality frame must run one reflection pass");
        let preview_params = SceneParams {
            preview: true,
            ..params
        };
        renderer.render_into(&preview_params, &mut out);
        assert_eq!(
            renderer.reflection_passes(),
            passes_full,
            "preview frame must not run a reflection pass"
        );
        let opaque = out.chunks(4).filter(|p| p[3] > 0).count();
        assert!(opaque > 10_000, "preview frame must still draw the board: {opaque}");
        // Picking is camera/size math only: identical between the
        // preview and full-quality params at sample points.
        for &(px, py) in &[(128.0f32, 128.0f32), (64.0, 180.0), (200.0, 90.0)] {
            assert_eq!(
                pick_square(params.camera, 256, px, py),
                pick_square(preview_params.camera, 256, px, py),
                "preview changed picking at ({px},{py})"
            );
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
            shadows: true,
            reflections: true,
            preview: false,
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
                preview: false,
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
                preview: false,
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
        // LOT 27 perf extension: 768px software frame (the real
        // board size at a 1240px window) — cold (shadow miss) and
        // warm (shadow hit + reflection) timings, prints only.
        {
            let mut big = Renderer::new(768);
            big.gpu_pref = BackendPref::Software;
            let params768 = SceneParams {
                size_px: 768,
                ..params
            };
            let mut out768 = vec![0u8; 768 * 768 * 4];
            let tb0 = Instant::now();
            big.render_into(&params768, &mut out768);
            println!(
                "render 768px (release, software cold): {:.1} ms (shadow_generations={})",
                tb0.elapsed().as_secs_f64() * 1000.0,
                big.shadow_map_generations()
            );
            let tb1 = Instant::now();
            big.render_into(&params768, &mut out768);
            println!(
                "render 768px (release, software warm: shadow hit+reflection): {:.1} ms (reflection_passes={})",
                tb1.elapsed().as_secs_f64() * 1000.0,
                big.reflection_passes()
            );
            // LOT 27 preview quality at 768px (drag frames): no
            // reflection pass, single-tap shadows; shadow map is
            // already cached (same FEN), so this is the warm cost.
            let params768_preview = SceneParams {
                preview: true,
                ..params768
            };
            let passes_before = big.reflection_passes();
            let tb2 = Instant::now();
            big.render_into(&params768_preview, &mut out768);
            println!(
                "render 768px (release, software warm preview: 1-tap shadows, no reflection): {:.1} ms (reflection_passes {}->{})",
                tb2.elapsed().as_secs_f64() * 1000.0,
                passes_before,
                big.reflection_passes()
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
                    preview: false,
                },
            );
            let sw_off = render_with_effects(
                &pawn,
                cam20,
                512,
                RenderEffects {
                    shadows: true,
                    reflections: false,
                    preview: false,
                },
            );
            let (on_red, _, _) = mean_at_points(&sw_on, cam20, 512, &roi);
            let (off_red, _, _) = mean_at_points(&sw_off, cam20, 512, &roi);
            println!(
                "reflection ROI red (el20, 512px): gpu={gpu_red:.1} software-on={on_red:.1} software-off={off_red:.1}"
            );
        }
        // LOT 29 perf extension: size table 512/768/900 x
        // software-full / software-preview (drag frames) / wgpu,
        // min of 3 reps after one warm-up frame each (prints
        // only; the drag-frame budget question is whether the
        // 768px preview frame stays under ~33 ms — the real
        // board size at a 1240px window is ~751px). Also times
        // the per-frame host buffer allocation + SharedPixel-
        // Buffer copy the UI upload pays today (hypothesis:
        // reuse only pays if this is measurable).
        for size in [512u32, 768, 900] {
            let psize = SceneParams {
                size_px: size,
                ..params
            };
            let psize_preview = SceneParams {
                preview: true,
                ..psize
            };
            let mut out_sz = vec![0u8; (size as usize) * (size as usize) * 4];
            let mut sws = Renderer::new(size);
            sws.gpu_pref = BackendPref::Software;
            sws.render_into(&psize, &mut out_sz); // warm-up (meshes+shadow)
            let mut full_ms = f64::MAX;
            for _ in 0..3 {
                let t = Instant::now();
                sws.render_into(&psize, &mut out_sz);
                full_ms = full_ms.min(t.elapsed().as_secs_f64() * 1000.0);
            }
            let mut prev_ms = f64::MAX;
            for _ in 0..3 {
                let t = Instant::now();
                sws.render_into(&psize_preview, &mut out_sz);
                prev_ms = prev_ms.min(t.elapsed().as_secs_f64() * 1000.0);
            }
            println!(
                "sizes {size}px (release): software full warm min-of-3 {full_ms:.1} ms, software preview warm min-of-3 {prev_ms:.1} ms"
            );
            let mut grs = Renderer::new(size);
            grs.gpu_pref = BackendPref::Gpu;
            grs.render_into(&psize, &mut out_sz); // warm-up (init+shadow)
            if grs.using_gpu() {
                let mut gpu_ms = f64::MAX;
                for _ in 0..3 {
                    let t = Instant::now();
                    grs.render_into(&psize, &mut out_sz);
                    gpu_ms = gpu_ms.min(t.elapsed().as_secs_f64() * 1000.0);
                }
                println!(
                    "sizes {size}px (release): wgpu full warm min-of-3 {gpu_ms:.1} ms"
                );
            } else {
                println!(
                    "sizes {size}px (release): wgpu unavailable: {}",
                    grs.gpu_diagnostic()
                );
            }
        }
        for size in [768u32, 900] {
            let n = (size as usize) * (size as usize) * 4;
            let reps = 20;
            let t = Instant::now();
            for _ in 0..reps {
                let buf = vec![0u8; n];
                let mut ib =
                    slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(size, size);
                ib.make_mut_bytes().copy_from_slice(&buf);
                std::hint::black_box(ib);
            }
            println!(
                "upload alloc {size}px (release): vec+SharedPixelBuffer+copy avg {:.2} ms/frame over {reps} reps",
                t.elapsed().as_secs_f64() * 1000.0 / reps as f64
            );
        }
    }
}