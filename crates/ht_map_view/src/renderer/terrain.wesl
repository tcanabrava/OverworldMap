// Ground detail over the baked colours: each surface type gets its own
// world-tiled noise (colour variation) and height (bumped normals).
import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    forward_io::{VertexOutput, FragmentOutput},
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
};

struct Terrain { detail: vec4<f32> }
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> terrain: Terrain;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var surface: texture_2d<u32>;

const GRASS: u32 = 0u;
const TREES: u32 = 1u;
const FIELD: u32 = 2u;
const PAVED: u32 = 3u;
const SOIL: u32 = 4u;

fn hash12(p: vec2<f32>) -> f32 {
    var p3 = fract(vec3<f32>(p.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

fn hash22(p: vec2<f32>) -> vec2<f32> {
    var p3 = fract(vec3<f32>(p.xyx) * vec3<f32>(0.1031, 0.1030, 0.0973));
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.xx + p3.yz) * p3.zy);
}

fn value_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(hash12(i), hash12(i + vec2<f32>(1.0, 0.0)), u.x),
        mix(hash12(i + vec2<f32>(0.0, 1.0)), hash12(i + vec2<f32>(1.0, 1.0)), u.x),
        u.y,
    );
}

// Roughly -1..1. Octaves finer than a few pixels fade out instead of
// shimmering when zoomed out.
fn fbm(p: vec2<f32>, wavelength: f32, octaves: i32, footprint: f32) -> f32 {
    var sum = 0.0;
    var amp = 0.5;
    var w = wavelength;
    for (var i = 0; i < octaves; i++) {
        let fade = smoothstep(footprint * 1.5, footprint * 4.0, w);
        sum += amp * fade * (value_noise(p / w) * 2.0 - 1.0);
        w *= 0.49;
        amp *= 0.5;
    }
    return sum;
}

// Distance to the nearest scattered point: 0 at a tree's centre.
fn worley(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    var d = 8.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let g = vec2<f32>(f32(x), f32(y));
            let r = g + hash22(i + g) * 0.8 + 0.1 - f;
            d = min(d, dot(r, r));
        }
    }
    return sqrt(d);
}

// x: height (map units, small), yzw: albedo multiplier.
fn detail(kind: u32, p: vec2<f32>, footprint: f32) -> vec4<f32> {
    let snow = terrain.detail.z;
    switch kind {
        case GRASS: {
            let tufts = fbm(p, 3.0, 3, footprint);
            let patches = fbm(p + 71.0, 40.0, 3, footprint);
            // Drier, yellower stretches among the green.
            let dry = smoothstep(0.05, 0.4, fbm(p + 211.0, 70.0, 2, footprint)) * (1.0 - snow);
            let light = 1.0 + mix(1.0, 0.3, snow) * (0.16 * patches + 0.08 * tufts);
            let hue = mix(vec3<f32>(1.0), vec3<f32>(1.18, 1.06, 0.72), dry * 0.6);
            return vec4<f32>(tufts * mix(0.4, 0.12, snow), hue * light);
        }
        case TREES: {
            // Tree crowns about 5 units across, with dark gaps between them.
            let fade = smoothstep(footprint * 1.5, footprint * 4.0, 5.0);
            let crown = 1.0 - smoothstep(0.0, 0.75, worley(p / 5.0));
            let leaves = fbm(p, 1.2, 2, footprint);
            let shade = mix(0.92, mix(0.62, 1.12, crown), fade);
            return vec4<f32>(fade * (crown * 1.4 + leaves * 0.15),
                vec3<f32>(shade + 0.06 * fbm(p + 13.0, 35.0, 2, footprint)));
        }
        case FIELD: {
            let clods = fbm(p, 2.0, 2, footprint);
            return vec4<f32>(clods * 0.2, vec3<f32>(1.0 + 0.07 * fbm(p + 5.0, 30.0, 3, footprint)));
        }
        case PAVED: {
            let grain = fbm(p, 0.8, 2, footprint);
            return vec4<f32>(grain * 0.05, vec3<f32>(1.0 + 0.05 * fbm(p + 3.0, 12.0, 3, footprint)));
        }
        default: {
            let grit = fbm(p, 1.5, 3, footprint);
            return vec4<f32>(grit * 0.25, vec3<f32>(1.0 + 0.12 * fbm(p + 9.0, 8.0, 3, footprint)));
        }
    }
}

// The four ground texels around `uv`, blended bilinearly so surface
// borders are as soft as the colours.
struct Blend { kinds: vec4<u32>, weights: vec4<f32> }

fn blend(uv: vec2<f32>) -> Blend {
    let size = vec2<i32>(textureDimensions(surface));
    let t = uv * vec2<f32>(size) - 0.5;
    let base = vec2<i32>(floor(t));
    let f = fract(t);
    let at = array<vec2<i32>, 4>(vec2<i32>(0, 0), vec2<i32>(1, 0), vec2<i32>(0, 1), vec2<i32>(1, 1));
    var out: Blend;
    for (var i = 0; i < 4; i++) {
        let texel = clamp(base + at[i], vec2<i32>(0), size - 1);
        out.kinds[i] = textureLoad(surface, texel, 0).r;
    }
    out.weights = vec4<f32>((1.0 - f.x) * (1.0 - f.y), f.x * (1.0 - f.y), (1.0 - f.x) * f.y, f.x * f.y);
    return out;
}

fn blended(b: Blend, p: vec2<f32>, footprint: f32) -> vec4<f32> {
    var sum = vec4<f32>(0.0);
    for (var i = 0; i < 4; i++) {
        // Texels sharing a surface evaluate it once.
        var seen = false;
        for (var j = 0; j < i; j++) {
            seen = seen || b.kinds[j] == b.kinds[i];
        }
        if seen { continue; }
        var w = 0.0;
        for (var j = i; j < 4; j++) {
            if b.kinds[j] == b.kinds[i] { w += b.weights[j]; }
        }
        sum += w * detail(b.kinds[i], p, footprint);
    }
    return sum;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr = pbr_input_from_standard_material(in, is_front);
    if terrain.detail.w > 0.5 {
        var o: FragmentOutput;
        o.color = apply_pbr_lighting(pbr);
        o.color = main_pass_post_lighting_processing(pbr, o.color);
        return o;
    }
    let p = in.world_position.xy;
    // Map units covered by one pixel.
    let footprint = max(length(fwidth(p)), 0.001);
    let b = blend(in.uv);
    let here = blended(b, p, footprint);
    let e = 0.3;
    let dx = blended(b, p + vec2<f32>(e, 0.0), footprint).x - here.x;
    let dy = blended(b, p + vec2<f32>(0.0, e), footprint).x - here.x;
    let slope = vec2<f32>(dx, dy) / e * terrain.detail.y;
    pbr.N = normalize(pbr.N - vec3<f32>(slope, 0.0));
    let tint = mix(vec3<f32>(1.0), here.yzw, terrain.detail.x);
    pbr.material.base_color = vec4<f32>(pbr.material.base_color.rgb * tint, 1.0);
    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr);
    out.color = main_pass_post_lighting_processing(pbr, out.color);
    return out;
}
