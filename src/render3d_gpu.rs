//! LOT 20B — wgpu backend for the 3D renderer (owner request
//! 2026-12-30). This file is the `gpu` submodule of `render3d`
//! (declared with `#[path]` in `render3d.rs`), so it reuses the
//! parent's private mesh/material/shading constants and the cached
//! piece meshes instead of duplicating them.
//!
//! Rendering model (parity with the software rasterizer):
//! - The same CPU mesh assembly (board base, 64 tiles with their
//!   overlay tints, pieces, arrows) is baked per frame into an
//!   interleaved vertex buffer: world position, world normal, albedo,
//!   overlay tint (tiles only) and (metallic, roughness, overlay
//!   alpha, reflectable) per vertex. Per-vertex overlay attributes
//!   replicate the software `tile_overlay` composite exactly: the
//!   fragment shader blends `overlay_color` over the shaded +
//!   reflected result with `overlay_alpha`, after shadows/reflection,
//!   exactly like `RasterFx::overlay` in the software pass.
//! - Main pass: Lambert + Blinn-Phong (same constants, same F0 tint
//!   and shininess derivation; LOT 22: the glass pieces add the
//!   per-material specular scale and the Fresnel rim term
//!   `rim * (1 - NdotV)^3` from the extra per-vertex `glass`
//!   attribute, mirroring the software formulas exactly), shadow
//!   factor from a cached
//!   `Depth32Float` shadow-map texture sampled with a comparison
//!   sampler (3x3 PCF in-shader, slope-scaled bias converted from mm
//!   to NDC depth via the ortho range), planar reflection sampled
//!   projectively from the mirrored-camera texture (premultiplied
//!   emulation: hardware bilinear over straight RGBA, then
//!   `col*(1-w*a) + rgb*w`, which is the software blend algebra).
//! - Shadow pass: depth-only ortho render from the fixed world
//!   light, regenerated only on a FEN change (same cache key and
//!   counter semantics as the software `Renderer`).
//! - Reflection pass: pieces only, half resolution, Lambert-only
//!   with normals oriented toward the real camera, regenerated every
//!   frame — mirroring `generate_reflection`.
//! - Arrows: separate pipeline, depth-compare Always / no depth
//!   write, flat exact 2D colors, drawn thinking-first/hint-last —
//!   the LOT 20A overlay semantics.
//!
//! The target is an offscreen `Rgba8Unorm` texture cleared to fully
//! transparent black; the format preserves alpha through readback,
//! so the returned buffer is byte-compatible with the software path
//! (alpha 0 background, 255 on geometry). No surface is ever created
//! (headless/offscreen only). Platform note: developed and verified
//! on Windows (Vulkan or DX12 adapter); the wgpu API used here is
//! the portable surface — Metal/macOS parity is NOT verified by this
//! lot and is not claimed.

use super::*;
use crate::board::{Board, Color};
use std::sync::Arc;
use std::time::Duration;

/// Camera far plane (mm) for the GPU perspective matrices. The orbit
/// distance is 1400 mm and the board fits within ~500 mm of the
/// target, so 6000 mm keeps depth precision ample at NEAR = 1 mm.
const GPU_FAR: f32 = 6000.0;
/// Readback/init wait budget: a mapping that takes longer is treated
/// as a GPU fault (disable + software fallback), never a silent hang.
const GPU_WAIT: Duration = Duration::from_secs(5);

// ---------------------------------------------------------------------------
// Vertex format
// ---------------------------------------------------------------------------

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct GpuVertex {
    pos: [f32; 3],
    normal: [f32; 3],
    color: [f32; 3],
    overlay_color: [f32; 3],
    /// metallic, roughness, overlay_alpha, reflectable (1 on the
    /// board base and tiles — the software reflection mask).
    params: [f32; 4],
    /// LOT 22/27 glass: (Fresnel rim weight, specular scale,
    /// analytic env-reflection factor) from the material —
    /// identical constants to the software pass.
    glass: [f32; 3],
}

const VERTEX_ATTRS: [wgpu::VertexAttribute; 6] = [
    wgpu::VertexAttribute {
        offset: 0,
        shader_location: 0,
        format: wgpu::VertexFormat::Float32x3,
    },
    wgpu::VertexAttribute {
        offset: 12,
        shader_location: 1,
        format: wgpu::VertexFormat::Float32x3,
    },
    wgpu::VertexAttribute {
        offset: 24,
        shader_location: 2,
        format: wgpu::VertexFormat::Float32x3,
    },
    wgpu::VertexAttribute {
        offset: 36,
        shader_location: 3,
        format: wgpu::VertexFormat::Float32x3,
    },
    wgpu::VertexAttribute {
        offset: 48,
        shader_location: 4,
        format: wgpu::VertexFormat::Float32x4,
    },
    wgpu::VertexAttribute {
        offset: 64,
        shader_location: 5,
        format: wgpu::VertexFormat::Float32x3,
    },
];

const CASTER_ATTRS: [wgpu::VertexAttribute; 1] = [wgpu::VertexAttribute {
    offset: 0,
    shader_location: 0,
    format: wgpu::VertexFormat::Float32x3,
}];

// ---------------------------------------------------------------------------
// Uniforms
// ---------------------------------------------------------------------------

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct MainUniforms {
    view_proj: [f32; 16],
    light_view_proj: [f32; 16],
    refl_view_proj: [f32; 16],
    camera_pos: [f32; 4],
    light_dir: [f32; 4],
    /// x: shadows on, y: reflections on, z: preview quality
    /// (LOT 21/27: from `SceneParams::{shadows, reflections,
    /// preview}`, parity with `RenderEffects`; the shader
    /// samples neither texture when its flag is off, and the
    /// passes below are skipped too; preview also folds the
    /// reflection flag off and selects single-tap shadows).
    params: [f32; 4],
    /// x: bias base (mm), y: bias slope (mm), z: 1/ortho_z_range,
    /// w: shadow texel size in uv (1/SHADOW_MAP_SIZE).
    shadow_params: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct SimpleUniforms {
    view_proj: [f32; 16],
    shading_eye: [f32; 4],
    light_dir: [f32; 4],
    /// x: unshaded (1 = flat albedo, the arrow overlay).
    params: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ShadowUniforms {
    view_proj: [f32; 16],
}

// ---------------------------------------------------------------------------
// Shaders
// ---------------------------------------------------------------------------

const MAIN_WGSL: &str = r#"
struct Uniforms {
  view_proj: mat4x4<f32>,
  light_view_proj: mat4x4<f32>,
  refl_view_proj: mat4x4<f32>,
  camera_pos: vec4<f32>,
  light_dir: vec4<f32>,
  params: vec4<f32>,
  shadow_params: vec4<f32>,
}
@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var shadow_map: texture_depth_2d;
@group(0) @binding(2) var shadow_cmp: sampler_comparison;
@group(0) @binding(3) var refl_map: texture_2d<f32>;
@group(0) @binding(4) var refl_sampler: sampler;

struct VsIn {
  @location(0) pos: vec3<f32>,
  @location(1) normal: vec3<f32>,
  @location(2) color: vec3<f32>,
  @location(3) overlay_color: vec3<f32>,
  @location(4) params: vec4<f32>,
  @location(5) glass: vec3<f32>,
}
struct VsOut {
  @builtin(position) clip: vec4<f32>,
  @location(0) world: vec3<f32>,
  @location(1) normal: vec3<f32>,
  @location(2) color: vec3<f32>,
  @location(3) overlay_color: vec3<f32>,
  @location(4) params: vec4<f32>,
  @location(5) glass: vec3<f32>,
}
@vertex
fn vs_main(in: VsIn) -> VsOut {
  var out: VsOut;
  out.clip = u.view_proj * vec4<f32>(in.pos, 1.0);
  out.world = in.pos;
  out.normal = in.normal;
  out.color = in.color;
  out.overlay_color = in.overlay_color;
  out.params = in.params;
  out.glass = in.glass;
  return out;
}

fn shadow_factor(world: vec3<f32>, n: vec3<f32>, light_dir: vec3<f32>) -> f32 {
  let lc = u.light_view_proj * vec4<f32>(world, 1.0);
  // Texture v runs top-to-bottom while NDC y runs bottom-to-top.
  let uv = vec2<f32>(lc.x * 0.5 + 0.5, 0.5 - lc.y * 0.5);
  if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0) {
    return 1.0;
  }
  let ndotl = clamp(dot(n, light_dir), 0.0, 1.0);
  let bias_mm = u.shadow_params.x + u.shadow_params.y * (1.0 - ndotl);
  let recv = lc.z - bias_mm * u.shadow_params.z;
  let texel = u.shadow_params.w;
  // LOT 27 preview (u.params.z): single centre tap, no PCF —
  // identical rule to the software ShadowMap 1-tap path.
  if (u.params.z > 0.5) {
    return textureSampleCompare(shadow_map, shadow_cmp, uv, recv);
  }
  var lit = 0.0;
  for (var dy: i32 = -1; dy <= 1; dy = dy + 1) {
    for (var dx: i32 = -1; dx <= 1; dx = dx + 1) {
      let off = vec2<f32>(f32(dx), f32(dy)) * texel;
      lit = lit + textureSampleCompare(shadow_map, shadow_cmp, uv + off, recv);
    }
  }
  return lit / 9.0;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
  let albedo = in.color;
  let metallic = in.params.x;
  let roughness = in.params.y;
  let overlay_alpha = in.params.z;
  let reflectable = in.params.w;
  let n_geom = normalize(in.normal);
  var n = n_geom;
  let view = normalize(u.camera_pos.xyz - in.world);
  if (dot(n, view) < 0.0) { n = -n; }
  let light_dir = u.light_dir.xyz;
  let diff = max(dot(n, light_dir), 0.0);
  var shadow = 1.0;
  if (u.params.x > 0.5) {
    shadow = shadow_factor(in.world, n, light_dir);
  }
  var col = albedo * (0.30 + 0.72 * diff * shadow);
  let f0 = vec3<f32>(0.04) * (1.0 - metallic) + albedo * metallic;
  let shininess = clamp(2.0 / (roughness * roughness) - 2.0, 4.0, 128.0);
  let half_v = normalize(light_dir + view);
  // LOT 22 glass: per-material specular scale (in.glass.y; 0.55
  // legacy on tiles/base) and the neutral Fresnel rim
  // rim*(1-NdotV)^3 (in.glass.x; 0 outside the pieces) — the same
  // formulas and constants as the software rasterizer.
  let sp = in.glass.y * pow(max(dot(n, half_v), 0.0), shininess);
  col = col + f0 * sp * shadow;
  let ndv = max(dot(n, view), 0.0);
  let rim = in.glass.x * pow(1.0 - ndv, 3.0) * shadow;
  col = col + vec3<f32>(rim);
  // LOT 27/29 analytic env reflection (identical constants/
  // formula to the software pass): reflected view vector samples
  // the sky/ground gradient plus a soft warm strip, weighted by
  // the Schlick Fresnel (F0 = f0), the LOT 29 albedo tint
  // (0.35 + 0.65 * albedo) per channel, the per-material env
  // factor (in.glass.z; 0.55 white / 0.45 black pieces, 0
  // tiles/base) and the shadow factor. Constants darkened in
  // LOT 29 (sky/ground/strip) like ENV_SKY/ENV_GROUND/
  // ENV_STRIP_COLOR in render3d.rs.
  if (in.glass.z > 0.0) {
    let r = normalize(2.0 * ndv * n - view);
    let t = clamp(r.z * 0.5 + 0.5, 0.0, 1.0);
    var env_col = mix(vec3<f32>(0.10, 0.08, 0.06), vec3<f32>(0.20, 0.25, 0.34), t);
    let strip = pow(max(dot(r, normalize(vec3<f32>(0.6, -0.5, 0.62))), 0.0), 6.0);
    env_col = env_col + vec3<f32>(0.55, 0.451, 0.319) * strip;
    let fres = f0 + (vec3<f32>(1.0) - f0) * pow(1.0 - ndv, 5.0);
    col = col + env_col * (0.35 + 0.65 * albedo) * fres * in.glass.z * shadow;
  }
  if (u.params.y > 0.5 && reflectable > 0.5 && n_geom.z > 0.9) {
    let rc = u.refl_view_proj * vec4<f32>(in.world, 1.0);
    if (rc.w > 1.0) {
      let ndc = rc.xy / rc.w;
      let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
      let s = textureSample(refl_map, refl_sampler, uv);
      if (s.a >= 0.05) {
        let cos_theta = max(dot(n, view), 0.0);
        let fres = 0.04 + 0.96 * pow(1.0 - cos_theta, 5.0);
        let weight = min(fres, 0.35) * (1.0 - 0.6 * roughness);
        col = col * (1.0 - weight * s.a) + s.rgb * weight;
      }
    }
  }
  if (overlay_alpha > 0.0) {
    col = mix(col, in.overlay_color, overlay_alpha);
  }
  return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#;

const SIMPLE_WGSL: &str = r#"
struct Uniforms {
  view_proj: mat4x4<f32>,
  shading_eye: vec4<f32>,
  light_dir: vec4<f32>,
  params: vec4<f32>,
}
@group(0) @binding(0) var<uniform> u: Uniforms;
struct VsIn {
  @location(0) pos: vec3<f32>,
  @location(1) normal: vec3<f32>,
  @location(2) color: vec3<f32>,
  @location(3) overlay_color: vec3<f32>,
  @location(4) params: vec4<f32>,
  @location(5) glass: vec3<f32>,
}
struct VsOut {
  @builtin(position) clip: vec4<f32>,
  @location(0) world: vec3<f32>,
  @location(1) normal: vec3<f32>,
  @location(2) color: vec3<f32>,
}
@vertex
fn vs_simple(in: VsIn) -> VsOut {
  var out: VsOut;
  out.clip = u.view_proj * vec4<f32>(in.pos, 1.0);
  out.world = in.pos;
  out.normal = in.normal;
  out.color = in.color;
  return out;
}
@fragment
fn fs_simple(in: VsOut) -> @location(0) vec4<f32> {
  if (u.params.x > 0.5) {
    return vec4<f32>(in.color, 1.0);
  }
  var n = normalize(in.normal);
  let view = normalize(u.shading_eye.xyz - in.world);
  if (dot(n, view) < 0.0) { n = -n; }
  let diff = max(dot(n, u.light_dir.xyz), 0.0);
  let col = in.color * (0.30 + 0.72 * diff);
  return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#;

const SHADOW_WGSL: &str = r#"
struct Uniforms { view_proj: mat4x4<f32> }
@group(0) @binding(0) var<uniform> u: Uniforms;
@vertex
fn vs_shadow(@location(0) pos: vec3<f32>) -> @builtin(position) vec4<f32> {
  return u.view_proj * vec4<f32>(pos, 1.0);
}
@fragment
fn fs_shadow() {}
"#;

// ---------------------------------------------------------------------------
// Matrices (column-major, matching the uniform layout above)
// ---------------------------------------------------------------------------

fn mat_mul(a: &[f32; 16], b: &[f32; 16]) -> [f32; 16] {
    let mut c = [0.0f32; 16];
    for col in 0..4 {
        for row in 0..4 {
            let mut s = 0.0f32;
            for k in 0..4 {
                s += a[k * 4 + row] * b[col * 4 + k];
            }
            c[col * 4 + row] = s;
        }
    }
    c
}

/// View matrix for an orthonormal (right, up, fwd) camera at `pos`:
/// view coords are (dot(v,right), dot(v,up), -dot(v,fwd)).
fn view_matrix(pos: [f32; 3], right: [f32; 3], up: [f32; 3], fwd: [f32; 3]) -> [f32; 16] {
    [
        right[0], up[0], -fwd[0], 0.0,
        right[1], up[1], -fwd[1], 0.0,
        right[2], up[2], -fwd[2], 0.0,
        -dot(right, pos), -dot(up, pos), dot(fwd, pos), 1.0,
    ]
}

fn viewport_view_matrix(vp: &Viewport) -> [f32; 16] {
    view_matrix(vp.pos, vp.right, vp.up, vp.fwd)
}

/// Perspective matching the CPU `project`: NDC x/y scale
/// `f/(size/2)`, wgpu depth 0..1 via clip_z/clip_w with w = zc.
fn perspective_matrix(vp: &Viewport) -> [f32; 16] {
    let sx = vp.f / (vp.w / 2.0);
    let sy = vp.f / (vp.h / 2.0);
    let near = NEAR;
    let far = GPU_FAR;
    let a = far / (far - near);
    let b = near * far / (far - near);
    [
        sx, 0.0, 0.0, 0.0,
        0.0, sy, 0.0, 0.0,
        0.0, 0.0, -a, -1.0,
        0.0, 0.0, -b, 0.0,
    ]
}

/// Orthographic light matrix in light-view coords (lx, ly, -lz):
/// NDC z maps lz in [zmin, zmax] to [0, 1].
fn ortho_light_matrix(half: f32, zmin: f32, zrange: f32) -> [f32; 16] {
    [
        1.0 / half, 0.0, 0.0, 0.0,
        0.0, 1.0 / half, 0.0, 0.0,
        0.0, 0.0, -1.0 / zrange, 0.0,
        0.0, 0.0, -zmin / zrange, 1.0,
    ]
}

/// Light frustum fit, mirroring `build_shadow_map`'s bounding box
/// (x/y ±260 mm, z -20..140 mm around LIGHT_CENTER): returns
/// (half_extent, zmin_mm, zrange_mm) in light space.
fn light_frustum() -> (f32, f32, f32) {
    let (right, up, fwd) = light_basis();
    let mut half = 1.0f32;
    let mut zmin = f32::MAX;
    let mut zmax = f32::MIN;
    for sx in [-260.0, 260.0] {
        for sy in [-260.0, 260.0] {
            for sz in [-20.0, 140.0] {
                let ls = light_space([sx, sy, sz], right, up, fwd);
                half = half.max(ls[0].abs()).max(ls[1].abs());
                zmin = zmin.min(ls[2]);
                zmax = zmax.max(ls[2]);
            }
        }
    }
    half *= 1.02;
    let pad = 20.0;
    (half, zmin - pad, (zmax - zmin) + 2.0 * pad)
}

// ---------------------------------------------------------------------------
// Scene assembly (CPU bake, same transforms as the software rasterizer)
// ---------------------------------------------------------------------------

fn xform(p: [f32; 3], scale: [f32; 3], cos_r: f32, sin_r: f32, t: [f32; 3]) -> [f32; 3] {
    let s = [p[0] * scale[0], p[1] * scale[1], p[2] * scale[2]];
    [
        s[0] * cos_r - s[1] * sin_r + t[0],
        s[0] * sin_r + s[1] * cos_r + t[1],
        s[2] + t[2],
    ]
}

fn xdir(n: [f32; 3], cos_r: f32, sin_r: f32) -> [f32; 3] {
    normalize([
        n[0] * cos_r - n[1] * sin_r,
        n[0] * sin_r + n[1] * cos_r,
        n[2],
    ])
}

#[allow(clippy::too_many_arguments)]
fn push_mesh(
    verts: &mut Vec<GpuVertex>,
    indices: &mut Vec<u32>,
    mesh: &Mesh,
    mat: &Material,
    overlay: Option<([f32; 3], f32)>,
    reflectable: f32,
    scale: [f32; 3],
    rot: f32,
    t: [f32; 3],
) {
    let base = verts.len() as u32;
    let (overlay_color, overlay_alpha) = overlay.unwrap_or(([0.0; 3], 0.0));
    let (cos_r, sin_r) = (rot.cos(), rot.sin());
    // LOT 26: optional per-vertex albedo overrides bake into the same
    // color attribute; vertices without an override keep `mat.color`.
    // The infrastructure remains available although no current mesh
    // produces overrides.
    for (vi, (v, n)) in mesh.verts.iter().zip(mesh.normals.iter()).enumerate() {
        verts.push(GpuVertex {
            pos: xform(*v, scale, cos_r, sin_r, t),
            normal: xdir(*n, cos_r, sin_r),
            color: mesh.color_or(vi, mat.color),
            overlay_color,
            params: [mat.metallic, mat.roughness, overlay_alpha, reflectable],
            glass: [mat.rim, mat.spec_scale, mat.env],
        });
    }
    for [a, b, c] in &mesh.tris {
        indices.push(a + base);
        indices.push(b + base);
        indices.push(c + base);
    }
}

fn push_caster(
    verts: &mut Vec<[f32; 3]>,
    indices: &mut Vec<u32>,
    mesh: &Mesh,
    scale: [f32; 3],
    rot: f32,
    t: [f32; 3],
) {
    let base = verts.len() as u32;
    let (cos_r, sin_r) = (rot.cos(), rot.sin());
    for v in &mesh.verts {
        verts.push(xform(*v, scale, cos_r, sin_r, t));
    }
    for [a, b, c] in &mesh.tris {
        indices.push(a + base);
        indices.push(b + base);
        indices.push(c + base);
    }
}

struct Assembled {
    verts: Vec<GpuVertex>,
    indices: Vec<u32>,
    pieces_start: u32,
    pieces_count: u32,
    /// Scene indices are [0, scene_count); arrow ranges follow in
    /// draw order (thinking first, hint last — LOT 20A layering).
    scene_count: u32,
    arrow_ranges: Vec<(u32, u32)>,
}

/// Bake one frame's scene exactly like `Renderer::render_inner`:
/// base, tiles (with overlay tints), pieces, then arrows in reverse
/// slice order.
fn assemble(r: &mut Renderer, params: &SceneParams<'_>) -> Assembled {
    let mut verts: Vec<GpuVertex> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    // Board base slab.
    push_mesh(
        &mut verts,
        &mut indices,
        &r.board_mesh,
        &Material {
            color: BASE_WOOD,
            metallic: 0.0,
            roughness: 0.5,
            rim: 0.0,
            spec_scale: SPEC_SCALE,
            env: 0.0,
        },
        None,
        1.0,
        [1.0, 1.0, 1.0],
        0.0,
        [0.0, 0.0, 0.0],
    );
    // 64 tiles with overlay tints.
    for rank in 0..8u8 {
        for file in 0..8u8 {
            let sq = Square::from_coords(file, rank);
            let (cx, cy) = square_center_mm(sq);
            push_mesh(
                &mut verts,
                &mut indices,
                &r.tile_mesh,
                &Material {
                    color: tile_base_color(sq),
                    metallic: 0.0,
                    roughness: 0.5,
                    rim: 0.0,
                    spec_scale: SPEC_SCALE,
                    env: 0.0,
                },
                tile_overlay(sq, params),
                1.0,
                [1.0, 1.0, 1.0],
                0.0,
                [cx, cy, BASE_H + TILE_H / 2.0],
            );
        }
    }
    let pieces_start = indices.len() as u32;
    for (sq, color, kind) in params.board.pieces_iter() {
        let white = color == Color::White;
        let idx = r.ensure_piece(kind, white);
        let mesh = r.pieces[idx].as_ref().expect("piece mesh cached");
        let (cx, cy) = square_center_mm(sq);
        let mat = if white { WHITE_PIECE_MAT } else { BLACK_PIECE_MAT };
        // push_mesh borrows `mesh` from the cache; `verts`/`indices`
        // are locals, so the borrow ends with the call.
        push_mesh(
            &mut verts,
            &mut indices,
            mesh,
            &mat,
            None,
            0.0,
            [1.0, 1.0, 1.0],
            0.0,
            [cx, cy, BOARD_TOP],
        );
    }
    let pieces_count = indices.len() as u32 - pieces_start;
    let scene_count = indices.len() as u32;
    // Arrows (at most 2), thinking first / hint last.
    let mut arrow_ranges: Vec<(u32, u32)> = Vec::new();
    let n_arrows = params.arrows.len().min(2);
    for idx in (0..n_arrows).rev() {
        let arrow = params.arrows[idx];
        let Some(geom) = arrow_geometry(arrow.from, arrow.to, arrow.kind) else {
            continue;
        };
        let mat = match arrow.kind {
            ArrowKind::Hint => ARROW_GREEN_MAT,
            ArrowKind::Thinking => ARROW_YELLOW_MAT,
        };
        let rot = geom.dir[1].atan2(geom.dir[0]);
        // LOT 28: same shared segmentation as the software path —
        // one continuous segment for Hint, dashed segments for
        // Thinking (gaps simply not pushed); one arrow range covers
        // every shaft segment of this arrow.
        let shaft_start = indices.len() as u32;
        let mut drew_shaft = false;
        for &segment in &geom.shaft_segments {
            let (center, half_len) = geom.shaft_segment_pose(segment);
            if half_len <= 0.05 {
                continue;
            }
            push_mesh(
                &mut verts,
                &mut indices,
                &r.arrow_shaft,
                &mat,
                None,
                0.0,
                [half_len, 5.0, 2.0],
                rot,
                center,
            );
            drew_shaft = true;
        }
        if drew_shaft {
            arrow_ranges.push((shaft_start, indices.len() as u32 - shaft_start));
        }
        let start = indices.len() as u32;
        push_mesh(
            &mut verts,
            &mut indices,
            &r.arrow_head,
            &mat,
            None,
            0.0,
            [16.0, 11.0, 2.0],
            rot,
            geom.head_base,
        );
        arrow_ranges.push((start, indices.len() as u32 - start));
    }
    Assembled {
        verts,
        indices,
        pieces_start,
        pieces_count,
        scene_count,
        arrow_ranges,
    }
}

/// Bake the shadow casters (base, tiles, pieces — no arrows), the
/// same set `build_shadow_map` depth-rasterizes on the software path.
fn assemble_casters(r: &mut Renderer, board: &Board) -> (Vec<[f32; 3]>, Vec<u32>) {
    let mut verts: Vec<[f32; 3]> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    push_caster(
        &mut verts,
        &mut indices,
        &r.board_mesh,
        [1.0, 1.0, 1.0],
        0.0,
        [0.0, 0.0, 0.0],
    );
    for rank in 0..8u8 {
        for file in 0..8u8 {
            let sq = Square::from_coords(file, rank);
            let (cx, cy) = square_center_mm(sq);
            push_caster(
                &mut verts,
                &mut indices,
                &r.tile_mesh,
                [1.0, 1.0, 1.0],
                0.0,
                [cx, cy, BASE_H + TILE_H / 2.0],
            );
        }
    }
    for (sq, color, kind) in board.pieces_iter() {
        let white = color == Color::White;
        let idx = r.ensure_piece(kind, white);
        let mesh = r.pieces[idx].as_ref().expect("piece mesh cached");
        let (cx, cy) = square_center_mm(sq);
        push_caster(
            &mut verts,
            &mut indices,
            mesh,
            [1.0, 1.0, 1.0],
            0.0,
            [cx, cy, BOARD_TOP],
        );
    }
    (verts, indices)
}

// ---------------------------------------------------------------------------
// GPU context
// ---------------------------------------------------------------------------

pub struct GpuContext {
    pub info: String,
    device: wgpu::Device,
    queue: wgpu::Queue,
    main_pipeline: wgpu::RenderPipeline,
    refl_pipeline: wgpu::RenderPipeline,
    arrow_pipeline: wgpu::RenderPipeline,
    shadow_pipeline: wgpu::RenderPipeline,
    main_layout: wgpu::BindGroupLayout,
    simple_layout: wgpu::BindGroupLayout,
    main_uniform: wgpu::Buffer,
    refl_uniform: wgpu::Buffer,
    arrow_uniform: wgpu::Buffer,
    shadow_uniform: wgpu::Buffer,
    shadow_tex: wgpu::Texture,
    shadow_bg: wgpu::BindGroup,
    shadow_cmp: wgpu::Sampler,
    refl_sampler: wgpu::Sampler,
    // Per-size resources (recreated by `ensure_size`).
    size: (u32, u32),
    main_tex: wgpu::Texture,
    main_depth: wgpu::Texture,
    refl_tex: wgpu::Texture,
    refl_depth: wgpu::Texture,
    readback: wgpu::Buffer,
    main_bg: Option<wgpu::BindGroup>,
    refl_bg: Option<wgpu::BindGroup>,
    arrow_bg: Option<wgpu::BindGroup>,
    // Reusable scene buffers (grown on demand).
    vertex_buf: Option<wgpu::Buffer>,
    vertex_cap: u64,
    index_buf: Option<wgpu::Buffer>,
    index_cap: u64,
    // Cached caster buffers for the shadow pass (rebuilt per FEN).
    caster_vbuf: Option<wgpu::Buffer>,
    caster_ibuf: Option<wgpu::Buffer>,
    caster_icount: u32,
    // Light frustum (static, position-independent).
    light_half: f32,
    light_zmin: f32,
    light_zrange: f32,
}

fn uniform_buffer(device: &wgpu::Device, label: &str, size: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label.into()),
        size,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn depth_texture(device: &wgpu::Device, label: &str, w: u32, h: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label.into()),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth32Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
        texture_binding_view_dimension: None,
    })
}

fn color_texture(
    device: &wgpu::Device,
    label: &str,
    w: u32,
    h: u32,
    usage: wgpu::TextureUsages,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label.into()),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage,
        view_formats: &[],
        texture_binding_view_dimension: None,
    })
}

fn padded_row_bytes(size: u32) -> u32 {
    let row = size * 4;
    row.div_ceil(256) * 256
}

impl GpuContext {
    fn init(size: (u32, u32)) -> Result<GpuContext, String> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let mut opts = wgpu::RequestAdapterOptions::default();
        opts.power_preference = wgpu::PowerPreference::HighPerformance;
        opts.compatible_surface = None;
        let adapter = pollster::block_on(instance.request_adapter(&opts))
            .map_err(|e| format!("request_adapter failed: {e}"))?;
        let ainfo = adapter.get_info();
        let info = format!(
            "{:?} {} (driver: {}; type: {:?})",
            ainfo.backend, ainfo.name, ainfo.driver, ainfo.device_type
        );
        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("simplechess-3d".into()),
                ..Default::default()
            },
        ))
        .map_err(|e| format!("request_device failed: {e}"))?;
        // Surface validation errors in the log instead of vanishing:
        // a broken pipeline shows up here (and as wrong pixels in
        // the GUI check), never as a silent blank frame.
        device.on_uncaptured_error(Arc::new(|e| {
            crate::log::add(&format!("render3d wgpu error: {e:?}"));
        }));

        let main_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("render3d-main-layout".into()),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let simple_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("render3d-simple-layout".into()),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let shadow_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("render3d-shadow-layout".into()),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let main_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("render3d-main".into()),
            source: wgpu::ShaderSource::Wgsl(MAIN_WGSL.into()),
        });
        let simple_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("render3d-simple".into()),
            source: wgpu::ShaderSource::Wgsl(SIMPLE_WGSL.into()),
        });
        let shadow_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("render3d-shadow".into()),
            source: wgpu::ShaderSource::Wgsl(SHADOW_WGSL.into()),
        });

        let depth_state = |compare: wgpu::CompareFunction, write: bool| wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: Some(write),
            depth_compare: Some(compare),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        };
        let vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<GpuVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &VERTEX_ATTRS,
        };
        let primitive = wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            strip_index_format: None,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: None,
            unclipped_depth: false,
            polygon_mode: wgpu::PolygonMode::Fill,
            conservative: false,
        };
        let multisample = wgpu::MultisampleState {
            count: 1,
            mask: !0,
            alpha_to_coverage_enabled: false,
        };

        let main_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("render3d-main-pl".into()),
                bind_group_layouts: &[Some(&main_layout)],
                immediate_size: 0,
            });
        let main_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("render3d-main".into()),
            layout: Some(&main_pipeline_layout),
            cache: None,
            vertex: wgpu::VertexState {
                module: &main_module,
                entry_point: Some("vs_main"),
                buffers: &[Some(vertex_layout)],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &main_module,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive,
            depth_stencil: Some(depth_state(wgpu::CompareFunction::Less, true)),
            multisample,
            multiview_mask: None,
        });

        let simple_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("render3d-simple-pl".into()),
                bind_group_layouts: &[Some(&simple_layout)],
                immediate_size: 0,
            });
        let simple_pipeline = |label: &'static str,
                               compare: wgpu::CompareFunction,
                               write: bool|
         -> wgpu::RenderPipeline {
            // Fresh layout value per call (the closure is called twice).
            let vl = wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<GpuVertex>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &VERTEX_ATTRS,
            };
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label.into()),
                layout: Some(&simple_pipeline_layout),
                cache: None,
                vertex: wgpu::VertexState {
                    module: &simple_module,
                    entry_point: Some("vs_simple"),
                    buffers: &[Some(vl)],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &simple_module,
                    entry_point: Some("fs_simple"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                }),
                primitive,
                depth_stencil: Some(depth_state(compare, write)),
                multisample,
                multiview_mask: None,
            })
        };
        let refl_pipeline = simple_pipeline(
            "render3d-refl",
            wgpu::CompareFunction::Less,
            true,
        );
        let arrow_pipeline = simple_pipeline(
            "render3d-arrow",
            wgpu::CompareFunction::Always,
            false,
        );

        let shadow_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("render3d-shadow-pl".into()),
                bind_group_layouts: &[Some(&shadow_layout)],
                immediate_size: 0,
            });
        let shadow_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("render3d-shadow".into()),
            layout: Some(&shadow_pipeline_layout),
            cache: None,
            vertex: wgpu::VertexState {
                module: &shadow_module,
                entry_point: Some("vs_shadow"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: 12,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &CASTER_ATTRS,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shadow_module,
                entry_point: Some("fs_shadow"),
                targets: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive,
            depth_stencil: Some(depth_state(wgpu::CompareFunction::Less, true)),
            multisample,
            multiview_mask: None,
        });

        let main_uniform = uniform_buffer(
            &device,
            "render3d-main-u",
            std::mem::size_of::<MainUniforms>() as u64,
        );
        let refl_uniform = uniform_buffer(
            &device,
            "render3d-refl-u",
            std::mem::size_of::<SimpleUniforms>() as u64,
        );
        let arrow_uniform = uniform_buffer(
            &device,
            "render3d-arrow-u",
            std::mem::size_of::<SimpleUniforms>() as u64,
        );
        let shadow_uniform = uniform_buffer(
            &device,
            "render3d-shadow-u",
            std::mem::size_of::<ShadowUniforms>() as u64,
        );

        let shadow_tex = depth_texture(
            &device,
            "render3d-shadow-map",
            SHADOW_MAP_SIZE as u32,
            SHADOW_MAP_SIZE as u32,
        );
        let shadow_cmp = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("render3d-shadow-cmp".into()),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            lod_min_clamp: 0.0,
            lod_max_clamp: 0.0,
            compare: Some(wgpu::CompareFunction::LessEqual),
            anisotropy_clamp: 1,
            border_color: None,
        });
        let refl_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("render3d-refl-sampler".into()),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            lod_min_clamp: 0.0,
            lod_max_clamp: 0.0,
            compare: None,
            anisotropy_clamp: 1,
            border_color: None,
        });

        let shadow_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("render3d-shadow-bg".into()),
            layout: &shadow_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(shadow_uniform.as_entire_buffer_binding()),
            }],
        });

        let (light_half, light_zmin, light_zrange) = light_frustum();
        let mut ctx = GpuContext {
            info,
            device: device.clone(),
            queue,
            main_pipeline,
            refl_pipeline,
            arrow_pipeline,
            shadow_pipeline,
            main_layout,
            simple_layout,
            main_uniform,
            refl_uniform,
            arrow_uniform,
            shadow_uniform,
            shadow_tex,
            shadow_bg,
            shadow_cmp,
            refl_sampler,
            size: (0, 0),
            main_tex: depth_texture(&device, "render3d-placeholder", 1, 1),
            main_depth: depth_texture(&device, "render3d-placeholder-d", 1, 1),
            refl_tex: color_texture(
                &device,
                "render3d-placeholder-r",
                1,
                1,
                wgpu::TextureUsages::TEXTURE_BINDING,
            ),
            refl_depth: depth_texture(&device, "render3d-placeholder-rd", 1, 1),
            readback: uniform_buffer(&device, "render3d-placeholder-b", 256),
            main_bg: None,
            refl_bg: None,
            arrow_bg: None,
            vertex_buf: None,
            vertex_cap: 0,
            index_buf: None,
            index_cap: 0,
            caster_vbuf: None,
            caster_ibuf: None,
            caster_icount: 0,
            light_half,
            light_zmin,
            light_zrange,
        };
        // Replace the throwaway `readback` (a uniform buffer) with a
        // real MAP_READ buffer at the requested size.
        ctx.ensure_size(size);
        Ok(ctx)
    }

    /// Recreate the per-size textures/bind groups when the frame
    /// size changes (the UI keys Renderers by size, but a plain
    /// `render_into` at a new size must still work — same contract
    /// as the software z-buffer resize).
    fn ensure_size(&mut self, size: (u32, u32)) {
        if size == self.size && size.0 > 0 && size.1 > 0 {
            return;
        }
        let (width, height) = size;
        let device = &self.device;
        self.main_tex = color_texture(
            device,
            "render3d-main",
            width,
            height,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        );
        self.main_depth = depth_texture(device, "render3d-main-depth", width, height);
        let refl_w = (width / 2).max(1);
        let refl_h = (height / 2).max(1);
        self.refl_tex = color_texture(
            device,
            "render3d-refl",
            refl_w,
            refl_h,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        self.refl_depth = depth_texture(device, "render3d-refl-depth", refl_w, refl_h);
        let readback_size = padded_row_bytes(width) as u64 * height as u64;
        self.readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("render3d-readback".into()),
            size: readback_size,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.main_bg = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("render3d-main-bg".into()),
            layout: &self.main_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(self.main_uniform.as_entire_buffer_binding()),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&self.shadow_tex.create_view(&wgpu::TextureViewDescriptor::default())),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.shadow_cmp),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&self.refl_tex.create_view(&wgpu::TextureViewDescriptor::default())),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::Sampler(&self.refl_sampler),
                },
            ],
        }));
        self.refl_bg = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("render3d-refl-bg".into()),
            layout: &self.simple_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(self.refl_uniform.as_entire_buffer_binding()),
            }],
        }));
        self.arrow_bg = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("render3d-arrow-bg".into()),
            layout: &self.simple_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(self.arrow_uniform.as_entire_buffer_binding()),
            }],
        }));
        self.size = size;
    }

    fn ensure_scene_buffers(&mut self, vertex_bytes: u64, index_bytes: u64) {
        if self.vertex_buf.is_none() || self.vertex_cap < vertex_bytes {
            let cap = vertex_bytes.max(64);
            self.vertex_buf = Some(self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("render3d-verts".into()),
                size: cap,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
            self.vertex_cap = cap;
        }
        if self.index_buf.is_none() || self.index_cap < index_bytes {
            let cap = index_bytes.max(64);
            self.index_buf = Some(self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("render3d-indices".into()),
                size: cap,
                usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
            self.index_cap = cap;
        }
    }

    fn light_view_proj(&self) -> [f32; 16] {
        let (right, up, fwd) = light_basis();
        let view = view_matrix(LIGHT_CENTER, right, up, fwd);
        let ortho = ortho_light_matrix(self.light_half, self.light_zmin, self.light_zrange);
        mat_mul(&ortho, &view)
    }
}

// ---------------------------------------------------------------------------
// Entry point used by `Renderer::render_into`
// ---------------------------------------------------------------------------

/// Try to render one frame on the GPU into `out`. Returns true on
/// success; on any failure the Renderer latches to software (the
/// caller then re-renders on CPU, fully overwriting `out`).
pub fn try_render(r: &mut Renderer, params: &SceneParams<'_>, out: &mut [u8]) -> bool {
    let size = (params.width_px, params.height_px);
    if size.0 == 0 || size.1 == 0 {
        return true;
    }
    if r.gpu.is_none() {
        match GpuContext::init(size) {
            Ok(g) => {
                crate::log::add(&format!("render3d: wgpu backend {}", g.info));
                r.gpu = Some(g);
            }
            Err(e) => {
                r.gpu_failed = true;
                r.gpu_reason = e.clone();
                crate::log::add(&format!(
                    "render3d: wgpu unavailable ({e}); using software renderer"
                ));
                return false;
            }
        }
    }
    let mut ctx = r.gpu.take().expect("gpu context initialized");
    match render_frame(r, &mut ctx, params, out) {
        Ok(()) => {
            r.gpu = Some(ctx);
            true
        }
        Err(e) => {
            r.gpu_failed = true;
            r.gpu_reason = e.clone();
            crate::log::add(&format!(
                "render3d: wgpu render failed ({e}); falling back to software renderer"
            ));
            false
        }
    }
}

fn render_frame(
    r: &mut Renderer,
    ctx: &mut GpuContext,
    params: &SceneParams<'_>,
    out: &mut [u8],
) -> Result<(), String> {
    let size = (params.width_px, params.height_px);
    let (width, height) = size;
    ctx.ensure_size(size);
    // Keep the stride in sync, exactly like the software path.
    r.width = width as usize;
    r.height = height as usize;
    let fen = params.board.to_fen();
    // LOT 21: shadows off skips the shadow pass entirely — no
    // regeneration and `gpu_key` stays at the last generated FEN,
    // so turning shadows back on regenerates when needed. The
    // shader also guards sampling on the same flag.
    let need_shadow = params.shadows && r.gpu_key.as_ref() != Some(&fen);

    let assembled = assemble(r, params);
    let vp = viewport(params.camera, width, height);
    let refl_w = (width / 2).max(1);
    let refl_h = (height / 2).max(1);
    let refl_vp =
        mirrored_viewport(&vp, refl_w, refl_h, params.camera.normalized().zoom);
    let light = light_dir();

    // --- Shadow pass (only on a FEN change; the texture persists).
    if need_shadow {
        let (cverts, cindices) = assemble_casters(r, params.board);
        let vbuf = ctx.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("render3d-casters-v".into()),
            size: (cverts.len() * 12).max(12) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        ctx.queue.write_buffer(&vbuf, 0, bytemuck::cast_slice(&cverts));
        let ibuf = ctx.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("render3d-casters-i".into()),
            size: (cindices.len() * 4).max(12) as u64,
            usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        ctx.queue
            .write_buffer(&ibuf, 0, bytemuck::cast_slice(&cindices));
        ctx.caster_vbuf = Some(vbuf);
        ctx.caster_ibuf = Some(ibuf);
        ctx.caster_icount = cindices.len() as u32;
        let sh_u = ShadowUniforms {
            view_proj: ctx.light_view_proj(),
        };
        ctx.queue
            .write_buffer(&ctx.shadow_uniform, 0, bytemuck::bytes_of(&sh_u));
        let mut enc = ctx.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("render3d-shadow-enc".into()),
        });
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("render3d-shadow-pass".into()),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &ctx.shadow_tex.create_view(&wgpu::TextureViewDescriptor::default()),
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&ctx.shadow_pipeline);
            pass.set_bind_group(0, &ctx.shadow_bg, &[]);
            pass.set_vertex_buffer(0, ctx.caster_vbuf.as_ref().unwrap().slice(..));
            pass.set_index_buffer(
                ctx.caster_ibuf.as_ref().unwrap().slice(..),
                wgpu::IndexFormat::Uint32,
            );
            if ctx.caster_icount > 0 {
                pass.draw_indexed(0..ctx.caster_icount, 0, 0..1);
            }
        }
        ctx.queue.submit(std::iter::once(enc.finish()));
        r.shadow_generations += 1;
        r.gpu_key = Some(fen);
    }

    // --- Scene buffers (grown on demand, rewritten every frame).
    let vert_bytes = (assembled.verts.len() * std::mem::size_of::<GpuVertex>()) as u64;
    let idx_bytes = (assembled.indices.len() * 4) as u64;
    ctx.ensure_scene_buffers(vert_bytes, idx_bytes);
    ctx.queue.write_buffer(
        ctx.vertex_buf.as_ref().unwrap(),
        0,
        bytemuck::cast_slice(&assembled.verts),
    );
    ctx.queue.write_buffer(
        ctx.index_buf.as_ref().unwrap(),
        0,
        bytemuck::cast_slice(&assembled.indices),
    );

    // --- Reflection pass: pieces only, mirrored camera, Lambert.
    // LOT 21: skipped entirely when reflections are off (no pass,
    // no counter advance; the shader blend is guarded likewise).
    // LOT 27 preview: also skipped while an orbit drag preview is
    // active (the settled frame after release renders full quality).
    if params.reflections && !params.preview {
        let u = SimpleUniforms {
            view_proj: mat_mul(
                &perspective_matrix(&refl_vp),
                &viewport_view_matrix(&refl_vp),
            ),
            shading_eye: [vp.pos[0], vp.pos[1], vp.pos[2], 0.0],
            light_dir: [light[0], light[1], light[2], 0.0],
            params: [0.0, 0.0, 0.0, 0.0],
        };
        ctx.queue
            .write_buffer(&ctx.refl_uniform, 0, bytemuck::bytes_of(&u));
        let mut enc = ctx.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("render3d-refl-enc".into()),
        });
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("render3d-refl-pass".into()),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &ctx.refl_tex.create_view(&wgpu::TextureViewDescriptor::default()),
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.0,
                            g: 0.0,
                            b: 0.0,
                            a: 0.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &ctx.refl_depth.create_view(&wgpu::TextureViewDescriptor::default()),
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&ctx.refl_pipeline);
            pass.set_bind_group(0, ctx.refl_bg.as_ref().expect("refl bg"), &[]);
            pass.set_vertex_buffer(0, ctx.vertex_buf.as_ref().unwrap().slice(..));
            pass.set_index_buffer(
                ctx.index_buf.as_ref().unwrap().slice(..),
                wgpu::IndexFormat::Uint32,
            );
            if assembled.pieces_count > 0 {
                pass.draw_indexed(
                    assembled.pieces_start..assembled.pieces_start + assembled.pieces_count,
                    0,
                    0..1,
                );
            }
        }
        ctx.queue.submit(std::iter::once(enc.finish()));
        r.reflection_generations += 1;
    }

    // --- Main pass + arrow overlay + readback copy.
    {
        let u = MainUniforms {
            view_proj: mat_mul(&perspective_matrix(&vp), &viewport_view_matrix(&vp)),
            light_view_proj: ctx.light_view_proj(),
            refl_view_proj: mat_mul(
                &perspective_matrix(&refl_vp),
                &viewport_view_matrix(&refl_vp),
            ),
            camera_pos: [vp.pos[0], vp.pos[1], vp.pos[2], 0.0],
            light_dir: [light[0], light[1], light[2], 0.0],
            params: [
                f32::from(params.shadows),
                f32::from(params.reflections && !params.preview),
                f32::from(params.preview),
                0.0,
            ],
            shadow_params: [
                SHADOW_BIAS_BASE,
                SHADOW_BIAS_SLOPE,
                1.0 / ctx.light_zrange,
                1.0 / SHADOW_MAP_SIZE as f32,
            ],
        };
        ctx.queue
            .write_buffer(&ctx.main_uniform, 0, bytemuck::bytes_of(&u));
        // Arrows: same camera, flat colors.
        let au = SimpleUniforms {
            view_proj: mat_mul(&perspective_matrix(&vp), &viewport_view_matrix(&vp)),
            shading_eye: [vp.pos[0], vp.pos[1], vp.pos[2], 0.0],
            light_dir: [light[0], light[1], light[2], 0.0],
            params: [1.0, 0.0, 0.0, 0.0],
        };
        ctx.queue
            .write_buffer(&ctx.arrow_uniform, 0, bytemuck::bytes_of(&au));

        let mut enc = ctx.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("render3d-main-enc".into()),
        });
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("render3d-main-pass".into()),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &ctx.main_tex.create_view(&wgpu::TextureViewDescriptor::default()),
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.0,
                            g: 0.0,
                            b: 0.0,
                            a: 0.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &ctx.main_depth.create_view(&wgpu::TextureViewDescriptor::default()),
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&ctx.main_pipeline);
            pass.set_bind_group(0, ctx.main_bg.as_ref().expect("main bg"), &[]);
            pass.set_vertex_buffer(0, ctx.vertex_buf.as_ref().unwrap().slice(..));
            pass.set_index_buffer(
                ctx.index_buf.as_ref().unwrap().slice(..),
                wgpu::IndexFormat::Uint32,
            );
            if assembled.scene_count > 0 {
                pass.draw_indexed(0..assembled.scene_count, 0, 0..1);
            }
            // Arrow overlay: no scene depth test/write, flat colors.
            if !assembled.arrow_ranges.is_empty() {
                pass.set_pipeline(&ctx.arrow_pipeline);
                pass.set_bind_group(0, ctx.arrow_bg.as_ref().expect("arrow bg"), &[]);
                for &(start, count) in &assembled.arrow_ranges {
                    if count > 0 {
                        pass.draw_indexed(start..start + count, 0, 0..1);
                    }
                }
            }
        }
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &ctx.main_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &ctx.readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_row_bytes(width)),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        ctx.queue.submit(std::iter::once(enc.finish()));
    }

    // --- Readback: map + bounded wait, then strip row padding.
    let (tx, rx) = std::sync::mpsc::channel::<Result<(), wgpu::BufferAsyncError>>();
    ctx.readback
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
    ctx.device
        .poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: Some(GPU_WAIT),
        })
        .map_err(|e| format!("device.poll timed out/failed: {e}"))?;
    rx.recv()
        .map_err(|_| "readback mapping channel closed".to_string())?
        .map_err(|e| format!("readback map failed: {e}"))?;
    let padded = padded_row_bytes(width) as usize;
    let row_bytes = width as usize * 4;
    {
        let view = ctx.readback.get_mapped_range(..).map_err(|e| format!("get_mapped_range failed: {e:?}"))?;
        if out.len() < row_bytes * height as usize {
            ctx.readback.unmap();
            return Err(format!(
                "output buffer too small: {} < {}",
                out.len(),
                row_bytes * height as usize
            ));
        }
        for y in 0..height as usize {
            let src = y * padded;
            out[y * row_bytes..(y + 1) * row_bytes]
                .copy_from_slice(&view[src..src + row_bytes]);
        }
    }
    ctx.readback.unmap();
    Ok(())
}
