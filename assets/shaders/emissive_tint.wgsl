// A cockpit part with a light in it (the landing gear handle's knob...). The mesh is drawn as the file has it,
// lit like any surface; only where its material glows (its emissive) shines, in the colour the avionics ask for.
// Parts that don't glow (emissive black) are untouched, so one material covers the whole mesh.

struct Params {
    tint: vec4<f32>,
    gain: f32,
};

fn fragment(f: FragmentIn) -> vec4<f32> {
    // How much this spot is the light: the file's emissive, whatever colour it was exported in
    let mask = max(max(f.emissive.r, f.emissive.g), f.emissive.b) * params.gain;
    let glow = mask * params.tint.rgb * params.tint.a;
    // Lit, the lens's own colour gives way to the lamp's - added on top of it, the lamp would look washed out
    let base = f.lighting * f.base_color.rgb * (1.0 - clamp(mask, 0.0, 1.0) * params.tint.a);
    return vec4<f32>(base + glow, 1.0);
}
