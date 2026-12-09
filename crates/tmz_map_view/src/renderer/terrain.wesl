// Ground detail over the baked colours: each surface type gets its own
// world-tiled noise (colour variation) and height (bumped normals).
import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    forward_io::{VertexOutput, FragmentOutput},
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
};
import package::renderer::restoration::break_surface;

struct Terrain { detail: vec4<f32> }
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> terrain: Terrain;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var surface: texture_2d<u32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var ground: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var field_ids: texture_2d<u32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(104) var field_uv: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(105) var field_table: texture_2d<f32>;
// hedge.w: map units per ground texel; track.w: 1 when fields are baked.
// lattice.x: ground texels per street-grid lattice step.
struct FieldColors { hedge: vec4<f32>, track: vec4<f32>, lattice: vec4<f32>, yard: vec4<f32> }
@group(constants::MATERIAL_BIND_GROUP) @binding(106) var<uniform> field_colors: FieldColors;

const HEDGE: u32 = 1u;
const TRACK_U: u32 = 2u;
const TRACK_V: u32 = 4u;
const FURROWS: u32 = 8u;
const FURROWS_ALONG_U: u32 = 16u;
const FARM: u32 = 32u;
// The farmyard: map units from the field's u0 and v0 edges (texels 2..15
// and 2..12 of 3 units, as tmz_terrain's farmstead lays it out).
const FARMYARD: vec4<f32> = vec4<f32>(6.0, 45.0, 6.0, 36.0);
const TABLE_WIDTH: u32 = 2048u;
// Widths in map units, measured into the field from its edge.
const HEDGE_WIDTH: f32 = 2.4;
const TRACK_WIDTH: f32 = 2.8;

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

fn table(id: u32, k: u32) -> vec4<f32> {
    let i = (id - 1u) * 2u + k;
    return textureLoad(field_table, vec2<i32>(i32(i % TABLE_WIDTH), i32(i / TABLE_WIDTH)), 0);
}

// Street-grid coordinates at texel position `t` (0 at the ground's
// top-left corner), interpolated from the lattice as the generator does.
fn grid_at(t: vec2<f32>) -> vec2<f32> {
    let size = vec2<i32>(textureDimensions(field_uv));
    let f = clamp(t / field_colors.lattice.x, vec2<f32>(0.0), vec2<f32>(size - 1));
    let c = min(vec2<i32>(floor(f)), size - 2);
    let k = f - vec2<f32>(c);
    let a = textureLoad(field_uv, c, 0).rg;
    let b = textureLoad(field_uv, c + vec2<i32>(1, 0), 0).rg;
    let d = textureLoad(field_uv, c + vec2<i32>(0, 1), 0).rg;
    let e = textureLoad(field_uv, c + vec2<i32>(1, 1), 0).rg;
    return mix(mix(a, b, k.x), mix(d, e, k.x), k.y);
}

fn inside(p: vec2<f32>, r: vec4<f32>) -> bool {
    return p.x >= r.x && p.x < r.z && p.y >= r.y && p.y < r.w;
}

// 1 within `width` of an edge, 0 beyond, antialiased over the pixel.
fn band(d: f32, width: f32, footprint: f32) -> f32 {
    return 1.0 - smoothstep(width - footprint * 0.5, width + footprint * 0.5, d);
}

struct Fields { found: bool, color: vec3<f32>, b: Blend }

// The field the point at `uv` lies in, drawn from its shape: colour from
// the field's own texels only (no bleeding across the edge), then hedges,
// tracks and furrows.
fn fields(uv: vec2<f32>, b_in: Blend, footprint: f32) -> Fields {
    var out: Fields;
    out.found = false;
    out.b = b_in;
    if field_colors.track.w < 0.5 { return out; }
    let size = vec2<i32>(textureDimensions(field_ids));
    let t = uv * vec2<f32>(size) - 0.5;
    let base = vec2<i32>(floor(t));
    let at = array<vec2<i32>, 4>(vec2<i32>(0, 0), vec2<i32>(1, 0), vec2<i32>(0, 1), vec2<i32>(1, 1));
    var texels: array<vec2<i32>, 4>;
    var ids: vec4<u32>;
    var nearest = 0;
    for (var i = 0; i < 4; i++) {
        texels[i] = clamp(base + at[i], vec2<i32>(0), size - 1);
        ids[i] = textureLoad(field_ids, texels[i], 0).r;
        if b_in.weights[i] > b_in.weights[nearest] { nearest = i; }
    }
    if ids[nearest] == 0u { return out; }
    let w = b_in.weights;
    let tp = uv * vec2<f32>(size);
    let gp = grid_at(tp);
    var chosen = ids[nearest];
    if !inside(gp, table(chosen, 0u)) {
        for (var i = 0; i < 4; i++) {
            if ids[i] > 0u && inside(gp, table(ids[i], 0u)) {
                chosen = ids[i];
                break;
            }
        }
    }
    var color = vec3<f32>(0.0);
    var total = 0.0;
    for (var i = 0; i < 4; i++) {
        if ids[i] == chosen {
            color += w[i] * textureLoad(ground, texels[i], 0).rgb;
            out.b.weights[i] = w[i];
            total += w[i];
        } else {
            out.b.weights[i] = 0.0;
        }
    }
    color /= total;
    out.b.weights /= total;
    // Grid units per map unit, from neighbouring texels.
    let texel = field_colors.hedge.w;
    let gx = grid_at(tp + vec2<f32>(0.5, 0.0)) - grid_at(tp - vec2<f32>(0.5, 0.0));
    let gy = grid_at(tp + vec2<f32>(0.0, 0.5)) - grid_at(tp - vec2<f32>(0.0, 0.5));
    let gu = max(length(vec2<f32>(gx.x, gy.x)), 1e-5) / texel;
    let gv = max(length(vec2<f32>(gx.y, gy.y)), 1e-5) / texel;
    let rect = table(chosen, 0u);
    let info = table(chosen, 1u);
    let flags = u32(info.x + 0.5);
    // Map units from the field's u0 and v0 edges.
    let du = (gp.x - rect.x) / gu;
    let dv = (gp.y - rect.y) / gv;
    if (flags & FURROWS) != 0u && info.y > 0.0 {
        let across = select(du, dv, (flags & FURROWS_ALONG_U) != 0u);
        let phase = abs(fract(across / info.y) - 0.5) * info.y;
        let furrow = band(phase, info.y * 0.18, footprint);
        // Furrows narrower than a pixel fade to their average.
        let fade = 1.0 - smoothstep(info.y * 0.3, info.y * 0.8, footprint);
        color *= 1.0 - 0.12 * furrow * fade;
    }
    if (flags & HEDGE) != 0u {
        let hedge = band(min(du, dv), HEDGE_WIDTH, footprint);
        color = mix(color, field_colors.hedge.rgb, hedge);
        if hedge > 0.5 { out.b.kinds = vec4<u32>(TREES); }
    }
    if (flags & FARM) != 0u {
        let yard = (1.0 - band(du, FARMYARD.x, footprint)) * band(du, FARMYARD.y, footprint)
            * (1.0 - band(dv, FARMYARD.z, footprint)) * band(dv, FARMYARD.w, footprint);
        color = mix(color, field_colors.yard.rgb, yard);
        if yard > 0.5 { out.b.kinds = vec4<u32>(PAVED); }
    }
    var track = 0.0;
    if (flags & TRACK_U) != 0u { track = max(track, band(du, TRACK_WIDTH, footprint)); }
    if (flags & TRACK_V) != 0u { track = max(track, band(dv, TRACK_WIDTH, footprint)); }
    color = mix(color, field_colors.track.rgb, track);
    if track > 0.5 { out.b.kinds = vec4<u32>(SOIL); }
    out.found = true;
    out.color = color;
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
    let field = fields(in.uv, blend(in.uv), footprint);
    let b = field.b;
    if field.found {
        pbr.material.base_color = vec4<f32>(field.color, 1.0);
    }
    let here = blended(b, p, footprint);
    let e = 0.3;
    let dx = blended(b, p + vec2<f32>(e, 0.0), footprint).x - here.x;
    let dy = blended(b, p + vec2<f32>(0.0, e), footprint).x - here.x;
    let slope = vec2<f32>(dx, dy) / e * terrain.detail.y;
    pbr.N = normalize(pbr.N - vec3<f32>(slope, 0.0));
    let tint = mix(vec3<f32>(1.0), here.yzw, terrain.detail.x);
    pbr.material.base_color = vec4<f32>(pbr.material.base_color.rgb * tint, 1.0);
    let broken = break_surface(&pbr, in.world_position.xyz);
    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr);
    out.color = vec4<f32>(out.color.rgb + broken.glow, out.color.a);
    out.color = main_pass_post_lighting_processing(pbr, out.color);
    return out;
}
