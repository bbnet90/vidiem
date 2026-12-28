import { describe, it } from "node:test"
import assert from "node:assert/strict"
import {
    formatTime,
    parseSubtitles,
    toSRT,
    toVTT,
    makeCues,
    wavFile,
    toBase64,
    chunkPlan,
    requestBody,
    readAnswer,
    cuesToClips
} from "../dist/captions.js"

const baseStyle = {
    content: "",
    font: "sans-serif",
    size: 0.05,
    colour: "#ffffff",
    bold: false,
    italic: false,
    align: "center",
    lineHeight: 1.2,
    letterSpacing: 0,
    outline: { colour: "#000000", width: 0.06 },
    shadow: { colour: "#000000", blur: 0.1, x: 0, y: 0.04 },
    box: { colour: "#00000088", padding: 0.2, radius: 0.1 },
    maxWidth: 0.85
}

describe("formatTime", () => {
    it("formats hours, minutes, seconds and milliseconds with comma or dot", () => {
        assert.equal(formatTime(3723.456, ","), "01:02:03,456")
        assert.equal(formatTime(3723.456, "."), "01:02:03.456")
        assert.equal(formatTime(0, ","), "00:00:00,000")
    })

    it("carries rounding overflow into the next second and minute", () => {
        assert.equal(formatTime(59.9999, ","), "00:01:00,000")
        assert.equal(formatTime(3599.9996, "."), "01:00:00.000")
    })

    it("clamps negative and non-finite values to zero", () => {
        assert.equal(formatTime(-5, ","), "00:00:00,000")
        assert.equal(formatTime(Number.NaN, "."), "00:00:00.000")
        assert.equal(formatTime(Number.POSITIVE_INFINITY, ","), "00:00:00,000")
    })
})

describe("parseSubtitles", () => {
    it("parses SRT with BOM, CRLF, and multi-line cues", () => {
        const srt = "\uFEFF1\r\n00:00:01,250 --> 00:00:03,500\r\nHello\r\nworld\r\n\r\n2\r\n00:00:04,000 --> 00:00:05,005\r\nBye\r\n"
        assert.deepEqual(parseSubtitles(srt), [
            { start: 1.25, end: 3.5, text: "Hello\nworld" },
            { start: 4, end: 5.005, text: "Bye" }
        ])
    })

    it("parses WebVTT with metadata, optional hours, cue settings, NOTE and STYLE blocks", () => {
        const vtt = [
            "WEBVTT - Example",
            "Kind: captions",
            "",
            "STYLE",
            "::cue { color: yellow; }",
            "",
            "NOTE Ignored comment",
            "",
            "cue-1",
            "00:01.200 --> 00:03.400 align:start position:10%",
            "First line",
            "Second line",
            "",
            "01:02:03.050 --> 01:02:05.000",
            "With hours"
        ].join("\n")
        assert.deepEqual(parseSubtitles(vtt), [
            { start: 1.2, end: 3.4, text: "First line\nSecond line" },
            { start: 3723.05, end: 3725, text: "With hours" }
        ])
    })

    it("strips HTML, WebVTT timestamp, and ASS override tags while keeping plain comparisons", () => {
        const srt = [
            "1",
            "00:00:00,000 --> 00:00:02,000",
            "{\\an8}<i>Hello</i> <font color=\"red\"><00:00:00.500>world</font>",
            "",
            "2",
            "00:00:02,000 --> 00:00:04,000",
            "a < b & c > d {keep}"
        ].join("\n")
        assert.deepEqual(parseSubtitles(srt), [
            { start: 0, end: 2, text: "Hello world" },
            { start: 2, end: 4, text: "a < b & c > d {keep}" }
        ])
    })

    it("decodes named, decimal, and hex entities without double-decoding", () => {
        const srt = "1\n00:00:01,000 --> 00:00:03,000\n&amp;lt;i&amp;gt; &lt;b&gt; &quot;hi&quot; &#39;ok&#39; &#x41;&nbsp;B &unknown;\n"
        assert.deepEqual(parseSubtitles(srt), [
            { start: 1, end: 3, text: "&lt;i&gt; <b> \"hi\" 'ok' A B &unknown;" }
        ])
    })

    it("skips damaged blocks and sorts cues by start then end", () => {
        const srt = [
            "bad block without timing",
            "",
            "1",
            "00:00:05,000 --> 00:00:07,000",
            "Later",
            "",
            "2",
            "00:75:00,000 --> 00:76:00,000",
            "Invalid minutes",
            "",
            "3",
            "00:00:04,000 --> 00:00:04,000",
            "Zero duration",
            "",
            "4",
            "00:00:04,000 --> 00:00:02,000",
            "Reversed",
            "",
            "5",
            "00:00:01,000 --> 00:00:02,000",
            "<i></i>{\\an8}   ",
            "",
            "6",
            "00:00:01,000 --> 00:00:03,000",
            "Earlier long",
            "",
            "7",
            "00:00:01,000 --> 00:00:02,000",
            "Earlier short"
        ].join("\n")
        assert.deepEqual(parseSubtitles(srt), [
            { start: 1, end: 2, text: "Earlier short" },
            { start: 1, end: 3, text: "Earlier long" },
            { start: 5, end: 7, text: "Later" }
        ])
    })

    it("preserves Turkish text and handles empty input and bare CR endings", () => {
        assert.deepEqual(parseSubtitles("   \n\n  "), [])
        const cr = "1\r00:00:00,500 --> 00:00:02,500\rİstanbul'da şğüöç İI\r"
        assert.deepEqual(parseSubtitles(cr), [
            { start: 0.5, end: 2.5, text: "İstanbul'da şğüöç İI" }
        ])
    })
})

describe("toSRT and toVTT", () => {
    it("exports empty cues cleanly", () => {
        assert.equal(toSRT([]), "")
        assert.equal(toVTT([]), "WEBVTT\n")
    })

    it("round-trips cues through SRT and WebVTT", () => {
        const cues = [
            { start: 0.5, end: 2.25, text: "First\nline" },
            { start: 3, end: 5.125, text: "İkinci satır" }
        ]
        const srt = toSRT(cues)
        const vtt = toVTT(cues)
        assert.match(srt, /^1\n00:00:00,500 --> 00:00:02,250\n/)
        assert.match(vtt, /^WEBVTT\n\n00:00:00\.500 --> 00:00:02\.250\n/)
        assert.deepEqual(parseSubtitles(srt), cues)
        assert.deepEqual(parseSubtitles(vtt), cues)
    })
})

describe("makeCues", () => {
    it("prefers words over segments and computes word times relative to cue start with offset", () => {
        const cues = makeCues(
            {
                text: "wrong fallback",
                segments: [{ start: 0, end: 10, text: "segment fallback" }],
                words: [
                    { word: " Hello", start: 1, end: 1.4 },
                    { word: " world.", start: 1.45, end: 2 },
                    { word: " Next", start: 2.1, end: 2.6 }
                ]
            },
            10,
            { maxChars: 40, maxSeconds: 5, duration: 10 }
        )
        assert.deepEqual(cues, [
            {
                start: 11,
                end: 12,
                text: "Hello world.",
                words: [
                    { at: 0, end: 0.4, text: "Hello" },
                    { at: 0.45, end: 1, text: "world." }
                ]
            },
            {
                start: 12.1,
                end: 12.6,
                text: "Next",
                words: [{ at: 0, end: 0.5, text: "Next" }]
            }
        ])
    })

    it("breaks on sentence endings including closing quotes and ellipsis", () => {
        const cues = makeCues(
            {
                text: "",
                words: [
                    { word: "One?", start: 0, end: 0.3 },
                    { word: "Two!\"", start: 0.3, end: 0.6 },
                    { word: "Three…", start: 0.6, end: 0.9 },
                    { word: "Four", start: 0.9, end: 1.2 }
                ]
            },
            0,
            { maxChars: 100, maxSeconds: 10, duration: 2 }
        )
        assert.deepEqual(cues.map(c => c.text), ["One?", "Two!\"", "Three…", "Four"])
    })

    it("breaks only when pause is strictly greater than 0.6 seconds", () => {
        const cues = makeCues(
            {
                text: "",
                words: [
                    { word: "a", start: 0, end: 0.2 },
                    { word: "b", start: 0.8, end: 1.0 },
                    { word: "c", start: 1.61, end: 1.9 }
                ]
            },
            0,
            { maxChars: 100, maxSeconds: 10, duration: 3 }
        )
        assert.deepEqual(cues.map(c => c.text), ["a b", "c"])
    })

    it("breaks on maxChars and maxSeconds while keeping oversized single words intact", () => {
        const cues = makeCues(
            {
                text: "",
                words: [
                    { word: "supercalifragilistic", start: 0, end: 0.5 },
                    { word: "hi", start: 0.5, end: 1.0 },
                    { word: "there", start: 1.0, end: 3.2 },
                    { word: "friend", start: 3.2, end: 3.6 }
                ]
            },
            0,
            { maxChars: 8, maxSeconds: 2, duration: 4 }
        )
        assert.deepEqual(cues.map(c => c.text), ["supercalifragilistic", "hi", "there", "friend"])
    })

    it("preserves exact Turkish casing and attaches punctuation tokens without leading spaces", () => {
        const cues = makeCues(
            {
                text: "",
                words: [
                    { word: "İSTANBUL", start: 0, end: 0.5 },
                    { word: ",", start: 0.5, end: 0.6 },
                    { word: " ışıklı", start: 0.6, end: 1.0 },
                    { word: " Şehir", start: 1.0, end: 1.5 }
                ]
            },
            0,
            { maxChars: 40, maxSeconds: 5, duration: 2 }
        )
        assert.equal(cues[0].text, "İSTANBUL, ışıklı Şehir")
    })

    it("falls back to segments divided proportionally by text length", () => {
        const cues = makeCues(
            {
                text: "",
                segments: [{ start: 0, end: 12, text: "aaaa bbbbbbbb" }]
            },
            2,
            { maxChars: 8, maxSeconds: 10, duration: 12 }
        )
        assert.equal(cues.length, 2)
        assert.equal(cues[0].text, "aaaa")
        assert.equal(cues[1].text, "bbbbbbbb")
        assert.equal(cues[0].start, 2)
        assert.equal(cues[0].end, 6)
        assert.equal(cues[1].start, 6)
        assert.equal(cues[1].end, 14)
    })

    it("splits a segment when duration exceeds maxSeconds even if short in characters", () => {
        const cues = makeCues(
            {
                text: "",
                segments: [{ start: 0, end: 12, text: "bir iki üç dört" }]
            },
            0,
            { maxChars: 100, maxSeconds: 5, duration: 12 }
        )
        assert.ok(cues.length >= 3)
        assert.equal(cues[0].start, 0)
        assert.equal(cues[cues.length - 1].end, 12)
        assert.equal(cues.map(c => c.text).join(" "), "bir iki üç dört")
    })

    it("falls back to whole text over duration and returns empty for blank text or zero duration", () => {
        const cues = makeCues(
            { text: "hello world again" },
            5,
            { maxChars: 12, maxSeconds: 10, duration: 6 }
        )
        assert.equal(cues.length, 2)
        assert.equal(cues[0].start, 5)
        assert.equal(cues[1].end, 11)
        assert.deepEqual(makeCues({ text: "   " }, 0, { maxChars: 20, maxSeconds: 5, duration: 5 }), [])
        assert.deepEqual(makeCues({ text: "hi" }, 0, { maxChars: 20, maxSeconds: 5, duration: 0 }), [])
    })

    it("prevents overlapping cues even when input words or segments overlap", () => {
        const cues = makeCues(
            {
                text: "",
                words: [
                    { word: "One.", start: 0, end: 1.5 },
                    { word: "Two.", start: 1.0, end: 2.0 },
                    { word: "Three.", start: 1.0, end: 2.5 }
                ]
            },
            0,
            { maxChars: 40, maxSeconds: 5, duration: 3 }
        )
        for (let i = 1; i < cues.length; i++) {
            assert.ok(cues[i].start >= cues[i - 1].end)
            assert.ok(cues[i].end > cues[i].start)
        }
        assert.ok(cues[0].words[0].end <= cues[0].end - cues[0].start)
    })
})

describe("wavFile", () => {
    it("writes a valid 16-bit mono RIFF/WAVE header", () => {
        const samples = new Float32Array([0, 0.5, -0.5])
        const wav = wavFile(samples, 16000)
        const view = new DataView(wav.buffer)
        assert.equal(wav.length, 44 + 6)
        assert.equal(String.fromCharCode(...wav.slice(0, 4)), "RIFF")
        assert.equal(view.getUint32(4, true), 36 + 6)
        assert.equal(String.fromCharCode(...wav.slice(8, 12)), "WAVE")
        assert.equal(String.fromCharCode(...wav.slice(12, 16)), "fmt ")
        assert.equal(view.getUint32(16, true), 16)
        assert.equal(view.getUint16(20, true), 1)
        assert.equal(view.getUint16(22, true), 1)
        assert.equal(view.getUint32(24, true), 16000)
        assert.equal(view.getUint32(28, true), 32000)
        assert.equal(view.getUint16(32, true), 2)
        assert.equal(view.getUint16(34, true), 16)
        assert.equal(String.fromCharCode(...wav.slice(36, 40)), "data")
        assert.equal(view.getUint32(40, true), 6)
    })

    it("clamps samples and sanitizes NaN and Infinity", () => {
        const wav = wavFile(new Float32Array([-2, -1, 0, 1, 2, Number.NaN, Number.POSITIVE_INFINITY]), 8000)
        const view = new DataView(wav.buffer)
        assert.equal(view.getInt16(44, true), -32768)
        assert.equal(view.getInt16(46, true), -32768)
        assert.equal(view.getInt16(48, true), 0)
        assert.equal(view.getInt16(50, true), 32767)
        assert.equal(view.getInt16(52, true), 32767)
        assert.equal(view.getInt16(54, true), 0)
        assert.equal(view.getInt16(56, true), 0)
    })

    it("handles empty sample arrays", () => {
        const wav = wavFile(new Float32Array(0), 44100)
        const view = new DataView(wav.buffer)
        assert.equal(wav.length, 44)
        assert.equal(view.getUint32(40, true), 0)
    })
})

describe("toBase64", () => {
    it("matches standard base64 for empty and all length remainders", () => {
        const inputs = [
            new Uint8Array([]),
            new Uint8Array([0]),
            new Uint8Array([0, 0]),
            new Uint8Array([77]),
            new Uint8Array([77, 97]),
            new Uint8Array([77, 97, 110]),
            new Uint8Array([255, 254, 253, 1, 2])
        ]
        for (const input of inputs) {
            assert.equal(toBase64(input), Buffer.from(input).toString("base64"))
        }
    })

    it("encodes 30 MB without stack overflow", () => {
        const size = 30 * 1024 * 1024
        const big = new Uint8Array(size)
        big[0] = 77
        big[1] = 97
        big[2] = 110
        big[size - 3] = 65
        big[size - 2] = 66
        big[size - 1] = 67
        const encoded = toBase64(big)
        assert.equal(encoded.length, Math.ceil(size / 3) * 4)
        assert.equal(encoded.slice(0, 4), "TWFu")
        assert.equal(encoded.slice(-4), "QUJD")
    })
})

describe("chunkPlan", () => {
    it("returns empty for empty, invalid, or completely silent audio", () => {
        assert.deepEqual(chunkPlan(new Float32Array(0), 1000, 10), [])
        assert.deepEqual(chunkPlan(new Float32Array(1000), 1000, 10), [])
        assert.deepEqual(chunkPlan(new Float32Array(1000).fill(0.5), 0, 10), [])
        assert.deepEqual(chunkPlan(new Float32Array(1000).fill(0.5), 1000, 0), [])
    })

    it("trims silence only at the very start and end while keeping middle silence", () => {
        const rate = 1000
        const samples = new Float32Array(8 * rate)
        for (let i = 1 * rate; i < 3 * rate; i++) samples[i] = 0.5
        for (let i = 5 * rate; i < 6 * rate; i++) samples[i] = 0.5
        assert.deepEqual(chunkPlan(samples, rate, 10), [{ from: 1, to: 6 }])
    })

    it("cuts in the quietest 200 ms within the last 20 percent of each part", () => {
        const rate = 1000
        const samples = new Float32Array(15 * rate)
        samples.fill(0.5)
        for (let i = 8600; i < 8800; i++) samples[i] = 0
        const plan = chunkPlan(samples, rate, 10)
        assert.equal(plan.length, 2)
        assert.equal(plan[0].from, 0)
        assert.ok(plan[0].to >= 8.6 && plan[0].to <= 8.8)
        assert.equal(plan[1].from, plan[0].to)
        assert.equal(plan[1].to, 15)
        for (const chunk of plan) {
            assert.ok(chunk.to - chunk.from <= 10)
        }
    })

    it("handles maxSeconds shorter than 200 ms without looping forever", () => {
        const rate = 1000
        const samples = new Float32Array(500).fill(0.3)
        const plan = chunkPlan(samples, rate, 0.1)
        assert.ok(plan.length >= 5)
        assert.equal(plan[0].from, 0)
        assert.equal(plan[plan.length - 1].to, 0.5)
        for (let i = 1; i < plan.length; i++) {
            assert.equal(plan[i].from, plan[i - 1].to)
            assert.ok(plan[i].to - plan[i].from <= 0.1)
        }
    })
})

describe("requestBody", () => {
    it("builds OpenRouter JSON payload with and without language", () => {
        assert.deepEqual(requestBody("AAAA", "openai/whisper", "tr"), {
            model: "openai/whisper",
            input_audio: { data: "AAAA", format: "wav" },
            language: "tr",
            response_format: "verbose_json",
            timestamp_granularities: ["word", "segment"]
        })
        const noLang = requestBody("BBBB", "openai/whisper", null)
        assert.equal("language" in noLang, false)
        const blankLang = requestBody("BBBB", "openai/whisper", "   ")
        assert.equal("language" in blankLang, false)
    })
})

describe("readAnswer", () => {
    it("parses valid transcription response with segments, words, and cost", () => {
        const ans = readAnswer(200, {
            text: "Merhaba",
            segments: [{ start: 0, end: 1, text: "Merhaba" }, { bad: true }],
            words: [{ word: "Merhaba", start: 0, end: 1 }, { word: "missing" }],
            usage: { cost: 0.0042 }
        })
        assert.deepEqual(ans, {
            ok: true,
            result: {
                text: "Merhaba",
                segments: [{ start: 0, end: 1, text: "Merhaba" }],
                words: [{ word: "Merhaba", start: 0, end: 1 }]
            },
            cost: 0.0042
        })
        assert.deepEqual(readAnswer(200, { text: "", cost: 0.001 }), {
            ok: true,
            result: { text: "" },
            cost: 0.001
        })
    })

    it("maps HTTP error statuses to the expected failure reasons", () => {
        assert.equal(readAnswer(401, { error: { message: "bad key" } }).reason, "key")
        assert.equal(readAnswer(403, { error: { message: "forbidden" } }).reason, "key")
        assert.equal(readAnswer(402, { error: { message: "no balance" } }).reason, "credit")
        assert.equal(readAnswer(429, { error: { message: "slow down" } }).reason, "limit")
        assert.equal(readAnswer(400, { error: { message: "response_format unsupported" } }).reason, "format")
        assert.equal(readAnswer(400, { error: { message: "timestamp_granularities invalid" } }).reason, "format")
        assert.equal(readAnswer(400, { error: { message: "bad audio" } }).reason, "server")
        assert.equal(readAnswer(500, "internal error").reason, "server")
    })

    it("redacts API keys from error messages and rejects malformed 200 bodies", () => {
        const secret = "sk-or-v1-1234567890abcdef"
        const res401 = readAnswer(401, { error: { message: `Invalid key ${secret} with Bearer tok_987654321` } })
        assert.equal(res401.ok, false)
        assert.equal(res401.message.includes(secret), false)
        assert.equal(res401.message.includes("tok_987654321"), false)

        const res500 = readAnswer(500, { error: { message: `Upstream error for ${secret}` } })
        assert.equal(res500.ok, false)
        assert.equal(res500.message.includes(secret), false)

        const bad200 = readAnswer(200, { hello: "world" })
        assert.equal(bad200.ok, false)
        assert.equal(bad200.reason, "server")
    })
})

describe("cuesToClips", () => {
    it("converts cues into text caption clips with y 0.36, cloned style/words, and offset", () => {
        const cueWords = [{ at: 0, end: 0.5, text: "Hi" }]
        const clips = cuesToClips(
            [
                { start: 1, end: 2.5, text: "Hi", words: cueWords },
                { start: 3, end: 3, text: "Skip" }
            ],
            baseStyle,
            10
        )
        assert.equal(clips.length, 1)
        const clip = clips[0]
        assert.equal(typeof clip.id, "string")
        assert.ok(clip.id.length > 0)
        assert.equal(clip.kind, "text")
        assert.equal(clip.caption, true)
        assert.equal(clip.start, 11)
        assert.equal(clip.duration, 1.5)
        assert.equal(clip.in, 0)
        assert.equal(clip.speed, 1)
        assert.equal(clip.volume, 1)
        assert.equal(clip.fadeIn, 0)
        assert.equal(clip.fadeOut, 0)
        assert.equal(clip.opacity, 1)
        assert.equal(clip.fit, "contain")
        assert.deepEqual(clip.transform, { x: 0, y: 0.36, scale: 1, rotation: 0 })
        assert.equal(clip.text.content, "Hi")
        assert.deepEqual(clip.words, [{ at: 0, end: 0.5, text: "Hi" }])

        clip.text.outline.colour = "#ff0000"
        clip.words[0].text = "Changed"
        assert.equal(baseStyle.outline.colour, "#000000")
        assert.equal(cueWords[0].text, "Hi")
    })
})
