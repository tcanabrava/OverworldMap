// Roads, buildings, trees and lit windows: the standard material with the
// broken world drawn over it.
import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    forward_io::{VertexOutput, FragmentOutput},
    pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing},
    pbr_types::STANDARD_MATERIAL_FLAGS_UNLIT_BIT,
};
import package::renderer::restoration::break_surface;

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr = pbr_input_from_standard_material(in, is_front);
    pbr.material.base_color = alpha_discard(
        pbr.material.flags,
        pbr.material.alpha_cutoff,
        pbr.material.base_color,
    );
    let broken = break_surface(&pbr, in.world_position.xyz);
    var out: FragmentOutput;
    if (pbr.material.flags & STANDARD_MATERIAL_FLAGS_UNLIT_BIT) == 0u {
        out.color = apply_pbr_lighting(pbr);
    } else {
        if broken.lit < 0.5 {
            discard;
        }
        out.color = pbr.material.base_color;
    }
    out.color = vec4<f32>(out.color.rgb + broken.glow, out.color.a);
    out.color = main_pass_post_lighting_processing(pbr, out.color);
    return out;
}
