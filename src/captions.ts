import { newId, round } from "./types"
import type { Clip, TextStyle, Word } from "./types"

export interface Cue {
    start: number
    end: number
    text: string
    words?: Word[]
}

export interface TranscriptSegment {
    start: number
    end: number
    text: string
}

export interface TranscriptWord {
    word: string
    start: number
    end: number
}

export interface TranscriptResult {
    text: string
    segments?: TranscriptSegment[]
    words?: TranscriptWord[]
}

export interface CueOptions {
    maxChars: number
    maxSeconds: number
    duration: number
}

export interface AudioChunk {
    from: number
    to: number
}

export interface TranscriptionRequestBody {
    model: string
    input_audio: { data: string; format: "wav" }
    language?: string
    response_format: "verbose_json"
    timestamp_granularities: ["word", "segment"]
}

export type ReadAnswerErrorReason = "key" | "credit" | "limit" | "format" | "server"

export type ReadAnswerResult =
    | { ok: true; result: TranscriptResult; cost?: number }
    | { ok: false; reason: ReadAnswerErrorReason; message: string }

const B64 = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"
const TIMING_LINE = /^((?:\d+:)?\d{1,2}:\d{2}(?:[.,]\d+)?)\s*-->\s*((?:\d+:)?\d{1,2}:\d{2}(?:[.,]\d+)?)(?:\s+.*)?$/
const TIME_PARTS = /^(?:(\d+):)?(\d{1,2}):(\d{2})(?:[.,](\d+))?$/
const HEADER_BLOCK = /^(?:WEBVTT|NOTE|STYLE|REGION)(?:[\s-]|$)/
const ASS_TAG = /\{\\[^}]*\}/g
const VTT_TIME_TAG = /<\d+:\d{2}(?::\d{2})?[.,]\d+>/g
const MARKUP_TAG = /<\/?[a-zA-Z][^>]*>/g
const ENTITY_REF = /&(#x[0-9a-fA-F]+|#[0-9]+|[a-zA-Z]+);/g
const SENTENCE_END = /[.!?…]["'”’)\]]*$/
const LEADING_PUNCT = /^[,.;:!?…)\]]/
const NAMED_ENTITIES: Record<string, string> = {
    amp: "&",
    lt: "<",
    gt: ">",
    quot: "\"",
    apos: "'",
    nbsp: " ",
    lrm: "",
    rlm: ""
}

const SILENCE_RMS = 0.002
const BOUND_WINDOW_SEC = 0.01
const QUIET_WINDOW_SEC = 0.2
const SEARCH_RATIO = 0.2

export function formatTime(seconds: number, separator = ","): string {
    const safe = Number.isFinite(seconds) && seconds > 0 ? seconds : 0
    const totalMs = Math.round(safe * 1000)
    const hours = Math.floor(totalMs / 3600000)
    const minutes = Math.floor((totalMs % 3600000) / 60000)
    const secs = Math.floor((totalMs % 60000) / 1000)
    const ms = totalMs % 1000
    const hh = String(hours).padStart(2, "0")
    const mm = String(minutes).padStart(2, "0")
    const ss = String(secs).padStart(2, "0")
    const mmm = String(ms).padStart(3, "0")
    return `${hh}:${mm}:${ss}${separator}${mmm}`
}

function parseTime(raw: string): number | null {
    const match = TIME_PARTS.exec(raw.trim())
    if (!match) return null
    const hours = match[1] ? Number(match[1]) : 0
    const minutes = Number(match[2])
    const seconds = Number(match[3])
    if (minutes >= 60 || seconds >= 60) return null
    const frac = match[4] ? Number(`0.${match[4]}`) : 0
    const total = hours * 3600 + minutes * 60 + seconds + frac
    return Number.isFinite(total) ? round(total) : null
}

function decodeEntities(text: string): string {
    return text.replace(ENTITY_REF, (full, body: string) => {
        if (body.startsWith("#x") || body.startsWith("#X")) {
            const code = parseInt(body.slice(2), 16)
            return code >= 0 && code <= 0x10ffff ? String.fromCodePoint(code) : full
        }
        if (body.startsWith("#")) {
            const code = parseInt(body.slice(1), 10)
            return code >= 0 && code <= 0x10ffff ? String.fromCodePoint(code) : full
        }
        const named = NAMED_ENTITIES[body.toLowerCase()]
        return named !== undefined ? named : full
    })
}

function cleanCueText(lines: string[]): string {
    const cleaned: string[] = []
    for (const line of lines) {
        const stripped = line
            .replace(ASS_TAG, "")
            .replace(VTT_TIME_TAG, "")
            .replace(MARKUP_TAG, "")
        // Decode after stripping tags so escaped markup stays literal text.
        const decoded = decodeEntities(stripped).trim()
        if (decoded) cleaned.push(decoded)
    }
    return cleaned.join("\n")
}

function parseBlock(block: string): Cue | null {
    const lines = block.split("\n")
    while (lines.length > 0 && lines[0].trim() === "") lines.shift()
    if (lines.length === 0) return null

    const first = lines[0].trim()
    let timingIdx = lines.findIndex(line => TIMING_LINE.test(line.trim()))
    if (HEADER_BLOCK.test(first)) {
        if (!first.startsWith("WEBVTT") || timingIdx < 0) return null
    }
    if (timingIdx < 0) return null

    const timingMatch = TIMING_LINE.exec(lines[timingIdx].trim())
    if (!timingMatch) return null

    const start = parseTime(timingMatch[1])
    const end = parseTime(timingMatch[2])
    if (start === null || end === null || end <= start) return null

    const text = cleanCueText(lines.slice(timingIdx + 1))
    if (!text) return null
    return { start, end, text }
}

export function parseSubtitles(text: string): Cue[] {
    const normalized = text
        .replace(/^\uFEFF/, "")
        .replace(/\r\n?/g, "\n")
    const blocks = normalized.split(/\n{2,}/)
    const cues: Cue[] = []
    for (const block of blocks) {
        const cue = parseBlock(block)
        if (cue) cues.push(cue)
    }
    cues.sort((a, b) => a.start - b.start || a.end - b.end)
    return cues
}

function validCuesForExport(cues: Cue[]): Cue[] {
    return cues.filter(c => Number.isFinite(c.start) && Number.isFinite(c.end) && c.end > c.start && c.text.trim().length > 0)
}

export function toSRT(cues: Cue[]): string {
    const valid = validCuesForExport(cues)
    if (valid.length === 0) return ""
    const blocks = valid.map((cue, index) => {
        const timing = `${formatTime(cue.start, ",")} --> ${formatTime(cue.end, ",")}`
        return `${index + 1}\n${timing}\n${cue.text}`
    })
    return `${blocks.join("\n\n")}\n`
}

export function toVTT(cues: Cue[]): string {
    const valid = validCuesForExport(cues)
    if (valid.length === 0) return "WEBVTT\n"
    const blocks = valid.map(cue => {
        const timing = `${formatTime(cue.start, ".")} --> ${formatTime(cue.end, ".")}`
        return `${timing}\n${cue.text}`
    })
    return `WEBVTT\n\n${blocks.join("\n\n")}\n`
}

function joinWords(words: TranscriptWord[]): string {
    let out = ""
    for (const word of words) {
        const trimmed = word.word.trim()
        if (!trimmed) continue
        if (!out) {
            out = trimmed
        } else if (!/^\s/.test(word.word) && LEADING_PUNCT.test(trimmed)) {
            out += trimmed
        } else {
            out += ` ${trimmed}`
        }
    }
    return out
}

function buildWordCue(group: TranscriptWord[], offset: number): Cue | null {
    const text = joinWords(group)
    if (!text) return null
    const rawStart = group[0].start
    const rawEnd = Math.max(rawStart, group[group.length - 1].end)
    const start = round(offset + rawStart)
    const end = round(offset + (rawEnd > rawStart ? rawEnd : rawStart + 0.01))
    const words: Word[] = group
        .filter(w => w.word.trim().length > 0)
        .map(w => {
            const at = round(Math.max(0, w.start - rawStart))
            const wEnd = round(Math.max(at, w.end - rawStart))
            return { at, end: wEnd, text: w.word.trim() }
        })
    return { start, end, text, words }
}

function cuesFromWords(rawWords: TranscriptWord[], offset: number, maxChars: number, maxSeconds: number): Cue[] {
    const usable = rawWords.filter(
        w => Number.isFinite(w.start) && Number.isFinite(w.end) && w.word.trim().length > 0
    )
    if (usable.length === 0) return []
    const sorted = [...usable].sort((a, b) => a.start - b.start || a.end - b.end)

    const cues: Cue[] = []
    let group: TranscriptWord[] = []

    const flush = (): void => {
        if (group.length === 0) return
        const cue = buildWordCue(group, offset)
        if (cue) cues.push(cue)
        group = []
    }

    for (const word of sorted) {
        if (group.length > 0) {
            const prev = group[group.length - 1]
            const prevText = prev.word.trim()
            const pause = word.start - prev.end
            const candidateText = joinWords([...group, word])
            const candidateDur = word.end - group[0].start
            if (
                SENTENCE_END.test(prevText) ||
                pause > 0.6 + 1e-6 ||
                candidateText.length > maxChars ||
                candidateDur > maxSeconds
            ) {
                flush()
            }
        }
        group.push(word)
    }
    flush()
    return cues
}

function splitTextIntoChunks(text: string, maxChars: number, minParts: number): string[] {
    const tokens = text.trim().split(/\s+/).filter(Boolean)
    if (tokens.length === 0) return []

    const chunks: string[] = []
    let current = ""
    for (const token of tokens) {
        const next = current ? `${current} ${token}` : token
        if (current && next.length > maxChars) {
            chunks.push(current)
            current = token
        } else {
            current = next
        }
    }
    if (current) chunks.push(current)

    if (chunks.length >= minParts || tokens.length <= chunks.length) return chunks

    const targetParts = Math.min(minParts, tokens.length)
    const totalChars = tokens.reduce((sum, t) => sum + t.length, 0) + Math.max(0, tokens.length - 1)
    const targetLen = totalChars / targetParts
    const balanced: string[] = []
    let idx = 0
    for (let part = 0; part < targetParts; part++) {
        const remainingParts = targetParts - part
        let partText = tokens[idx++]
        while (tokens.length - idx >= remainingParts && partText.length < targetLen) {
            const candidate = `${partText} ${tokens[idx]}`
            const overshoot = Math.abs(candidate.length - targetLen)
            const undershoot = Math.abs(partText.length - targetLen)
            if (overshoot > undershoot) break
            partText = candidate
            idx++
        }
        balanced.push(partText)
    }
    while (idx < tokens.length) {
        balanced[balanced.length - 1] += ` ${tokens[idx++]}`
    }
    return balanced
}

function cuesFromSpan(text: string, spanStart: number, spanEnd: number, offset: number, maxChars: number, maxSeconds: number): Cue[] {
    const trimmed = text.trim()
    const duration = spanEnd - spanStart
    if (!trimmed || !Number.isFinite(duration) || duration <= 0) return []

    const minParts = Number.isFinite(maxSeconds) && maxSeconds > 0 ? Math.max(1, Math.ceil(duration / maxSeconds)) : 1
    const chunks = splitTextIntoChunks(trimmed, maxChars, minParts)
    if (chunks.length === 0) return []

    const totalLen = chunks.reduce((sum, chunk) => sum + chunk.length, 0)
    const cues: Cue[] = []
    let cursor = spanStart
    for (let i = 0; i < chunks.length; i++) {
        const isLast = i === chunks.length - 1
        const partDur = isLast ? spanEnd - cursor : duration * (chunks[i].length / totalLen)
        const nextCursor = isLast ? spanEnd : cursor + partDur
        const start = round(offset + cursor)
        const end = round(offset + nextCursor)
        if (end > start) cues.push({ start, end, text: chunks[i] })
        cursor = nextCursor
    }
    return cues
}

function cuesFromSegments(segments: TranscriptSegment[], offset: number, maxChars: number, maxSeconds: number): Cue[] {
    const usable = segments.filter(
        s => Number.isFinite(s.start) && Number.isFinite(s.end) && s.end > s.start && s.text.trim().length > 0
    )
    if (usable.length === 0) return []
    const sorted = [...usable].sort((a, b) => a.start - b.start || a.end - b.end)
    const cues: Cue[] = []
    for (const seg of sorted) {
        cues.push(...cuesFromSpan(seg.text, seg.start, seg.end, offset, maxChars, maxSeconds))
    }
    return cues
}

function clampCueWords(cue: Cue): void {
    if (!cue.words) return
    const dur = round(cue.end - cue.start)
    for (const word of cue.words) {
        if (word.at > dur) word.at = dur
        if (word.end > dur) word.end = dur
        if (word.end < word.at) word.end = word.at
    }
}

function resolveOverlaps(cues: Cue[]): Cue[] {
    const sorted = [...cues].sort((a, b) => a.start - b.start || a.end - b.end)
    const result: Cue[] = []
    for (const cue of sorted) {
        if (cue.end <= cue.start) continue
        if (result.length > 0) {
            const prev = result[result.length - 1]
            if (cue.start < prev.end) {
                if (cue.start > prev.start) {
                    prev.end = round(cue.start)
                    clampCueWords(prev)
                } else {
                    const shift = cue.start - prev.end
                    cue.start = prev.end
                    if (cue.words) {
                        for (const word of cue.words) {
                            word.at = round(Math.max(0, word.at + shift))
                            word.end = round(Math.max(word.at, word.end + shift))
                        }
                    }
                }
            }
        }
        if (cue.end > cue.start) {
            clampCueWords(cue)
            result.push(cue)
        }
    }
    return result
}

export function makeCues(result: TranscriptResult, offset: number, options: CueOptions): Cue[] {
    const maxChars = options.maxChars > 0 ? options.maxChars : Infinity
    const maxSeconds = options.maxSeconds > 0 ? options.maxSeconds : Infinity
    const safeOffset = Number.isFinite(offset) ? offset : 0

    let raw: Cue[] = []
    if (result.words && result.words.length > 0) {
        raw = cuesFromWords(result.words, safeOffset, maxChars, maxSeconds)
    }
    if (raw.length === 0 && result.segments && result.segments.length > 0) {
        raw = cuesFromSegments(result.segments, safeOffset, maxChars, maxSeconds)
    }
    if (raw.length === 0 && result.text.trim().length > 0 && options.duration > 0) {
        raw = cuesFromSpan(result.text, 0, options.duration, safeOffset, maxChars, maxSeconds)
    }
    return resolveOverlaps(raw)
}

function writeAscii(view: DataView, offset: number, text: string): void {
    for (let i = 0; i < text.length; i++) {
        view.setUint8(offset + i, text.charCodeAt(i))
    }
}

export function wavFile(samples: Float32Array, rate: number): Uint8Array {
    const sampleRate = Math.max(1, Math.round(Number.isFinite(rate) ? rate : 16000))
    const dataBytes = samples.length * 2
    const bytes = new Uint8Array(44 + dataBytes)
    const view = new DataView(bytes.buffer)

    writeAscii(view, 0, "RIFF")
    view.setUint32(4, 36 + dataBytes, true)
    writeAscii(view, 8, "WAVE")
    writeAscii(view, 12, "fmt ")
    view.setUint32(16, 16, true)
    view.setUint16(20, 1, true)
    view.setUint16(22, 1, true)
    view.setUint32(24, sampleRate, true)
    view.setUint32(28, sampleRate * 2, true)
    view.setUint16(32, 2, true)
    view.setUint16(34, 16, true)
    writeAscii(view, 36, "data")
    view.setUint32(40, dataBytes, true)

    for (let i = 0; i < samples.length; i++) {
        const s = Number.isFinite(samples[i]) ? Math.max(-1, Math.min(1, samples[i])) : 0
        const pcm = s < 0 ? Math.round(s * 0x8000) : Math.round(s * 0x7fff)
        view.setInt16(44 + i * 2, Math.max(-32768, Math.min(32767, pcm)), true)
    }
    return bytes
}

export function toBase64(bytes: Uint8Array): string {
    // Multiple of 3 avoids mid-stream padding and keeps memory usage flat on large files.
    const chunkSize = 3 * 4096
    const parts: string[] = []
    for (let start = 0; start < bytes.length; start += chunkSize) {
        const end = Math.min(start + chunkSize, bytes.length)
        let out = ""
        let i = start
        for (; i + 2 < end; i += 3) {
            const n = (bytes[i] << 16) | (bytes[i + 1] << 8) | bytes[i + 2]
            out += B64[(n >> 18) & 63] + B64[(n >> 12) & 63] + B64[(n >> 6) & 63] + B64[n & 63]
        }
        const rem = end - i
        if (rem === 1) {
            const n = bytes[i] << 16
            out += B64[(n >> 18) & 63] + B64[(n >> 12) & 63] + "=="
        } else if (rem === 2) {
            const n = (bytes[i] << 16) | (bytes[i + 1] << 8)
            out += B64[(n >> 18) & 63] + B64[(n >> 12) & 63] + B64[(n >> 6) & 63] + "="
        }
        parts.push(out)
    }
    return parts.join("")
}

function rangeEnergy(samples: Float32Array, from: number, to: number): number {
    let sum = 0
    for (let i = from; i < to; i++) {
        sum += samples[i] * samples[i]
    }
    return sum
}

function findSpeechBounds(samples: Float32Array, rate: number): { start: number; end: number } | null {
    const step = Math.max(1, Math.round(rate * BOUND_WINDOW_SEC))
    const thresholdSq = SILENCE_RMS * SILENCE_RMS
    let start = -1
    for (let i = 0; i < samples.length; i += step) {
        const end = Math.min(samples.length, i + step)
        if (rangeEnergy(samples, i, end) / (end - i) > thresholdSq) {
            start = i
            break
        }
    }
    if (start < 0) return null

    let end = samples.length
    for (let i = samples.length; i > start; i -= step) {
        const from = Math.max(start, i - step)
        if (rangeEnergy(samples, from, i) / (i - from) > thresholdSq) {
            end = i
            break
        }
    }
    return { start, end }
}

function findQuietestCut(samples: Float32Array, searchFrom: number, limit: number, rate: number): number {
    const searchLen = limit - searchFrom
    const winSamples = Math.min(Math.max(1, Math.round(rate * QUIET_WINDOW_SEC)), searchLen)
    const hop = Math.max(1, Math.round(rate * BOUND_WINDOW_SEC))
    if (winSamples <= hop || searchLen <= winSamples) {
        return Math.round((searchFrom + limit) / 2)
    }

    const blockCount = Math.ceil(searchLen / hop)
    const blockEnergy = new Float64Array(blockCount)
    const blockSize = new Uint32Array(blockCount)
    for (let b = 0; b < blockCount; b++) {
        const from = searchFrom + b * hop
        const to = Math.min(limit, from + hop)
        blockEnergy[b] = rangeEnergy(samples, from, to)
        blockSize[b] = to - from
    }

    const winBlocks = Math.min(blockCount, Math.max(1, Math.round(winSamples / hop)))
    let bestMean = Infinity
    let bestStart = searchFrom
    let bestEnd = Math.min(limit, searchFrom + winSamples)
    let energy = 0
    let count = 0

    for (let b = 0; b < blockCount; b++) {
        energy += blockEnergy[b]
        count += blockSize[b]
        if (b >= winBlocks) {
            energy -= blockEnergy[b - winBlocks]
            count -= blockSize[b - winBlocks]
        }
        if (b >= winBlocks - 1 && count > 0) {
            const mean = energy / count
            if (mean <= bestMean) {
                bestMean = mean
                const firstBlock = b - winBlocks + 1
                bestStart = searchFrom + firstBlock * hop
                bestEnd = Math.min(limit, searchFrom + (b + 1) * hop)
            }
        }
    }
    return Math.round((bestStart + bestEnd) / 2)
}

export function chunkPlan(samples: Float32Array, rate: number, maxSeconds: number): AudioChunk[] {
    if (samples.length === 0 || !Number.isFinite(rate) || rate <= 0 || !Number.isFinite(maxSeconds) || maxSeconds <= 0) {
        return []
    }
    const maxSamples = Math.floor(maxSeconds * rate)
    if (maxSamples <= 0) return []

    const bounds = findSpeechBounds(samples, rate)
    if (!bounds) return []

    const chunks: AudioChunk[] = []
    let pos = bounds.start
    while (pos < bounds.end) {
        if (bounds.end - pos <= maxSamples) {
            chunks.push({ from: round(pos / rate), to: round(bounds.end / rate) })
            break
        }
        const limit = pos + maxSamples
        const searchFrom = Math.max(pos + 1, limit - Math.floor(maxSamples * SEARCH_RATIO))
        const rawCut = searchFrom < limit ? findQuietestCut(samples, searchFrom, limit, rate) : limit
        const cut = Math.min(limit, Math.max(pos + 1, rawCut))
        chunks.push({ from: round(pos / rate), to: round(cut / rate) })
        pos = cut
    }
    return chunks
}

export function requestBody(base64: string, model: string, language: string | null): TranscriptionRequestBody {
    const body: TranscriptionRequestBody = {
        model,
        input_audio: { data: base64, format: "wav" },
        response_format: "verbose_json",
        timestamp_granularities: ["word", "segment"]
    }
    if (language !== null && language.trim() !== "") {
        body.language = language.trim()
    }
    return body
}

function isRecord(value: unknown): value is Record<string, unknown> {
    return typeof value === "object" && value !== null && !Array.isArray(value)
}

function redactSecrets(message: string): string {
    return message
        .replace(/\bBearer\s+[A-Za-z0-9._\-]+/gi, "Bearer [redacted]")
        .replace(/\bsk-[A-Za-z0-9_\-]+/gi, "[redacted]")
        .replace(/\b(api[_-]?key|authorization|token)\s*[:=]\s*["']?[A-Za-z0-9._\-]{8,}["']?/gi, "$1: [redacted]")
}

function extractRawError(body: unknown): string {
    if (isRecord(body)) {
        if (isRecord(body.error) && typeof body.error.message === "string") return body.error.message
        if (typeof body.error === "string") return body.error
        if (typeof body.message === "string") return body.message
    }
    if (typeof body === "string") return body
    return ""
}

function safeMessage(raw: string, fallback: string): string {
    const cleaned = redactSecrets(raw).trim()
    if (!cleaned) return fallback
    return cleaned.length > 300 ? `${cleaned.slice(0, 297)}...` : cleaned
}

function extractSegments(value: unknown): TranscriptSegment[] | undefined {
    if (!Array.isArray(value)) return undefined
    const segments: TranscriptSegment[] = []
    for (const item of value) {
        if (
            isRecord(item) &&
            typeof item.start === "number" &&
            Number.isFinite(item.start) &&
            typeof item.end === "number" &&
            Number.isFinite(item.end) &&
            typeof item.text === "string"
        ) {
            segments.push({ start: item.start, end: item.end, text: item.text })
        }
    }
    return segments.length > 0 ? segments : undefined
}

function extractWords(value: unknown): TranscriptWord[] | undefined {
    if (!Array.isArray(value)) return undefined
    const words: TranscriptWord[] = []
    for (const item of value) {
        if (
            isRecord(item) &&
            typeof item.word === "string" &&
            typeof item.start === "number" &&
            Number.isFinite(item.start) &&
            typeof item.end === "number" &&
            Number.isFinite(item.end)
        ) {
            words.push({ word: item.word, start: item.start, end: item.end })
        }
    }
    return words.length > 0 ? words : undefined
}

function extractCost(body: Record<string, unknown>): number | undefined {
    if (typeof body.cost === "number" && Number.isFinite(body.cost)) return body.cost
    if (isRecord(body.usage) && typeof body.usage.cost === "number" && Number.isFinite(body.usage.cost)) {
        return body.usage.cost
    }
    return undefined
}

export function readAnswer(status: number, body: unknown): ReadAnswerResult {
    const rawError = extractRawError(body)
    if (status === 401 || status === 403) {
        return { ok: false, reason: "key", message: safeMessage(rawError, "API key was rejected.") }
    }
    if (status === 402) {
        return { ok: false, reason: "credit", message: safeMessage(rawError, "Insufficient credits.") }
    }
    if (status === 429) {
        return { ok: false, reason: "limit", message: safeMessage(rawError, "Rate limit reached.") }
    }
    if (status === 400) {
        const lower = rawError.toLowerCase()
        if (lower.includes("response_format") || lower.includes("timestamp")) {
            return { ok: false, reason: "format", message: safeMessage(rawError, "Requested format or timestamps are not supported.") }
        }
        return { ok: false, reason: "server", message: safeMessage(rawError, "Transcription request failed.") }
    }
    if (status < 200 || status >= 300) {
        return { ok: false, reason: "server", message: safeMessage(rawError, `Transcription failed (${status}).`) }
    }
    if (!isRecord(body) || typeof body.text !== "string") {
        return { ok: false, reason: "server", message: safeMessage(rawError, "Unexpected response from transcription service.") }
    }

    const result: TranscriptResult = { text: body.text }
    const segments = extractSegments(body.segments)
    const words = extractWords(body.words)
    if (segments) result.segments = segments
    if (words) result.words = words

    const cost = extractCost(body)
    return cost !== undefined ? { ok: true, result, cost } : { ok: true, result }
}

function cloneStyle(style: TextStyle, content: string): TextStyle {
    return {
        ...style,
        content,
        outline: style.outline ? { ...style.outline } : null,
        shadow: style.shadow ? { ...style.shadow } : null,
        box: style.box ? { ...style.box } : null
    }
}

function clipName(text: string): string {
    const firstLine = text.split("\n")[0].trim()
    if (!firstLine) return "Caption"
    return firstLine.length > 40 ? `${firstLine.slice(0, 39)}…` : firstLine
}

export function cuesToClips(cues: Cue[], style: TextStyle, offset: number): Clip[] {
    const safeOffset = Number.isFinite(offset) ? offset : 0
    const clips: Clip[] = []
    for (const cue of cues) {
        if (!Number.isFinite(cue.start) || !Number.isFinite(cue.end) || cue.end <= cue.start) continue
        const clip: Clip = {
            id: newId(),
            kind: "text",
            name: clipName(cue.text),
            start: round(cue.start + safeOffset),
            duration: round(cue.end - cue.start),
            in: 0,
            speed: 1,
            volume: 1,
            fadeIn: 0,
            fadeOut: 0,
            opacity: 1,
            transform: { x: 0, y: 0.36, scale: 1, rotation: 0 },
            fit: "contain",
            text: cloneStyle(style, cue.text),
            caption: true
        }
        if (cue.words) {
            clip.words = cue.words.map(w => ({ at: w.at, end: w.end, text: w.text }))
        }
        clips.push(clip)
    }
    return clips
}
