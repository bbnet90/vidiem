import { lookById, neutralColour } from "./looks"
import type { Animation, Blend, Clip, Colour, Transform, TransitionName } from "./types"

export interface Layer {
    image: TexImageSource | null
    key: string
    version: number
    width: number
    height: number
    clip: Clip
    transform: Transform
    opacity: number
    progressIn: number
    progressOut: number
}

export interface Pair {
    from: Layer | null
    to: Layer | null
    name: TransitionName
    progress: number
}

export type Item = { layer: Layer } | { pair: Pair }

export type Mat3 = [number, number, number, number, number, number, number, number, number]

interface CropRect {
    left: number
    top: number
    width: number
    height: number
}

interface AnimState {
    x: number
    y: number
    scale: number
    rotation: number
    opacity: number
    blur: number
}

interface ResolvedGrade {
    colour: Colour
    lift: [number, number, number]
    gamma: [number, number, number]
    gain: [number, number, number]
    mono: number
    hasColour: boolean
    hasChroma: boolean
    chromaColour: [number, number, number]
    chromaTolerance: number
    chromaSoftness: number
    blur: number
    sharpen: number
}

interface TexEntry {
    tex: WebGLTexture
    width: number
    height: number
    version: number
    lastUsed: number
}

interface FboEntry {
    fbo: WebGLFramebuffer
    tex: WebGLTexture
    width: number
    height: number
}

interface ProgramInfo {
    program: WebGLProgram
    uniforms: Record<string, WebGLUniformLocation | null>
}

const MAX_UNUSED_DRAWS = 120

const BLEND_ID: Record<Blend, number> = {
    normal: 0,
    screen: 1,
    multiply: 2,
    overlay: 3,
    add: 4,
    darken: 5,
    lighten: 6,
}

const TRANSITION_ID: Record<TransitionName, number> = {
    dissolve: 0,
    "fade-black": 1,
    "fade-white": 2,
    "slide-left": 3,
    "slide-right": 4,
    "slide-up": 5,
    "wipe-left": 6,
    "wipe-right": 7,
    zoom: 8,
    blur: 9,
    circle: 10,
    glitch: 11,
}

const VS_LAYER = `#version 300 es
precision highp float;
layout(location = 0) in vec2 aPos;
uniform mat3 uMatrix;
uniform vec2 uResolution;
uniform vec4 uCrop;
out vec2 vUv;
out vec2 vPicUv;
void main() {
    vec3 pic = uMatrix * vec3(aPos, 1.0);
    vPicUv = pic.xy / uResolution;
    vUv = uCrop.xy + (aPos + 0.5) * uCrop.zw;
    gl_Position = vec4(vPicUv.x * 2.0 - 1.0, 1.0 - vPicUv.y * 2.0, 0.0, 1.0);
}
`

const VS_QUAD = `#version 300 es
precision highp float;
layout(location = 0) in vec2 aPos;
out vec2 vUv;
void main() {
    vUv = aPos * 0.5 + 0.5;
    gl_Position = vec4(aPos, 0.0, 1.0);
}
`

const FS_FAST = `#version 300 es
precision highp float;
in vec2 vUv;
uniform sampler2D uTex;
uniform float uOpacity;
out vec4 fragColor;
void main() {
    fragColor = texture(uTex, vUv) * uOpacity;
}
`

const FS_GRADE = `#version 300 es
precision highp float;
in vec2 vUv;
in vec2 vPicUv;
uniform sampler2D uTex;
uniform float uOpacity;
uniform int uHasChroma;
uniform vec3 uChromaColour;
uniform float uChromaTolerance;
uniform float uChromaSoftness;
uniform int uHasColour;
uniform float uBrightness;
uniform float uContrast;
uniform float uSaturation;
uniform float uTemperature;
uniform float uTint;
uniform float uHighlights;
uniform float uShadows;
uniform float uVignette;
uniform float uGrain;
uniform vec3 uLift;
uniform vec3 uGamma;
uniform vec3 uGain;
uniform float uMono;
uniform float uTime;
out vec4 fragColor;

float hash12(vec2 p) {
    vec3 p3 = fract(vec3(p.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

vec2 toCbCr(vec3 c) {
    float cb = -0.168736 * c.r - 0.331264 * c.g + 0.5 * c.b;
    float cr = 0.5 * c.r - 0.418688 * c.g - 0.081312 * c.b;
    return vec2(cb, cr);
}

void main() {
    vec4 texel = texture(uTex, vUv);
    if (texel.a <= 0.0001) {
        fragColor = vec4(0.0);
        return;
    }
    vec3 rgb = clamp(texel.rgb / texel.a, 0.0, 1.0);
    float alpha = texel.a;

    if (uHasChroma == 1) {
        float dist = distance(toCbCr(rgb), toCbCr(uChromaColour));
        float tol = uChromaTolerance * 0.5;
        float soft = max(0.001, uChromaSoftness * 0.35);
        float keyAlpha = smoothstep(tol, tol + soft, dist);
        alpha *= keyAlpha;

        float luma = dot(rgb, vec3(0.2126, 0.7152, 0.0722));
        vec3 keyNorm = uChromaColour - vec3(dot(uChromaColour, vec3(0.2126, 0.7152, 0.0722)));
        float keyLenSq = dot(keyNorm, keyNorm);
        if (keyLenSq > 0.001) {
            float spill = 1.0 - smoothstep(tol, tol + soft * 2.5 + 0.12, dist);
            float excess = max(0.0, dot(rgb - vec3(luma), keyNorm) / keyLenSq);
            rgb = clamp(rgb - keyNorm * excess * spill * 0.85, 0.0, 1.0);
        }
    }

    if (alpha <= 0.0001) {
        fragColor = vec4(0.0);
        return;
    }

    if (uHasColour == 1) {
        rgb.r += uTemperature * 0.14 - uTint * 0.04;
        rgb.g -= uTint * 0.11;
        rgb.b -= uTemperature * 0.14 + uTint * 0.04;

        rgb = rgb * (1.0 + uBrightness * 0.4) + uBrightness * 0.15;

        float l = clamp(dot(rgb, vec3(0.2126, 0.7152, 0.0722)), 0.0, 1.0);
        float sm = pow(1.0 - l, 2.0);
        float hm = pow(l, 2.0);
        rgb += vec3(uShadows * 0.42 * sm + uHighlights * 0.42 * hm);

        float c = uContrast >= 0.0 ? 1.0 + uContrast * 1.2 : 1.0 + uContrast * 0.7;
        rgb = (rgb - 0.5) * c + 0.5;

        rgb = clamp(rgb, 0.0, 1.0);
        rgb = rgb * uGain + uLift * (1.0 - rgb);
        rgb = pow(max(rgb, vec3(0.0)), vec3(1.0) / max(uGamma, vec3(0.05)));

        float luma = dot(rgb, vec3(0.2126, 0.7152, 0.0722));
        rgb = mix(vec3(luma), rgb, max(0.0, 1.0 + uSaturation));
        rgb = mix(rgb, vec3(luma), uMono);

        if (uVignette > 0.0) {
            float d = length(vPicUv - 0.5);
            float vig = smoothstep(0.32, 0.85, d);
            rgb *= 1.0 - uVignette * 0.75 * vig;
        }

        if (uGrain > 0.0) {
            float noise = hash12(gl_FragCoord.xy + fract(uTime * 17.31) * 317.0) - 0.5;
            float mid = 0.4 + 0.6 * (1.0 - abs(clamp(luma, 0.0, 1.0) * 2.0 - 1.0));
            rgb += noise * uGrain * 0.24 * mid;
        }

        rgb = clamp(rgb, 0.0, 1.0);
    }

    float outAlpha = alpha * uOpacity;
    fragColor = vec4(rgb * outAlpha, outAlpha);
}
`

const FS_BLUR = `#version 300 es
precision highp float;
in vec2 vUv;
uniform sampler2D uTex;
uniform vec2 uDir;
out vec4 fragColor;
void main() {
    vec4 sum = texture(uTex, vUv) * 0.204164;
    sum += texture(uTex, vUv + uDir * 1.0) * 0.180174;
    sum += texture(uTex, vUv - uDir * 1.0) * 0.180174;
    sum += texture(uTex, vUv + uDir * 2.0) * 0.123832;
    sum += texture(uTex, vUv - uDir * 2.0) * 0.123832;
    sum += texture(uTex, vUv + uDir * 3.0) * 0.066282;
    sum += texture(uTex, vUv - uDir * 3.0) * 0.066282;
    sum += texture(uTex, vUv + uDir * 4.0) * 0.027631;
    sum += texture(uTex, vUv - uDir * 4.0) * 0.027631;
    fragColor = sum;
}
`

const FS_SHARPEN = `#version 300 es
precision highp float;
in vec2 vUv;
uniform sampler2D uTex;
uniform sampler2D uBlur;
uniform float uAmount;
uniform float uOpacity;
out vec4 fragColor;
void main() {
    vec4 orig = texture(uTex, vUv);
    if (orig.a <= 0.0001) {
        fragColor = vec4(0.0);
        return;
    }
    vec4 blur = texture(uBlur, vUv);
    vec3 oRgb = orig.rgb / orig.a;
    vec3 bRgb = blur.a > 0.0001 ? blur.rgb / blur.a : oRgb;
    vec3 sharp = clamp(oRgb + (oRgb - bRgb) * uAmount, 0.0, 1.0);
    float outAlpha = orig.a * uOpacity;
    fragColor = vec4(sharp * outAlpha, outAlpha);
}
`

// One area: the changed picture inside the shape, the picture before it outside
const FS_AREA = `#version 300 es
precision highp float;
in vec2 vUv;
uniform sampler2D uBase;
uniform sampler2D uTop;
uniform mat3 uInverse;
uniform vec2 uResolution;
uniform vec4 uPlace;
uniform float uFeather;
uniform int uRectangle;
uniform int uOutside;
out vec4 fragColor;
void main() {
    vec2 q = (uInverse * vec3(vUv.x * uResolution.x, (1.0 - vUv.y) * uResolution.y, 1.0)).xy + 0.5;
    vec2 d = abs(q - uPlace.xy) / uPlace.zw;
    float far = uRectangle == 1 ? max(d.x, d.y) : length(d);
    float mask = 1.0 - smoothstep(1.0 - max(uFeather, 0.01), 1.0, far);
    if (uOutside == 1) mask = 1.0 - mask;
    fragColor = mix(texture(uBase, vUv), texture(uTop, vUv), mask);
}
`

const FS_BLEND = `#version 300 es
precision highp float;
in vec2 vUv;
uniform sampler2D uBase;
uniform sampler2D uTop;
uniform int uMode;
out vec4 fragColor;

vec3 blendRgb(vec3 cb, vec3 cs, int mode) {
    if (mode == 1) return 1.0 - (1.0 - cb) * (1.0 - cs);
    if (mode == 2) return cb * cs;
    if (mode == 3) return mix(2.0 * cb * cs, 1.0 - 2.0 * (1.0 - cb) * (1.0 - cs), step(vec3(0.5), cb));
    if (mode == 4) return min(vec3(1.0), cb + cs);
    if (mode == 5) return min(cb, cs);
    if (mode == 6) return max(cb, cs);
    return cs;
}

void main() {
    vec4 base = texture(uBase, vUv);
    vec4 top = texture(uTop, vUv);
    if (top.a <= 0.0001) {
        fragColor = base;
        return;
    }
    if (base.a <= 0.0001) {
        fragColor = top;
        return;
    }
    vec3 cb = base.rgb / base.a;
    vec3 cs = top.rgb / top.a;
    vec3 mixed = blendRgb(cb, cs, uMode);
    vec3 outRgb = (1.0 - top.a) * base.rgb + (1.0 - base.a) * top.rgb + base.a * top.a * mixed;
    float outA = top.a + base.a * (1.0 - top.a);
    fragColor = vec4(outRgb, outA);
}
`

const FS_TRANSITION = `#version 300 es
precision highp float;
in vec2 vUv;
uniform sampler2D uFrom;
uniform sampler2D uTo;
uniform int uMode;
uniform float uProgress;
uniform float uAspect;
uniform float uTime;
out vec4 fragColor;

float hash11(float p) {
    p = fract(p * 0.1031);
    p *= p + 33.33;
    p *= p + p;
    return fract(p);
}

vec4 sampleBound(sampler2D tex, vec2 uv) {
    if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0) return vec4(0.0);
    return texture(tex, uv);
}

float easeInOut(float t) {
    return t < 0.5 ? 4.0 * t * t * t : 1.0 - pow(-2.0 * t + 2.0, 3.0) / 2.0;
}

void main() {
    float p = clamp(uProgress, 0.0, 1.0);
    float ep = easeInOut(p);

    if (uMode == 0 || uMode == 9) {
        fragColor = mix(texture(uFrom, vUv), texture(uTo, vUv), smoothstep(0.0, 1.0, p));
        return;
    }

    if (uMode == 1 || uMode == 2) {
        vec4 solid = uMode == 1 ? vec4(0.0, 0.0, 0.0, 1.0) : vec4(1.0);
        if (p < 0.5) {
            fragColor = mix(texture(uFrom, vUv), solid, smoothstep(0.0, 1.0, p * 2.0));
        } else {
            fragColor = mix(solid, texture(uTo, vUv), smoothstep(0.0, 1.0, (p - 0.5) * 2.0));
        }
        return;
    }

    if (uMode == 3) {
        vec2 fUv = vec2(vUv.x + ep, vUv.y);
        vec2 tUv = vec2(vUv.x - (1.0 - ep), vUv.y);
        fragColor = sampleBound(uFrom, fUv) + sampleBound(uTo, tUv);
        return;
    }

    if (uMode == 4) {
        vec2 fUv = vec2(vUv.x - ep, vUv.y);
        vec2 tUv = vec2(vUv.x + (1.0 - ep), vUv.y);
        fragColor = sampleBound(uFrom, fUv) + sampleBound(uTo, tUv);
        return;
    }

    if (uMode == 5) {
        // FBO v grows upward, so subtracting moves the image up toward the top edge
        vec2 fUv = vec2(vUv.x, vUv.y - ep);
        vec2 tUv = vec2(vUv.x, vUv.y + (1.0 - ep));
        fragColor = sampleBound(uFrom, fUv) + sampleBound(uTo, tUv);
        return;
    }

    if (uMode == 6) {
        float edge = 1.0 - ep;
        float m = smoothstep(edge - 0.015, edge + 0.015, vUv.x);
        fragColor = mix(texture(uFrom, vUv), texture(uTo, vUv), m);
        return;
    }

    if (uMode == 7) {
        float edge = ep;
        float m = 1.0 - smoothstep(edge - 0.015, edge + 0.015, vUv.x);
        fragColor = mix(texture(uFrom, vUv), texture(uTo, vUv), m);
        return;
    }

    if (uMode == 8) {
        float sf = 1.0 + ep * 1.1;
        float st = 0.65 + ep * 0.35;
        vec2 fUv = (vUv - 0.5) / sf + 0.5;
        vec2 tUv = (vUv - 0.5) / st + 0.5;
        fragColor = mix(sampleBound(uFrom, fUv), sampleBound(uTo, tUv), ep);
        return;
    }

    if (uMode == 10) {
        vec2 dVec = (vUv - 0.5) * vec2(uAspect, 1.0);
        float dist = length(dVec);
        float maxR = length(vec2(0.5 * uAspect, 0.5)) + 0.02;
        float r = ep * maxR;
        float m = 1.0 - smoothstep(r - 0.02, r + 0.02, dist);
        fragColor = mix(texture(uFrom, vUv), texture(uTo, vUv), m);
        return;
    }

    // Glitch
    float env = sin(p * 3.14159265);
    float band = floor(vUv.y * 28.0);
    float tick = floor(uTime * 24.0 + p * 12.0);
    float rnd = hash11(band * 19.1 + tick * 7.3);
    float shift = (rnd - 0.5) * 0.14 * env * step(0.42, hash11(band * 3.7 + tick * 5.1));
    float split = 0.025 * env;
    vec2 gUv = vec2(clamp(vUv.x + shift, 0.0, 1.0), vUv.y);
    float pickTo = step(1.0 - p, rnd * 0.6 + p * 0.4);
    vec4 rS = mix(texture(uFrom, vec2(clamp(gUv.x + split, 0.0, 1.0), gUv.y)), texture(uTo, vec2(clamp(gUv.x + split, 0.0, 1.0), gUv.y)), pickTo);
    vec4 gS = mix(texture(uFrom, gUv), texture(uTo, gUv), pickTo);
    vec4 bS = mix(texture(uFrom, vec2(clamp(gUv.x - split, 0.0, 1.0), gUv.y)), texture(uTo, vec2(clamp(gUv.x - split, 0.0, 1.0), gUv.y)), pickTo);
    fragColor = vec4(rS.r, gS.g, bS.b, gS.a);
}
`

const clamp = (v: number, min: number, max: number): number => v < min ? min : v > max ? max : v

const easeOutCubic = (t: number): number => 1 - Math.pow(1 - t, 3)

const easeInCubic = (t: number): number => t * t * t

function easeOutBack(t: number): number {
    const c1 = 1.70158
    const c3 = c1 + 1
    return 1 + c3 * Math.pow(t - 1, 3) + c1 * Math.pow(t - 1, 2)
}

function easeInBack(t: number): number {
    const c1 = 1.70158
    const c3 = c1 + 1
    return c3 * t * t * t - c1 * t * t
}

function parseHex(hex: string): [number, number, number] {
    const clean = hex.trim().replace(/^#/, "")
    if (clean.length === 3 || clean.length === 4) {
        const r = parseInt(clean[0] + clean[0], 16)
        const g = parseInt(clean[1] + clean[1], 16)
        const b = parseInt(clean[2] + clean[2], 16)
        if (Number.isFinite(r) && Number.isFinite(g) && Number.isFinite(b)) {
            return [r / 255, g / 255, b / 255]
        }
    } else if (clean.length >= 6) {
        const r = parseInt(clean.slice(0, 2), 16)
        const g = parseInt(clean.slice(2, 4), 16)
        const b = parseInt(clean.slice(4, 6), 16)
        if (Number.isFinite(r) && Number.isFinite(g) && Number.isFinite(b)) {
            return [r / 255, g / 255, b / 255]
        }
    }
    return [0, 0, 0]
}

function cropRect(clip: Clip): CropRect {
    const crop = clip.crop
    if (!crop) return { left: 0, top: 0, width: 1, height: 1 }
    const left = clamp(crop.left, 0, 0.95)
    const top = clamp(crop.top, 0, 0.95)
    const right = Math.min(clamp(crop.right, 0, 0.95), Math.max(0, 0.99 - left))
    const bottom = Math.min(clamp(crop.bottom, 0, 0.95), Math.max(0, 0.99 - top))
    return {
        left,
        top,
        width: Math.max(0.01, 1 - left - right),
        height: Math.max(0.01, 1 - top - bottom),
    }
}

function applyAnim(state: AnimState, anim: Animation | undefined, rawP: number, isOut: boolean): void {
    if (!anim || anim.name === "typewriter") return
    const p = clamp(rawP, 0, 1)
    if (isOut ? p <= 0 : p >= 1) return

    const k = isOut ? easeInCubic(p) : 1 - easeOutCubic(p)
    const sign = isOut ? -1 : 1

    switch (anim.name) {
        case "fade":
            state.opacity *= 1 - k
            break
        case "slide-left":
            state.x += sign * k
            break
        case "slide-right":
            state.x -= sign * k
            break
        case "slide-up":
            state.y += sign * k
            break
        case "slide-down":
            state.y -= sign * k
            break
        case "zoom-in":
            state.scale *= isOut ? 1 + 0.5 * k : 1 - 0.5 * k
            state.opacity *= 1 - k
            break
        case "zoom-out":
            state.scale *= isOut ? 1 - 0.5 * k : 1 + 0.5 * k
            state.opacity *= 1 - k
            break
        case "spin":
            state.rotation += -sign * 180 * k
            state.scale *= Math.max(0.01, 1 - 0.7 * k)
            state.opacity *= 1 - k
            break
        case "pop": {
            const s = isOut ? Math.max(0.01, 1 - easeInBack(p)) : Math.max(0.01, easeOutBack(p))
            const fade = isOut ? Math.min(1, (1 - p) * 2.5) : Math.min(1, p * 2.5)
            state.scale *= s
            state.opacity *= fade
            break
        }
        case "blur":
            state.blur += k * 0.45
            state.opacity *= 1 - k
            break
    }
}

function animatedState(layer: Layer): AnimState {
    const state: AnimState = {
        x: 0,
        y: 0,
        scale: 1,
        rotation: 0,
        opacity: clamp(layer.opacity, 0, 1),
        blur: 0,
    }
    applyAnim(state, layer.clip.animIn, layer.progressIn, false)
    applyAnim(state, layer.clip.animOut, layer.progressOut, true)
    return state
}

function buildMatrix(
    pw: number,
    ph: number,
    sw: number,
    sh: number,
    fit: "contain" | "cover",
    tx: number,
    ty: number,
    scale: number,
    rotationDeg: number,
    flipX: boolean,
    flipY: boolean,
): Mat3 {
    const safeW = Math.max(1, sw)
    const safeH = Math.max(1, sh)
    const fitScale = fit === "cover" ? Math.max(pw / safeW, ph / safeH) : Math.min(pw / safeW, ph / safeH)
    const bw = safeW * fitScale
    const bh = safeH * fitScale
    const sx = scale * (flipX ? -1 : 1)
    const sy = scale * (flipY ? -1 : 1)
    const rad = rotationDeg * Math.PI / 180
    const cos = Math.cos(rad)
    const sin = Math.sin(rad)
    const cx = pw * (0.5 + tx)
    const cy = ph * (0.5 + ty)

    return [
        cos * bw * sx,
        sin * bw * sx,
        0,
        -sin * bh * sy,
        cos * bh * sy,
        0,
        cx,
        cy,
        1,
    ]
}

export function layerMatrix(layer: Layer, pictureWidth: number, pictureHeight: number): Mat3 {
    const crop = cropRect(layer.clip)
    const anim = animatedState(layer)
    const t = layer.transform
    return buildMatrix(
        pictureWidth,
        pictureHeight,
        layer.width * crop.width,
        layer.height * crop.height,
        layer.clip.fit,
        t.x + anim.x,
        t.y + anim.y,
        t.scale * anim.scale,
        t.rotation + anim.rotation,
        Boolean(t.flipX),
        Boolean(t.flipY),
    )
}

export function layerCorners(layer: Layer, pictureWidth: number, pictureHeight: number): [number, number][] {
    const m = layerMatrix(layer, pictureWidth, pictureHeight)
    const project = (x: number, y: number): [number, number] => [
        m[0] * x + m[3] * y + m[6],
        m[1] * x + m[4] * y + m[7],
    ]
    return [
        project(-0.5, -0.5),
        project(0.5, -0.5),
        project(0.5, 0.5),
        project(-0.5, 0.5),
    ]
}

function resolveGrade(clip: Clip, animBlur: number): ResolvedGrade {
    const c = clip.colour
    const look = clip.filter && clip.filter.strength > 0 ? lookById(clip.filter.id) : undefined
    const strength = look && clip.filter ? clamp(clip.filter.strength, 0, 1) : 0
    const mixVal = (key: keyof Colour, min: number): number => {
        const base = c?.[key] ?? neutralColour[key]
        const extra = look?.colour[key] ?? 0
        return clamp(base + extra * strength, min, 1)
    }

    const colour: Colour = {
        brightness: mixVal("brightness", -1),
        contrast: mixVal("contrast", -1),
        saturation: mixVal("saturation", -1),
        temperature: mixVal("temperature", -1),
        tint: mixVal("tint", -1),
        highlights: mixVal("highlights", -1),
        shadows: mixVal("shadows", -1),
        sharpen: mixVal("sharpen", 0),
        blur: clamp(mixVal("blur", 0) + animBlur, 0, 1),
        vignette: mixVal("vignette", 0),
        grain: mixVal("grain", 0),
    }

    const mixVec = (target: [number, number, number] | undefined, neutral: number): [number, number, number] => {
        if (!target || strength === 0) return [neutral, neutral, neutral]
        return [
            neutral + (target[0] - neutral) * strength,
            neutral + (target[1] - neutral) * strength,
            neutral + (target[2] - neutral) * strength,
        ]
    }

    const lift = mixVec(look?.lift, 0)
    const gamma = mixVec(look?.gamma, 1)
    const gain = mixVec(look?.gain, 1)
    const mono = look?.mono ? clamp(look.mono * strength, 0, 1) : 0

    const eps = 1e-4
    const hasColour =
        Math.abs(colour.brightness) > eps ||
        Math.abs(colour.contrast) > eps ||
        Math.abs(colour.saturation) > eps ||
        Math.abs(colour.temperature) > eps ||
        Math.abs(colour.tint) > eps ||
        Math.abs(colour.highlights) > eps ||
        Math.abs(colour.shadows) > eps ||
        colour.vignette > eps ||
        colour.grain > eps ||
        mono > eps ||
        Math.abs(lift[0]) > eps || Math.abs(lift[1]) > eps || Math.abs(lift[2]) > eps ||
        Math.abs(gamma[0] - 1) > eps || Math.abs(gamma[1] - 1) > eps || Math.abs(gamma[2] - 1) > eps ||
        Math.abs(gain[0] - 1) > eps || Math.abs(gain[1] - 1) > eps || Math.abs(gain[2] - 1) > eps

    const chroma = clip.chroma
    const hasChroma = Boolean(chroma && chroma.tolerance > 0)
    const chromaColour = chroma ? parseHex(chroma.colour) : ([0, 1, 0] as [number, number, number])

    return {
        colour,
        lift,
        gamma,
        gain,
        mono,
        hasColour,
        hasChroma,
        chromaColour,
        chromaTolerance: chroma ? clamp(chroma.tolerance, 0, 1) : 0,
        chromaSoftness: chroma ? clamp(chroma.softness, 0, 1) : 0,
        blur: colour.blur,
        sharpen: colour.sharpen,
    }
}

function compileShader(gl: WebGL2RenderingContext, type: number, source: string): WebGLShader {
    const shader = gl.createShader(type)
    if (!shader) throw new Error("Failed to create WebGL shader")
    gl.shaderSource(shader, source)
    gl.compileShader(shader)
    if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) {
        const log = gl.getShaderInfoLog(shader) ?? "Unknown shader error"
        gl.deleteShader(shader)
        throw new Error(`Shader compile failed: ${log}`)
    }
    return shader
}

function linkProgram(
    gl: WebGL2RenderingContext,
    vsSource: string,
    fsSource: string,
    uniformNames: string[],
): ProgramInfo {
    const vs = compileShader(gl, gl.VERTEX_SHADER, vsSource)
    const fs = compileShader(gl, gl.FRAGMENT_SHADER, fsSource)
    const program = gl.createProgram()
    if (!program) {
        gl.deleteShader(vs)
        gl.deleteShader(fs)
        throw new Error("Failed to create WebGL program")
    }
    gl.attachShader(program, vs)
    gl.attachShader(program, fs)
    gl.linkProgram(program)
    gl.deleteShader(vs)
    gl.deleteShader(fs)
    if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
        const log = gl.getProgramInfoLog(program) ?? "Unknown link error"
        gl.deleteProgram(program)
        throw new Error(`Program link failed: ${log}`)
    }
    const uniforms: Record<string, WebGLUniformLocation | null> = {}
    for (const name of uniformNames) {
        uniforms[name] = gl.getUniformLocation(program, name)
    }
    return { program, uniforms }
}

function createFbo(gl: WebGL2RenderingContext, width: number, height: number): FboEntry {
    const tex = gl.createTexture()
    const fbo = gl.createFramebuffer()
    if (!tex || !fbo) {
        if (tex) gl.deleteTexture(tex)
        if (fbo) gl.deleteFramebuffer(fbo)
        throw new Error("Failed to allocate framebuffer")
    }
    gl.bindTexture(gl.TEXTURE_2D, tex)
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR)
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR)
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE)
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE)
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, width, height, 0, gl.RGBA, gl.UNSIGNED_BYTE, null)

    gl.bindFramebuffer(gl.FRAMEBUFFER, fbo)
    gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, tex, 0)
    gl.bindFramebuffer(gl.FRAMEBUFFER, null)
    return { fbo, tex, width, height }
}

export class Compositor {
    private readonly canvas: HTMLCanvasElement | OffscreenCanvas
    private readonly gl: WebGL2RenderingContext
    private width: number
    private height: number
    private _lost = false
    private drawCount = 0

    private textures = new Map<string, TexEntry>()
    private fbos: Record<string, FboEntry> = {}

    private layerVao: WebGLVertexArrayObject | null = null
    private layerBuf: WebGLBuffer | null = null
    private quadVao: WebGLVertexArrayObject | null = null
    private quadBuf: WebGLBuffer | null = null

    private progFast!: ProgramInfo
    private progBlit!: ProgramInfo
    private progGrade!: ProgramInfo
    private progBlur!: ProgramInfo
    private progSharpen!: ProgramInfo
    private progBlend!: ProgramInfo
    private progArea!: ProgramInfo
    private progTransition!: ProgramInfo

    private readonly onContextLost = (e: Event): void => {
        e.preventDefault()
        this._lost = true
    }

    private readonly onContextRestored = (): void => {
        this._lost = false
        // Old GL handles belong to the lost context, so drop references without deleting
        this.textures.clear()
        this.fbos = {}
        this.layerVao = null
        this.layerBuf = null
        this.quadVao = null
        this.quadBuf = null
        this.init()
    }

    constructor(canvas: HTMLCanvasElement | OffscreenCanvas) {
        this.canvas = canvas
        this.width = Math.max(1, Math.round(canvas.width || 1))
        this.height = Math.max(1, Math.round(canvas.height || 1))

        const gl = canvas.getContext("webgl2", {
            alpha: false,
            antialias: false,
            premultipliedAlpha: true,
            preserveDrawingBuffer: true,
            powerPreference: "high-performance",
        }) as WebGL2RenderingContext | null
        if (!gl) throw new Error("WebGL2 is not available")
        this.gl = gl

        canvas.addEventListener("webglcontextlost", this.onContextLost)
        canvas.addEventListener("webglcontextrestored", this.onContextRestored)
        this.init()
    }

    get lost(): boolean {
        return this._lost || this.gl.isContextLost()
    }

    private init(): void {
        const gl = this.gl
        this.progFast = linkProgram(gl, VS_LAYER, FS_FAST, ["uMatrix", "uResolution", "uCrop", "uTex", "uOpacity"])
        this.progBlit = linkProgram(gl, VS_QUAD, FS_FAST, ["uTex", "uOpacity"])
        this.progGrade = linkProgram(gl, VS_LAYER, FS_GRADE, [
            "uMatrix", "uResolution", "uCrop", "uTex", "uOpacity",
            "uHasChroma", "uChromaColour", "uChromaTolerance", "uChromaSoftness",
            "uHasColour", "uBrightness", "uContrast", "uSaturation", "uTemperature",
            "uTint", "uHighlights", "uShadows", "uVignette", "uGrain",
            "uLift", "uGamma", "uGain", "uMono", "uTime",
        ])
        this.progBlur = linkProgram(gl, VS_QUAD, FS_BLUR, ["uTex", "uDir"])
        this.progSharpen = linkProgram(gl, VS_QUAD, FS_SHARPEN, ["uTex", "uBlur", "uAmount", "uOpacity"])
        this.progArea = linkProgram(gl, VS_QUAD, FS_AREA, ["uBase", "uTop", "uInverse", "uResolution", "uPlace", "uFeather", "uRectangle", "uOutside"])
        this.progBlend = linkProgram(gl, VS_QUAD, FS_BLEND, ["uBase", "uTop", "uMode"])
        this.progTransition = linkProgram(gl, VS_QUAD, FS_TRANSITION, [
            "uFrom", "uTo", "uMode", "uProgress", "uAspect", "uTime",
        ])

        this.layerVao = gl.createVertexArray()
        this.layerBuf = gl.createBuffer()
        gl.bindVertexArray(this.layerVao)
        gl.bindBuffer(gl.ARRAY_BUFFER, this.layerBuf)
        gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-0.5, -0.5, 0.5, -0.5, -0.5, 0.5, 0.5, 0.5]), gl.STATIC_DRAW)
        gl.enableVertexAttribArray(0)
        gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0)

        this.quadVao = gl.createVertexArray()
        this.quadBuf = gl.createBuffer()
        gl.bindVertexArray(this.quadVao)
        gl.bindBuffer(gl.ARRAY_BUFFER, this.quadBuf)
        gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 1, -1, -1, 1, 1, 1]), gl.STATIC_DRAW)
        gl.enableVertexAttribArray(0)
        gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0)
        gl.bindVertexArray(null)

        gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, true)
        gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, false)
        gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA)
    }

    resize(w: number, h: number): void {
        const nw = Math.max(1, Math.round(w))
        const nh = Math.max(1, Math.round(h))
        if (nw === this.width && nh === this.height && this.canvas.width === nw && this.canvas.height === nh) return
        this.width = nw
        this.height = nh
        // WebKitGTK can crash when a WebGL canvas changes its size: give it the right size before the Compositor is made
        if (this.canvas.width !== nw) this.canvas.width = nw
        if (this.canvas.height !== nh) this.canvas.height = nh
    }

    forget(keyPrefix: string): void {
        const gl = this.gl
        for (const [key, entry] of this.textures) {
            if (key.startsWith(keyPrefix)) {
                if (!this.lost) gl.deleteTexture(entry.tex)
                this.textures.delete(key)
            }
        }
    }

    dispose(): void {
        this.canvas.removeEventListener("webglcontextlost", this.onContextLost)
        this.canvas.removeEventListener("webglcontextrestored", this.onContextRestored)
        if (!this.lost) {
            const gl = this.gl
            for (const entry of this.textures.values()) gl.deleteTexture(entry.tex)
            for (const fbo of Object.values(this.fbos)) {
                gl.deleteFramebuffer(fbo.fbo)
                gl.deleteTexture(fbo.tex)
            }
            if (this.layerBuf) gl.deleteBuffer(this.layerBuf)
            if (this.layerVao) gl.deleteVertexArray(this.layerVao)
            if (this.quadBuf) gl.deleteBuffer(this.quadBuf)
            if (this.quadVao) gl.deleteVertexArray(this.quadVao)
            gl.deleteProgram(this.progFast.program)
            gl.deleteProgram(this.progBlit.program)
            gl.deleteProgram(this.progGrade.program)
            gl.deleteProgram(this.progArea.program)
            gl.deleteProgram(this.progBlur.program)
            gl.deleteProgram(this.progSharpen.program)
            gl.deleteProgram(this.progBlend.program)
            gl.deleteProgram(this.progTransition.program)
        }
        this.textures.clear()
        this.fbos = {}
    }

    draw(items: Item[], background: string, time: number): void {
        if (this.lost) return
        const gl = this.gl
        this.drawCount++

        if (this.canvas.width !== this.width || this.canvas.height !== this.height) {
            this.canvas.width = this.width
            this.canvas.height = this.height
        }

        const bg = parseHex(background)
        const needsPingPong = items.some(item => "layer" in item && item.layer.clip.blend && item.layer.clip.blend !== "normal")

        let sceneA: FboEntry | null = null
        let sceneB: FboEntry | null = null
        if (needsPingPong) {
            sceneA = this.getFbo("sceneA", this.width, this.height)
            sceneB = this.getFbo("sceneB", this.width, this.height)
            this.bindTarget(sceneA, bg[0], bg[1], bg[2], 1)
        } else {
            this.bindTarget(null, bg[0], bg[1], bg[2], 1)
        }

        for (const item of items) {
            if ("layer" in item) {
                const blend = item.layer.clip.blend ?? "normal"
                if (needsPingPong && sceneA && sceneB && blend !== "normal") {
                    sceneA = this.drawBlendedLayer(item.layer, sceneA, sceneB, blend, time)
                } else {
                    this.drawLayer(item.layer, sceneA, time)
                }
            } else {
                this.drawPair(item.pair, sceneA, time)
            }
        }

        if (needsPingPong && sceneA) {
            this.bindTarget(null)
            gl.disable(gl.BLEND)
            this.blit(sceneA.tex, 1)
        }

        this.pruneTextures()
    }

    private getFbo(name: string, width: number, height: number): FboEntry {
        const w = Math.max(1, Math.round(width))
        const h = Math.max(1, Math.round(height))
        const existing = this.fbos[name]
        if (existing && existing.width === w && existing.height === h) return existing
        if (existing) {
            this.gl.deleteFramebuffer(existing.fbo)
            this.gl.deleteTexture(existing.tex)
        }
        const entry = createFbo(this.gl, w, h)
        this.fbos[name] = entry
        return entry
    }

    private bindTarget(target: FboEntry | null, r?: number, g?: number, b?: number, a?: number): void {
        const gl = this.gl
        if (target) {
            gl.bindFramebuffer(gl.FRAMEBUFFER, target.fbo)
            gl.viewport(0, 0, target.width, target.height)
        } else {
            gl.bindFramebuffer(gl.FRAMEBUFFER, null)
            gl.viewport(0, 0, this.width, this.height)
        }
        if (r !== undefined && g !== undefined && b !== undefined && a !== undefined) {
            gl.clearColor(r, g, b, a)
            gl.clear(gl.COLOR_BUFFER_BIT)
        }
    }

    private uploadTexture(layer: Layer): WebGLTexture | null {
        if (!layer.image || layer.width <= 0 || layer.height <= 0) return null
        const gl = this.gl
        const w = Math.round(layer.width)
        const h = Math.round(layer.height)
        let entry = this.textures.get(layer.key)

        if (entry) {
            entry.lastUsed = this.drawCount
            if (entry.version === layer.version && entry.width === w && entry.height === h) {
                return entry.tex
            }
            gl.bindTexture(gl.TEXTURE_2D, entry.tex)
            gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, true)
            gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, false)
            if (entry.width === w && entry.height === h) {
                gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, gl.RGBA, gl.UNSIGNED_BYTE, layer.image)
            } else {
                gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, layer.image)
                entry.width = w
                entry.height = h
            }
            entry.version = layer.version
            return entry.tex
        }

        const tex = gl.createTexture()
        if (!tex) throw new Error("Failed to create texture")
        gl.bindTexture(gl.TEXTURE_2D, tex)
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR)
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR)
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE)
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE)
        gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, true)
        gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, false)
        gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, layer.image)

        entry = { tex, width: w, height: h, version: layer.version, lastUsed: this.drawCount }
        this.textures.set(layer.key, entry)
        return tex
    }

    private pruneTextures(): void {
        const gl = this.gl
        for (const [key, entry] of this.textures) {
            if (this.drawCount - entry.lastUsed > MAX_UNUSED_DRAWS) {
                gl.deleteTexture(entry.tex)
                this.textures.delete(key)
            }
        }
    }

    private drawBlendedLayer(layer: Layer, base: FboEntry, out: FboEntry, blend: Blend, time: number): FboEntry {
        const tex = this.uploadTexture(layer)
        if (!tex) return base
        const anim = animatedState(layer)
        if (anim.opacity <= 0.0001) return base

        const crop = cropRect(layer.clip)
        const grade = resolveGrade(layer.clip, anim.blur)
        if (layer.clip.blurBack) {
            this.drawBlurBack(tex, layer, crop, grade, anim.opacity, base, time)
        }

        const top = this.renderLayerOffscreen(tex, layer, crop, anim, grade, time)
        const gl = this.gl
        this.bindTarget(out)
        gl.disable(gl.BLEND)
        gl.useProgram(this.progBlend.program)
        gl.bindVertexArray(this.quadVao)
        gl.activeTexture(gl.TEXTURE0)
        gl.bindTexture(gl.TEXTURE_2D, base.tex)
        gl.uniform1i(this.progBlend.uniforms.uBase, 0)
        gl.activeTexture(gl.TEXTURE1)
        gl.bindTexture(gl.TEXTURE_2D, top.tex)
        gl.uniform1i(this.progBlend.uniforms.uTop, 1)
        gl.uniform1i(this.progBlend.uniforms.uMode, BLEND_ID[blend])
        gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4)
        return out
    }

    private drawLayer(layer: Layer, target: FboEntry | null, time: number): void {
        const tex = this.uploadTexture(layer)
        if (!tex) return
        const anim = animatedState(layer)
        if (anim.opacity <= 0.0001) return

        const crop = cropRect(layer.clip)
        const grade = resolveGrade(layer.clip, anim.blur)
        const hasAnim = Boolean(
            (layer.clip.animIn && layer.clip.animIn.name !== "typewriter" && layer.progressIn < 1) ||
            (layer.clip.animOut && layer.clip.animOut.name !== "typewriter" && layer.progressOut > 0),
        )

        if (layer.clip.blurBack) {
            this.drawBlurBack(tex, layer, crop, grade, anim.opacity, target, time)
        }

        const needsFilter = grade.blur > 1e-4 || grade.sharpen > 1e-4 || Boolean(layer.clip.areas?.length)
        if (!needsFilter && !grade.hasColour && !grade.hasChroma && !hasAnim && !layer.clip.blurBack) {
            this.bindTarget(target)
            this.drawFast(tex, layer, crop, anim, anim.opacity)
            return
        }

        if (!needsFilter) {
            this.bindTarget(target)
            this.drawGraded(tex, layer, crop, anim, grade, anim.opacity, time)
            return
        }

        const processed = this.renderLayerOffscreen(tex, layer, crop, anim, grade, time)
        const gl = this.gl
        this.bindTarget(target)
        gl.enable(gl.BLEND)
        gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA)
        this.blit(processed.tex, 1)
    }

    private renderLayerOffscreen(
        tex: WebGLTexture,
        layer: Layer,
        crop: CropRect,
        anim: AnimState,
        grade: ResolvedGrade,
        time: number,
    ): FboEntry {
        const gl = this.gl
        const layerA = this.getFbo("layerA", this.width, this.height)
        this.bindTarget(layerA, 0, 0, 0, 0)
        gl.disable(gl.BLEND)

        if (grade.hasColour || grade.hasChroma) {
            this.drawGradedRaw(tex, layer, crop, anim, grade, 1, time)
        } else {
            this.drawFastRaw(tex, layer, crop, anim, 1)
        }

        let current = layerA
        if (grade.blur > 1e-4) {
            const layerB = this.getFbo("layerB", this.width, this.height)
            const radiusPx = grade.blur * this.height * 0.025
            this.runBlur(current, layerB, radiusPx)
        }

        if (grade.sharpen > 1e-4) {
            current = this.runSharpen(current, this.getFbo("layerB", this.width, this.height), grade.sharpen)
        }
        if (layer.clip.areas?.length) current = this.drawAreas(current, layer, crop, anim, time)

        if (anim.opacity < 0.9999) {
            const out = this.getFbo("layerD", this.width, this.height)
            this.bindTarget(out)
            gl.disable(gl.BLEND)
            this.blit(current.tex, anim.opacity)
            current = out
        }

        return current
    }

    private runSharpen(src: FboEntry, out: FboEntry, amount: number): FboEntry {
        const gl = this.gl
        const soft = this.getFbo("layerC", this.width, this.height)
        this.runBlurCopy(src, out, soft, Math.max(0.75, this.height * 0.0022))
        this.bindTarget(out)
        gl.disable(gl.BLEND)
        gl.useProgram(this.progSharpen.program)
        gl.bindVertexArray(this.quadVao)
        gl.activeTexture(gl.TEXTURE0)
        gl.bindTexture(gl.TEXTURE_2D, src.tex)
        gl.uniform1i(this.progSharpen.uniforms.uTex, 0)
        gl.activeTexture(gl.TEXTURE1)
        gl.bindTexture(gl.TEXTURE_2D, soft.tex)
        gl.uniform1i(this.progSharpen.uniforms.uBlur, 1)
        gl.uniform1f(this.progSharpen.uniforms.uAmount, amount * 2.2)
        gl.uniform1f(this.progSharpen.uniforms.uOpacity, 1)
        gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4)
        return out
    }

    /** Every area changes the picture that the areas before it left behind. */
    private drawAreas(src: FboEntry, layer: Layer, crop: CropRect, anim: AnimState, time: number): FboEntry {
        const gl = this.gl
        const w = this.width
        const h = this.height
        const place = layerMatrixFromState(layer, crop, anim, w, h)
        const inverse = invertPlace(place)
        if (!inverse) return src
        // A picture made by the graphics card starts at the bottom: drawn upside down it is the right way up
        const whole = buildMatrix(w, h, w, h, "contain", 0, 0, 1, 0, false, true)
        let current = src
        let turn = 0
        for (const area of layer.clip.areas ?? []) {
            const grade = resolveGrade({ ...layer.clip, colour: area.colour, filter: area.filter, chroma: undefined }, 0)
            if (!area.cut && !grade.hasColour && grade.blur <= 1e-4 && grade.sharpen <= 1e-4) continue
            let top = this.getFbo("areaTop", w, h)
            const scratch = this.getFbo("areaScratch", w, h)
            this.bindTarget(top, 0, 0, 0, 0)
            gl.disable(gl.BLEND)
            this.bindGradeProgram(current.tex, whole, w, h, { left: 0, top: 0, width: 1, height: 1 }, grade, 1, time, false)
            gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4)
            if (grade.blur > 1e-4) this.runBlur(top, scratch, grade.blur * h * 0.025)
            if (grade.sharpen > 1e-4) top = this.runSharpen(top, scratch, grade.sharpen)

            const out = this.getFbo(turn++ % 2 ? "areaB" : "areaA", w, h)
            // A mask has nothing around the shape
            const around = area.cut ? this.getFbo("areaNone", w, h) : current
            if (area.cut) this.bindTarget(around, 0, 0, 0, 0)
            this.bindTarget(out)
            gl.disable(gl.BLEND)
            const u = this.progArea.uniforms
            gl.useProgram(this.progArea.program)
            gl.bindVertexArray(this.quadVao)
            gl.activeTexture(gl.TEXTURE0)
            gl.bindTexture(gl.TEXTURE_2D, around.tex)
            gl.uniform1i(u.uBase, 0)
            gl.activeTexture(gl.TEXTURE1)
            gl.bindTexture(gl.TEXTURE_2D, top.tex)
            gl.uniform1i(u.uTop, 1)
            gl.uniformMatrix3fv(u.uInverse, false, inverse)
            gl.uniform2f(u.uResolution, w, h)
            gl.uniform4f(u.uPlace, area.x, area.y, Math.max(0.005, area.width / 2), Math.max(0.005, area.height / 2))
            gl.uniform1f(u.uFeather, area.feather)
            gl.uniform1i(u.uRectangle, area.shape === "rectangle" ? 1 : 0)
            gl.uniform1i(u.uOutside, area.outside ? 1 : 0)
            gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4)
            current = out
        }
        return current
    }

    private drawBlurBack(
        tex: WebGLTexture,
        layer: Layer,
        crop: CropRect,
        grade: ResolvedGrade,
        opacity: number,
        target: FboEntry | null,
        time: number,
    ): void {
        const gl = this.gl
        const scale = Math.min(1, 256 / Math.max(this.width, this.height), 0.125)
        const bw = Math.max(16, Math.round(this.width * scale))
        const bh = Math.max(16, Math.round(this.height * scale))
        const fboA = this.getFbo("blurBackA", bw, bh)
        const fboB = this.getFbo("blurBackB", bw, bh)

        const coverMatrix = buildMatrix(
            bw,
            bh,
            layer.width * crop.width,
            layer.height * crop.height,
            "cover",
            0,
            0,
            1,
            0,
            Boolean(layer.transform.flipX),
            Boolean(layer.transform.flipY),
        )

        this.bindTarget(fboA, 0, 0, 0, 0)
        gl.disable(gl.BLEND)
        if (grade.hasColour) {
            this.bindGradeProgram(tex, coverMatrix, bw, bh, crop, grade, 1, time, false)
        } else {
            this.bindFastProgram(tex, coverMatrix, bw, bh, crop, 1)
        }
        gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4)

        const stepPx = Math.max(1.5, bh * 0.045)
        this.runBlur(fboA, fboB, stepPx * 4)
        this.runBlur(fboA, fboB, stepPx * 4)

        this.bindTarget(target)
        gl.enable(gl.BLEND)
        gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA)
        this.blit(fboA.tex, opacity)
    }

    private drawPair(pair: Pair, target: FboEntry | null, time: number): void {
        const gl = this.gl
        const fromFbo = this.getFbo("transFrom", this.width, this.height)
        const toFbo = this.getFbo("transTo", this.width, this.height)

        this.bindTarget(fromFbo, 0, 0, 0, 0)
        if (pair.from) this.drawLayer(pair.from, fromFbo, time)

        this.bindTarget(toFbo, 0, 0, 0, 0)
        if (pair.to) this.drawLayer(pair.to, toFbo, time)

        const p = clamp(pair.progress, 0, 1)
        if (pair.name === "blur") {
            const blurPx = Math.sin(p * Math.PI) * this.height * 0.03
            if (blurPx > 0.5) {
                const scratch = this.getFbo("layerB", this.width, this.height)
                if (pair.from) this.runBlur(fromFbo, scratch, blurPx)
                if (pair.to) this.runBlur(toFbo, scratch, blurPx)
            }
        }

        this.bindTarget(target)
        gl.enable(gl.BLEND)
        gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA)
        gl.useProgram(this.progTransition.program)
        gl.bindVertexArray(this.quadVao)
        gl.activeTexture(gl.TEXTURE0)
        gl.bindTexture(gl.TEXTURE_2D, fromFbo.tex)
        gl.uniform1i(this.progTransition.uniforms.uFrom, 0)
        gl.activeTexture(gl.TEXTURE1)
        gl.bindTexture(gl.TEXTURE_2D, toFbo.tex)
        gl.uniform1i(this.progTransition.uniforms.uTo, 1)
        gl.uniform1i(this.progTransition.uniforms.uMode, TRANSITION_ID[pair.name])
        gl.uniform1f(this.progTransition.uniforms.uProgress, p)
        gl.uniform1f(this.progTransition.uniforms.uAspect, this.width / Math.max(1, this.height))
        gl.uniform1f(this.progTransition.uniforms.uTime, time)
        gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4)
    }

    private runBlur(target: FboEntry, scratch: FboEntry, radiusPx: number): void {
        const passes = radiusPx > 8 ? 2 : 1
        const stepPx = (passes === 2 ? radiusPx * 0.7071 : radiusPx) / 4
        for (let i = 0; i < passes; i++) {
            this.blurPass(target, scratch, stepPx / target.width, 0)
            this.blurPass(scratch, target, 0, stepPx / target.height)
        }
    }

    private runBlurCopy(src: FboEntry, scratch: FboEntry, dst: FboEntry, radiusPx: number): void {
        const stepPx = radiusPx / 4
        this.blurPass(src, scratch, stepPx / src.width, 0)
        this.blurPass(scratch, dst, 0, stepPx / src.height)
    }

    private blurPass(src: FboEntry, dst: FboEntry, dx: number, dy: number): void {
        const gl = this.gl
        this.bindTarget(dst)
        gl.disable(gl.BLEND)
        gl.useProgram(this.progBlur.program)
        gl.bindVertexArray(this.quadVao)
        gl.activeTexture(gl.TEXTURE0)
        gl.bindTexture(gl.TEXTURE_2D, src.tex)
        gl.uniform1i(this.progBlur.uniforms.uTex, 0)
        gl.uniform2f(this.progBlur.uniforms.uDir, dx, dy)
        gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4)
    }

    private blit(tex: WebGLTexture, opacity: number): void {
        const gl = this.gl
        gl.useProgram(this.progBlit.program)
        gl.bindVertexArray(this.quadVao)
        gl.activeTexture(gl.TEXTURE0)
        gl.bindTexture(gl.TEXTURE_2D, tex)
        gl.uniform1i(this.progBlit.uniforms.uTex, 0)
        gl.uniform1f(this.progBlit.uniforms.uOpacity, opacity)
        gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4)
    }

    private drawFast(tex: WebGLTexture, layer: Layer, crop: CropRect, anim: AnimState, opacity: number): void {
        const gl = this.gl
        gl.enable(gl.BLEND)
        gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA)
        this.drawFastRaw(tex, layer, crop, anim, opacity)
    }

    private drawFastRaw(tex: WebGLTexture, layer: Layer, crop: CropRect, anim: AnimState, opacity: number): void {
        const matrix = layerMatrixFromState(layer, crop, anim, this.width, this.height)
        this.bindFastProgram(tex, matrix, this.width, this.height, crop, opacity)
        this.gl.drawArrays(this.gl.TRIANGLE_STRIP, 0, 4)
    }

    private bindFastProgram(
        tex: WebGLTexture,
        matrix: Mat3,
        pw: number,
        ph: number,
        crop: CropRect,
        opacity: number,
    ): void {
        const gl = this.gl
        const u = this.progFast.uniforms
        gl.useProgram(this.progFast.program)
        gl.bindVertexArray(this.layerVao)
        gl.activeTexture(gl.TEXTURE0)
        gl.bindTexture(gl.TEXTURE_2D, tex)
        gl.uniform1i(u.uTex, 0)
        gl.uniformMatrix3fv(u.uMatrix, false, matrix)
        gl.uniform2f(u.uResolution, pw, ph)
        gl.uniform4f(u.uCrop, crop.left, crop.top, crop.width, crop.height)
        gl.uniform1f(u.uOpacity, opacity)
    }

    private drawGraded(
        tex: WebGLTexture,
        layer: Layer,
        crop: CropRect,
        anim: AnimState,
        grade: ResolvedGrade,
        opacity: number,
        time: number,
    ): void {
        const gl = this.gl
        gl.enable(gl.BLEND)
        gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA)
        this.drawGradedRaw(tex, layer, crop, anim, grade, opacity, time)
    }

    private drawGradedRaw(
        tex: WebGLTexture,
        layer: Layer,
        crop: CropRect,
        anim: AnimState,
        grade: ResolvedGrade,
        opacity: number,
        time: number,
    ): void {
        const matrix = layerMatrixFromState(layer, crop, anim, this.width, this.height)
        this.bindGradeProgram(tex, matrix, this.width, this.height, crop, grade, opacity, time, grade.hasChroma)
        this.gl.drawArrays(this.gl.TRIANGLE_STRIP, 0, 4)
    }

    private bindGradeProgram(
        tex: WebGLTexture,
        matrix: Mat3,
        pw: number,
        ph: number,
        crop: CropRect,
        grade: ResolvedGrade,
        opacity: number,
        time: number,
        allowChroma: boolean,
    ): void {
        const gl = this.gl
        const u = this.progGrade.uniforms
        const c = grade.colour
        gl.useProgram(this.progGrade.program)
        gl.bindVertexArray(this.layerVao)
        gl.activeTexture(gl.TEXTURE0)
        gl.bindTexture(gl.TEXTURE_2D, tex)
        gl.uniform1i(u.uTex, 0)
        gl.uniformMatrix3fv(u.uMatrix, false, matrix)
        gl.uniform2f(u.uResolution, pw, ph)
        gl.uniform4f(u.uCrop, crop.left, crop.top, crop.width, crop.height)
        gl.uniform1f(u.uOpacity, opacity)

        gl.uniform1i(u.uHasChroma, allowChroma && grade.hasChroma ? 1 : 0)
        gl.uniform3f(u.uChromaColour, grade.chromaColour[0], grade.chromaColour[1], grade.chromaColour[2])
        gl.uniform1f(u.uChromaTolerance, grade.chromaTolerance)
        gl.uniform1f(u.uChromaSoftness, grade.chromaSoftness)

        gl.uniform1i(u.uHasColour, grade.hasColour ? 1 : 0)
        gl.uniform1f(u.uBrightness, c.brightness)
        gl.uniform1f(u.uContrast, c.contrast)
        gl.uniform1f(u.uSaturation, c.saturation)
        gl.uniform1f(u.uTemperature, c.temperature)
        gl.uniform1f(u.uTint, c.tint)
        gl.uniform1f(u.uHighlights, c.highlights)
        gl.uniform1f(u.uShadows, c.shadows)
        gl.uniform1f(u.uVignette, c.vignette)
        gl.uniform1f(u.uGrain, c.grain)
        gl.uniform3f(u.uLift, grade.lift[0], grade.lift[1], grade.lift[2])
        gl.uniform3f(u.uGamma, grade.gamma[0], grade.gamma[1], grade.gamma[2])
        gl.uniform3f(u.uGain, grade.gain[0], grade.gain[1], grade.gain[2])
        gl.uniform1f(u.uMono, grade.mono)
        gl.uniform1f(u.uTime, time)
    }
}

function invertPlace(m: Mat3): Mat3 | null {
    const [a, b, , c, d, , e, f] = m
    const det = a * d - b * c
    if (Math.abs(det) < 1e-9) return null
    return [d / det, -b / det, 0, -c / det, a / det, 0, (c * f - d * e) / det, (b * e - a * f) / det, 1]
}

function layerMatrixFromState(layer: Layer, crop: CropRect, anim: AnimState, pw: number, ph: number): Mat3 {
    const t = layer.transform
    return buildMatrix(
        pw,
        ph,
        layer.width * crop.width,
        layer.height * crop.height,
        layer.clip.fit,
        t.x + anim.x,
        t.y + anim.y,
        t.scale * anim.scale,
        t.rotation + anim.rotation,
        Boolean(t.flipX),
        Boolean(t.flipY),
    )
}
