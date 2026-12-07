import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    forward_io::{VertexOutput, FragmentOutput},
    mesh_view_bindings::globals,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
};
struct Water { waves: vec4<f32> }
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> water: Water;
@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr = pbr_input_from_standard_material(in, is_front);
    let p = in.world_position.xy;
    let t = globals.time;
    let a = dot(p, vec2<f32>(0.34,0.19)) + t*1.6;
    let b = dot(p, vec2<f32>(-0.17,0.43)) - t*1.1;
    let slope = vec2<f32>(cos(a)*0.34-cos(b)*0.17, cos(a)*0.19+cos(b)*0.43);
    pbr.N = normalize(pbr.N + vec3<f32>(slope*water.waves.x,0.0));
    let ripple = 0.5+0.25*(sin(a)+sin(b));
    pbr.material.base_color = vec4<f32>(mix(vec3<f32>(0.008,0.12,0.29), vec3<f32>(0.018,0.33,0.47),ripple),1.0);
    // Small moving highlights, broad enough to survive distant map views.
    let glint=pow(max(0.0,sin(a)*sin(b)),12.0)*0.08;
    pbr.material.base_color = vec4<f32>(pbr.material.base_color.rgb+vec3<f32>(glint),1.0);
    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr);
    out.color = main_pass_post_lighting_processing(pbr,out.color);
    return out;
}
