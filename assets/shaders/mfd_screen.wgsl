// A cockpit screen's glass (an MFD's) showing a picture the game draws every frame: the material's texture is one
// of the display slots (see src/prefabs/aircraft/avionics/mfd/present.rs). The glass is dark and lit like any
// surface; what's drawn shines on top of it, by itself, in the dark too. Black in the picture adds nothing: a
// label's black box hides the lines under it and shows the glass, the same as the rest of the screen.

struct Params {
    // The glass's own color where nothing's drawn (rgb, linear), lit by the sun
    glass: vec4<f32>,
    // From the mesh's texture coordinates to the picture's (see mfd::uv_map): x = map_x.xyz . (u, v, 1),
    // y = map_y.xyz . (u, v, 1) - the picture upright and whole however the glass's coordinates are laid out
    map_x: vec4<f32>,
    map_y: vec4<f32>,
    // How bright the picture shines (1 as drawn)
    brightness: f32,
    // The picture mirrored across (x) or upside down (y): 1 to, 0 not
    flip: vec2<f32>,
};

fn fragment(f: FragmentIn) -> vec4<f32> {
    let mapped = vec2<f32>(dot(params.map_x.xy, f.uv) + params.map_x.z, dot(params.map_y.xy, f.uv) + params.map_y.z);
    let uv = mix(mapped, vec2<f32>(1.0) - mapped, params.flip);
    // The picture: its lines blended over a cleared (transparent) image, so its color is already times its alpha.
    // Read everywhere (a texture's read in step for the whole quad), kept only on the page
    let on_page = f32(all(uv >= vec2<f32>(0.0)) && all(uv <= vec2<f32>(1.0)));
    let picture = textureSample(t_diffuse, s_diffuse, clamp(uv, vec2<f32>(0.0), vec2<f32>(1.0))) * on_page;
    let glass = f.lighting * params.glass.rgb;
    return vec4<f32>(glass + picture.rgb * params.brightness, 1.0);
}
