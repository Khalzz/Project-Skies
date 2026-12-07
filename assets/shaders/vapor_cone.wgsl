// The vapor cone around a jet near Mach 1: noise running back over nested shells (aircraft/vapor.rs
// builds them), thickening toward the back and ending at once where the shock is.
// Texture coordinates: y 0 in front .. 1 at the back, x 0..1 around, plus 2 for every shell inside it.

struct Params {
    color: vec3<f32>,
    strength: f32,
    opacity: f32,
    flow_speed: f32,
    wisps: f32,
    stretch: f32,
    raggedness: f32,
    front_fade: f32,
    back_fade: f32,
    soft_edge: f32,
};

// The depth of the solid world (vapor_cone.ron's `reads: [Depth]`)
@group(0) @binding(16)
var scene_depth: texture_2d<f32>;
@group(0) @binding(17)
var scene_depth_sampler: sampler;

const LAYERS: f32 = 6.0; // vapor.rs's CONE_LAYERS

// The same noise as vapor.wgsl's
fn hash(cell: vec3<i32>) -> f32 {
    var h = bitcast<u32>(cell.x) * 374761393u + bitcast<u32>(cell.y) * 668265263u + bitcast<u32>(cell.z) * 2147483647u;
    h = (h ^ (h >> 13u)) * 1274126177u;
    h = h ^ (h >> 16u);
    return f32(h & 0xffffu) / 65535.0;
}

// Smooth noise, 0..1
fn noise(p: vec3<f32>) -> f32 {
    let cell = vec3<i32>(floor(p));
    let f = fract(p);
    let s = f * f * (3.0 - 2.0 * f);
    let near = mix(
        mix(hash(cell), hash(cell + vec3<i32>(1, 0, 0)), s.x),
        mix(hash(cell + vec3<i32>(0, 1, 0)), hash(cell + vec3<i32>(1, 1, 0)), s.x),
        s.y,
    );
    let far = mix(
        mix(hash(cell + vec3<i32>(0, 0, 1)), hash(cell + vec3<i32>(1, 0, 1)), s.x),
        mix(hash(cell + vec3<i32>(0, 1, 1)), hash(cell + vec3<i32>(1, 1, 1)), s.x),
        s.y,
    );
    return mix(near, far, s.z);
}

fn wisps(position: vec3<f32>) -> f32 {
    let scale = vec3<f32>(params.wisps, params.wisps, params.wisps / params.stretch);
    let p = position * scale;
    let flow = vec3<f32>(0.0, 0.0, engine.time * params.flow_speed * scale.z);
    return noise(p - flow) * 0.55
        + noise(p * 2.1 - flow * 2.6 + 17.0) * 0.3
        + noise(p * 4.3 - flow * 5.6 + 41.0) * 0.15;
}

fn fragment(f: FragmentIn) -> vec4<f32> {
    let layer = floor(f.uv.x / 2.0);
    let outward = layer / (LAYERS - 1.0);
    let back = f.uv.y;
    let strength = clamp(params.strength, 0.0, 1.0);

    // Gathers slowly from the front, gone at once at the shock; weak, only the part by the shock is left
    let gather = mix(0.45, 0.0, strength);
    var cover = smoothstep(gather, gather + params.front_fade, back)
        * (1.0 - smoothstep(1.0 - params.back_fade, 1.0, back));
    // Thinner the farther out
    cover *= 1.0 - 0.4 * outward * outward;

    let torn = (1.0 - wisps(f.local_position)) * params.raggedness;
    var density = smoothstep(0.0, 0.8, cover * mix(0.8, 1.25, strength) - torn);
    density *= smoothstep(0.0, 0.25, strength);

    // Seen at a slant there's more of it to look through
    let slant = max(abs(dot(f.normal, view_direction(f.position))), 0.25);
    var alpha = 1.0 - exp(-density * params.opacity / slant);

    // Fading into whatever solid is right behind it
    let point = camera.view_proj * vec4<f32>(f.position, 1.0);
    let uv = vec2<f32>(point.x / point.w * 0.5 + 0.5, 0.5 - point.y / point.w * 0.5);
    let size = vec2<f32>(textureDimensions(scene_depth));
    let behind = linear_depth(textureLoad(scene_depth, vec2<i32>(uv * size), 0).x);
    let gap = behind - linear_depth(point.z / point.w);
    alpha *= clamp(gap / max(params.soft_edge, 0.001), 0.0, 1.0);

    // Lit like the cloud over the wings
    let light = engine.ambient_color + engine.sun_color * (0.4 + 0.6 * max(engine.sun_direction.y, 0.0));
    return vec4<f32>(params.color * light, alpha);
}
