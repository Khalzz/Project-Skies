// The cloud over a lifting wing: noise running back over a stack of thin sheets (vapor.rs builds them).
// Texture coordinates: y 0 at the leading edge .. 1 at the back end, x 0 inboard .. 1 at the tip, plus
// 2 for every sheet under it - so any mesh with plain 0..1 coordinates laid out like that works too.

struct Params {
    color: vec3<f32>,
    strength: f32,
    coverage: f32,
    position: f32,
    opacity: f32,
    flow_speed: f32,
    wisps: f32,
    stretch: f32,
    raggedness: f32,
    soft_edge: f32,
};

// The depth of the solid world (vapor.ron's `reads: [Depth]`)
@group(0) @binding(16)
var scene_depth: texture_2d<f32>;
@group(0) @binding(17)
var scene_depth_sampler: sampler;

const LAYERS: f32 = 6.0; // vapor.rs's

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

// Three sizes of it, the small ones running back faster so it boils instead of sliding
fn wisps(position: vec3<f32>) -> f32 {
    let scale = vec3<f32>(params.wisps, params.wisps * 1.5, params.wisps / params.stretch);
    let p = position * scale;
    let flow = vec3<f32>(0.0, 0.0, engine.time * params.flow_speed * scale.z);
    return noise(p - flow) * 0.55
        + noise(p * 2.1 - flow * 2.6 + 17.0) * 0.3
        + noise(p * 4.3 - flow * 5.6 + 41.0) * 0.15;
}

fn fragment(f: FragmentIn) -> vec4<f32> {
    let layer = floor(f.uv.x / 2.0);
    let height = layer / (LAYERS - 1.0);
    let along = f.uv.x - 2.0 * layer;
    let back = f.uv.y;
    let strength = clamp(params.strength, 0.0, 1.0);

    // It starts where the pressure drops the most, by the leading edge at the wing's root, and clears as the
    // pressure comes back toward the trailing edge. Harder pulls start it right at the edge and carry it farther back and out, as far as
    // `coverage` lets it. Outboard it starts farther back, so it tapers off instead of ending square
    let reach = strength * clamp(params.coverage, 0.0, 1.0);
    let start = mix(0.15, 0.0, strength) + 0.1 * along + params.position;
    let end = mix(0.5, 0.85, reach) + params.position;
    let outer = mix(0.35, 1.0, reach);
    var cover = smoothstep(start, start + 0.08, back) * (1.0 - smoothstep(end - 0.4, end, back));
    // Thickest inboard, thinning out toward the tip and upward
    cover *= smoothstep(0.0, 0.08, along) * (1.0 - smoothstep(outer * 0.35, outer, along));
    cover *= 1.0 - 0.6 * height * height;

    // Torn by the noise, the thin parts first
    let torn = (1.0 - wisps(f.local_position)) * params.raggedness;
    var density = smoothstep(0.0, 0.7, cover * mix(0.85, 1.3, strength) - torn);
    density *= smoothstep(0.0, 0.25, strength);

    // Seen at a slant there's more of it to look through
    let slant = max(abs(dot(f.normal, view_direction(f.position))), 0.2);
    var alpha = 1.0 - exp(-density * params.opacity / slant);

    // Fading into whatever solid is right behind it
    let point = camera.view_proj * vec4<f32>(f.position, 1.0);
    let uv = vec2<f32>(point.x / point.w * 0.5 + 0.5, 0.5 - point.y / point.w * 0.5);
    let size = vec2<f32>(textureDimensions(scene_depth));
    let behind = linear_depth(textureLoad(scene_depth, vec2<i32>(uv * size), 0).x);
    let gap = behind - linear_depth(point.z / point.w);
    alpha *= clamp(gap / max(params.soft_edge, 0.001), 0.0, 1.0);

    // Lit like the engine's trails: a cloud scatters the light, whichever way its sheets face
    let light = engine.ambient_color + engine.sun_color * (0.4 + 0.6 * max(engine.sun_direction.y, 0.0));
    return vec4<f32>(params.color * light, alpha);
}
