// Takes the HUD out of its image where something is between the eye and its glass (see hud_cover.rs)

struct Params {
    // The HUD's glass as the camera sees it (its space: x right, y up, looking along -z), in meters: its middle
    glass_center: vec4<f32>,
    // The way to its right edge, w: half its width
    glass_right: vec4<f32>,
    // The way to its top edge, w: half its height
    glass_up: vec4<f32>,
    // The camera: tan of half its field of view across and up, its near and far planes
    lens: vec4<f32>,
}

@group(0) @binding(0)
var<uniform> params: Params;

// The world's depth, the cockpit in it
@group(0) @binding(1)
var scene_depth: texture_depth_2d;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0);
}

// Writes nothing (transparent) over the covered pixels, leaves the rest as they are
@fragment
fn fs_main(@builtin(position) pixel: vec4<f32>) -> @location(0) vec4<f32> {
    let ndc = pixel.xy / vec2<f32>(textureDimensions(scene_depth)) * 2.0 - vec2<f32>(1.0);
    // The pixel's ray, one meter of depth long
    let ray = vec3<f32>(ndc.x * params.lens.x, -ndc.y * params.lens.y, -1.0);
    let normal = cross(params.glass_right.xyz, params.glass_up.xyz);
    let facing = dot(ray, normal);
    if (abs(facing) < 1e-6) {
        discard;
    }
    let glass = dot(params.glass_center.xyz, normal) / facing;
    if (glass <= 0.0) {
        discard;
    }
    // Only over the glass
    let on_glass = ray * glass - params.glass_center.xyz;
    if (abs(dot(on_glass, params.glass_right.xyz)) > params.glass_right.w
        || abs(dot(on_glass, params.glass_up.xyz)) > params.glass_up.w) {
        discard;
    }
    // Reversed-Z: 1 at the near plane, 0 at the far one
    let raw = textureLoad(scene_depth, vec2<i32>(pixel.xy), 0);
    let near_plane = params.lens.z;
    let far_plane = params.lens.w;
    let depth = near_plane * far_plane / (near_plane + raw * (far_plane - near_plane));
    if (depth >= glass - 0.02) {
        discard;
    }
    return vec4<f32>(0.0);
}
