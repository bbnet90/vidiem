// The finished picture as the encoder wants it: brightness in full size, colour in half size (BT.709, limited range)
@group(0) @binding(0) var t: texture_2d<f32>;
@group(0) @binding(1) var s: sampler;
struct Q { @builtin(position) p: vec4<f32>, @location(0) uv: vec2<f32> }
@vertex fn vs(@builtin(vertex_index) i: u32) -> Q {
    let p = vec2<f32>(f32(i32(i & 1u) * 4 - 1), f32(i32(i >> 1u) * 4 - 1));
    return Q(vec4<f32>(p, 0.0, 1.0), vec2<f32>(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5));
}
@fragment fn luma(q: Q) -> @location(0) vec4<f32> {
    let y = dot(textureSampleLevel(t, s, q.uv, 0.0).rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
    return vec4<f32>((16.0 + 219.0 * y) / 255.0, 0.0, 0.0, 1.0);
}
@fragment fn chroma(q: Q) -> @location(0) vec4<f32> {
    // Left-sited, as players expect it
    let px = 1.0 / vec2<f32>(textureDimensions(t));
    let at = q.uv - vec2<f32>(px.x * 0.5, 0.0);
    let c = textureSampleLevel(t, s, at - vec2<f32>(px.x * 0.5, 0.0), 0.0).rgb * 0.5 + textureSampleLevel(t, s, at + vec2<f32>(px.x * 0.5, 0.0), 0.0).rgb * 0.5;
    let y = dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
    return vec4<f32>((128.0 + 224.0 * (c.b - y) / 1.8556) / 255.0, (128.0 + 224.0 * (c.r - y) / 1.5748) / 255.0, 0.0, 1.0);
}
