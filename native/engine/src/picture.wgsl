// One clip onto the picture: reads the decoder's own format, then key, colours and edges in one pass.
struct Layer {
    m: vec4<f32>,        // columns of the 2x2 part: picture pixels per clip width and height
    c: vec4<f32>,        // middle in picture pixels, size of the picture
    u: vec4<f32>,        // clip place -> upright source place, 2x2
    v: vec4<f32>,        // offset, size of the source texture in pixels
    a: vec4<f32>,        // opacity, time, kind (0 Y+UV, 1 Y U V, 2 straight, 3 multiplied), 16-bit scale
    y: vec4<f32>,        // Kr, Kb, full range, curve (0 SDR, 1 PQ, 2 HLG)
    key: vec4<f32>,      // colour that is taken out, on
    f: vec4<f32>,        // tolerance, softness, has colours, has cutout
    c0: vec4<f32>,       // brightness, contrast, saturation, temperature
    c1: vec4<f32>,       // tint, highlights, shadows, vignette
    c2: vec4<f32>,       // grain, mono, wide colours, quarter turns clockwise
    lift: vec4<f32>,
    gamma: vec4<f32>,
    gain: vec4<f32>,
}
@group(0) @binding(0) var<uniform> l: Layer;
@group(0) @binding(1) var t0: texture_2d<f32>;
@group(0) @binding(2) var t1: texture_2d<f32>;
@group(0) @binding(3) var t2: texture_2d<f32>;
@group(0) @binding(4) var cutout: texture_2d<f32>;
@group(0) @binding(5) var smp: sampler;
@group(0) @binding(6) var table: texture_3d<f32>;

struct Out { @builtin(position) position: vec4<f32>, @location(0) uv: vec2<f32>, @location(1) upright: vec2<f32>, @location(2) place: vec2<f32>, @location(3) picture: vec2<f32> }

@vertex fn vs(@builtin(vertex_index) i: u32) -> Out {
    let q = vec2<f32>(f32(i & 1u), f32(i >> 1u)) - 0.5;
    // One pixel larger, so that the soft edge has room
    let grow = vec2<f32>(1.0) + 2.0 / max(vec2<f32>(length(l.m.xy), length(l.m.zw)), vec2<f32>(1.0));
    let p = q * grow;
    let px = l.m.xy * p.x + l.m.zw * p.y + l.c.xy;
    var o: Out;
    o.picture = px / l.c.zw;
    o.position = vec4<f32>(o.picture.x * 2.0 - 1.0, 1.0 - o.picture.y * 2.0, 0.0, 1.0);
    o.place = p;
    o.upright = l.u.xy * p.x + l.u.zw * p.y + l.v.xy;
    let turn = u32(l.c2.w);
    o.uv = o.upright;
    if turn == 1u { o.uv = vec2<f32>(o.upright.y, 1.0 - o.upright.x); }
    if turn == 2u { o.uv = 1.0 - o.upright; }
    if turn == 3u { o.uv = vec2<f32>(1.0 - o.upright.y, o.upright.x); }
    return o;
}

fn yuv(uv: vec2<f32>) -> vec4<f32> {
    let kind = u32(l.a.z);
    if kind >= 2u {
        var t = textureSampleLevel(t0, smp, uv, 0.0);
        if kind == 2u { t = vec4<f32>(t.rgb * t.a, t.a); }
        return t;
    }
    var n = vec3<f32>(textureSampleLevel(t0, smp, uv, 0.0).r, 0.0, 0.0);
    if kind == 0u { n = vec3<f32>(n.x, textureSampleLevel(t1, smp, uv, 0.0).rg); }
    else { n = vec3<f32>(n.x, textureSampleLevel(t1, smp, uv, 0.0).r, textureSampleLevel(t2, smp, uv, 0.0).r); }
    n *= l.a.w;
    var y = n.x;
    var c = n.yz - 128.0 / 255.0;
    if l.y.z < 0.5 { y = (y - 16.0 / 255.0) * (255.0 / 219.0); c *= 255.0 / 224.0; }
    let kr = l.y.x; let kb = l.y.y; let kg = 1.0 - kr - kb;
    let r = y + 2.0 * (1.0 - kr) * c.y;
    let b = y + 2.0 * (1.0 - kb) * c.x;
    let g = (y - kr * r - kb * b) / kg;
    return vec4<f32>(clamp(vec3<f32>(r, g, b), vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
// Several samples per pixel when the clip is shown much smaller than it is, so that fine lines do not flicker
fn take(uv: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>) -> vec4<f32> {
    let foot = max(length(dx * l.v.zw), length(dy * l.v.zw));
    let n = clamp(i32(ceil(foot * 0.5 - 0.2)), 1, 4);
    if n == 1 { return yuv(uv); }
    var sum = vec4<f32>(0.0);
    for (var j = 0; j < n; j++) { for (var i = 0; i < n; i++) {
        let o = (vec2<f32>(f32(i), f32(j)) + 0.5) / f32(n) - 0.5;
        sum += yuv(uv + dx * o.x + dy * o.y);
    } }
    return sum / f32(n * n);
}
fn sdr(c: vec3<f32>) -> vec3<f32> {
    var lin: vec3<f32>; // 1.0 is white paper, 203 nits
    if l.y.w < 1.5 {
        let e = pow(c, vec3<f32>(1.0 / 78.84375));
        lin = pow(max(e - 0.8359375, vec3<f32>(0.0)) / (18.8515625 - 18.6875 * e), vec3<f32>(1.0 / 0.1593017578125)) * (10000.0 / 203.0);
    } else {
        let lo = c * c / 3.0;
        let hi = (exp((c - 0.55991073) / 0.17883277) + 0.28466892) / 12.0;
        let s = select(hi, lo, c <= vec3<f32>(0.5));
        let y = dot(s, vec3<f32>(0.2627, 0.678, 0.0593));
        lin = s * pow(max(y, 1e-5), 0.2) * (1000.0 / 203.0);
    }
    if l.c2.z > 0.5 {
        lin = vec3<f32>(dot(lin, vec3<f32>(1.6605, -0.5876, -0.0728)), dot(lin, vec3<f32>(-0.1246, 1.1329, -0.0083)), dot(lin, vec3<f32>(-0.0182, -0.1006, 1.1187)));
    }
    lin = max(lin, vec3<f32>(0.0));
    let top = max(max(lin.r, lin.g), max(lin.b, 1e-5));
    let white = 4.9;
    let mapped = top * (1.0 + top / (white * white)) / (1.0 + top);
    // Skin and grey stay where they were; only bright parts are pressed together
    let knee = mix(top, mapped * 1.15, smoothstep(0.2, 1.2, top));
    return pow(clamp(lin * (min(knee, 1.0) / top), vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(1.0 / 2.2));
}
fn hash(p: vec2<f32>) -> f32 {
    var q = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}
fn cbcr(c: vec3<f32>) -> vec2<f32> { return vec2<f32>(dot(c, vec3<f32>(-0.168736, -0.331264, 0.5)), dot(c, vec3<f32>(0.5, -0.418688, -0.081312))); }
const LUMA = vec3<f32>(0.2126, 0.7152, 0.0722);

@fragment fn fs(in: Out) -> @location(0) vec4<f32> {
    let dx = dpdx(in.uv); let dy = dpdy(in.uv);
    let w = max(fwidth(in.place), vec2<f32>(1e-6));
    let cover = clamp((0.5 - abs(in.place)) / w + 0.5, vec2<f32>(0.0), vec2<f32>(1.0));
    var alpha = cover.x * cover.y;
    if alpha <= 0.0 || in.upright.x < -0.002 || in.upright.x > 1.002 || in.upright.y < -0.002 || in.upright.y > 1.002 { return vec4<f32>(0.0); }
    let t = take(in.uv, dx, dy);
    if t.a <= 0.0001 { return vec4<f32>(0.0); }
    var rgb = clamp(t.rgb / t.a, vec3<f32>(0.0), vec3<f32>(1.0));
    alpha *= t.a;
    if l.y.w > 0.5 { rgb = sdr(rgb); }
    if l.f.w > 0.5 { alpha *= smoothstep(0.12, 0.88, textureSampleLevel(cutout, smp, in.upright, 0.0).r); }
    if l.key.w > 0.5 {
        let d = distance(cbcr(rgb), cbcr(l.key.rgb));
        let tol = l.f.x * 0.5;
        let soft = max(0.001, l.f.y * 0.35);
        alpha *= smoothstep(tol, tol + soft, d);
        let luma = dot(rgb, LUMA);
        let k = l.key.rgb - vec3<f32>(dot(l.key.rgb, LUMA));
        let kk = dot(k, k);
        if kk > 0.001 {
            let spill = 1.0 - smoothstep(tol, tol + soft * 2.5 + 0.12, d);
            let excess = max(0.0, dot(rgb - vec3<f32>(luma), k) / kk);
            rgb = clamp(rgb - k * excess * spill * 0.85, vec3<f32>(0.0), vec3<f32>(1.0));
        }
    }
    if l.f.z > 0.5 {
        rgb.r += l.c0.w * 0.14 - l.c1.x * 0.04;
        rgb.g -= l.c1.x * 0.11;
        rgb.b -= l.c0.w * 0.14 + l.c1.x * 0.04;
        rgb = rgb * (1.0 + l.c0.x * 0.4) + l.c0.x * 0.15;
        let y = clamp(dot(rgb, LUMA), 0.0, 1.0);
        rgb += vec3<f32>(l.c1.z * 0.42 * (1.0 - y) * (1.0 - y) + l.c1.y * 0.42 * y * y);
        let c = select(1.0 + l.c0.y * 0.7, 1.0 + l.c0.y * 1.2, l.c0.y >= 0.0);
        rgb = clamp((rgb - 0.5) * c + 0.5, vec3<f32>(0.0), vec3<f32>(1.0));
        rgb = rgb * l.gain.rgb + l.lift.rgb * (1.0 - rgb);
        rgb = pow(max(rgb, vec3<f32>(0.0)), vec3<f32>(1.0) / max(l.gamma.rgb, vec3<f32>(0.05)));
        let luma = dot(rgb, LUMA);
        rgb = mix(vec3<f32>(luma), rgb, max(0.0, 1.0 + l.c0.z));
        rgb = mix(rgb, vec3<f32>(luma), l.c2.y);
        if l.c1.w > 0.0 { rgb *= 1.0 - l.c1.w * 0.75 * smoothstep(0.32, 0.85, length(in.picture - 0.5)); }
        if l.c2.x > 0.0 {
            // As if the picture always had 1080 lines, so that preview and export match
            let cell = floor(in.picture * vec2<f32>(1080.0 * l.c.z / l.c.w, 1080.0));
            let mid = 0.4 + 0.6 * (1.0 - abs(clamp(luma, 0.0, 1.0) * 2.0 - 1.0));
            rgb += (hash(cell + fract(l.a.y * 17.31) * 317.0) - 0.5) * l.c2.x * 0.24 * mid;
        }
        rgb = clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    // Curves, single colours and colour tables; the middle of the first and last cell are 0 and 1
    if l.lift.w > 1.5 { rgb = textureSampleLevel(table, smp, (rgb * (l.lift.w - 1.0) + 0.5) / l.lift.w, 0.0).rgb; }
    let out = alpha * l.a.x;
    return vec4<f32>(rgb * out, out);
}
