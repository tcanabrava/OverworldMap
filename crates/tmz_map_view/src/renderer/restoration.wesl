// The broken world, shared by every city surface. Materials carrying the
// repair mask bind it at 110..112 (see restoration.rs).
import bevy_pbr::render::{
    mesh_view_bindings::globals,
    pbr_types::PbrInput,
};

struct Restoration {
    // xy: south-west corner of the mask, zw: north-east corner.
    bounds: vec4<f32>,
    // rgb: linear tint of the broken world; w: 1 while it is shown.
    tint: vec4<f32>,
    // x: desaturation, y: darkening, z: glitch.
    look: vec4<f32>,
    // rgb: linear seam glow; w: its strength.
    seam: vec4<f32>,
}
@group(constants::MATERIAL_BIND_GROUP) @binding(110) var<uniform> restoration: Restoration;
@group(constants::MATERIAL_BIND_GROUP) @binding(111) var repair_mask: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(112) var repair_sampler: sampler;

// amount: 0 repaired .. 1 broken. glow: light to add after lighting.
// lit: 0 when a lit window has died here.
struct Broken {
    amount: f32,
    glow: vec3<f32>,
    lit: f32,
}

fn hash(p: vec3<f32>) -> f32 {
    var q = fract(p * vec3<f32>(0.1031, 0.1030, 0.0973));
    q += dot(q, q.yxz + 33.33);
    return fract((q.x + q.y) * q.z);
}

fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash(vec3<f32>(i, 0.0));
    let b = hash(vec3<f32>(i + vec2<f32>(1.0, 0.0), 0.0));
    let c = hash(vec3<f32>(i + vec2<f32>(0.0, 1.0), 0.0));
    let d = hash(vec3<f32>(i + vec2<f32>(1.0, 1.0), 0.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

// Recolours `pbr` where `world` is not repaired. Call before lighting.
fn break_surface(pbr: ptr<function, PbrInput>, world: vec3<f32>) -> Broken {
    var out = Broken(0.0, vec3<f32>(0.0), 1.0);
    if restoration.tint.w < 0.5 {
        return out;
    }
    let p = world.xy;
    // Map units per pixel: seam and glitch blocks fade before they shrink
    // into noise on distant views. Taken before any non-uniform branch.
    let footprint = length(fwidth(world));
    let fine = 1.0 - smoothstep(1.2, 3.0, footprint);
    // Warp the lookup so repaired areas end in an organic frontier, not in
    // the mask's round discs.
    let warp = vec2<f32>(noise(p * 0.018), noise(p * 0.018 + 41.0)) - 0.5;
    let at = p + warp * 70.0;
    let uv = (at - restoration.bounds.xy) / (restoration.bounds.zw - restoration.bounds.xy);
    let mask = textureSampleLevel(repair_mask, repair_sampler, uv, 0.0).r;
    let ragged = (noise(p * 0.09) - 0.5) * 0.3 + (noise(p * 0.4) - 0.5) * 0.1;
    let repaired = mask + ragged;
    out.amount = 1.0 - smoothstep(0.42, 0.58, repaired);
    let t = globals.time;
    let pulse = 0.75 + 0.25 * sin(t * 2.4 + p.x * 0.02 + p.y * 0.015);
    let seam = (1.0 - smoothstep(0.0, 0.09, abs(repaired - 0.5))) * step(0.02, mask) * fine;
    out.glow = restoration.seam.rgb * restoration.seam.w * seam * pulse;
    if out.amount <= 0.0 {
        return out;
    }

    let base = (*pbr).material.base_color;
    let grey = vec3<f32>(dot(base.rgb, vec3<f32>(0.2126, 0.7152, 0.0722)));
    var broken = mix(base.rgb, grey, restoration.look.x);
    broken *= (1.0 - restoration.look.y) * restoration.tint.rgb;
    let glitch = restoration.look.z * fine;
    // Blocks of the world that flicker, a few times a second.
    let block = floor(world / 6.0);
    let tick = floor(t * 5.0 + hash(block) * 7.0);
    if hash(block + vec3<f32>(tick * 0.37, tick * 1.13, 0.0)) > 1.0 - glitch * 0.08 {
        broken = restoration.tint.rgb * (0.4 + 0.6 * hash(block + tick));
        out.glow += restoration.tint.rgb * 0.15 * glitch * out.amount;
    }
    // Faint scanlines that crawl across the broken ground.
    broken *= 1.0 - glitch * 0.18 * step(0.5, fract(p.y * 0.25 - t * 0.6));
    (*pbr).material.base_color = vec4<f32>(mix(base.rgb, broken, out.amount), base.a);

    // Lit windows: most die, a few flicker.
    let window = floor(world / 2.5);
    let flick = floor(t * 3.0 + hash(window) * 11.0);
    let alive = step(0.55 + glitch * 0.4, hash(window + flick * 0.71));
    out.lit = mix(1.0, alive, out.amount);
    return out;
}
