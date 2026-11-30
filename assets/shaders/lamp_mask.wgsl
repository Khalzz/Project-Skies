// A cockpit indicator's face (the AOA indexer, the AR/NWS lights...). Its emissive map is a mask,
// one lamp per channel - each channel glows in its lamp's colour, as lit as the avionics say.

struct Params {
    red: vec4<f32>,
    green: vec4<f32>,
    blue: vec4<f32>,
    mask_gain: f32,
};

fn fragment(f: FragmentIn) -> vec4<f32> {
    let mask = f.emissive * params.mask_gain;
    let glow = mask.r * params.red.rgb * params.red.a
        + mask.g * params.green.rgb * params.green.a
        + mask.b * params.blue.rgb * params.blue.a;
    // The face itself lit like any surface (black), the lamps on top
    return vec4<f32>(f.lighting * f.base_color.rgb + glow, 1.0);
}
