import test from "node:test"
import assert from "node:assert/strict"
import { performance } from "node:perf_hooks"
import { FFT, HOP, REACH, NoiseProfile, cleanBlock } from "../dist/denoise.js"

const SR = 48000

function makeRng(seed) {
    let state = seed >>> 0
    return () => {
        state = (Math.imul(state, 1664525) + 1013904223) >>> 0
        return (state + 0.5) / 4294967296
    }
}

function makeGaussianNoise(length, rms, seed) {
    const rng = makeRng(seed)
    const out = new Float32Array(length)
    for (let i = 0; i < length; i += 2) {
        const u1 = Math.max(rng(), 1e-12)
        const u2 = rng()
        const mag = rms * Math.sqrt(-2 * Math.log(u1))
        const theta = 2 * Math.PI * u2
        out[i] = mag * Math.cos(theta)
        if (i + 1 < length) {
            out[i + 1] = mag * Math.sin(theta)
        }
    }
    return out
}

function padBlock(src, first, length) {
    const out = new Float32Array(length + 2 * REACH)
    const start = first - REACH
    for (let i = 0; i < out.length; i++) {
        const s = start + i
        if (s >= 0 && s < src.length) {
            out[i] = src[s]
        }
    }
    return out
}

function rmsRange(buf, start, end) {
    let sum = 0
    for (let i = start; i < end; i++) {
        const s = buf[i]
        sum += s * s
    }
    return Math.sqrt(sum / (end - start))
}

function buildProfile(src, chunkSizes) {
    const profile = new NoiseProfile()
    let pos = 0
    let ci = 0
    while (pos < src.length) {
        const size = chunkSizes ? chunkSizes[ci % chunkSizes.length] : src.length
        ci++
        const end = Math.min(src.length, pos + size)
        profile.add(src.subarray(pos, end))
        pos = end
    }
    return profile.done()
}

test("NoiseProfile returns null for silence and fewer than 8 usable frames", () => {
    const silence = new Float32Array(SR * 2)
    assert.equal(buildProfile(silence), null)

    const sevenFrames = makeGaussianNoise(FFT + 6 * HOP + (HOP - 1), 0.05, 1)
    assert.equal(buildProfile(sevenFrames), null)

    const eightFrames = makeGaussianNoise(FFT + 7 * HOP, 0.05, 2)
    const prof = buildProfile(eightFrames)
    assert.ok(prof !== null)
    assert.equal(prof.length, FFT / 2 + 1)

    // Leading silence is ignored, so noise following silence still produces a valid profile.
    const mixed = new Float32Array(SR + eightFrames.length)
    mixed.set(eightFrames, SR)
    const mixedProf = buildProfile(mixed, [137, 500, 1023])
    assert.ok(mixedProf !== null)
    assert.equal(mixedProf.length, FFT / 2 + 1)
})

test("one long block equals smaller arbitrary blocks to 1e-5", () => {
    const len = 12345
    const noise = makeGaussianNoise(len, 0.03, 10)
    const src = new Float32Array(len)
    for (let i = 0; i < len; i++) {
        const t = i / SR
        src[i] = noise[i] + 0.15 * Math.sin(2 * Math.PI * 220 * t)
    }

    const prof = buildProfile(noise, [300, 1025, 777])
    assert.ok(prof !== null)

    const whole = cleanBlock(padBlock(src, 0, len), 0, len, prof, 1)

    // Vary block sizes across non-multiples of HOP and single-sample boundaries.
    const sizes = [1, 13, 333, 512, 777, 1024, 2500]
    let pos = 0
    let si = 0
    let maxDiff = 0
    while (pos < len) {
        const size = Math.min(len - pos, sizes[si % sizes.length])
        si++
        const part = cleanBlock(padBlock(src, pos, size), pos, size, prof, 1)
        for (let i = 0; i < size; i++) {
            const d = Math.abs(part[i] - whole[pos + i])
            if (d > maxDiff) {
                maxDiff = d
            }
        }
        pos += size
    }

    // Because every block aligns to the absolute HOP grid and computes the full
    // finite smoothing reach, stitched blocks agree within Float32 rounding (< 1e-5).
    assert.ok(maxDiff <= 1e-5, `expected block diff <= 1e-5, got ${maxDiff}`)

    // Negative first (outside the start of the file) must agree with the same grid.
    const negStart = -777
    const negLen = 2000
    const negOut = cleanBlock(padBlock(src, negStart, negLen), negStart, negLen, prof, 1)
    let negDiff = 0
    for (let i = 0; i < negLen; i++) {
        const abs = negStart + i
        if (abs >= 0) {
            const d = Math.abs(negOut[i] - whole[abs])
            if (d > negDiff) {
                negDiff = d
            }
        }
    }
    assert.ok(negDiff <= 1e-5, `expected negative-first diff <= 1e-5, got ${negDiff}`)
})

test("strength 0 returns the input to 1e-5", () => {
    const len = 8192
    const noise = makeGaussianNoise(len, 0.04, 20)
    const src = new Float32Array(len)
    for (let i = 0; i < len; i++) {
        src[i] = noise[i] + 0.2 * Math.sin((2 * Math.PI * 300 * i) / SR)
    }
    const prof = buildProfile(noise)
    assert.ok(prof !== null)

    const first = 137
    const length = 5000
    const out = cleanBlock(padBlock(src, first, length), first, length, prof, 0)
    let maxDiff = 0
    for (let i = 0; i < length; i++) {
        const d = Math.abs(out[i] - src[first + i])
        if (d > maxDiff) {
            maxDiff = d
        }
    }
    // Strength 0 applies unit gain (0 dB floor, 0 over-subtraction), so output equals input.
    assert.ok(maxDiff <= 1e-5, `expected strength-0 diff <= 1e-5, got ${maxDiff}`)
})

test("white noise alone drops by at least 15 dB at strength 1", () => {
    const len = SR * 4
    const noise = makeGaussianNoise(len, 0.05, 30)
    const prof = buildProfile(noise, [1000, 4096, 313])
    assert.ok(prof !== null)

    const cleaned = cleanBlock(padBlock(noise, 0, len), 0, len, prof, 1)
    const margin = FFT
    const inRms = rmsRange(noise, margin, len - margin)
    const outRms = rmsRange(cleaned, margin, len - margin)
    const dropDb = 20 * Math.log10(inRms / outRms)

    // With over-subtraction 2 and a -24 dB floor, a soft Wiener gate drops Rayleigh
    // white noise by ~17 dB raw and ~20 dB after time-frequency smoothing (well above 15 dB).
    assert.ok(dropDb >= 15, `expected white noise drop >= 15 dB, got ${dropDb.toFixed(2)} dB`)
})

test("speech-like tones keep energy while pause noise drops at least 12 dB", () => {
    const segLen = SR / 2
    const segments = 8
    const len = segLen * segments
    const noise = makeGaussianNoise(len, 0.02, 40)
    const tones = new Float32Array(len)
    const mixed = new Float32Array(len)

    // Build 8 harmonics of 150 Hz with 1/h rolloff, normalized to 0.15 RMS when active.
    const rawTone = new Float32Array(segLen)
    let rawSq = 0
    for (let i = 0; i < segLen; i++) {
        const t = i / SR
        let v = 0
        for (let h = 1; h <= 8; h++) {
            v += Math.sin(2 * Math.PI * 150 * h * t) / h
        }
        rawTone[i] = v
        rawSq += v * v
    }
    const toneScale = 0.15 / Math.sqrt(rawSq / segLen)

    for (let seg = 0; seg < segments; seg++) {
        const base = seg * segLen
        const isTone = seg % 2 === 1
        for (let i = 0; i < segLen; i++) {
            const tv = isTone ? rawTone[i] * toneScale : 0
            tones[base + i] = tv
            mixed[base + i] = tv + noise[base + i]
        }
    }

    // Learn profile from the full mixed signal so the 15th percentile must find the pauses.
    const prof = buildProfile(mixed)
    assert.ok(prof !== null)

    const cleaned = cleanBlock(padBlock(mixed, 0, len), 0, len, prof, 1)

    // Exclude REACH samples around segment edges so steady-state frames are measured.
    let pauseInSq = 0
    let pauseOutSq = 0
    let pauseCount = 0
    let toneRefSq = 0
    let toneOutSq = 0
    let toneCount = 0
    for (let seg = 0; seg < segments; seg++) {
        const start = seg * segLen + REACH
        const end = (seg + 1) * segLen - REACH
        if (seg % 2 === 0) {
            for (let i = start; i < end; i++) {
                pauseInSq += noise[i] * noise[i]
                pauseOutSq += cleaned[i] * cleaned[i]
                pauseCount++
            }
        } else {
            for (let i = start; i < end; i++) {
                toneRefSq += tones[i] * tones[i]
                toneOutSq += cleaned[i] * cleaned[i]
                toneCount++
            }
        }
    }

    const pauseDropDb = 10 * Math.log10((pauseInSq / pauseCount) / (pauseOutSq / pauseCount))
    const toneChangeDb = 10 * Math.log10((toneOutSq / toneCount) / (toneRefSq / toneCount))

    // Pause noise is steady white noise (~20 dB drop, well past 12 dB).
    assert.ok(pauseDropDb >= 12, `expected pause noise drop >= 12 dB, got ${pauseDropDb.toFixed(2)} dB`)
    // Harmonic bins sit >25 dB above the noise floor per bin, so gain stays close to 1
    // and total tone energy changes by less than 1.5 dB.
    assert.ok(Math.abs(toneChangeDb) < 1.5, `expected |tone change| < 1.5 dB, got ${toneChangeDb.toFixed(2)} dB`)
})

test("cleans 10 s of 48 kHz mono in under 600 ms", () => {
    const len = SR * 10
    const noise = makeGaussianNoise(len, 0.03, 50)
    const prof = buildProfile(noise.subarray(0, SR * 2))
    assert.ok(prof !== null)

    const padded = padBlock(noise, 0, len)
    const t0 = performance.now()
    const out = cleanBlock(padded, 0, len, prof, 1)
    const elapsed = performance.now() - t0

    assert.equal(out.length, len)
    // A 1024-point real FFT with zero inner-loop allocation takes well under 600 ms for 938 frames.
    assert.ok(elapsed < 600, `expected < 600 ms, took ${elapsed.toFixed(1)} ms`)
})
