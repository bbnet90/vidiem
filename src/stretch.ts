export const ANCHOR = 2 // seconds of output between fresh starts

let cachedHop = 0
let cachedWindow: Float32Array<ArrayBuffer> = new Float32Array(0)
let monoScratch: Float32Array<ArrayBuffer> = new Float32Array(0)

function clampSpeed(speed: number): number {
    if (speed < 0.1) {
        return 0.1
    }
    if (speed > 10) {
        return 10
    }
    return speed
}

function gridParams(rate: number): { hop: number; grain: number; search: number; anchorGrains: number } {
    const hop = Math.max(1, Math.round(rate * 0.02))
    const grain = hop * 2
    const search = Math.max(1, Math.round(rate * 0.012))
    const anchorGrains = Math.max(1, Math.round((ANCHOR * rate) / hop))
    return { hop, grain, search, anchorGrains }
}

function getWindow(hop: number): Float32Array<ArrayBuffer> {
    if (cachedHop === hop) {
        return cachedWindow
    }
    const grain = hop * 2
    const win = new Float32Array(grain)
    const scale = (2 * Math.PI) / grain
    // Periodic Hann satisfies win[k] + win[k + hop] === 1
    for (let k = 0; k < grain; k++) {
        win[k] = 0.5 * (1 - Math.cos(scale * k))
    }
    cachedHop = hop
    cachedWindow = win
    return win
}

function getMono(size: number): Float32Array<ArrayBuffer> {
    if (monoScratch.length < size) {
        monoScratch = new Float32Array(size)
    }
    return monoScratch
}

function findBestOffset(
    mono: Float32Array,
    tplBase: number,
    nomBase: number,
    corrLen: number,
    search: number,
    coarseStep: number,
    coarseStride: number
): number {
    let eTpl = 0
    for (let k = 0; k < corrLen; k += coarseStride) {
        const tv = mono[tplBase + k]!
        eTpl += tv * tv
    }
    if (eTpl <= 1e-24) {
        return 0
    }
    const minCoarseEnergy = eTpl * 1e-8
    const startLag = -Math.floor(search / coarseStep) * coarseStep
    const endLag = Math.floor(search / coarseStep) * coarseStep
    let bestCoarseLag = 0
    let bestCoarseScore = -Infinity

    // sign(dot) * dot^2 / eCand orders identically to dot / sqrt(eCand) without sqrt
    for (let lag = startLag; lag <= endLag; lag += coarseStep) {
        const candBase = nomBase + lag
        let dot = 0
        let eCand = 0
        for (let k = 0; k < corrLen; k += coarseStride) {
            const cv = mono[candBase + k]!
            dot += mono[tplBase + k]! * cv
            eCand += cv * cv
        }
        if (eCand <= minCoarseEnergy) {
            continue
        }
        const score = dot >= 0 ? (dot * dot) / eCand : -(dot * dot) / eCand
        if (score > bestCoarseScore) {
            bestCoarseScore = score
            bestCoarseLag = lag
        }
    }

    if (coarseStep === 1 || bestCoarseScore === -Infinity) {
        return bestCoarseLag
    }

    let eTplFine = 0
    for (let k = 0; k < corrLen; k++) {
        const tv = mono[tplBase + k]!
        eTplFine += tv * tv
    }
    if (eTplFine <= 1e-24) {
        return 0
    }
    const minFineEnergy = eTplFine * 1e-8
    const fineStart = Math.max(-search, bestCoarseLag - coarseStep)
    const fineEnd = Math.min(search, bestCoarseLag + coarseStep)
    let bestLag = bestCoarseLag
    let bestScore = -Infinity

    for (let lag = fineStart; lag <= fineEnd; lag++) {
        const candBase = nomBase + lag
        let dot = 0
        let eCand = 0
        for (let k = 0; k < corrLen; k++) {
            const cv = mono[candBase + k]!
            dot += mono[tplBase + k]! * cv
            eCand += cv * cv
        }
        if (eCand <= minFineEnergy) {
            continue
        }
        const score = dot >= 0 ? (dot * dot) / eCand : -(dot * dot) / eCand
        if (score > bestScore) {
            bestScore = score
            bestLag = lag
        }
    }

    return bestLag
}

/** The stretch of the source, in seconds after the clip's first source moment, that stretchBlock needs for the output samples first..first+length (counted from the start of the clip). from may be below 0. */
export function sourceNeeded(first: number, length: number, speed: number, rate: number): { from: number; to: number } {
    if (length <= 0 || first + length <= 0) {
        return { from: 0, to: 0 }
    }
    const s = clampSpeed(speed)
    const { hop, grain, search, anchorGrains } = gridParams(rate)
    const startSample = first > 0 ? first : 0
    const endSample = first + length - 1
    const firstGrain = Math.max(0, Math.floor(startSample / hop) - 1)
    const lastGrain = Math.floor(endSample / hop)
    const anchorGrain = Math.floor(firstGrain / anchorGrains) * anchorGrains
    const minSrc = Math.round(anchorGrain * hop * s) - search
    const maxSrc = Math.round(lastGrain * hop * s) + search + grain
    // 1-sample pad absorbs rounding when callers convert seconds back to indices
    return { from: (minSrc - 1) / rate, to: (maxSrc + 1) / rate }
}

/** left/right: source samples at `rate`; index 0 is the source moment `offset` seconds (relative to the clip's first source moment). Samples outside the arrays count as silence. Returns `length` output samples per side starting at output sample `first` of the clip. */
export function stretchBlock(
    left: Float32Array,
    right: Float32Array,
    offset: number,
    first: number,
    length: number,
    speed: number,
    rate: number
): [Float32Array<ArrayBuffer>, Float32Array<ArrayBuffer>] {
    if (length <= 0) {
        return [new Float32Array(0), new Float32Array(0)]
    }
    const outLeft = new Float32Array(length)
    const outRight = new Float32Array(length)
    if (first + length <= 0) {
        return [outLeft, outRight]
    }

    const s = clampSpeed(speed)
    const base = Math.round(offset * rate)
    const leftLen = left.length
    const rightLen = right.length

    if (s === 1) {
        const outStart = first < 0 ? -first : 0
        const clipStart = first + outStart
        const count = length - outStart
        const lStart = Math.max(0, base - clipStart)
        const lEnd = Math.min(count, base + leftLen - clipStart)
        for (let i = lStart; i < lEnd; i++) {
            outLeft[outStart + i] = left[clipStart + i - base]!
        }
        const rStart = Math.max(0, base - clipStart)
        const rEnd = Math.min(count, base + rightLen - clipStart)
        for (let i = rStart; i < rEnd; i++) {
            outRight[outStart + i] = right[clipStart + i - base]!
        }
        return [outLeft, outRight]
    }

    const { hop, grain, search, anchorGrains } = gridParams(rate)
    const win = getWindow(hop)
    const startSample = first > 0 ? first : 0
    const endSample = first + length - 1
    const firstGrain = Math.max(0, Math.floor(startSample / hop) - 1)
    const lastGrain = Math.floor(endSample / hop)
    const anchorGrain = Math.floor(firstGrain / anchorGrains) * anchorGrains

    const minSrc = Math.round(anchorGrain * hop * s) - search
    const maxSrc = Math.round(lastGrain * hop * s) + search + grain
    const monoLen = maxSrc - minSrc
    const mono = getMono(monoLen)

    // Pre-sum mono into a zero-padded buffer so correlation loops need no bounds checks
    const shift = minSrc - base
    const lStart = Math.max(0, -shift)
    const lEnd = Math.min(monoLen, leftLen - shift)
    const rStart = Math.max(0, -shift)
    const rEnd = Math.min(monoLen, rightLen - shift)
    if (leftLen === rightLen) {
        if (lStart < lEnd) {
            if (lStart > 0) {
                mono.fill(0, 0, lStart)
            }
            for (let i = lStart; i < lEnd; i++) {
                const j = i + shift
                mono[i] = left[j]! + right[j]!
            }
            if (lEnd < monoLen) {
                mono.fill(0, lEnd, monoLen)
            }
        } else {
            mono.fill(0, 0, monoLen)
        }
    } else {
        mono.fill(0, 0, monoLen)
        for (let i = lStart; i < lEnd; i++) {
            mono[i] = left[i + shift]!
        }
        for (let i = rStart; i < rEnd; i++) {
            mono[i] = mono[i]! + right[i + shift]!
        }
    }

    const coarseStep = Math.max(1, Math.round(rate / 12000))
    const coarseStride = Math.max(1, Math.floor(coarseStep / 2))

    let prevPos = 0
    for (let g = anchorGrain; g <= lastGrain; g++) {
        const nomPos = Math.round(g * hop * s)
        let pos: number
        if (g % anchorGrains === 0) {
            pos = nomPos
        } else {
            const delta = findBestOffset(
                mono,
                prevPos + hop - minSrc,
                nomPos - minSrc,
                hop,
                search,
                coarseStep,
                coarseStride
            )
            pos = nomPos + delta
        }
        prevPos = pos

        if (g >= firstGrain) {
            const outOffset = g * hop - first
            const kStart = outOffset < 0 ? -outOffset : 0
            const kEnd = outOffset + grain > length ? length - outOffset : grain
            const srcBase = pos - base
            const lkStart = srcBase + kStart < 0 ? -srcBase : kStart
            const lkEnd = srcBase + kEnd > leftLen ? leftLen - srcBase : kEnd
            for (let k = lkStart; k < lkEnd; k++) {
                const oi = outOffset + k
                outLeft[oi] = outLeft[oi]! + left[srcBase + k]! * win[k]!
            }
            const rkStart = srcBase + kStart < 0 ? -srcBase : kStart
            const rkEnd = srcBase + kEnd > rightLen ? rightLen - srcBase : kEnd
            for (let k = rkStart; k < rkEnd; k++) {
                const oi = outOffset + k
                outRight[oi] = outRight[oi]! + right[srcBase + k]! * win[k]!
            }
        }
    }

    return [outLeft, outRight]
}
