// Pictures between two pictures: how every place moves is searched from coarse to fine, then both pictures are pulled together.
struct Data { mode: u32, count: u32, amount: f32, time: f32, size: vec2<f32>, a: vec2<f32>, p: vec4<f32>, q: vec4<f32>, r: vec4<f32> }
@group(0) @binding(0) var<uniform> data: Data; // amount: where between the two, 0-1; size: of the target; a: one pixel of the coarser way
@group(0) @binding(1) var ta: texture_2d<f32>;
@group(0) @binding(2) var tb: texture_2d<f32>;
@group(0) @binding(3) var way: texture_2d<f32>;
@group(0) @binding(4) var smp: sampler;
struct Quad { @builtin(position) position: vec4<f32>, @location(0) uv: vec2<f32> }

@vertex fn quad(@builtin(vertex_index) i: u32) -> Quad {
    let p = vec2<f32>(f32(i32(i & 1u) * 4 - 1), f32(i32(i >> 1u) * 4 - 1));
    return Quad(vec4<f32>(p, 0.0, 1.0), vec2<f32>(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5));
}
fn pa(uv: vec2<f32>) -> vec3<f32> { return textureSampleLevel(ta, smp, uv, 0.0).rgb; }
fn pb(uv: vec2<f32>) -> vec3<f32> { return textureSampleLevel(tb, smp, uv, 0.0).rgb; }
fn old(uv: vec2<f32>) -> vec2<f32> { return textureSampleLevel(way, smp, uv, 0.0).xy; }

const NEAR = array<vec2<f32>, 13>(vec2(0.0, 0.0), vec2(1.0, 0.0), vec2(-1.0, 0.0), vec2(0.0, 1.0), vec2(0.0, -1.0), vec2(1.5, 1.5), vec2(-1.5, 1.5), vec2(1.5, -1.5), vec2(-1.5, -1.5), vec2(3.0, 0.0), vec2(-3.0, 0.0), vec2(0.0, 3.0), vec2(0.0, -3.0));
// How badly the two pictures fit when this place moves by d (parts of the picture) from the first to the second
fn cost(uv: vec2<f32>, d: vec2<f32>, around: vec2<f32>) -> f32 {
    let one = 1.0 / data.size;
    let a = uv - d * data.amount; let b = uv + d * (1.0 - data.amount);
    var list = NEAR;
    var sum = 0.0;
    for (var i = 0; i < 13; i++) {
        let o = list[i] * one;
        let e = abs(pa(a + o) - pb(b + o));
        // One wrong place does not decide for all
        sum += min(e.x + e.y + e.z, 0.7) * select(0.7, 1.0, i < 5);
    }
    // Without a clear reason it moves as its surroundings do
    return sum + 0.02 * min(length((d - around) * data.size), 8.0) + 0.002 * length(d * data.size);
}
// mode 0: the coarsest picture, everything is tried; 1: around what was found before; 2: the last, finer steps
@fragment fn search(in: Quad) -> @location(0) vec4<f32> {
    let one = 1.0 / data.size;
    var best = vec2<f32>(0.0);
    var around = vec2<f32>(0.0);
    if data.mode > 0u { around = old(in.uv); }
    var least = cost(in.uv, best, around);
    if data.mode == 0u {
        for (var y = -4; y <= 4; y++) { for (var x = -4; x <= 4; x++) {
            let d = vec2<f32>(f32(x), f32(y)) * one;
            let c = cost(in.uv, d, around);
            if c < least { least = c; best = d; }
        } }
    } else {
        for (var i = 0; i < 5; i++) {
            var o = vec2<f32>(0.0);
            if i == 1 { o = vec2<f32>(data.a.x, 0.0); } else if i == 2 { o = vec2<f32>(-data.a.x, 0.0); } else if i == 3 { o = vec2<f32>(0.0, data.a.y); } else if i == 4 { o = vec2<f32>(0.0, -data.a.y); }
            let d = old(in.uv + o * 1.5 * f32(i > 0));
            let c = cost(in.uv, d, around);
            if c < least { least = c; best = d; }
        }
    }
    var step = 1.0;
    for (var n = 0; n < select(2, 3, data.mode == 2u); n++) {
        let begin = best;
        for (var y = -1; y <= 1; y++) { for (var x = -1; x <= 1; x++) {
            if x == 0 && y == 0 { continue; }
            let d = begin + vec2<f32>(f32(x), f32(y)) * one * step;
            let c = cost(in.uv, d, around);
            if c < least { least = c; best = d; }
        } }
        step *= 0.5;
    }
    return vec4<f32>(best, least, 1.0);
}
// The way that is nearest to the ways around it: single wrong ones go, edges stay
@fragment fn calm(in: Quad) -> @location(0) vec4<f32> {
    var v: array<vec2<f32>, 9>;
    for (var i = 0; i < 9; i++) { v[i] = old(in.uv + vec2<f32>(f32(i % 3 - 1), f32(i / 3 - 1)) / data.size); }
    var best = v[4];
    var least = 1e9;
    for (var i = 0; i < 9; i++) {
        var s = 0.0;
        for (var j = 0; j < 9; j++) { s += length((v[i] - v[j]) * data.size); }
        if i == 4 { s *= 0.95; }
        if s < least { least = s; best = v[i]; }
    }
    return vec4<f32>(best, 0.0, 1.0);
}
fn inside(uv: vec2<f32>) -> f32 { let q = step(vec2<f32>(0.0), uv) * step(uv, vec2<f32>(1.0)); return q.x * q.y; }
// mode 0: only mixed, 1: moved
@fragment fn weave(in: Quad) -> @location(0) vec4<f32> {
    let t = data.amount;
    if data.mode == 0u { return vec4<f32>(mix(pa(in.uv), pb(in.uv), t), 1.0); }
    let d = old(in.uv);
    let ua = in.uv - d * t; let ub = in.uv + d * (1.0 - t);
    let a = pa(ua); let b = pb(ub);
    let e = abs(a - b);
    // Where something was covered the nearer picture counts alone, so that no ghosts are seen
    var k = mix(t, smoothstep(0.35, 0.65, t), smoothstep(0.2, 0.6, e.x + e.y + e.z));
    let ia = inside(ua); let ib = inside(ub);
    if ia != ib { k = ib; }
    return vec4<f32>(mix(a, b, k), 1.0);
}
