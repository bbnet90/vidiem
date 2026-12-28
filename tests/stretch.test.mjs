import test from "node:test"
import assert from "node:assert/strict"
import { ANCHOR, sourceNeeded, stretchBlock } from "../dist/stretch.js"

const RATE = 48000

function makeRichStereo(seconds) {
    const n = Math.round(seconds * RATE)
    const left = new Float32Array(n)
    const right = new Float32Array(n)
    for (let i = 0; i < n; i++) {
        const t = i / RATE
        const env = 0.5 + 0.4 * Math.sin(2 * Math.PI * 1.7 * t)
        left[i] = env * (0.45 * Math.sin(2 * Math.PI * 220 * t) + 0.25 * Math.sin(2 * Math.PI * 554.37 * t + 0.4))
        right[i] = env * (0.4 * Math.sin(2 * Math.PI * 220 * t + 0.3) + 0.3 * Math.sin(2 * Math.PI * 440 * t + 1.1))
    }
    return [left, right]
}

function makeSineStereo(freq, amp, seconds, rightScale = 1) {
    const n = Math.round(seconds * RATE)
    const left = new Float32Array(n)
    const right = new Float32Array(n)
    const w = (2 * Math.PI * freq) / RATE
    for (let i = 0; i < n; i++) {
        const v = amp * Math.sin(w * i)
        left[i] = v
        right[i] = v * rightScale
    }
    return [left, right]
}

function sliceFor(left, right, first, length, speed) {
    const { from, to } = sourceNeeded(first, length, speed, RATE)
    const start = Math.floor(from * RATE)
    const end = Math.ceil(to * RATE)
    const len = Math.max(0, end - start)
    const sl = new Float32Array(len)
    const sr = new Float32Array(len)
    const cStart = Math.max(0, start)
    const lEnd = Math.min(left.length, end)
    for (let i = cStart; i < lEnd; i++) {
        sl[i - start] = left[i]
    }
    const rEnd = Math.min(right.length, end)
    for (let i = cStart; i < rEnd; i++) {
        sr[i - start] = right[i]
    }
    return { sl, sr, offset: start / RATE }
}

function maxDiff(a, b) {
    assert.equal(a.length, b.length)
    let m = 0
    for (let i = 0; i < a.length; i++) {
        const d = Math.abs(a[i] - b[i])
        if (d > m) {
            m = d
        }
    }
    return m
}

function countUpwardZeroCrossings(buf, start, end) {
    let count = 0
    for (let i = start + 1; i < end; i++) {
        if (buf[i - 1] <= 0 && buf[i] > 0) {
            count++
        }
    }
    return count
}

function rms(buf, start, end) {
    let sum = 0
    for (let i = start; i < end; i++) {
        const v = buf[i]
        sum += v * v
    }
    return Math.sqrt(sum / (end - start))
}

test("pieces equal the whole across grain and anchor boundaries", () => {
    const outSeconds = ANCHOR + 0.5
    const total = Math.round(outSeconds * RATE)
    const [srcL, srcR] = makeRichStereo(outSeconds * 2 + 0.5)

    for (const speed of [0.5, 1.5, 2.0]) {
        const [wholeL, wholeR] = stretchBlock(srcL, srcR, 0, 0, total, speed, RATE)
        const pieceSizes = [137, 1000, 960, 46903, 50000, 777, 12345]
        const joinedL = new Float32Array(total)
        const joinedR = new Float32Array(total)
        let pos = 0
        let idx = 0
        while (pos < total) {
            const len = idx < pieceSizes.length ? Math.min(pieceSizes[idx], total - pos) : total - pos
            idx++
            const { sl, sr, offset } = sliceFor(srcL, srcR, pos, len, speed)
            const [pl, pr] = stretchBlock(sl, sr, offset, pos, len, speed, RATE)
            joinedL.set(pl, pos)
            joinedR.set(pr, pos)
            pos += len
        }
        // Every piece restarts from the same anchor with the same search range,
        // so grain offsets and overlap-add order match the single render (diff = 0 < 1e-6)
        assert.ok(maxDiff(wholeL, joinedL) < 1e-6, `left mismatch at speed ${speed}`)
        assert.ok(maxDiff(wholeR, joinedR) < 1e-6, `right mismatch at speed ${speed}`)
    }
})

test("speed 1 is an exact identity", () => {
    const [srcL, srcR] = makeRichStereo(1.0)
    const [outL, outR] = stretchBlock(srcL, srcR, 0, 0, srcL.length, 1, RATE)
    // Speed 1 copies source samples directly without windowing or rounding
    assert.ok(maxDiff(srcL, outL) < 1e-6)
    assert.ok(maxDiff(srcR, outR) < 1e-6)

    const start = 12345
    const len = 20000
    const offset = start / RATE
    const [subL, subR] = stretchBlock(srcL.subarray(start), srcR.subarray(start), offset, start, len, 1, RATE)
    assert.ok(maxDiff(srcL.subarray(start, start + len), subL) < 1e-6)
    assert.ok(maxDiff(srcR.subarray(start, start + len), subR) < 1e-6)
})

test("440 Hz sine keeps its pitch and RMS at speeds 0.5, 1.5 and 2", () => {
    const amp = 0.8
    const expectedRms = amp / Math.SQRT2
    const [srcL, srcR] = makeSineStereo(440, amp, 2.5)
    // Skip the first 0.05 s so grain 0 ramp-in from 0 is excluded; measure 0.9 s (396 cycles)
    const measStart = Math.round(0.05 * RATE)
    const measEnd = Math.round(0.95 * RATE)
    const measSeconds = (measEnd - measStart) / RATE

    for (const speed of [0.5, 1.5, 2.0]) {
        const [outL, outR] = stretchBlock(srcL, srcR, 0, 0, RATE, speed, RATE)
        const crossingsL = countUpwardZeroCrossings(outL, measStart, measEnd)
        const crossingsR = countUpwardZeroCrossings(outR, measStart, measEnd)
        const freqL = crossingsL / measSeconds
        const freqR = crossingsR / measSeconds
        // Integer count over 0.9 s has up to 1 boundary cycle (1.11 Hz),
        // plus <=0.5 sample phase rounding per grain (45 grains / 109 samples per cycle = 0.23 Hz)
        assert.ok(Math.abs(freqL - 440) <= 2, `left freq ${freqL} at speed ${speed}`)
        assert.ok(Math.abs(freqR - 440) <= 2, `right freq ${freqR} at speed ${speed}`)

        const rmsL = rms(outL, measStart, measEnd)
        const rmsR = rms(outR, measStart, measEnd)
        // Periodic Hann sums to 1 and <=0.5 sample phase error gives cos(0.0144) = 0.9999 amplitude,
        // so RMS stays well inside the required 5% bound
        assert.ok(Math.abs(rmsL - expectedRms) / expectedRms < 0.05, `left RMS ${rmsL} at speed ${speed}`)
        assert.ok(Math.abs(rmsR - expectedRms) / expectedRms < 0.05, `right RMS ${rmsR} at speed ${speed}`)
    }
})

test("stereo sides stay in step", () => {
    const ratio = 0.5
    const [srcL, srcR] = makeSineStereo(440, 0.8, 2.5, ratio)
    for (const speed of [0.5, 1.5, 2.0]) {
        const [outL, outR] = stretchBlock(srcL, srcR, 0, 0, RATE, speed, RATE)
        let worst = 0
        for (let i = 0; i < outL.length; i++) {
            const d = Math.abs(outR[i] - ratio * outL[i])
            if (d > worst) {
                worst = d
            }
        }
        // Both channels share the same grain offsets and Hann weights,
        // so R = 0.5 * L holds up to Float32 rounding (~1e-7 < 1e-6)
        assert.ok(worst < 1e-6, `stereo drift ${worst} at speed ${speed}`)
    }
})

test("samples outside the source arrays are silence", () => {
    const offset = 0.5
    const srcLen = Math.round(0.5 * RATE)
    const [srcL, srcR] = makeSineStereo(440, 0.8, 0.5)
    const outLen = Math.round(1.5 * RATE)

    const [idL, idR] = stretchBlock(srcL, srcR, offset, 0, outLen, 1, RATE)
    for (let i = 0; i < Math.round(0.5 * RATE); i++) {
        assert.equal(idL[i], 0)
        assert.equal(idR[i], 0)
    }
    for (let i = Math.round(1.0 * RATE); i < outLen; i++) {
        assert.equal(idL[i], 0)
        assert.equal(idR[i], 0)
    }

    // At speed 1.5 (hop 960, grain 1920, search 576), source starts at 24000 and ends at 48000.
    // Grain 14 max end: 14*1440 + 576 + 1920 = 22656 < 24000 (grain 15 starts at output 14400).
    // Grain 34 min start: 34*1440 - 576 = 48384 >= 48000 (grain 33 ends at output 33600).
    const [stL, stR] = stretchBlock(srcL, srcR, offset, 0, outLen, 1.5, RATE)
    for (let i = 0; i < 14400; i++) {
        assert.equal(stL[i], 0)
        assert.equal(stR[i], 0)
    }
    for (let i = 33600; i < outLen; i++) {
        assert.equal(stL[i], 0)
        assert.equal(stR[i], 0)
    }
    let peak = 0
    for (let i = 18000; i < 30000; i++) {
        peak = Math.max(peak, Math.abs(stL[i]), Math.abs(stR[i]))
    }
    assert.ok(peak > 0.5, `expected audible output inside source span, got peak ${peak}`)

    const [preL, preR] = stretchBlock(srcL, srcR, 0, -200, 400, 1.5, RATE)
    for (let i = 0; i < 200; i++) {
        assert.equal(preL[i], 0)
        assert.equal(preR[i], 0)
    }
})

test("1 s of output at speed 1.5 takes under 60 ms after warm-up", () => {
    const [srcL, srcR] = makeRichStereo(2.0)
    for (let i = 0; i < 3; i++) {
        stretchBlock(srcL, srcR, 0, 0, RATE, 1.5, RATE)
    }
    const t0 = performance.now()
    const [outL] = stretchBlock(srcL, srcR, 0, 0, RATE, 1.5, RATE)
    const elapsed = performance.now() - t0
    assert.equal(outL.length, RATE)
    // Required performance budget is 60 ms for 1 s of output at speed 1.5
    assert.ok(elapsed < 60, `took ${elapsed.toFixed(2)} ms (limit 60 ms)`)
})
