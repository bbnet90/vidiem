import test from "node:test"
import assert from "node:assert/strict"
import { DUCK_AFTER, DUCK_BEFORE, Loudness, duckGains, evenGain } from "../dist/loudness.js"

function makeSine(length, freq, amp, rate) {
    const buf = new Float32Array(length)
    const step = (2 * Math.PI * freq) / rate
    for (let i = 0; i < length; i++) {
        buf[i] = amp * Math.sin(step * i)
    }
    return buf
}

function concat(a, b) {
    const out = new Float32Array(a.length + b.length)
    out.set(a, 0)
    out.set(b, a.length)
    return out
}

function slicePadded(src, start, end) {
    const out = new Float32Array(end - start)
    const copyStart = Math.max(0, start)
    const copyEnd = Math.min(src.length, end)
    if (copyEnd > copyStart) {
        out.set(src.subarray(copyStart, copyEnd), copyStart - start)
    }
    return out
}

function callDuck(trackL, trackR, first, length, low, rate) {
    const start = first - Math.round(DUCK_BEFORE * rate)
    const end = first + length + Math.round(DUCK_AFTER * rate)
    return duckGains(slicePadded(trackL, start, end), slicePadded(trackR, start, end), first, length, low, rate)
}

test("997 Hz full-scale sine on one channel is -3.01 LUFS at 48000 Hz", () => {
    const rate = 48000
    const len = rate * 2
    const sine = makeSine(len, 997, 1, rate)
    const zero = new Float32Array(len)

    const meter = new Loudness(rate)
    meter.add(sine, zero)

    // Mean square of a unit sine is 0.5, and K-weighting at 997 Hz cancels the -0.691 offset: 10*log10(0.5) = -3.0103.
    assert.ok(Math.abs(meter.value - -3.01) <= 0.1, `got ${meter.value}`)
    // Discrete samples of a 997 Hz sine over 2 s hit essentially 1.0 peak.
    assert.ok(Math.abs(meter.peak - 1) < 1e-4, `got ${meter.peak}`)
})

test("997 Hz full-scale sine on one channel is -3.01 LUFS at 44100 Hz", () => {
    const rate = 44100
    const len = rate * 2
    const sine = makeSine(len, 997, 1, rate)
    const zero = new Float32Array(len)

    const meter = new Loudness(rate)
    meter.add(zero, sine)

    // Same 0.5 mean square with K-weighting recomputed for 44100 Hz gives 10*log10(0.5) = -3.0103.
    assert.ok(Math.abs(meter.value - -3.01) <= 0.1, `got ${meter.value}`)
})

test("997 Hz full-scale sine on both channels is 0 LUFS", () => {
    const rate = 48000
    const len = rate * 2
    const sine = makeSine(len, 997, 1, rate)

    const meter = new Loudness(rate)
    meter.add(sine, sine)

    // Sum of channel mean squares is 0.5 + 0.5 = 1.0, so 10*log10(1.0) = 0.0 LUFS.
    assert.ok(Math.abs(meter.value - 0) <= 0.1, `got ${meter.value}`)
})

test("Loudness gives the same value regardless of block size", () => {
    const rate = 48000
    const len = rate * 2
    const left = makeSine(len, 997, 0.7, rate)
    const right = makeSine(len, 440, 0.4, rate)

    const whole = new Loudness(rate)
    whole.add(left, right)

    const sizes = [1, 137, 1000, 4800, 19199]
    for (const size of sizes) {
        const chunked = new Loudness(rate)
        for (let i = 0; i < len; i += size) {
            const end = Math.min(len, i + size)
            chunked.add(left.subarray(i, end), right.subarray(i, end))
        }
        // Subblock boundaries depend only on sample count, so energy sums match identically.
        assert.equal(chunked.value, whole.value, `block size ${size}`)
        assert.equal(chunked.peak, whole.peak, `peak block size ${size}`)
    }
})

test("silence and audio below the absolute gate return -Infinity", () => {
    const rate = 48000
    assert.equal(new Loudness(rate).value, -Infinity)

    const shortMeter = new Loudness(rate)
    shortMeter.add(new Float32Array(rate * 0.2), new Float32Array(rate * 0.2))
    assert.equal(shortMeter.value, -Infinity)

    const silentMeter = new Loudness(rate)
    silentMeter.add(new Float32Array(rate * 2), new Float32Array(rate * 2))
    assert.equal(silentMeter.value, -Infinity)
    assert.equal(silentMeter.peak, 0)

    // Amplitude 1e-4 is -80 dBFS peak (~-83 LUFS single channel), below the -70 LUFS absolute gate.
    const quiet = makeSine(rate * 2, 997, 1e-4, rate)
    const quietMeter = new Loudness(rate)
    quietMeter.add(quiet, new Float32Array(quiet.length))
    assert.equal(quietMeter.value, -Infinity)
})

test("relative gate drops quiet passages that pass the absolute gate", () => {
    const rate = 48000
    const loud = makeSine(rate * 2, 997, 1, rate)
    // Amplitude 0.05 is 26.02 dB below 1.0, giving -29.03 LUFS single channel: above -70 but well below -3.01 - 10.
    const quiet = makeSine(rate * 10, 997, 0.05, rate)
    const silence = new Float32Array(rate * 10)

    const quietOnly = new Loudness(rate)
    quietOnly.add(quiet, new Float32Array(quiet.length))
    assert.ok(Math.abs(quietOnly.value - -29.03) <= 0.1, `got ${quietOnly.value}`)

    const withQuiet = new Loudness(rate)
    withQuiet.add(concat(loud, quiet), new Float32Array(loud.length + quiet.length))

    const withSilence = new Loudness(rate)
    withSilence.add(concat(loud, silence), new Float32Array(loud.length + silence.length))

    // Only the same 2 s loud + 3 transition blocks pass the -10 LU relative gate in both cases.
    // The quiet tail contributes only inside those 3 transition blocks (~0.001 dB).
    assert.ok(Math.abs(withQuiet.value - withSilence.value) < 0.01, `withQuiet=${withQuiet.value} withSilence=${withSilence.value}`)
})

test("evenGain applies target, peak ceiling, clamp bounds, and silence fallback", () => {
    assert.equal(evenGain(-Infinity, 0), 1)
    assert.equal(evenGain(-Infinity, 0.5, -14), 1)

    // Default target is -16 LUFS.
    assert.equal(evenGain(-16, 0.5), 1)
    // +6 dB is 10^(6/20); peak 0.2 * 1.995 = 0.399 stays under 0.98.
    const expected6dB = Math.pow(10, 6 / 20)
    assert.ok(Math.abs(evenGain(-22, 0.2) - expected6dB) < 1e-12)

    // Peak 0.9 limits gain to 0.98 / 0.9 instead of 10^(6/20).
    assert.ok(Math.abs(evenGain(-22, 0.9, -16) - 0.98 / 0.9) < 1e-12)

    // Desired +24 dB (15.85x) with tiny peak is capped at 4.
    assert.equal(evenGain(-40, 0.05, -16), 4)

    // Desired -26 dB (0.0501x) is floored at 0.1.
    assert.equal(evenGain(10, 0.5, -16), 0.1)
})

test("duckGains ducks during speech, stays 1 far away, and transitions smoothly", () => {
    const rate = 48000
    const total = rate * 6
    const trackL = new Float32Array(total)
    const trackR = new Float32Array(total)
    // 1 s of 440 Hz tone at 0.3 peak (-13.5 dBFS RMS, well above -40 dBFS) from 2.0 s to 3.0 s.
    const speech = makeSine(rate, 440, 0.3, rate)
    trackL.set(speech, rate * 2)
    trackR.set(speech, rate * 2)

    const low = 0.25
    const gains = callDuck(trackL, trackR, 0, total, low, rate)
    assert.equal(gains.length, total)

    // Far before (0.5 s) and far after (4.5 s) are well outside hold (0.16 / 0.36 s) + smooth (0.11 s).
    assert.equal(gains[Math.round(rate * 0.5)], 1)
    assert.equal(gains[Math.round(rate * 4.5)], 1)
    // At 1.5 s and 3.6 s the gain is still completely open.
    assert.equal(gains[Math.round(rate * 1.5)], 1)
    assert.equal(gains[Math.round(rate * 3.6)], 1)

    // Fully ducked during speech (2.5 s) and inside the pre-duck (1.97 s) and release hold (3.20 s) windows.
    assert.equal(gains[Math.round(rate * 1.97)], low)
    assert.equal(gains[Math.round(rate * 2.5)], low)
    assert.equal(gains[Math.round(rate * 3.2)], low)

    // Every sample stays within [low, 1] and step size stays far below 0.02 (0.75 / (11 * 960) ~= 7.1e-5).
    for (let i = 0; i < gains.length; i++) {
        const g = gains[i]
        assert.ok(g >= low && g <= 1, `out of range at ${i}: ${g}`)
        if (i > 0) {
            const jump = Math.abs(g - gains[i - 1])
            assert.ok(jump <= 0.02, `jump too big at ${i}: ${jump}`)
        }
    }
})

test("duckGains long block matches unaligned smaller blocks to 1e-6", () => {
    for (const rate of [48000, 44100, 22050]) {
        const total = rate * 5
        const trackL = new Float32Array(total)
        const trackR = new Float32Array(total)
        const tone = makeSine(Math.round(rate * 0.8), 330, 0.2, rate)
        trackL.set(tone, Math.round(rate * 1.3))
        trackR.set(tone, Math.round(rate * 1.3))
        const burst = makeSine(Math.round(rate * 0.25), 880, 0.15, rate)
        trackL.set(burst, Math.round(rate * 3.1))

        const first = 333
        const length = total - 700
        const low = 0.2
        const full = callDuck(trackL, trackR, first, length, low, rate)

        const chunkSizes = [1, 777, 12345, Math.round(rate * 0.02), 50000]
        let pos = 0
        let ci = 0
        while (pos < length) {
            const len = Math.min(length - pos, chunkSizes[ci % chunkSizes.length])
            ci++
            const part = callDuck(trackL, trackR, first + pos, len, low, rate)
            for (let i = 0; i < len; i++) {
                // Frame boundaries are anchored at absolute sample 0, so chunks agree to float32 precision.
                assert.ok(
                    Math.abs(part[i] - full[pos + i]) <= 1e-6,
                    `rate=${rate} sample=${first + pos + i}: ${part[i]} vs ${full[pos + i]}`,
                )
            }
            pos += len
        }
    }
})
