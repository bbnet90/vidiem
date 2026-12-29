// Passes over the whole picture. All pictures hold colours that are multiplied with alpha.
struct Post { mode: u32, count: u32, amount: f32, time: f32, size: vec2<f32>, a: vec2<f32>, p: vec4<f32>, q: vec4<f32>, r: vec4<f32> }
@group(0) @binding(0) var<uniform> post: Post;
@group(0) @binding(1) var tex_a: texture_2d<f32>;
@group(0) @binding(2) var tex_b: texture_2d<f32>;
@group(0) @binding(3) var samp: sampler;
struct Quad { @builtin(position) position: vec4<f32>, @location(0) uv: vec2<f32> }

@vertex fn quad(@builtin(vertex_index) i: u32) -> Quad {
    let p = vec2<f32>(f32(i32(i & 1u) * 4 - 1), f32(i32(i >> 1u) * 4 - 1));
    return Quad(vec4<f32>(p, 0.0, 1.0), vec2<f32>(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5));
}
// amount: opacity
@fragment fn copy(in: Quad) -> @location(0) vec4<f32> { return textureSampleLevel(tex_a, samp, in.uv, 0.0) * post.amount; }
// a: one pixel of the source
@fragment fn half(in: Quad) -> @location(0) vec4<f32> {
    return (textureSampleLevel(tex_a, samp, in.uv + post.a * vec2<f32>(-0.5, -0.5), 0.0) + textureSampleLevel(tex_a, samp, in.uv + post.a * vec2<f32>(0.5, -0.5), 0.0)
        + textureSampleLevel(tex_a, samp, in.uv + post.a * vec2<f32>(-0.5, 0.5), 0.0) + textureSampleLevel(tex_a, samp, in.uv + post.a * vec2<f32>(0.5, 0.5), 0.0)) * 0.25;
}
// a: step of the blur, amount: its width in steps
@fragment fn blur(in: Quad) -> @location(0) vec4<f32> {
    var sum = textureSampleLevel(tex_a, samp, in.uv, 0.0);
    var all = 1.0;
    let k = -0.5 / max(post.amount * post.amount, 1e-4);
    for (var i = 1; i <= 8; i++) {
        let w = exp(k * f32(i * i));
        sum += (textureSampleLevel(tex_a, samp, in.uv + post.a * f32(i), 0.0) + textureSampleLevel(tex_a, samp, in.uv - post.a * f32(i), 0.0)) * w;
        all += 2.0 * w;
    }
    return sum / all;
}
@fragment fn sharpen(in: Quad) -> @location(0) vec4<f32> {
    let o = textureSampleLevel(tex_a, samp, in.uv, 0.0);
    let b = textureSampleLevel(tex_b, samp, in.uv, 0.0);
    return vec4<f32>(clamp(o.rgb + (o.rgb - b.rgb) * post.amount, vec3<f32>(0.0), vec3<f32>(o.a)), o.a);
}
// One area: b inside the shape, a outside. p: picture pixels -> place on the clip (2x2), q: middle of the clip, middle of the area, r: size, feather, turn
@fragment fn area(in: Quad) -> @location(0) vec4<f32> {
    let d0 = in.uv * post.size - post.q.xy;
    let c = vec2<f32>(dot(post.p.xy, d0), dot(post.p.zw, d0)) + 0.5;
    var d = (c - post.q.zw) * vec2<f32>(post.a.x, 1.0);
    let s = sin(-post.r.w); let k = cos(-post.r.w);
    d = vec2<f32>(d.x * k - d.y * s, d.x * s + d.y * k) / vec2<f32>(post.a.x, 1.0);
    let n = d / max(post.r.xy * 0.5, vec2<f32>(0.001));
    var far = 0.0;
    switch post.mode {
        case 0u: { far = length(n); }
        case 1u: { far = max(abs(n.x), abs(n.y)); }
        case 2u: { far = 1.0 + n.y; }
        case 3u: { far = abs(n.y); }
        case 4u: {
            let h = vec2<f32>(abs(n.x) * 1.15, -n.y * 1.1 + 0.15);
            let e = h.y - 0.75 * sqrt(max(h.x, 0.0)) * 0.9;
            far = sqrt(h.x * h.x + e * e) * 1.08;
        }
        default: {
            let ang = atan2(n.x, -n.y);
            let seg = 6.2831853 / 5.0;
            let q = abs(ang - seg * round(ang / seg)) / (seg * 0.5);
            far = length(n) / mix(1.0, 0.42, q);
        }
    }
    var m = 1.0 - smoothstep(1.0 - max(post.r.z, 0.008), 1.0, far);
    if post.count == 1u { m = 1.0 - m; }
    return mix(textureSampleLevel(tex_a, samp, in.uv, 0.0), textureSampleLevel(tex_b, samp, in.uv, 0.0), m);
}
// a: what lies below, b: the clip
@fragment fn blend(in: Quad) -> @location(0) vec4<f32> {
    let a = textureSampleLevel(tex_a, samp, in.uv, 0.0);
    let b = textureSampleLevel(tex_b, samp, in.uv, 0.0);
    if b.a <= 0.0001 { return a; }
    if a.a <= 0.0001 { return b; }
    let ca = a.rgb / a.a; let cb = b.rgb / b.a;
    var c = cb;
    switch post.mode {
        case 1u: { c = 1.0 - (1.0 - ca) * (1.0 - cb); }
        case 2u: { c = ca * cb; }
        case 3u: { c = mix(2.0 * ca * cb, 1.0 - 2.0 * (1.0 - ca) * (1.0 - cb), step(vec3<f32>(0.5), ca)); }
        case 4u: { c = min(vec3<f32>(1.0), ca + cb); }
        case 5u: { c = min(ca, cb); }
        case 6u: { c = max(ca, cb); }
        default: {}
    }
    return vec4<f32>((1.0 - b.a) * a.rgb + (1.0 - a.a) * b.rgb + a.a * b.a * c, b.a + a.a * (1.0 - b.a));
}
