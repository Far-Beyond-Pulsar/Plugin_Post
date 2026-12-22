// A capture's lit scene-linear colour into the picture widgets and materials
// sample: exposed, clipped by the target's range, sRGB-encoded by its format.
// The two targets are the same size, so it reads one texel per pixel.

@group(0) @binding(0) var hdr: texture_2d<f32>;
// x: the exposure multiplier.
@group(0) @binding(1) var<uniform> exposure: vec4<f32>;

@vertex
fn vs(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let p = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4<f32>(p * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
}

@fragment
fn fs(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let colour = textureLoad(hdr, vec2<i32>(position.xy), 0).rgb;
    return vec4<f32>(colour * exposure.x, 1.0);
}
