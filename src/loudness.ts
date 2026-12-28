// ITU-R BS.1770-4 constants: -0.691 compensates for the K-weighting gain at 997 Hz.
const ABS_GATE_Z = Math.pow(10, (-70 + 0.691) / 10)
const REL_GATE_FACTOR = 0.1 // -10 dB in linear energy

const FRAME_SEC = 0.02
const SPEECH_THRESHOLD_SQ = Math.pow(10, -40 / 10)
const HOLD_BEFORE_FRAMES = 18 // 0.36 s at 20 ms/frame, covers 0.35 s
const HOLD_AFTER_FRAMES = 8 // 0.16 s at 20 ms/frame, covers 0.15 s
const SMOOTH_HALF = 5 // 11-frame (0.22 s) centered moving average
const SMOOTH_LEN = SMOOTH_HALF * 2 + 1

export const DUCK_BEFORE = 0.6
export const DUCK_AFTER = 0.4

interface Biquad {
    b0: number
    b1: number
    b2: number
    a1: number
    a2: number
}

// Bilinear transform of the ITU-R BS.1770-4 analog K-weighting stages for any rate.
function makePreFilter(rate: number): Biquad {
    const f0 = 1681.974450955533
    const gDb = 3.999843853973347
    const q = 0.7071752369554196
    const k = Math.tan((Math.PI * f0) / rate)
    const vh = Math.pow(10, gDb / 20)
    const vb = Math.pow(vh, 0.4996667741545416)
    const a0 = 1 + k / q + k * k
    return {
        b0: (vh + (vb * k) / q + k * k) / a0,
        b1: (2 * (k * k - vh)) / a0,
        b2: (vh - (vb * k) / q + k * k) / a0,
        a1: (2 * (k * k - 1)) / a0,
        a2: (1 - k / q + k * k) / a0,
    }
}

function makeRlbFilter(rate: number): Biquad {
    const f0 = 38.13547087602444
    const q = 0.5003270373238773
    const k = Math.tan((Math.PI * f0) / rate)
    const a0 = 1 + k / q + k * k
    return {
        // BS.1770-4 keeps the RLB numerator unnormalized (matches the -0.691 offset).
        b0: 1,
        b1: -2,
        b2: 1,
        a1: (2 * (k * k - 1)) / a0,
        a2: (1 - k / q + k * k) / a0,
    }
}

export class Loudness {
    private readonly pre: Biquad
    private readonly rlb: Biquad
    private readonly stepSize: number
    private readonly blockSize: number

    // Direct Form II Transposed filter states (double precision for stability at low f0/rate).
    private p1L = 0
    private p2L = 0
    private r1L = 0
    private r2L = 0
    private p1R = 0
    private p2R = 0
    private r1R = 0
    private r2R = 0

    // Last four 100 ms subblock energy sums form each 400 ms block without cancellation drift.
    private sum0 = 0
    private sum1 = 0
    private sum2 = 0
    private sum3 = 0
    private subSum = 0
    private subCount = 0
    private subBlocks = 0

    private blocks = new Float64Array(1024)
    private blockCount = 0
    private maxPeak = 0

    constructor(rate: number) {
        if (!Number.isFinite(rate) || rate <= 0) {
            throw new RangeError("rate must be a positive finite number")
        }
        this.pre = makePreFilter(rate)
        this.rlb = makeRlbFilter(rate)
        this.stepSize = Math.max(1, Math.round(rate * 0.1))
        this.blockSize = this.stepSize * 4
    }

    add(left: Float32Array, right: Float32Array): void {
        const n = left.length < right.length ? left.length : right.length
        if (n === 0) return

        const { b0: pb0, b1: pb1, b2: pb2, a1: pa1, a2: pa2 } = this.pre
        const { b0: rb0, b1: rb1, b2: rb2, a1: ra1, a2: ra2 } = this.rlb
        const stepSize = this.stepSize
        const blockSize = this.blockSize

        let p1L = this.p1L
        let p2L = this.p2L
        let r1L = this.r1L
        let r2L = this.r2L
        let p1R = this.p1R
        let p2R = this.p2R
        let r1R = this.r1R
        let r2R = this.r2R

        let sum0 = this.sum0
        let sum1 = this.sum1
        let sum2 = this.sum2
        let sum3 = this.sum3
        let subSum = this.subSum
        let subCount = this.subCount
        let subBlocks = this.subBlocks
        let blocks = this.blocks
        let blockCount = this.blockCount
        let maxPeak = this.maxPeak

        for (let i = 0; i < n; i++) {
            const l = left[i]!
            const r = right[i]!
            const al = l < 0 ? -l : l
            const ar = r < 0 ? -r : r
            if (al > maxPeak) maxPeak = al
            if (ar > maxPeak) maxPeak = ar

            const pl = pb0 * l + p1L
            p1L = pb1 * l - pa1 * pl + p2L
            p2L = pb2 * l - pa2 * pl
            const yl = rb0 * pl + r1L
            r1L = rb1 * pl - ra1 * yl + r2L
            r2L = rb2 * pl - ra2 * yl

            const pr = pb0 * r + p1R
            p1R = pb1 * r - pa1 * pr + p2R
            p2R = pb2 * r - pa2 * pr
            const yr = rb0 * pr + r1R
            r1R = rb1 * pr - ra1 * yr + r2R
            r2R = rb2 * pr - ra2 * yr

            subSum += yl * yl + yr * yr
            subCount++

            if (subCount === stepSize) {
                sum0 = sum1
                sum1 = sum2
                sum2 = sum3
                sum3 = subSum
                subSum = 0
                subCount = 0
                subBlocks++

                if (subBlocks >= 4) {
                    if (blockCount === blocks.length) {
                        const grown = new Float64Array(blocks.length * 2)
                        grown.set(blocks)
                        blocks = grown
                    }
                    blocks[blockCount++] = (sum0 + sum1 + sum2 + sum3) / blockSize
                }
            }
        }

        this.p1L = p1L
        this.p2L = p2L
        this.r1L = r1L
        this.r2L = r2L
        this.p1R = p1R
        this.p2R = p2R
        this.r1R = r1R
        this.r2R = r2R

        this.sum0 = sum0
        this.sum1 = sum1
        this.sum2 = sum2
        this.sum3 = sum3
        this.subSum = subSum
        this.subCount = subCount
        this.subBlocks = subBlocks
        this.blocks = blocks
        this.blockCount = blockCount
        this.maxPeak = maxPeak
    }

    /** LUFS, or -Infinity for silence. */
    get value(): number {
        const count = this.blockCount
        if (count === 0) return -Infinity
        const blocks = this.blocks

        let absSum = 0
        let absCount = 0
        for (let i = 0; i < count; i++) {
            const z = blocks[i]!
            if (z > ABS_GATE_Z) {
                absSum += z
                absCount++
            }
        }
        if (absCount === 0) return -Infinity

        const relGateZ = (absSum / absCount) * REL_GATE_FACTOR
        const gateZ = relGateZ > ABS_GATE_Z ? relGateZ : ABS_GATE_Z
        let relSum = 0
        let relCount = 0
        for (let i = 0; i < count; i++) {
            const z = blocks[i]!
            if (z > gateZ) {
                relSum += z
                relCount++
            }
        }
        if (relCount === 0) return -Infinity
        return -0.691 + 10 * Math.log10(relSum / relCount)
    }

    /** highest absolute sample */
    get peak(): number {
        return this.maxPeak
    }
}

/** The factor that brings `lufs` to `target`, but never lets the peak pass 0.98 and stays between 0.1 and 4. 1 for silence. */
export function evenGain(lufs: number, peak: number, target = -16): number {
    if (!Number.isFinite(lufs)) return 1
    let gain = Math.pow(10, (target - lufs) / 20)
    if (gain > 4) gain = 4
    if (peak > 0 && gain * peak > 0.98) gain = 0.98 / peak
    if (gain < 0.1) gain = 0.1
    return gain
}

/** speechL/R start DUCK_BEFORE seconds before the output sample `first` (an absolute sample number on the timeline) and end DUCK_AFTER after the block. Returns `length` gains between `low` and 1. */
export function duckGains(
    speechL: Float32Array,
    speechR: Float32Array,
    first: number,
    length: number,
    low: number,
    rate: number,
): Float32Array<ArrayBuffer> {
    if (length <= 0) return new Float32Array(0)

    const frameSize = Math.max(1, Math.round(rate * FRAME_SEC))
    const halfFrame = frameSize * 0.5
    const invFrame = 1 / frameSize

    // Each frame k is centered at sample (k + 0.5) * frameSize on the global timeline.
    const smoothStart = Math.floor((first - halfFrame) / frameSize)
    const smoothEnd = Math.floor((first + length - 1 - halfFrame) / frameSize) + 1
    const smoothCount = smoothEnd - smoothStart + 1

    const heldStart = smoothStart - SMOOTH_HALF
    const heldCount = smoothCount + SMOOTH_LEN - 1

    const holdLen = HOLD_BEFORE_FRAMES + HOLD_AFTER_FRAMES + 1
    const speechStart = heldStart - HOLD_BEFORE_FRAMES
    const speechCount = heldCount + holdLen - 1

    const speech = new Uint8Array(speechCount)
    const thresholdSq = SPEECH_THRESHOLD_SQ * 2 * frameSize
    const bufLen = speechL.length < speechR.length ? speechL.length : speechR.length
    const speechOrigin = first - Math.round(DUCK_BEFORE * rate)

    for (let i = 0; i < speechCount; i++) {
        const start = (speechStart + i) * frameSize - speechOrigin
        const end = start + frameSize
        let sumSq = 0
        if (start >= 0 && end <= bufLen) {
            for (let j = start; j < end; j++) {
                const l = speechL[j]!
                const r = speechR[j]!
                sumSq += l * l + r * r
            }
        } else {
            const s0 = start > 0 ? start : 0
            const s1 = end < bufLen ? end : bufLen
            for (let j = s0; j < s1; j++) {
                const l = speechL[j]!
                const r = speechR[j]!
                sumSq += l * l + r * r
            }
        }
        speech[i] = sumSq > thresholdSq ? 1 : 0
    }

    const held = new Uint8Array(heldCount)
    let active = 0
    for (let i = 0; i < holdLen - 1; i++) {
        active += speech[i]!
    }
    for (let h = 0; h < heldCount; h++) {
        active += speech[h + holdLen - 1]!
        held[h] = active > 0 ? 1 : 0
        active -= speech[h]!
    }

    // Count integer held frames inside the moving average to avoid floating-point drift.
    const smooth = new Float64Array(smoothCount)
    const diff = 1 - low
    let ducked = 0
    for (let i = 0; i < SMOOTH_LEN - 1; i++) {
        ducked += held[i]!
    }
    for (let j = 0; j < smoothCount; j++) {
        ducked += held[j + SMOOTH_LEN - 1]!
        if (ducked === 0) {
            smooth[j] = 1
        } else if (ducked === SMOOTH_LEN) {
            smooth[j] = low
        } else {
            smooth[j] = 1 - diff * (ducked / SMOOTH_LEN)
        }
        ducked -= held[j]!
    }

    const out = new Float32Array(length)
    let ki = 0
    let offset = first - (smoothStart * frameSize + halfFrame)
    for (let i = 0; i < length; i++) {
        const a = smooth[ki]!
        const b = smooth[ki + 1]!
        out[i] = a + (b - a) * (offset * invFrame)
        offset += 1
        if (offset >= frameSize) {
            offset -= frameSize
            ki++
        }
    }

    return out
}
