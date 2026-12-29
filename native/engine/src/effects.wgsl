const FX_PI: f32 = 3.14159265;
const FX_TAU: f32 = 6.28318530;

fn fx_aspect() -> f32 {
    return max(post.size.x, 1.0) / max(post.size.y, 1.0);
}

fn fx_luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

fn fx_clamp_pm(c: vec4<f32>) -> vec4<f32> {
    let a = clamp(c.a, 0.0, 1.0);
    return vec4<f32>(clamp(c.rgb, vec3<f32>(0.0), vec3<f32>(a)), a);
}

fn fx_unpremul(c: vec4<f32>) -> vec3<f32> {
    if (c.a > 1e-4) {
        return clamp(c.rgb / c.a, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    return vec3<f32>(0.0);
}

fn fx_screen(a: vec3<f32>, b: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(1.0) - (vec3<f32>(1.0) - clamp(a, vec3<f32>(0.0), vec3<f32>(1.0))) * (vec3<f32>(1.0) - clamp(b, vec3<f32>(0.0), vec3<f32>(1.0)));
}

fn fx_sat(c: vec3<f32>, s: f32) -> vec3<f32> {
    let l = fx_luma(c);
    return clamp(mix(vec3<f32>(l), c, s), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn fx_hash11(p_in: f32) -> f32 {
    var p = fract(p_in * 0.1031);
    p = p * (p + 33.33);
    p = p * (p + p);
    return fract(p);
}

fn fx_hash21(p_in: vec2<f32>) -> f32 {
    var p = fract(vec3<f32>(p_in.x, p_in.y, p_in.x) * 0.1031);
    p = p + dot(p, vec3<f32>(p.y, p.z, p.x) + vec3<f32>(33.33));
    return fract((p.x + p.y) * p.z);
}

fn fx_hash22(p_in: vec2<f32>) -> vec2<f32> {
    var p3 = fract(vec3<f32>(p_in.x, p_in.y, p_in.x) * vec3<f32>(0.1031, 0.1030, 0.0973));
    p3 = p3 + dot(p3, vec3<f32>(p3.y, p3.z, p3.x) + vec3<f32>(33.33));
    return fract((vec2<f32>(p3.x, p3.x) + vec2<f32>(p3.y, p3.z)) * vec2<f32>(p3.z, p3.y));
}

fn fx_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (vec2<f32>(3.0) - 2.0 * f);
    let a = fx_hash21(i);
    let b = fx_hash21(i + vec2<f32>(1.0, 0.0));
    let c = fx_hash21(i + vec2<f32>(0.0, 1.0));
    let d = fx_hash21(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn fx_fbm(p_in: vec2<f32>) -> f32 {
    var p = p_in;
    var val = 0.0;
    var amp = 0.5;
    for (var i: u32 = 0u; i < 4u; i = i + 1u) {
        val = val + amp * fx_noise(p);
        p = vec2<f32>(p.x * 1.6 - p.y * 1.2, p.x * 1.2 + p.y * 1.6) + vec2<f32>(17.3, 9.2);
        amp = amp * 0.5;
    }
    return val;
}

fn fx_ease_io(t: f32) -> f32 {
    if (t < 0.5) {
        return 4.0 * t * t * t;
    }
    let u = -2.0 * t + 2.0;
    return 1.0 - (u * u * u) * 0.5;
}

fn fx_sample_bound(tex: texture_2d<f32>, uv: vec2<f32>) -> vec4<f32> {
    if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0) {
        return vec4<f32>(0.0);
    }
    return textureSampleLevel(tex, samp, uv, 0.0);
}

fn fx_mirror_uv(uv: vec2<f32>) -> vec2<f32> {
    let t = abs(fract(uv * 0.5 + vec2<f32>(0.5)) * 2.0 - vec2<f32>(1.0));
    return clamp(vec2<f32>(1.0) - t, vec2<f32>(0.0), vec2<f32>(1.0));
}

fn fx_rot(v: vec2<f32>, a: f32) -> vec2<f32> {
    let s = sin(a);
    let c = cos(a);
    return vec2<f32>(v.x * c - v.y * s, v.x * s + v.y * c);
}

fn fx_ironbow(t_in: f32) -> vec3<f32> {
    let t = clamp(t_in, 0.0, 1.0);
    let c0 = vec3<f32>(0.03, 0.02, 0.14);
    let c1 = vec3<f32>(0.29, 0.04, 0.44);
    let c2 = vec3<f32>(0.68, 0.11, 0.42);
    let c3 = vec3<f32>(0.93, 0.36, 0.12);
    let c4 = vec3<f32>(1.00, 0.78, 0.18);
    let c5 = vec3<f32>(1.00, 0.98, 0.88);
    if (t < 0.2) { return mix(c0, c1, t / 0.2); }
    if (t < 0.4) { return mix(c1, c2, (t - 0.2) / 0.2); }
    if (t < 0.6) { return mix(c2, c3, (t - 0.4) / 0.2); }
    if (t < 0.8) { return mix(c3, c4, (t - 0.6) / 0.2); }
    return mix(c4, c5, (t - 0.8) / 0.2);
}

fn fx_rain_layer(uv: vec2<f32>, t: f32, cols: f32, rows: f32, speed: f32, seed: f32, thickness: f32) -> f32 {
    let asp = fx_aspect();
    var p = vec2<f32>(uv.x * asp, uv.y);
    p.x = p.x + p.y * 0.20;
    let scaled = vec2<f32>(p.x * cols, p.y * rows - t * speed);
    let cell = floor(scaled);
    let f = fract(scaled);
    let h = fx_hash22(cell + vec2<f32>(seed, seed * 1.7));
    if (h.x < 0.56) {
        return 0.0;
    }
    let x_pos = 0.2 + 0.6 * h.y;
    let dx = abs(f.x - x_pos);
    let w = max(thickness, 0.015);
    let line_m = 1.0 - smoothstep(0.0, w, dx);
    let tail = smoothstep(0.08, 0.88, f.y) * (1.0 - smoothstep(0.88, 0.99, f.y));
    return line_m * tail;
}

fn fx_snow_layer(uv: vec2<f32>, t: f32, scale: f32, speed: f32, sway: f32, rad: f32, seed: f32) -> f32 {
    let asp = fx_aspect();
    let p = vec2<f32>(uv.x * asp + sin(t * 0.6 + uv.y * 3.5 + seed) * sway, uv.y - t * speed);
    let scaled = p * scale;
    let cell = floor(scaled);
    let f = fract(scaled) - vec2<f32>(0.5);
    let h = fx_hash22(cell + vec2<f32>(seed, seed * 2.3));
    if (h.x < 0.52) {
        return 0.0;
    }
    let drift = vec2<f32>(sin(t * (1.2 + h.y) + h.x * FX_TAU) * 0.16, (h.y - 0.5) * 0.28);
    let d = length(f - drift);
    let r = rad * (0.55 + 0.75 * h.y);
    return (1.0 - smoothstep(r * 0.25, r, d)) * (0.45 + 0.55 * h.x);
}

fn fx_sparkle_layer(uv: vec2<f32>, t: f32, scale: f32, speed: f32, seed: f32) -> f32 {
    let asp = fx_aspect();
    let p = vec2<f32>(uv.x * asp, uv.y) * scale;
    let cell = floor(p);
    let f = fract(p) - vec2<f32>(0.5);
    let h = fx_hash22(cell + vec2<f32>(seed, seed * 3.1));
    if (h.x < 0.74) {
        return 0.0;
    }
    let center = (h - vec2<f32>(0.5)) * 0.42;
    let q = f - center;
    let tw = pow(max(0.5 + 0.5 * sin(t * speed * (1.1 + h.y) + h.x * 31.7), 0.0), 4.0);
    if (tw < 0.01) {
        return 0.0;
    }
    let d = length(q);
    let core = exp(-d * 18.0);
    let spike_h = exp(-abs(q.y) * 58.0) * exp(-abs(q.x) * 7.5);
    let spike_v = exp(-abs(q.x) * 58.0) * exp(-abs(q.y) * 7.5);
    let star = (spike_h + spike_v) * 0.75 + core;
    return clamp(star * tw * (0.7 + 0.6 * h.y), 0.0, 1.5);
}

fn fx_halftone_dot(uv: vec2<f32>, angle: f32, cells: f32, darkness: f32) -> f32 {
    let asp = fx_aspect();
    let p = fx_rot(vec2<f32>((uv.x - 0.5) * asp, uv.y - 0.5) * cells, angle);
    let f = fract(p) - vec2<f32>(0.5);
    let r = sqrt(clamp(darkness, 0.0, 1.0)) * 0.60;
    let d = length(f);
    return 1.0 - smoothstep(max(r - 0.08, 0.0), r + 0.08, d);
}

fn fx_sample_luma(uv: vec2<f32>) -> f32 {
    let c = textureSampleLevel(tex_a, samp, clamp(uv, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0);
    return fx_luma(fx_unpremul(c));
}

fn fx_sobel(uv: vec2<f32>, step_h: f32) -> f32 {
    let asp = fx_aspect();
    let d = vec2<f32>(step_h / asp, step_h);
    let tl = fx_sample_luma(uv + vec2<f32>(-d.x, -d.y));
    let tc = fx_sample_luma(uv + vec2<f32>(0.0, -d.y));
    let tr = fx_sample_luma(uv + vec2<f32>(d.x, -d.y));
    let ml = fx_sample_luma(uv + vec2<f32>(-d.x, 0.0));
    let mr = fx_sample_luma(uv + vec2<f32>(d.x, 0.0));
    let bl = fx_sample_luma(uv + vec2<f32>(-d.x, d.y));
    let bc = fx_sample_luma(uv + vec2<f32>(0.0, d.y));
    let br = fx_sample_luma(uv + vec2<f32>(d.x, d.y));
    let gx = -tl - 2.0 * ml - bl + tr + 2.0 * mr + br;
    let gy = -tl - 2.0 * tc - tr + bl + 2.0 * bc + br;
    return clamp(sqrt(gx * gx + gy * gy), 0.0, 2.0);
}

@fragment fn effect(in: Quad) -> @location(0) vec4<f32> {
    let uv = in.uv;
    let amt = clamp(post.amount, 0.0, 1.0);
    let base = textureSampleLevel(tex_a, samp, uv, 0.0);
    if (amt <= 0.0) {
        return base;
    }
    let t = post.time;
    let asp = fx_aspect();
    let col = fx_unpremul(base);
    let a = clamp(base.a, 0.0, 1.0);

    switch post.mode {
        case 0u: {
            // glow: cinematic halation bloom from wide gaussian blur (tex_b)
            let blur_s = textureSampleLevel(tex_b, samp, uv, 0.0);
            let blur_c = fx_unpremul(blur_s);
            let bl = fx_luma(blur_c);
            let mask = smoothstep(0.20, 0.85, bl);
            let warm_tint = mix(vec3<f32>(1.0), vec3<f32>(1.08, 0.99, 0.90), 0.35);
            let bloom = clamp(blur_c * warm_tint * (0.45 + 1.05 * mask) * (amt * 1.15), vec3<f32>(0.0), vec3<f32>(1.0));
            let lit = fx_screen(col, bloom);
            let out_rgb = clamp(mix(lit, col + bloom * 0.65, 0.25 * amt), vec3<f32>(0.0), vec3<f32>(1.0));
            let out_a = clamp(max(a, blur_s.a * (0.28 + 0.52 * mask) * amt), 0.0, 1.0);
            return fx_clamp_pm(vec4<f32>(out_rgb * out_a, out_a));
        }
        case 1u: {
            // tilt-shift: miniature shallow depth of field band with vibrance
            let blur_s = textureSampleLevel(tex_b, samp, uv, 0.0);
            let focus_y = 0.52;
            let dist = abs(uv.y - focus_y);
            let band = mix(0.24, 0.07, amt);
            let feather = mix(0.32, 0.16, amt);
            let m = smoothstep(band, band + feather, dist) * smoothstep(0.0, 0.25, amt);
            var mixed = mix(base, blur_s, m);
            let mc = fx_unpremul(mixed);
            var graded = fx_sat(mc, 1.0 + 0.32 * amt);
            graded = clamp((graded - vec3<f32>(0.5)) * (1.0 + 0.09 * amt) + vec3<f32>(0.5), vec3<f32>(0.0), vec3<f32>(1.0));
            graded = graded * (1.0 - m * 0.10 * amt);
            return fx_clamp_pm(vec4<f32>(graded * mixed.a, mixed.a));
        }
        case 2u: {
            // vhs: analog tracking wobble, chroma bleed, soft horizontal smear, noise
            let bar_y = fract(t * 0.13 + 0.27);
            let bar = exp(-pow((uv.y - bar_y) * 14.0, 2.0));
            let line_id = floor(uv.y * 220.0);
            let line_j = (fx_hash11(line_id * 1.37 + floor(t * 24.0) * 11.7) - 0.5) * 0.004 * amt;
            let wave_j = sin(uv.y * 42.0 + t * 5.0) * 0.0014 * amt + sin(uv.y * 190.0 - t * 23.0) * 0.0008 * amt;
            let bar_j = bar * (fx_hash11(line_id + floor(t * 18.0) * 3.1) - 0.5) * 0.028 * amt;
            let u = clamp(uv.x + line_j + wave_j + bar_j, 0.0, 1.0);
            let shift = (0.005 + bar * 0.009) * amt;
            let c_l = textureSampleLevel(tex_a, samp, vec2<f32>(clamp(u - shift * 0.6, 0.0, 1.0), uv.y), 0.0);
            let c_c = textureSampleLevel(tex_a, samp, vec2<f32>(u, uv.y), 0.0);
            let c_r = textureSampleLevel(tex_a, samp, vec2<f32>(clamp(u + shift, 0.0, 1.0), uv.y), 0.0);
            let c_b = textureSampleLevel(tex_a, samp, vec2<f32>(clamp(u - shift * 1.4, 0.0, 1.0), uv.y), 0.0);
            let luma_c = mix(fx_unpremul(c_c), fx_unpremul(c_l), 0.22 * amt);
            var rgb = vec3<f32>(mix(luma_c.r, fx_unpremul(c_r).r, 0.85), luma_c.g, mix(luma_c.b, fx_unpremul(c_b).b, 0.85));
            let scan = 1.0 - (0.5 + 0.5 * sin(uv.y * 240.0 * FX_TAU)) * 0.14 * amt;
            let grain = (fx_hash21(vec2<f32>(floor(uv.x * 360.0), floor(uv.y * 240.0)) + vec2<f32>(floor(t * 24.0) * 7.3)) - 0.5) * 0.11 * amt;
            let bar_snow = bar * fx_hash21(uv * 320.0 + vec2<f32>(t * 113.0)) * 0.28 * amt;
            rgb = rgb * scan + vec3<f32>(grain + bar_snow);
            // Faded analog lift and gentle tape warmth
            rgb = mix(rgb, rgb * vec3<f32>(1.03, 0.99, 1.02) * 0.90 + vec3<f32>(0.045, 0.038, 0.05), amt * 0.7);
            let out_rgb = clamp(mix(col, rgb, smoothstep(0.0, 0.2, amt)), vec3<f32>(0.0), vec3<f32>(1.0));
            return fx_clamp_pm(vec4<f32>(out_rgb * c_c.a, c_c.a));
        }
        case 3u: {
            // glitch: crisp digital block displacement with RGB tear and bursts
            let tick = floor(t * 11.0);
            let pulse = smoothstep(0.25, 0.85, fx_hash11(tick * 3.71));
            let strength = amt * (0.45 + 0.85 * pulse);
            let band_coarse = floor(uv.y * 14.0);
            let band_fine = floor(uv.y * 54.0);
            let r_c = fx_hash11(band_coarse * 17.3 + tick * 7.1);
            let r_f = fx_hash11(band_fine * 29.7 + tick * 13.3);
            let trigger_c = step(0.68 - amt * 0.28, r_c);
            let trigger_f = step(0.84 - amt * 0.22, r_f);
            let shift_x = ((r_c - 0.5) * 0.10 * trigger_c + (r_f - 0.5) * 0.045 * trigger_f) * strength;
            let block_uv = vec2<f32>(floor(uv.x * 10.0), band_coarse);
            let block_r = fx_hash21(block_uv + vec2<f32>(tick * 5.9, tick * 2.3));
            let block_shift = (block_r - 0.5) * 0.05 * step(0.88 - amt * 0.18, block_r) * strength;
            let gx = clamp(uv.x + shift_x + block_shift, 0.0, 1.0);
            let split = (0.008 + 0.018 * (trigger_c + 0.5 * trigger_f)) * strength;
            let sr = textureSampleLevel(tex_a, samp, vec2<f32>(clamp(gx + split, 0.0, 1.0), uv.y), 0.0);
            let sg = textureSampleLevel(tex_a, samp, vec2<f32>(gx, uv.y), 0.0);
            let sb = textureSampleLevel(tex_a, samp, vec2<f32>(clamp(gx - split, 0.0, 1.0), uv.y), 0.0);
            var rgb = vec3<f32>(fx_unpremul(sr).r, fx_unpremul(sg).g, fx_unpremul(sb).b);
            // Occasional tinted digital slice
            let slice_m = step(0.93 - amt * 0.08, r_f) * pulse;
            rgb = mix(rgb, mix(rgb.gbr, vec3<f32>(1.0) - rgb, 0.45), slice_m * amt);
            let scan = 1.0 - step(0.5, fract(uv.y * 160.0)) * 0.08 * strength;
            rgb = clamp(rgb * scan, vec3<f32>(0.0), vec3<f32>(1.0));
            return fx_clamp_pm(vec4<f32>(rgb * sg.a, sg.a));
        }
        case 4u: {
            // rgb-split: radial lens chromatic aberration plus subtle angled prism offset
            let dv = uv - vec2<f32>(0.5);
            let r = length(dv * vec2<f32>(asp, 1.0));
            let dir_ang = t * 0.7;
            let drift = vec2<f32>(cos(dir_ang) / asp, sin(dir_ang)) * 0.004 * amt;
            let rad_dir = dv * (0.028 * amt * (0.35 + 1.35 * r));
            let off = rad_dir + drift;
            let sr = textureSampleLevel(tex_a, samp, clamp(uv + off, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0);
            let sg = base;
            let sb = textureSampleLevel(tex_a, samp, clamp(uv - off, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0);
            // Soft 1-tap intermediate blend for smoother prism look
            let sr2 = textureSampleLevel(tex_a, samp, clamp(uv + off * 0.5, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0);
            let sb2 = textureSampleLevel(tex_a, samp, clamp(uv - off * 0.5, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0);
            let r_ch = mix(sr.r, sr2.r, 0.35);
            let b_ch = mix(sb.b, sb2.b, 0.35);
            let out_a = clamp(max(sg.a, max(sr.a, sb.a) * 0.7), 0.0, 1.0);
            return fx_clamp_pm(vec4<f32>(r_ch, sg.g, b_ch, out_a));
        }
        case 5u: {
            // pixelate: crisp aspect-correct mosaic blocks
            let cells_y = mix(180.0, 12.0, pow(amt, 0.55));
            let cells = vec2<f32>(max(cells_y * asp, 1.0), max(cells_y, 1.0));
            let p_uv = clamp((floor(uv * cells) + vec2<f32>(0.5)) / cells, vec2<f32>(0.0), vec2<f32>(1.0));
            let pix = textureSampleLevel(tex_a, samp, p_uv, 0.0);
            let blend = smoothstep(0.0, 0.14, amt);
            return fx_clamp_pm(mix(base, pix, blend));
        }
        case 6u: {
            // shake: energetic handheld camera shake with subtle roll & shutter motion blur
            let s1 = vec2<f32>(sin(t * 17.3) * 0.55 + sin(t * 29.1 + 1.2) * 0.45, cos(t * 19.7 + 0.4) * 0.55 + sin(t * 31.3) * 0.45);
            let s2 = vec2<f32>(sin(t * 43.0 + 2.1), cos(t * 37.0 + 0.8)) * 0.25;
            let amp = 0.036 * amt;
            let shift_h = (s1 + s2) * amp;
            let roll = sin(t * 14.7 + 0.6) * 0.032 * amt;
            let zoom = 1.0 + amp * 2.5 + abs(roll) * 0.85;
            let dv = (uv - vec2<f32>(0.5)) * vec2<f32>(asp, 1.0) / zoom;
            let rd = fx_rot(dv, roll);
            let suv = vec2<f32>(rd.x / asp, rd.y) + vec2<f32>(0.5) + vec2<f32>(shift_h.x / asp, shift_h.y);
            let vel = vec2<f32>(cos(t * 17.3) / asp, -sin(t * 19.7 + 0.4)) * (0.008 * amt);
            var acc = vec4<f32>(0.0);
            acc = acc + textureSampleLevel(tex_a, samp, clamp(suv - vel, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0) * 0.25;
            acc = acc + textureSampleLevel(tex_a, samp, clamp(suv, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0) * 0.50;
            acc = acc + textureSampleLevel(tex_a, samp, clamp(suv + vel, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0) * 0.25;
            return fx_clamp_pm(acc);
        }
        case 7u: {
            // zoom-pulse: beat-synced punchy zoom with subtle radial shutter blur
            let phase = fract(t * 1.5);
            let pulse = exp(-phase * 4.2);
            let zoom = 1.0 + amt * (0.03 + 0.20 * pulse);
            let dv = uv - vec2<f32>(0.5);
            let blur_k = amt * pulse * 0.045;
            var acc = vec4<f32>(0.0);
            for (var i: u32 = 0u; i < 5u; i = i + 1u) {
                let f = (f32(i) / 4.0) - 0.5;
                let z = max(zoom + f * blur_k * 2.0, 1.0);
                let suv = dv / z + vec2<f32>(0.5);
                acc = acc + textureSampleLevel(tex_a, samp, clamp(suv, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0);
            }
            acc = acc * 0.2;
            let boost = 1.0 + amt * pulse * 0.14;
            return fx_clamp_pm(vec4<f32>(acc.rgb * boost, acc.a));
        }
        case 8u: {
            // flash: warm camera-flash exposure pulse with soft blur bloom
            let phase = fract(t * 1.25);
            let pulse = pow(max(1.0 - phase, 0.0), 2.8);
            let k = amt * (0.14 + 0.86 * pulse);
            let blur_s = textureSampleLevel(tex_b, samp, uv, 0.0);
            let blur_c = fx_unpremul(blur_s);
            let glow = fx_screen(col, blur_c * k * 0.9);
            let warm_white = vec3<f32>(1.0, 0.985, 0.94);
            let out_rgb = clamp(mix(glow, warm_white, k * 0.72), vec3<f32>(0.0), vec3<f32>(1.0));
            return fx_clamp_pm(vec4<f32>(out_rgb * a, a));
        }
        case 9u: {
            // strobe: rhythmic music-video exposure snap with bloom hits
            let beat = fract(t * 5.0);
            let hit = smoothstep(0.55, 0.45, beat);
            let blur_c = fx_unpremul(textureSampleLevel(tex_b, samp, uv, 0.0));
            var rgb = col;
            // Bright pop on hit, subtle contrast dip between hits
            let up = fx_screen(rgb * 1.12, blur_c * (0.45 * amt) + vec3<f32>(0.32 * amt));
            let up_c = clamp((fx_sat(up, 1.0 - 0.35 * amt) - vec3<f32>(0.5)) * (1.0 + 0.25 * amt) + vec3<f32>(0.5), vec3<f32>(0.0), vec3<f32>(1.0));
            let down_c = rgb * (1.0 - 0.42 * amt);
            rgb = mix(down_c, up_c, hit);
            return fx_clamp_pm(vec4<f32>(rgb * a, a));
        }
        case 10u: {
            // old-film: warm vintage 16mm with weave, flicker, grain, dust, scratches, vignette
            let f_tick = floor(t * 16.0);
            let weave = vec2<f32>(sin(t * 3.1) * 0.002 + (fx_hash11(f_tick * 1.9) - 0.5) * 0.0025, cos(t * 4.7) * 0.002 + (fx_hash11(f_tick * 5.3) - 0.5) * 0.0025) * amt;
            let zoom = 1.0 + 0.015 * amt;
            let suv = clamp((uv - vec2<f32>(0.5)) / zoom + vec2<f32>(0.5) + weave, vec2<f32>(0.0), vec2<f32>(1.0));
            let src = textureSampleLevel(tex_a, samp, suv, 0.0);
            let sc = fx_unpremul(src);
            let l = fx_luma(sc);
            let sepia = vec3<f32>(l * 1.07 + 0.05, l * 0.94 + 0.02, l * 0.72);
            var rgb = mix(sc, mix(fx_sat(sc, 0.45), sepia, 0.72), amt);
            // Lifted milky shadows
            rgb = rgb * mix(1.0, 0.88, amt) + vec3<f32>(0.05, 0.04, 0.025) * amt;
            // Projector flicker
            let flick = 1.0 + (fx_hash11(f_tick * 9.7) - 0.5) * 0.14 * amt;
            rgb = rgb * flick;
            // Vertical drifting hair scratches
            let sx1 = fract(fx_hash11(floor(t * 1.2) * 3.1) + sin(t * 0.7) * 0.04);
            let scratch = (1.0 - smoothstep(0.0, 0.0018, abs(uv.x - sx1))) * (0.4 + 0.6 * fx_hash11(floor(uv.y * 90.0) + f_tick)) * step(0.35, fx_hash11(f_tick * 2.1));
            rgb = rgb + vec3<f32>(0.9, 0.85, 0.72) * scratch * 0.35 * amt;
            // Fine film grain
            let grain = (fx_hash21(vec2<f32>(floor(uv.x * 480.0), floor(uv.y * 270.0)) + vec2<f32>(f_tick * 13.1)) - 0.5) * 0.14 * amt;
            rgb = rgb + vec3<f32>(grain);
            // Subtle warm dust specks
            let d_cell = floor(uv * vec2<f32>(28.0 * asp, 28.0));
            let d_rnd = fx_hash21(d_cell + vec2<f32>(f_tick * 7.7));
            if (d_rnd > 0.994) {
                let dp = length(fract(uv * vec2<f32>(28.0 * asp, 28.0)) - vec2<f32>(0.5));
                rgb = mix(rgb, vec3<f32>(0.08, 0.06, 0.04), (1.0 - smoothstep(0.05, 0.25, dp)) * amt * 0.75);
            }
            // Vignette
            let vig_d = length((uv - vec2<f32>(0.5)) * vec2<f32>(1.15, 1.2));
            let vig = 1.0 - smoothstep(0.35, 0.92, vig_d) * 0.62 * amt;
            return fx_clamp_pm(vec4<f32>(clamp(rgb * vig, vec3<f32>(0.0), vec3<f32>(1.0)) * src.a, src.a));
        }
        case 11u: {
            // halftone: editorial rotated CMY-style halftone dots on warm paper
            let cells = mix(115.0, 44.0, amt);
            let cmy = vec3<f32>(1.0) - col;
            let dc = fx_halftone_dot(uv, 0.26, cells, cmy.r);
            let dm = fx_halftone_dot(uv, 1.31, cells, cmy.g);
            let dy = fx_halftone_dot(uv, 0.00, cells, cmy.b);
            let ink_c = vec3<f32>(0.06, 0.68, 0.88);
            let ink_m = vec3<f32>(0.88, 0.14, 0.52);
            let ink_y = vec3<f32>(0.96, 0.80, 0.10);
            var paper = vec3<f32>(0.96, 0.94, 0.90);
            paper = paper * mix(vec3<f32>(1.0), ink_c, dc * 0.88);
            paper = paper * mix(vec3<f32>(1.0), ink_m, dm * 0.88);
            paper = paper * mix(vec3<f32>(1.0), ink_y, dy * 0.82);
            let dk = fx_halftone_dot(uv, 0.785, cells, pow(max(1.0 - fx_luma(col), 0.0), 1.65) * 0.75);
            paper = mix(paper, vec3<f32>(0.08, 0.07, 0.09), dk * 0.70);
            let blend = smoothstep(0.0, 0.85, amt);
            let out_rgb = clamp(mix(col, paper, blend), vec3<f32>(0.0), vec3<f32>(1.0));
            return fx_clamp_pm(vec4<f32>(out_rgb * a, a));
        }
        case 12u: {
            // edges: sleek glowing chromatic Sobel contours over darkened footage
            let e = fx_sobel(uv, 0.0022);
            let edge_m = smoothstep(0.09, 0.52, e);
            let edge_hue = mix(vec3<f32>(0.15, 0.92, 1.0), vec3<f32>(1.0, 0.25, 0.78), clamp(uv.x * 0.7 + uv.y * 0.3, 0.0, 1.0));
            let tint_e = mix(edge_hue, fx_sat(col, 1.6) * 1.4 + vec3<f32>(0.12), 0.45);
            let bg = col * mix(1.0, 0.14, amt);
            let glow_e = clamp(tint_e * edge_m * (1.25 * amt + 0.35), vec3<f32>(0.0), vec3<f32>(1.0));
            let out_rgb = fx_screen(bg, glow_e * smoothstep(0.0, 0.25, amt));
            return fx_clamp_pm(vec4<f32>(out_rgb * a, a));
        }
        case 13u: {
            // posterize: smooth-stepped tonal silkscreen posterization keeping rich hue
            let levels = mix(14.0, 3.0, pow(amt, 0.65));
            let l = fx_luma(col);
            let scaled = l * levels;
            let base_l = floor(scaled);
            let f = fract(scaled);
            let q = (base_l + smoothstep(0.32, 0.68, f)) / levels;
            var rgb = col * (q / max(l, 0.002));
            rgb = fx_sat(clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0 + 0.35 * amt);
            let out_rgb = mix(col, rgb, smoothstep(0.0, 0.35, amt));
            return fx_clamp_pm(vec4<f32>(out_rgb * a, a));
        }
        case 14u: {
            // invert: progressive luminance solarization -> exact full negative at 1.0
            let l = fx_luma(col);
            let inv = vec3<f32>(1.0) - col;
            let sweep = amt * 1.36 - 0.18;
            let m = 1.0 - smoothstep(sweep - 0.18, sweep + 0.18, l);
            var rgb = mix(col, inv, m);
            // Smooth convergence to exact invert as amt approaches 1.0
            rgb = mix(rgb, inv, smoothstep(0.82, 1.0, amt));
            return fx_clamp_pm(vec4<f32>(clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)) * a, a));
        }
        case 15u: {
            // duotone: modern editorial deep-indigo to warm-coral S-curve gradient map
            let l = fx_luma(col);
            let sc = smoothstep(0.04, 0.96, l);
            let shadow_c = vec3<f32>(0.08, 0.05, 0.25);
            let mid_c = vec3<f32>(0.62, 0.16, 0.44);
            let hi_c = vec3<f32>(1.00, 0.62, 0.30);
            var duo = mix(shadow_c, mid_c, clamp(sc * 2.0, 0.0, 1.0));
            duo = mix(duo, hi_c, clamp((sc - 0.5) * 2.0, 0.0, 1.0));
            let out_rgb = mix(col, duo, smoothstep(0.0, 0.9, amt));
            return fx_clamp_pm(vec4<f32>(out_rgb * a, a));
        }
        case 16u: {
            // wave: silky liquid glass ripple distortion with subtle specular sheen
            let env = smoothstep(0.0, 0.12, uv.x) * smoothstep(0.0, 0.12, 1.0 - uv.x) * smoothstep(0.0, 0.12, uv.y) * smoothstep(0.0, 0.12, 1.0 - uv.y);
            let wx = sin(uv.y * 14.0 + t * 2.8) * 0.65 + sin(uv.y * 29.0 - t * 3.9 + uv.x * 7.0) * 0.35;
            let wy = cos(uv.x * 11.0 * asp + t * 2.3) * 0.65 + sin(uv.x * 23.0 - t * 3.2 + uv.y * 6.0) * 0.35;
            let disp = vec2<f32>(wx / asp, wy) * (0.024 * amt * (0.35 + 0.65 * env));
            let wuv = clamp(uv + disp, vec2<f32>(0.0), vec2<f32>(1.0));
            let ws = textureSampleLevel(tex_a, samp, wuv, 0.0);
            let wc = fx_unpremul(ws);
            let sheen = max(wx * wy, 0.0) * 0.12 * amt;
            return fx_clamp_pm(vec4<f32>(clamp(wc + vec3<f32>(sheen), vec3<f32>(0.0), vec3<f32>(1.0)) * ws.a, ws.a));
        }
        case 17u: {
            // fisheye: smooth optical barrel lens with subtle edge CA and lens vignette
            let dv = (uv - vec2<f32>(0.5)) * vec2<f32>(asp, 1.0);
            let r = length(dv);
            let k = 1.65 * amt;
            let zoom = 1.0 + 0.32 * amt;
            let factor = (1.0 + k * r * r) / zoom;
            let f_dir = dv * factor;
            let ca = 0.012 * amt * r * r;
            let uv_r = vec2<f32>((f_dir.x * (1.0 + ca)) / asp, f_dir.y * (1.0 + ca)) + vec2<f32>(0.5);
            let uv_g = vec2<f32>(f_dir.x / asp, f_dir.y) + vec2<f32>(0.5);
            let uv_b = vec2<f32>((f_dir.x * (1.0 - ca)) / asp, f_dir.y * (1.0 - ca)) + vec2<f32>(0.5);
            let sr = textureSampleLevel(tex_a, samp, clamp(uv_r, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0);
            let sg = textureSampleLevel(tex_a, samp, clamp(uv_g, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0);
            let sb = textureSampleLevel(tex_a, samp, clamp(uv_b, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0);
            let vig = 1.0 - smoothstep(0.55, 1.05, r) * 0.45 * amt;
            let rgb = vec3<f32>(sr.r, sg.g, sb.b) * vig;
            return fx_clamp_pm(vec4<f32>(rgb, sg.a));
        }
        case 18u: {
            // light-leak: lush drifting 35mm amber/rose/gold analog film burns
            let p1 = vec2<f32>(0.08 + sin(t * 0.45) * 0.14, 0.25 + cos(t * 0.38) * 0.22);
            let p2 = vec2<f32>(0.92 + cos(t * 0.52) * 0.15, 0.65 + sin(t * 0.41) * 0.26);
            let p3 = vec2<f32>(0.42 + sin(t * 0.29 + 1.4) * 0.32, 0.05 + sin(t * 0.33) * 0.12);
            let d1 = length((uv - p1) * vec2<f32>(asp * 0.72, 1.0));
            let d2 = length((uv - p2) * vec2<f32>(asp * 0.85, 0.90));
            let d3 = length((uv - p3) * vec2<f32>(asp * 0.65, 1.25));
            let b1 = exp(-d1 * d1 * 3.8) * (0.65 + 0.35 * sin(t * 1.1));
            let b2 = exp(-d2 * d2 * 4.4) * (0.65 + 0.35 * cos(t * 0.9 + 0.8));
            let b3 = exp(-d3 * d3 * 5.2) * (0.55 + 0.45 * sin(t * 0.7 + 2.1));
            let leak = (vec3<f32>(1.00, 0.42, 0.12) * b1 + vec3<f32>(0.96, 0.22, 0.45) * b2 + vec3<f32>(1.00, 0.78, 0.36) * b3) * (amt * 0.95);
            let blur_c = fx_unpremul(textureSampleLevel(tex_b, samp, uv, 0.0));
            let bloom_leak = clamp(leak * (0.8 + 0.45 * fx_luma(blur_c)), vec3<f32>(0.0), vec3<f32>(1.0));
            let out_rgb = fx_screen(col, bloom_leak);
            return fx_clamp_pm(vec4<f32>(out_rgb * a, a));
        }
        case 19u: {
            // scanlines: crisp broadcast CRT scanlines with subtle RGB phosphor & hum bar
            let scan_wave = 0.5 + 0.5 * sin(uv.y * 230.0 * FX_TAU);
            let dark = 1.0 - scan_wave * 0.34 * amt;
            let hum_y = fract(t * 0.18);
            let hum = 1.0 + exp(-pow((uv.y - hum_y) * 9.0, 2.0)) * 0.10 * amt;
            // Subtle RGB triad shimmer
            let px_x = uv.x * asp * 320.0;
            let ph = fract(px_x);
            let mask_r = 0.92 + 0.12 * smoothstep(0.0, 0.33, ph) * (1.0 - smoothstep(0.33, 0.66, ph));
            let mask_g = 0.92 + 0.12 * smoothstep(0.25, 0.58, ph) * (1.0 - smoothstep(0.58, 0.92, ph));
            let mask_b = 0.92 + 0.12 * (smoothstep(0.58, 0.92, ph) + (1.0 - smoothstep(0.0, 0.25, ph)));
            let triad = mix(vec3<f32>(1.0), vec3<f32>(mask_r, mask_g, mask_b), amt * 0.55);
            let vig = 1.0 - smoothstep(0.45, 0.98, length((uv - vec2<f32>(0.5)) * vec2<f32>(1.1, 1.1))) * 0.38 * amt;
            let rgb = clamp(col * dark * hum * triad * vig, vec3<f32>(0.0), vec3<f32>(1.0));
            return fx_clamp_pm(vec4<f32>(rgb * a, a));
        }
        case 20u: {
            // night-vision: P43 phosphor green NVG with bloom, fine ISO noise, optic vignette
            let blur_l = fx_luma(fx_unpremul(textureSampleLevel(tex_b, samp, uv, 0.0)));
            let l = fx_luma(col);
            let boost = pow(max(l * 1.18 + blur_l * 0.28, 0.0), 0.72);
            let grain = (fx_hash21(vec2<f32>(floor(uv.x * 500.0), floor(uv.y * 280.0)) + vec2<f32>(floor(t * 24.0) * 19.3)) - 0.5) * 0.14;
            let scan = 1.0 - (0.5 + 0.5 * sin(uv.y * 260.0 * FX_TAU)) * 0.09;
            let v = clamp((boost + grain) * scan, 0.0, 1.0);
            let nvg = mix(vec3<f32>(0.01, 0.06, 0.02), vec3<f32>(0.24, 0.98, 0.38), v);
            let hot = mix(nvg, vec3<f32>(0.85, 1.00, 0.88), smoothstep(0.75, 1.0, v));
            let vig_d = length((uv - vec2<f32>(0.5)) * vec2<f32>(asp * 0.72, 1.0));
            let optic = 1.0 - smoothstep(0.46, 0.78, vig_d) * 0.82;
            let out_rgb = mix(col, clamp(hot * optic, vec3<f32>(0.0), vec3<f32>(1.0)), smoothstep(0.0, 0.75, amt));
            return fx_clamp_pm(vec4<f32>(out_rgb * a, a));
        }
        case 21u: {
            // thermal: crisp ironbow infrared gradient with subtle local contrast pop
            let blur_l = fx_luma(fx_unpremul(textureSampleLevel(tex_b, samp, uv, 0.0)));
            let l = fx_luma(col);
            let sharp_l = clamp(l + (l - blur_l) * 0.35, 0.0, 1.0);
            let therm = fx_ironbow(smoothstep(0.05, 0.95, sharp_l));
            let out_rgb = mix(col, therm, smoothstep(0.0, 0.85, amt));
            return fx_clamp_pm(vec4<f32>(out_rgb * a, a));
        }
        case 22u: {
            // mirror: crisp left-right symmetry at 0.5, easing into 4-way reflection above 0.55
            let mx = 0.5 - abs(uv.x - 0.5);
            let my = 0.5 - abs(uv.y - 0.5);
            let m2 = vec2<f32>(mx, uv.y);
            let m4 = vec2<f32>(mx, my);
            let k2 = smoothstep(0.0, 0.32, amt);
            let k4 = smoothstep(0.58, 0.96, amt);
            let target_uv = mix(m2, m4, k4);
            let m_col = textureSampleLevel(tex_a, samp, clamp(target_uv, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0);
            return fx_clamp_pm(mix(base, m_col, k2));
        }
        case 23u: {
            // kaleidoscope: smooth rotating polar mirror wedges
            let segs = 6.0;
            let sector = FX_TAU / segs;
            let dv = (uv - vec2<f32>(0.5)) * vec2<f32>(asp, 1.0);
            let r = length(dv);
            var ang = atan2(dv.y, dv.x) + t * 0.22;
            ang = ang - sector * floor(ang / sector);
            ang = abs(ang - sector * 0.5);
            let p = vec2<f32>(cos(ang), sin(ang)) * r;
            let k_uv = fx_mirror_uv(vec2<f32>(p.x / asp, p.y) + vec2<f32>(0.5));
            let k_col = textureSampleLevel(tex_a, samp, k_uv, 0.0);
            let blend = smoothstep(0.0, 0.28, amt);
            return fx_clamp_pm(mix(base, k_col, blend));
        }
        case 24u: {
            // sketch: graphite pencil color-dodge drawing + fine cross-hatching on warm paper
            let blur_l = fx_luma(fx_unpremul(textureSampleLevel(tex_b, samp, uv, 0.0)));
            let l = fx_luma(col);
            let dodge = clamp(l / max(1.0 - blur_l * 0.88, 0.08), 0.0, 1.0);
            let e = fx_sobel(uv, 0.0018);
            let edge_ink = smoothstep(0.08, 0.42, e);
            let hatch_p = (uv.x * asp + uv.y) * 165.0;
            let hatch_1 = 0.5 + 0.5 * sin(hatch_p + fx_noise(uv * 24.0) * 2.0);
            let hatch_2 = 0.5 + 0.5 * sin((uv.x * asp - uv.y) * 145.0 + fx_noise(uv * 19.0 + vec2<f32>(5.2)) * 2.0);
            let shade = smoothstep(0.72, 0.14, l);
            let hatch = shade * (0.28 * step(0.55, hatch_1) + 0.22 * smoothstep(0.55, 0.90, shade) * step(0.62, hatch_2));
            let ink = clamp(max((1.0 - dodge) * 0.85, edge_ink * 0.88) + hatch, 0.0, 1.0);
            let paper_n = (fx_noise(uv * vec2<f32>(asp * 180.0, 180.0)) - 0.5) * 0.05;
            let paper = vec3<f32>(0.96, 0.94, 0.89) + vec3<f32>(paper_n);
            let graphite = vec3<f32>(0.13, 0.12, 0.12);
            let sketched = mix(paper, graphite, ink);
            let out_rgb = clamp(mix(col, sketched, smoothstep(0.0, 0.85, amt)), vec3<f32>(0.0), vec3<f32>(1.0));
            return fx_clamp_pm(vec4<f32>(out_rgb * a, a));
        }
        case 25u: {
            // rain: three-layer parallax atmospheric rain with cool overcast mood
            let r1 = fx_rain_layer(uv, t, 36.0, 6.0, 2.8, 1.1, 0.028) * 0.45;
            let r2 = fx_rain_layer(uv, t, 24.0, 4.2, 4.1, 4.7, 0.036) * 0.72;
            let r3 = fx_rain_layer(uv, t, 15.0, 2.8, 5.6, 9.3, 0.044) * 0.92;
            let drops = clamp(r1 + r2 + r3, 0.0, 1.4);
            let cool = mix(col, fx_sat(col, 0.68) * vec3<f32>(0.82, 0.90, 1.02), amt * 0.42);
            let rain_col = vec3<f32>(0.78, 0.87, 0.98) * (drops * (0.28 + 0.52 * amt));
            let out_rgb = fx_screen(cool, clamp(rain_col, vec3<f32>(0.0), vec3<f32>(1.0)));
            return fx_clamp_pm(vec4<f32>(out_rgb * a, a));
        }
        case 26u: {
            // snow: soft-focus multi-layer bokeh snowfall with gentle drift
            let s1 = fx_snow_layer(uv, t, 26.0, 0.11, 0.03, 0.10, 2.3) * 0.55;
            let s2 = fx_snow_layer(uv, t, 16.0, 0.17, 0.05, 0.13, 6.1) * 0.78;
            let s3 = fx_snow_layer(uv, t, 9.0, 0.25, 0.08, 0.18, 11.7) * 0.95;
            let flakes = clamp(s1 + s2 + s3, 0.0, 1.3);
            let chilly = mix(col, col * vec3<f32>(0.93, 0.96, 1.04), amt * 0.35);
            let out_rgb = mix(chilly, vec3<f32>(0.96, 0.98, 1.0), clamp(flakes * (0.35 + 0.65 * amt), 0.0, 1.0));
            return fx_clamp_pm(vec4<f32>(out_rgb * a, a));
        }
        case 27u: {
            // sparkles: crisp luxury 4-point star glints favoring luminous highlights
            let blur_l = fx_luma(fx_unpremul(textureSampleLevel(tex_b, samp, uv, 0.0)));
            let hi_bias = 0.45 + 0.95 * smoothstep(0.28, 0.85, blur_l);
            let s1 = fx_sparkle_layer(uv, t, 7.5, 2.6, 1.7);
            let s2 = fx_sparkle_layer(uv + vec2<f32>(0.17, 0.29), t, 11.0, 3.4, 8.3) * 0.82;
            let s3 = fx_sparkle_layer(uv + vec2<f32>(0.41, 0.11), t, 16.0, 4.2, 15.9) * 0.62;
            let star = clamp((s1 + s2 + s3) * hi_bias * amt * 1.15, 0.0, 1.0);
            let glint_c = mix(vec3<f32>(1.00, 0.90, 0.66), vec3<f32>(1.00, 0.99, 0.96), clamp(star * 1.2, 0.0, 1.0));
            let out_rgb = fx_screen(col, glint_c * star);
            return fx_clamp_pm(vec4<f32>(out_rgb * a, a));
        }
        case 28u: {
            // spotlight: dramatic drifting stage light pool with soft cool falloff
            let center = vec2<f32>(0.5 + sin(t * 0.45) * 0.04 * amt, 0.47 + cos(t * 0.36) * 0.025 * amt);
            let d = length((uv - center) * vec2<f32>(asp * 0.78, 1.0));
            let r_in = mix(0.65, 0.26, amt);
            let r_out = r_in + mix(0.55, 0.32, amt);
            let pool = 1.0 - smoothstep(r_in, r_out, d);
            let blur_c = fx_unpremul(textureSampleLevel(tex_b, samp, uv, 0.0));
            let lit = fx_screen(col * (1.0 + 0.16 * amt * pool), blur_c * (0.14 * amt * pool));
            let dark = col * vec3<f32>(0.84, 0.89, 1.02) * mix(1.0, 0.16, amt);
            let out_rgb = clamp(mix(dark, lit, pool), vec3<f32>(0.0), vec3<f32>(1.0));
            return fx_clamp_pm(vec4<f32>(out_rgb * a, a));
        }
        case 29u: {
            // letterbox: crisp widescreen cinema matte bars
            let bar_h = amt * 0.24;
            let aa = 1.0 / max(post.size.y, 1.0);
            let edge_d = min(uv.y, 1.0 - uv.y);
            let bar_m = 1.0 - smoothstep(max(bar_h - aa, 0.0), bar_h + aa, edge_d);
            let grade = clamp((col - vec3<f32>(0.5)) * (1.0 + 0.06 * amt) + vec3<f32>(0.5), vec3<f32>(0.0), vec3<f32>(1.0));
            let out_rgb = mix(grade, vec3<f32>(0.0), bar_m);
            return fx_clamp_pm(vec4<f32>(out_rgb * a, a));
        }
        default: {
            return base;
        }
    }
}

@fragment fn transition(in: Quad) -> @location(0) vec4<f32> {
    let uv = in.uv;
    let p = clamp(post.amount, 0.0, 1.0);
    if (p <= 0.0) {
        return textureSampleLevel(tex_a, samp, uv, 0.0);
    }
    if (p >= 1.0) {
        return textureSampleLevel(tex_b, samp, uv, 0.0);
    }
    let ep = fx_ease_io(p);
    let asp = fx_aspect();
    let t = post.time;

    switch post.mode {
        case 0u: {
            // dissolve
            return fx_clamp_pm(mix(textureSampleLevel(tex_a, samp, uv, 0.0), textureSampleLevel(tex_b, samp, uv, 0.0), smoothstep(0.0, 1.0, p)));
        }
        case 1u: {
            // fade-black
            let solid = vec4<f32>(0.0, 0.0, 0.0, 1.0);
            if (p < 0.5) {
                return fx_clamp_pm(mix(textureSampleLevel(tex_a, samp, uv, 0.0), solid, smoothstep(0.0, 1.0, p * 2.0)));
            }
            return fx_clamp_pm(mix(solid, textureSampleLevel(tex_b, samp, uv, 0.0), smoothstep(0.0, 1.0, (p - 0.5) * 2.0)));
        }
        case 2u: {
            // fade-white
            let solid = vec4<f32>(1.0);
            if (p < 0.5) {
                return fx_clamp_pm(mix(textureSampleLevel(tex_a, samp, uv, 0.0), solid, smoothstep(0.0, 1.0, p * 2.0)));
            }
            return fx_clamp_pm(mix(solid, textureSampleLevel(tex_b, samp, uv, 0.0), smoothstep(0.0, 1.0, (p - 0.5) * 2.0)));
        }
        case 3u: {
            // slide-left
            let f_uv = vec2<f32>(uv.x + ep, uv.y);
            let t_uv = vec2<f32>(uv.x - (1.0 - ep), uv.y);
            return fx_clamp_pm(fx_sample_bound(tex_a, f_uv) + fx_sample_bound(tex_b, t_uv));
        }
        case 4u: {
            // slide-right
            let f_uv = vec2<f32>(uv.x - ep, uv.y);
            let t_uv = vec2<f32>(uv.x + (1.0 - ep), uv.y);
            return fx_clamp_pm(fx_sample_bound(tex_a, f_uv) + fx_sample_bound(tex_b, t_uv));
        }
        case 5u: {
            // slide-up (top-left UV: increasing v moves image upward toward y = 0)
            let f_uv = vec2<f32>(uv.x, uv.y + ep);
            let t_uv = vec2<f32>(uv.x, uv.y - (1.0 - ep));
            return fx_clamp_pm(fx_sample_bound(tex_a, f_uv) + fx_sample_bound(tex_b, t_uv));
        }
        case 6u: {
            // wipe-left
            let edge = 1.0 - ep;
            let m = smoothstep(edge - 0.015, edge + 0.015, uv.x);
            return fx_clamp_pm(mix(textureSampleLevel(tex_a, samp, uv, 0.0), textureSampleLevel(tex_b, samp, uv, 0.0), m));
        }
        case 7u: {
            // wipe-right
            let edge = ep;
            let m = 1.0 - smoothstep(edge - 0.015, edge + 0.015, uv.x);
            return fx_clamp_pm(mix(textureSampleLevel(tex_a, samp, uv, 0.0), textureSampleLevel(tex_b, samp, uv, 0.0), m));
        }
        case 8u: {
            // zoom
            let sf = 1.0 + ep * 1.1;
            let st = 0.65 + ep * 0.35;
            let f_uv = (uv - vec2<f32>(0.5)) / sf + vec2<f32>(0.5);
            let t_uv = (uv - vec2<f32>(0.5)) / st + vec2<f32>(0.5);
            return fx_clamp_pm(mix(fx_sample_bound(tex_a, f_uv), fx_sample_bound(tex_b, t_uv), ep));
        }
        case 9u: {
            // blur: dissolve with 16 golden-angle spiral taps whose radius peaks in the middle
            let rad = sin(p * FX_PI) * 0.048;
            let mix_t = smoothstep(0.0, 1.0, p);
            var acc = vec4<f32>(0.0);
            for (var i: u32 = 0u; i < 16u; i = i + 1u) {
                let ang = f32(i) * 2.39996323;
                let rr = sqrt((f32(i) + 0.5) / 16.0) * rad;
                let off = vec2<f32>(cos(ang) * rr / asp, sin(ang) * rr);
                let s_uv = clamp(uv + off, vec2<f32>(0.0), vec2<f32>(1.0));
                let sa = textureSampleLevel(tex_a, samp, s_uv, 0.0);
                let sb = textureSampleLevel(tex_b, samp, s_uv, 0.0);
                acc = acc + mix(sa, sb, mix_t);
            }
            return fx_clamp_pm(acc * 0.0625);
        }
        case 10u: {
            // circle
            let d_vec = (uv - vec2<f32>(0.5)) * vec2<f32>(asp, 1.0);
            let dist = length(d_vec);
            let max_r = length(vec2<f32>(0.5 * asp, 0.5)) + 0.02;
            let r = ep * max_r;
            let m = 1.0 - smoothstep(r - 0.02, r + 0.02, dist);
            return fx_clamp_pm(mix(textureSampleLevel(tex_a, samp, uv, 0.0), textureSampleLevel(tex_b, samp, uv, 0.0), m));
        }
        case 11u: {
            // glitch
            let env = sin(p * FX_PI);
            let band = floor(uv.y * 28.0);
            let tick = floor(t * 24.0 + p * 12.0);
            let rnd = fx_hash11(band * 19.1 + tick * 7.3);
            let shift = (rnd - 0.5) * 0.14 * env * step(0.42, fx_hash11(band * 3.7 + tick * 5.1));
            let split = 0.025 * env;
            let g_uv = vec2<f32>(clamp(uv.x + shift, 0.0, 1.0), uv.y);
            let pick_to = step(1.0 - p, rnd * 0.6 + p * 0.4);
            let r_uv = vec2<f32>(clamp(g_uv.x + split, 0.0, 1.0), g_uv.y);
            let b_uv = vec2<f32>(clamp(g_uv.x - split, 0.0, 1.0), g_uv.y);
            let r_s = mix(textureSampleLevel(tex_a, samp, r_uv, 0.0), textureSampleLevel(tex_b, samp, r_uv, 0.0), pick_to);
            let g_s = mix(textureSampleLevel(tex_a, samp, g_uv, 0.0), textureSampleLevel(tex_b, samp, g_uv, 0.0), pick_to);
            let b_s = mix(textureSampleLevel(tex_a, samp, b_uv, 0.0), textureSampleLevel(tex_b, samp, b_uv, 0.0), pick_to);
            return fx_clamp_pm(vec4<f32>(r_s.r, g_s.g, b_s.b, g_s.a));
        }
        case 12u: {
            // slide-down (top-left UV: decreasing v moves image downward toward y = 1)
            let f_uv = vec2<f32>(uv.x, uv.y - ep);
            let t_uv = vec2<f32>(uv.x, uv.y + (1.0 - ep));
            return fx_clamp_pm(fx_sample_bound(tex_a, f_uv) + fx_sample_bound(tex_b, t_uv));
        }
        case 13u: {
            // wipe-up (reveals tex_b upward from bottom edge)
            let edge = 1.0 - ep;
            let m = smoothstep(edge - 0.015, edge + 0.015, uv.y);
            return fx_clamp_pm(mix(textureSampleLevel(tex_a, samp, uv, 0.0), textureSampleLevel(tex_b, samp, uv, 0.0), m));
        }
        case 14u: {
            // wipe-down (reveals tex_b downward from top edge)
            let edge = ep;
            let m = 1.0 - smoothstep(edge - 0.015, edge + 0.015, uv.y);
            return fx_clamp_pm(mix(textureSampleLevel(tex_a, samp, uv, 0.0), textureSampleLevel(tex_b, samp, uv, 0.0), m));
        }
        case 15u: {
            // spin: eased rotational whip with subtle zoom punch
            let zoom = 1.0 + sin(p * FX_PI) * 0.42;
            let dv = (uv - vec2<f32>(0.5)) * vec2<f32>(asp, 1.0) / zoom;
            let fa = ep * FX_PI;
            let ta = -(1.0 - ep) * FX_PI;
            let f_rd = fx_rot(dv, fa);
            let t_rd = fx_rot(dv, ta);
            let f_uv = fx_mirror_uv(vec2<f32>(f_rd.x / asp, f_rd.y) + vec2<f32>(0.5));
            let t_uv = fx_mirror_uv(vec2<f32>(t_rd.x / asp, t_rd.y) + vec2<f32>(0.5));
            let sa = textureSampleLevel(tex_a, samp, f_uv, 0.0);
            let sb = textureSampleLevel(tex_b, samp, t_uv, 0.0);
            return fx_clamp_pm(mix(sa, sb, ep));
        }
        case 16u: {
            // pixels: mosaic block dissolve peaking at midpoint with per-block flip
            let env = sin(p * FX_PI);
            let cells_y = mix(220.0, 12.0, pow(max(env, 0.0), 0.7));
            let cells = vec2<f32>(max(cells_y * asp, 1.0), max(cells_y, 1.0));
            let cid = floor(uv * cells);
            let p_uv = clamp((cid + vec2<f32>(0.5)) / cells, vec2<f32>(0.0), vec2<f32>(1.0));
            let sa = textureSampleLevel(tex_a, samp, p_uv, 0.0);
            let sb = textureSampleLevel(tex_b, samp, p_uv, 0.0);
            let dly = fx_hash21(cid * 0.37) * 0.36;
            let m = smoothstep(dly, dly + 0.64, ep);
            return fx_clamp_pm(mix(sa, sb, m));
        }
        case 17u: {
            // blinds: sleek staggered horizontal slats
            let count = 10.0;
            let idx = floor(uv.y * count);
            let local_y = fract(uv.y * count);
            let delay = (idx / count) * 0.35;
            let slat_p = clamp((ep - delay) / 0.65, 0.0, 1.0);
            let m = 1.0 - smoothstep(slat_p - 0.03, slat_p + 0.03, local_y);
            let sa = textureSampleLevel(tex_a, samp, uv, 0.0);
            let sb = textureSampleLevel(tex_b, samp, uv, 0.0);
            return fx_clamp_pm(mix(sa, sb, m));
        }
        case 18u: {
            // clock: smooth clockwise radial wipe starting at 12 o'clock
            let dv = (uv - vec2<f32>(0.5)) * vec2<f32>(asp, 1.0);
            let ang = fract(atan2(dv.x, -dv.y) / FX_TAU + 1.0);
            let w = 0.015;
            let sweep = ep * (1.0 + 2.0 * w) - w;
            let m = 1.0 - smoothstep(sweep - w, sweep + w, ang);
            return fx_clamp_pm(mix(textureSampleLevel(tex_a, samp, uv, 0.0), textureSampleLevel(tex_b, samp, uv, 0.0), m));
        }
        case 19u: {
            // ripple: expanding concentric liquid wave revealing tex_b
            let dv = (uv - vec2<f32>(0.5)) * vec2<f32>(asp, 1.0);
            let dist = max(length(dv), 1e-4);
            let dir = dv / dist;
            let max_r = length(vec2<f32>(0.5 * asp, 0.5)) + 0.12;
            let front = ep * max_r;
            let env = sin(p * FX_PI);
            let band = exp(-pow((dist - front) * 9.0, 2.0));
            let wave = sin((dist - front) * 42.0) * band * 0.036 * env;
            let off = vec2<f32>(dir.x / asp, dir.y) * wave;
            let sa = textureSampleLevel(tex_a, samp, clamp(uv + off, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0);
            let sb = textureSampleLevel(tex_b, samp, clamp(uv - off * 0.7, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0);
            let m = 1.0 - smoothstep(front - 0.09, front + 0.09, dist);
            var out_c = mix(sa, sb, m);
            let crest = max(sin((dist - front) * 42.0), 0.0) * band * env * 0.22;
            out_c = vec4<f32>(out_c.rgb + vec3<f32>(crest) * out_c.a, out_c.a);
            return fx_clamp_pm(out_c);
        }
        case 20u: {
            // burn: organic film-burn noise dissolve with glowing amber ember edge
            let n = fx_fbm(vec2<f32>(uv.x * asp, uv.y) * 3.6 + vec2<f32>(2.7, 5.1));
            let sweep = ep * 1.32 - 0.16;
            let m = 1.0 - smoothstep(sweep - 0.07, sweep + 0.07, n);
            let sa = textureSampleLevel(tex_a, samp, uv, 0.0);
            let sb = textureSampleLevel(tex_b, samp, uv, 0.0);
            let mixed = mix(sa, sb, m);
            let edge = exp(-pow((n - sweep) * 16.0, 2.0)) * sin(p * FX_PI);
            let ember = mix(vec3<f32>(1.0, 0.30, 0.04), vec3<f32>(1.0, 0.92, 0.55), clamp(edge * 1.2, 0.0, 1.0));
            let out_rgb = fx_screen(fx_unpremul(mixed), clamp(ember * edge * 1.35, vec3<f32>(0.0), vec3<f32>(1.0)));
            return fx_clamp_pm(vec4<f32>(out_rgb * mixed.a, mixed.a));
        }
        case 21u: {
            // split: sleek barn-door split sliding open horizontally over zooming tex_b
            let scale_b = 0.94 + ep * 0.06;
            let b_uv = clamp((uv - vec2<f32>(0.5)) / scale_b + vec2<f32>(0.5), vec2<f32>(0.0), vec2<f32>(1.0));
            let sb = textureSampleLevel(tex_b, samp, b_uv, 0.0);
            let half = 0.5 * (1.0 - ep);
            let dist_c = abs(uv.x - 0.5);
            let door_x = select(uv.x - 0.5 * ep, uv.x + 0.5 * ep, uv.x < 0.5);
            let sa = fx_sample_bound(tex_a, vec2<f32>(door_x, uv.y));
            let shadow = 1.0 - exp(-max(half - dist_c, 0.0) * 18.0) * 0.30 * (1.0 - ep);
            let door_m = smoothstep(0.5 - half - 0.004, 0.5 - half + 0.004, dist_c);
            let bg = vec4<f32>(sb.rgb * mix(shadow, 1.0, 1.0 - door_m * 0.5), sb.a);
            return fx_clamp_pm(mix(bg, sa, door_m));
        }
        default: {
            return fx_clamp_pm(mix(textureSampleLevel(tex_a, samp, uv, 0.0), textureSampleLevel(tex_b, samp, uv, 0.0), smoothstep(0.0, 1.0, p)));
        }
    }
}
