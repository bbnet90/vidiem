import test from "node:test"
import assert from "node:assert/strict"
import {
    newProject,
    projectDuration,
    findClip,
    defaultClip,
    addSource,
    addClip,
    moveClips,
    trimClip,
    splitClips,
    deleteClips,
    duplicateClips,
    pasteClips,
    closeGaps,
    setSpeed,
    updateClips,
    setKey,
    removeKey,
    valueAt,
    detachAudio,
    setTrack,
    removeEmptyTracks,
    setTransition,
    snapPoints,
    snap,
    checkProject,
} from "../dist/edit.js"

const MIN_CLIP = 1 / 60
const EPS = 1e-5
const round = t => Math.round(t * 1e6) / 1e6
const clipEnd = c => round(c.start + c.duration)

const makeSource = (id, kind = "video", duration = 20, hasAudio = true) => ({
    id,
    kind,
    name: `${id}.${kind === "audio" ? "wav" : kind === "image" ? "png" : "mp4"}`,
    path: `/media/${id}`,
    duration: kind === "image" ? 0 : duration,
    width: kind === "audio" ? 0 : 1920,
    height: kind === "audio" ? 0 : 1080,
    fps: kind === "video" ? 30 : 0,
    hasAudio: kind === "image" ? false : hasAudio,
    size: 1024,
})

const assertInvariants = p => {
    for (const track of p.tracks) {
        let prevEnd = -1
        for (let i = 0; i < track.clips.length; i++) {
            const c = track.clips[i]
            assert.ok(Number.isFinite(c.start) && c.start >= 0, `bad start ${c.start}`)
            assert.ok(Number.isFinite(c.duration) && c.duration >= MIN_CLIP - EPS, `bad duration ${c.duration}`)
            assert.ok(c.start >= prevEnd - EPS, `overlap on ${track.kind} track: ${prevEnd} > ${c.start}`)
            if (c.transition) {
                assert.ok(i > 0, "transition on first clip")
                const prev = track.clips[i - 1]
                assert.ok(Math.abs(clipEnd(prev) - c.start) <= 1e-4, "transition on non-touching clip")
                const maxDur = Math.min(prev.duration, c.duration) / 2
                assert.ok(c.transition.duration <= maxDur + EPS, "transition exceeds half shorter clip")
            }
            prevEnd = clipEnd(c)
        }
    }
}

const makeRng = seed => {
    let s = seed >>> 0
    return () => {
        s = (Math.imul(1664525, s) + 1013904223) >>> 0
        return s / 0x100000000
    }
}

test("newProject uses sensible defaults and custom dimensions", () => {
    const p = newProject("Demo")
    assert.equal(p.app, "vidiem")
    assert.equal(p.format, 1)
    assert.equal(p.width, 1920)
    assert.equal(p.height, 1080)
    assert.equal(p.fps, 30)
    assert.equal(p.background, "#000000")
    assert.equal(p.tracks.length, 1)
    assert.equal(p.tracks[0].kind, "main")
    assert.deepEqual(p.sources, [])

    const vertical = newProject("Short", 1080, 1920, 60)
    assert.equal(vertical.width, 1080)
    assert.equal(vertical.height, 1920)
    assert.equal(vertical.fps, 60)
})

test("projectDuration returns 0 for empty and max clip end across tracks", () => {
    let p = newProject("Dur")
    assert.equal(projectDuration(p), 0)
    const v = makeSource("v1", "video", 10)
    p = addSource(p, v)
    const c1 = defaultClip("video", v)
    const c2 = defaultClip("text")
    p = addClip(p, c1, { at: 2 })
    p = addClip(p, c2, { at: 15 })
    assert.equal(projectDuration(p), 18)
})

test("findClip locates clips across tracks and returns null when missing", () => {
    let p = newProject("Find")
    const v = makeSource("v1", "video", 5)
    p = addSource(p, v)
    const c1 = defaultClip("video", v)
    p = addClip(p, c1, { at: 0 })
    const found = findClip(p, c1.id)
    assert.ok(found)
    assert.equal(found.trackIndex, 0)
    assert.equal(found.index, 0)
    assert.equal(found.clip.id, c1.id)
    assert.equal(findClip(p, "nope"), null)
})

test("defaultClip initializes video, image, audio, and text clips", () => {
    const v = makeSource("v1", "video", 12.5)
    const vc = defaultClip("video", v)
    assert.equal(vc.duration, 12.5)
    assert.equal(vc.fit, "contain")
    assert.equal(vc.transform.scale, 1)
    assert.equal(vc.opacity, 1)
    assert.equal(vc.volume, 1)
    assert.equal(vc.speed, 1)

    const img = makeSource("i1", "image", 0)
    assert.equal(defaultClip("image", img).duration, 5)

    const txt = defaultClip("text")
    assert.equal(txt.duration, 3)
    assert.equal(txt.text.font, "Inter")
    assert.equal(txt.text.size, 0.08)
    assert.equal(txt.text.colour, "#ffffff")
    assert.equal(txt.text.outline, null)
    assert.equal(txt.text.shadow, null)
    assert.equal(txt.text.box, null)
    assert.equal(txt.text.maxWidth, 0.9)
})

test("addSource adds new source and returns same object for duplicate id", () => {
    const p0 = newProject("Src")
    const s = makeSource("s1", "video", 10)
    const p1 = addSource(p0, s)
    assert.notEqual(p1, p0)
    assert.equal(p1.sources.length, 1)
    const p2 = addSource(p1, s)
    assert.equal(p2, p1)
})

test("addClip routes by kind and keeps audio tracks at the end", () => {
    let p = newProject("Route")
    const a = makeSource("a1", "audio", 8)
    const v = makeSource("v1", "video", 8)
    p = addSource(addSource(p, a), v)
    p = addClip(p, defaultClip("audio", a), { at: 0 })
    p = addClip(p, defaultClip("text"), { at: 0 })
    p = addClip(p, defaultClip("video", v), { at: 0 })
    p = addClip(p, defaultClip("video", v), { at: 2 }) // overlaps main -> overlay before audio
    assert.deepEqual(
        p.tracks.map(t => t.kind),
        ["main", "text", "overlay", "audio"],
    )
    assertInvariants(p)
})

test("addClip on main with magnet inserts at nearest cut and pushes later clips right", () => {
    let p = newProject("MagAdd")
    const v = makeSource("v1", "video", 4)
    p = addSource(p, v)
    const c1 = defaultClip("video", v)
    const c2 = defaultClip("video", v)
    const c3 = { ...defaultClip("video", v), duration: 2 }
    p = addClip(p, c1, { at: 0 })
    p = addClip(p, c2, { at: 4 })
    p = addClip(p, c3, { at: 4.5, magnet: true })
    assert.equal(findClip(p, c1.id).clip.start, 0)
    assert.equal(findClip(p, c3.id).clip.start, 4)
    assert.equal(findClip(p, c2.id).clip.start, 6)
    assertInvariants(p)
})

test("addClip skips or ignores locked tracks", () => {
    let p = newProject("LockAdd")
    const v = makeSource("v1", "video", 4)
    p = addSource(p, v)
    const mainId = p.tracks[0].id
    p = setTrack(p, mainId, { locked: true })
    const c = defaultClip("video", v)
    const same = addClip(p, c, { track: mainId, at: 0 })
    assert.equal(same, p)
    const auto = addClip(p, c, { at: 0 })
    assert.equal(auto.tracks[0].clips.length, 0)
    assert.equal(auto.tracks[1].kind, "overlay")
    assert.equal(auto.tracks[1].clips.length, 1)
})

test("moveClips preserves relative distances and clamps group at 0", () => {
    let p = newProject("Move")
    const v = makeSource("v1", "video", 3)
    p = addSource(p, v)
    const c1 = defaultClip("video", v)
    const c2 = defaultClip("video", v)
    p = addClip(p, c1, { at: 2 })
    p = addClip(p, c2, { at: 6 })
    p = moveClips(p, [c1.id, c2.id], -10, null, false)
    assert.equal(findClip(p, c1.id).clip.start, 0)
    assert.equal(findClip(p, c2.id).clip.start, 4)
    assertInvariants(p)
})

test("moveClips allows video/image between main and overlay, rejects incompatible targets", () => {
    let p = newProject("MoveKind")
    const v = makeSource("v1", "video", 3)
    p = addSource(p, v)
    const vc = defaultClip("video", v)
    const tc = defaultClip("text")
    p = addClip(p, vc, { at: 0 })
    p = addClip(p, tc, { at: 0 })

    const moved = moveClips(p, [vc.id], 1, "new-overlay", false)
    assert.equal(findClip(moved, vc.id).track.kind, "overlay")
    assert.equal(findClip(moved, vc.id).clip.start, 1)

    assert.equal(moveClips(moved, [tc.id], 1, "new-overlay", false), moved)
    assert.equal(moveClips(moved, [tc.id], 1, moved.tracks[0].id, false), moved)
    assert.equal(moveClips(moved, [vc.id], 1, "new-audio", false), moved)
})

test("moveClips on non-main track routes overlap to another track of the same kind", () => {
    let p = newProject("MoveOv")
    const tc1 = defaultClip("text")
    const tc2 = defaultClip("text")
    p = addClip(p, tc1, { at: 0 })
    p = addClip(p, tc2, { at: 5 })
    p = moveClips(p, [tc2.id], -5, null, false)
    const textTracks = p.tracks.filter(t => t.kind === "text")
    assert.equal(textTracks.length, 2)
    assertInvariants(p)
})

test("moveClips with magnet on main closes gaps and inserts at nearest cut", () => {
    let p = newProject("MoveMag")
    const v = makeSource("v1", "video", 4)
    p = addSource(p, v)
    const c1 = defaultClip("video", v)
    const c2 = defaultClip("video", v)
    const c3 = defaultClip("video", v)
    p = addClip(p, c1, { at: 0 })
    p = addClip(p, c2, { at: 4 })
    p = addClip(p, c3, { at: 8 })
    p = moveClips(p, [c1.id], 10, null, true)
    assert.equal(findClip(p, c2.id).clip.start, 0)
    assert.equal(findClip(p, c3.id).clip.start, 4)
    assert.equal(findClip(p, c1.id).clip.start, 8)
    assertInvariants(p)
})

test("moveClips returns same object when nothing changes", () => {
    let p = newProject("MoveNoop")
    const v = makeSource("v1", "video", 4)
    p = addSource(p, v)
    const c = defaultClip("video", v)
    p = addClip(p, c, { at: 0 })
    assert.equal(moveClips(p, [c.id], 0, null, false), p)
    assert.equal(moveClips(p, [c.id], -5, null, false), p)
})

test("moveClips does not modify locked tracks", () => {
    let p = newProject("MoveLock")
    const v = makeSource("v1", "video", 4)
    p = addSource(p, v)
    const c = defaultClip("video", v)
    p = addClip(p, c, { at: 0 })
    p = setTrack(p, p.tracks[0].id, { locked: true })
    assert.equal(moveClips(p, [c.id], 5, null, false), p)
})

test("trimClip end respects source range, MIN_CLIP, and next neighbour", () => {
    let p = newProject("TrimEnd")
    const v = makeSource("v1", "video", 10)
    p = addSource(p, v)
    const c1 = { ...defaultClip("video", v), duration: 5 }
    const c2 = { ...defaultClip("video", v), duration: 3 }
    p = addClip(p, c1, { at: 0 })
    p = addClip(p, c2, { at: 7 })

    p = trimClip(p, c1.id, "end", 12, false)
    assert.equal(findClip(p, c1.id).clip.duration, 7)

    p = trimClip(p, c1.id, "end", -5, false)
    assert.ok(findClip(p, c1.id).clip.duration >= MIN_CLIP - EPS)

    p = trimClip(p, c2.id, "end", 50, false)
    assert.equal(findClip(p, c2.id).clip.duration, 10)
    assertInvariants(p)
})

test("trimClip allows images and texts to grow freely", () => {
    let p = newProject("TrimFree")
    const img = makeSource("i1", "image", 0)
    p = addSource(p, img)
    const ic = defaultClip("image", img)
    const tc = defaultClip("text")
    p = addClip(p, ic, { at: 0 })
    p = addClip(p, tc, { at: 0 })
    p = trimClip(p, ic.id, "end", 100, false)
    p = trimClip(p, tc.id, "end", 60, false)
    assert.equal(findClip(p, ic.id).clip.duration, 100)
    assert.equal(findClip(p, tc.id).clip.duration, 60)
})

test("trimClip start updates in by moved * speed and shifts keys and words", () => {
    let p = newProject("TrimStart")
    const v = makeSource("v1", "video", 30)
    p = addSource(p, v)
    const c = {
        ...defaultClip("video", v),
        duration: 10,
        speed: 2,
        words: [{ at: 4, end: 6, text: "hello" }],
    }
    p = addClip(p, c, { at: 2 })
    p = setKey(p, c.id, "opacity", 5, 0.5, "linear")
    p = trimClip(p, c.id, "start", 4, false)
    const trimmed = findClip(p, c.id).clip
    assert.equal(trimmed.start, 4)
    assert.equal(trimmed.duration, 8)
    assert.equal(trimmed.in, 4)
    assert.equal(trimmed.keys.opacity[0].at, 3)
    assert.deepEqual(trimmed.words[0], { at: 2, end: 4, text: "hello" })
})

test("trimClip on main with magnet keeps start on start-trim and shifts later clips", () => {
    let p = newProject("TrimMag")
    const v = makeSource("v1", "video", 20)
    p = addSource(p, v)
    const c1 = { ...defaultClip("video", v), duration: 10 }
    const c2 = { ...defaultClip("video", v), duration: 5 }
    p = addClip(p, c1, { at: 0 })
    p = addClip(p, c2, { at: 10 })

    p = trimClip(p, c1.id, "start", 3, true)
    assert.equal(findClip(p, c1.id).clip.start, 0)
    assert.equal(findClip(p, c1.id).clip.duration, 7)
    assert.equal(findClip(p, c1.id).clip.in, 3)
    assert.equal(findClip(p, c2.id).clip.start, 7)

    p = trimClip(p, c1.id, "end", 12, true)
    assert.equal(findClip(p, c1.id).clip.duration, 12)
    assert.equal(findClip(p, c2.id).clip.start, 12)
    assertInvariants(p)
})

test("splitClips divides fades, animations, transitions, keys with cut interpolation, and words", () => {
    let p = newProject("Split")
    const v = makeSource("v1", "video", 20)
    p = addSource(p, v)
    const prev = { ...defaultClip("video", v), duration: 4 }
    const c = {
        ...defaultClip("video", v),
        duration: 10,
        fadeIn: 1,
        fadeOut: 2,
        animIn: { name: "fade", duration: 1 },
        animOut: { name: "slide-left", duration: 1.5 },
        words: [
            { at: 1, end: 2, text: "one" },
            { at: 4, end: 6, text: "two" },
            { at: 7, end: 8, text: "three" },
        ],
    }
    p = addClip(p, prev, { at: 0 })
    p = addClip(p, c, { at: 4 })
    p = setTransition(p, c.id, { name: "dissolve", duration: 1 })
    p = setKey(p, c.id, "x", 0, 0, "linear")
    p = setKey(p, c.id, "x", 10, 1, "linear")

    p = splitClips(p, [c.id], 9)
    const main = p.tracks[0].clips
    assert.equal(main.length, 3)
    const left = main[1]
    const right = main[2]
    assert.equal(left.duration, 5)
    assert.equal(right.start, 9)
    assert.equal(right.duration, 5)
    assert.equal(right.in, 5)

    assert.equal(left.fadeIn, 1)
    assert.equal(left.fadeOut, 0)
    assert.equal(right.fadeIn, 0)
    assert.equal(right.fadeOut, 2)
    assert.ok(left.animIn && !left.animOut)
    assert.ok(!right.animIn && right.animOut)
    assert.ok(left.transition && !right.transition)

    assert.equal(valueAt(left, "x", 9), 0.5)
    assert.equal(valueAt(right, "x", 9), 0.5)
    assert.equal(left.words.length, 2)
    assert.deepEqual(left.words[1], { at: 4, end: 5, text: "two" })
    assert.deepEqual(right.words[0], { at: 0, end: 1, text: "two" })
    assert.deepEqual(right.words[1], { at: 2, end: 3, text: "three" })
    assertInvariants(p)
})

test("splitClips ignores cuts within MIN_CLIP of edges and respects locked tracks when ids is null", () => {
    let p = newProject("SplitAll")
    const v = makeSource("v1", "video", 10)
    p = addSource(p, v)
    const c = defaultClip("video", v)
    const t = { ...defaultClip("text"), duration: 10 }
    p = addClip(p, c, { at: 0 })
    p = addClip(p, t, { at: 0 })

    assert.equal(splitClips(p, [c.id], 0.005), p)
    assert.equal(splitClips(p, [c.id], 9.995), p)

    const textTrackId = p.tracks[1].id
    p = setTrack(p, textTrackId, { locked: true })
    p = splitClips(p, null, 5)
    assert.equal(p.tracks[0].clips.length, 2)
    assert.equal(p.tracks[1].clips.length, 1)
})

test("deleteClips removes clips, closes main gaps with magnet, and clears orphaned transitions", () => {
    let p = newProject("Del")
    const v = makeSource("v1", "video", 5)
    p = addSource(p, v)
    const c1 = defaultClip("video", v)
    const c2 = defaultClip("video", v)
    const c3 = defaultClip("video", v)
    p = addClip(p, c1, { at: 0 })
    p = addClip(p, c2, { at: 5 })
    p = addClip(p, c3, { at: 10 })
    p = setTransition(p, c2.id, { name: "dissolve", duration: 1 })
    p = setTransition(p, c3.id, { name: "dissolve", duration: 1 })

    const noMag = deleteClips(p, [c1.id], false)
    assert.equal(findClip(noMag, c2.id).clip.start, 5)
    assert.equal(findClip(noMag, c2.id).clip.transition, undefined)

    const mag = deleteClips(p, [c1.id], true)
    assert.equal(findClip(mag, c2.id).clip.start, 0)
    assert.equal(findClip(mag, c3.id).clip.start, 5)
    assert.equal(findClip(mag, c2.id).clip.transition, undefined)
    assert.ok(findClip(mag, c3.id).clip.transition)
    assertInvariants(mag)
})

test("duplicateClips creates new ids without overlap", () => {
    let p = newProject("Dup")
    const v = makeSource("v1", "video", 4)
    p = addSource(p, v)
    const c1 = defaultClip("video", v)
    const c2 = defaultClip("video", v)
    p = addClip(p, c1, { at: 0 })
    p = addClip(p, c2, { at: 4 })
    const res = duplicateClips(p, [c1.id])
    assert.equal(res.ids.length, 1)
    assert.notEqual(res.ids[0], c1.id)
    assert.equal(res.project.tracks[0].clips.length, 3)
    assert.equal(findClip(res.project, res.ids[0]).clip.start, 4)
    assert.equal(findClip(res.project, c2.id).clip.start, 8)
    assertInvariants(res.project)
})

test("pasteClips preserves spacing and routes by clip kind", () => {
    let p = newProject("Paste")
    const v = makeSource("v1", "video", 3)
    p = addSource(p, v)
    const c1 = { ...defaultClip("video", v), start: 2 }
    const c2 = { ...defaultClip("text"), start: 5 }
    const res = pasteClips(p, [c1, c2], 10)
    assert.equal(res.ids.length, 2)
    assert.equal(findClip(res.project, res.ids[0]).clip.start, 10)
    assert.equal(findClip(res.project, res.ids[1]).clip.start, 13)
    assert.equal(findClip(res.project, res.ids[1]).track.kind, "text")
    assertInvariants(res.project)
})

test("closeGaps packs main track only", () => {
    let p = newProject("Gaps")
    const v = makeSource("v1", "video", 3)
    p = addSource(p, v)
    const c1 = defaultClip("video", v)
    const c2 = defaultClip("video", v)
    const t = defaultClip("text")
    p = addClip(p, c1, { at: 2 })
    p = addClip(p, c2, { at: 10 })
    p = addClip(p, t, { at: 7 })
    p = closeGaps(p)
    assert.equal(findClip(p, c1.id).clip.start, 0)
    assert.equal(findClip(p, c2.id).clip.start, 3)
    assert.equal(findClip(p, t.id).clip.start, 7)
    assert.equal(closeGaps(p), p)
})

test("setSpeed keeps source range, scales keys/words, clamps speed, and handles collisions", () => {
    let p = newProject("Speed")
    const v = makeSource("v1", "video", 20)
    p = addSource(p, v)
    const c = {
        ...defaultClip("video", v),
        duration: 8,
        words: [{ at: 2, end: 6, text: "hi" }],
    }
    p = addClip(p, c, { at: 0 })
    p = setKey(p, c.id, "opacity", 4, 0.2, "linear")
    p = setSpeed(p, c.id, 2, false)
    const faster = findClip(p, c.id).clip
    assert.equal(faster.speed, 2)
    assert.equal(faster.duration, 4)
    assert.equal(faster.keys.opacity[0].at, 2)
    assert.deepEqual(faster.words[0], { at: 1, end: 3, text: "hi" })

    p = setSpeed(p, c.id, 99, false)
    assert.equal(findClip(p, c.id).clip.speed, 10)

    // Non-main track shortens instead of overlapping next clip
    let p2 = newProject("SpeedOv")
    const t1 = { ...defaultClip("text"), duration: 4 }
    const t2 = { ...defaultClip("text"), duration: 2 }
    p2 = addClip(p2, t1, { at: 0 })
    p2 = addClip(p2, t2, { at: 6 })
    p2 = setSpeed(p2, t1.id, 0.25, false)
    assert.equal(findClip(p2, t1.id).clip.duration, 6)
    assertInvariants(p2)
})

test("updateClips supports partial objects, updater functions, and returns same ref on no-op", () => {
    let p = newProject("Update")
    const tc = defaultClip("text")
    p = addClip(p, tc, { at: 0 })
    assert.equal(updateClips(p, [tc.id], { opacity: 1 }), p)
    p = updateClips(p, [tc.id], { opacity: 0.5 })
    assert.equal(findClip(p, tc.id).clip.opacity, 0.5)
    p = updateClips(p, [tc.id], c => ({ name: `${c.name}!` }))
    assert.equal(findClip(p, tc.id).clip.name, "Text!")
})

test("setKey and removeKey clamp values, replace within 1/120s, and keep keys sorted", () => {
    let p = newProject("Keys")
    const tc = defaultClip("text")
    p = addClip(p, tc, { at: 0 })
    p = setKey(p, tc.id, "opacity", 2, 5, "smooth")
    p = setKey(p, tc.id, "opacity", 0.5, -3, "in")
    p = setKey(p, tc.id, "opacity", 2 + 1 / 200, 0.8)
    const keys = findClip(p, tc.id).clip.keys.opacity
    assert.equal(keys.length, 2)
    assert.equal(keys[0].at, 0.5)
    assert.equal(keys[0].value, 0)
    assert.equal(keys[1].value, 0.8)
    assert.equal(keys[1].ease, "smooth")

    p = removeKey(p, tc.id, "opacity", 0.5)
    assert.equal(findClip(p, tc.id).clip.keys.opacity.length, 1)
    assert.equal(removeKey(p, tc.id, "opacity", 10), p)
})

test("valueAt evaluates plain values and all easing curves", () => {
    let p = newProject("Ease")
    const tc = { ...defaultClip("text"), duration: 4, opacity: 0.7 }
    p = addClip(p, tc, { at: 0 })
    assert.equal(valueAt(findClip(p, tc.id).clip, "opacity", 1), 0.7)

    p = setKey(p, tc.id, "x", 0, 0, "linear")
    p = setKey(p, tc.id, "x", 2, 1, "linear")
    assert.equal(valueAt(findClip(p, tc.id).clip, "x", 1), 0.5)

    p = setKey(p, tc.id, "x", 2, 1, "in")
    assert.equal(valueAt(findClip(p, tc.id).clip, "x", 1), 0.25)

    p = setKey(p, tc.id, "x", 2, 1, "out")
    assert.equal(valueAt(findClip(p, tc.id).clip, "x", 1), 0.75)

    p = setKey(p, tc.id, "x", 2, 1, "smooth")
    assert.equal(valueAt(findClip(p, tc.id).clip, "x", 0.5), 0.25 * 0.25 * (3 - 0.5))
    assert.equal(valueAt(findClip(p, tc.id).clip, "x", 1), 0.5)
    assert.equal(valueAt(findClip(p, tc.id).clip, "x", -1), 0)
    assert.equal(valueAt(findClip(p, tc.id).clip, "x", 5), 1)
})

test("detachAudio mutes video and copies range and volume keys to audio track", () => {
    let p = newProject("Detach")
    const v = makeSource("v1", "video", 12, true)
    const silent = makeSource("v2", "video", 5, false)
    p = addSource(addSource(p, v), silent)
    const vc = { ...defaultClip("video", v), in: 2, duration: 6, speed: 1.5 }
    const sc = defaultClip("video", silent)
    p = addClip(p, vc, { at: 1 })
    p = addClip(p, sc, { at: 10 })
    p = setKey(p, vc.id, "volume", 1, 0.5, "linear")

    assert.equal(detachAudio(p, sc.id), p)
    p = detachAudio(p, vc.id)
    assert.equal(findClip(p, vc.id).clip.muted, true)
    const audioTrack = p.tracks.find(t => t.kind === "audio")
    assert.ok(audioTrack)
    assert.equal(audioTrack.clips.length, 1)
    assert.equal(audioTrack.clips[0].in, 2)
    assert.equal(audioTrack.clips[0].duration, 6)
    assert.equal(audioTrack.clips[0].speed, 1.5)
    assert.equal(audioTrack.clips[0].keys.volume[0].value, 0.5)
})

test("setTrack updates flags including unlocking a locked track", () => {
    let p = newProject("Track")
    const id = p.tracks[0].id
    p = setTrack(p, id, { muted: true, hidden: true, locked: true })
    assert.equal(p.tracks[0].muted, true)
    assert.equal(p.tracks[0].hidden, true)
    assert.equal(p.tracks[0].locked, true)
    assert.equal(setTrack(p, id, { locked: true }), p)
    p = setTrack(p, id, { locked: false })
    assert.equal(p.tracks[0].locked, false)
})

test("removeEmptyTracks keeps main and locked empty tracks", () => {
    let p = newProject("Clean")
    const tc = defaultClip("text")
    const a = makeSource("a1", "audio", 4)
    p = addSource(p, a)
    const ac = defaultClip("audio", a)
    p = addClip(p, tc, { at: 0 })
    p = addClip(p, ac, { at: 0 })
    const textTrackId = p.tracks[1].id
    p = deleteClips(p, [tc.id, ac.id], false)
    p = setTrack(p, textTrackId, { locked: true })
    p = removeEmptyTracks(p)
    assert.equal(p.tracks.length, 2)
    assert.equal(p.tracks[0].kind, "main")
    assert.equal(p.tracks[1].id, textTrackId)
})

test("setTransition requires touching previous clip and clamps to half shorter clip", () => {
    let p = newProject("Trans")
    const v = makeSource("v1", "video", 10)
    p = addSource(p, v)
    const c1 = { ...defaultClip("video", v), duration: 4 }
    const c2 = { ...defaultClip("video", v), duration: 2 }
    p = addClip(p, c1, { at: 0 })
    p = addClip(p, c2, { at: 5 })
    assert.equal(setTransition(p, c1.id, { name: "dissolve", duration: 0.5 }), p)
    assert.equal(setTransition(p, c2.id, { name: "dissolve", duration: 0.5 }), p)

    p = moveClips(p, [c2.id], -1, null, false)
    p = setTransition(p, c2.id, { name: "dissolve", duration: 5 })
    assert.equal(findClip(p, c2.id).clip.transition.duration, 1)
    p = setTransition(p, c2.id, null)
    assert.equal(findClip(p, c2.id).clip.transition, undefined)
})

test("snapPoints and snap respect except, playhead, markers, and tolerance", () => {
    let p = newProject("Snap")
    const v = makeSource("v1", "video", 4)
    p = addSource(p, v)
    const c = defaultClip("video", v)
    p = addClip(p, c, { at: 2 })
    p = { ...p, markers: [{ at: 9, name: "M" }] }
    const pts = snapPoints(p, [], 5)
    assert.deepEqual(pts, [0, 2, 5, 6, 9])
    assert.deepEqual(snapPoints(p, [c.id], 5), [0, 5, 9])
    assert.equal(snap(5.15, pts, 0.2), 5)
    assert.equal(snap(5.3, pts, 0.2), 5.3)
})

test("checkProject drops unknown sources, repairs order/overlaps, and clamps values", () => {
    const raw = {
        app: "vidiem",
        format: 1,
        id: "proj1",
        name: "Loaded",
        width: 999999,
        height: 4,
        fps: 500,
        background: "#000000",
        changed: -10,
        sources: [makeSource("s1", "video", 10)],
        tracks: [
            {
                id: "t1",
                kind: "main",
                clips: [
                    {
                        id: "c2",
                        kind: "video",
                        source: "s1",
                        name: "Second",
                        start: 1,
                        duration: 5,
                        in: 50,
                        speed: 99,
                        volume: 5,
                        fadeIn: 100,
                        fadeOut: -2,
                        opacity: 2,
                        transform: { x: 10, y: -10, scale: 0, rotation: 9999 },
                        fit: "cover",
                    },
                    {
                        id: "c1",
                        kind: "video",
                        source: "s1",
                        name: "First",
                        start: 0,
                        duration: 4,
                        in: 0,
                        speed: 1,
                        volume: 1,
                        fadeIn: 0,
                        fadeOut: 0,
                        opacity: 1,
                        transform: { x: 0, y: 0, scale: 1, rotation: 0 },
                        fit: "contain",
                    },
                    {
                        id: "ghost",
                        kind: "video",
                        source: "missing",
                        name: "Ghost",
                        start: 0,
                        duration: 2,
                        in: 0,
                        speed: 1,
                        volume: 1,
                        fadeIn: 0,
                        fadeOut: 0,
                        opacity: 1,
                        transform: { x: 0, y: 0, scale: 1, rotation: 0 },
                        fit: "contain",
                    },
                ],
            },
        ],
        markers: [{ at: -5, name: "Start" }],
    }
    const clean = checkProject(raw)
    assert.equal(clean.width, 16384)
    assert.equal(clean.height, 16)
    assert.equal(clean.fps, 240)
    assert.equal(clean.changed, 0)
    assert.equal(clean.tracks[0].clips.length, 2)
    assert.equal(clean.tracks[0].clips[0].id, "c1")
    assert.equal(clean.tracks[0].clips[1].id, "c2")
    assert.equal(clean.tracks[0].clips[1].start, 4)
    assert.equal(clean.tracks[0].clips[1].speed, 10)
    assert.equal(clean.tracks[0].clips[1].volume, 2)
    assert.equal(clean.tracks[0].clips[1].opacity, 1)
    assert.equal(clean.tracks[0].clips[1].transform.scale, 0.01)
    assert.equal(clean.markers[0].at, 0)
    assertInvariants(clean)
})

test("checkProject rejects wrong shape, NaN/Infinity, >200 tracks, and >20000 clips", () => {
    assert.throws(() => checkProject(null))
    assert.throws(() => checkProject({ ...newProject("Bad"), app: "other" }))
    assert.throws(() => checkProject({ ...newProject("Bad"), format: 2 }))
    assert.throws(() => checkProject({ ...newProject("Bad"), width: Number.NaN }))
    assert.throws(() => checkProject({ ...newProject("Bad"), fps: Number.POSITIVE_INFINITY }))
    assert.throws(() => checkProject({ ...newProject("Bad"), tracks: [] }))

    const tooManyTracks = newProject("ManyTracks")
    tooManyTracks.tracks = Array.from({ length: 201 }, (_, i) => ({
        id: `t${i}`,
        kind: i === 0 ? "main" : "overlay",
        clips: [],
    }))
    assert.throws(() => checkProject(tooManyTracks), /200/)

    const tooManyClips = newProject("ManyClips")
    const txt = defaultClip("text")
    tooManyClips.tracks[0].clips = Array.from({ length: 20001 }, (_, i) => ({
        ...txt,
        id: `c${i}`,
        start: i * 4,
    }))
    assert.throws(() => checkProject(tooManyClips), /20000/)
})

test("fuzz: 500 seeded random operations never produce overlaps or invalid state", () => {
    const rng = makeRng(20261229)
    let p = newProject("Fuzz")
    const vSrc = makeSource("fv", "video", 30, true)
    const iSrc = makeSource("fi", "image", 0, false)
    const aSrc = makeSource("fa", "audio", 30, true)
    p = addSource(addSource(addSource(p, vSrc), iSrc), aSrc)

    const allClipIds = proj => proj.tracks.flatMap(t => t.clips.map(c => c.id))
    const pick = arr => arr[Math.floor(rng() * arr.length)]

    for (let step = 0; step < 500; step++) {
        const op = Math.floor(rng() * 11)
        const ids = allClipIds(p)
        const magnet = rng() < 0.5
        if (op === 0 || ids.length === 0) {
            const roll = rng()
            const c = roll < 0.4
                ? { ...defaultClip("video", vSrc), duration: round(0.5 + rng() * 6) }
                : roll < 0.65
                    ? { ...defaultClip("image", iSrc), duration: round(0.5 + rng() * 6) }
                    : roll < 0.85
                        ? { ...defaultClip("text"), duration: round(0.5 + rng() * 6) }
                        : { ...defaultClip("audio", aSrc), duration: round(0.5 + rng() * 6) }
            p = addClip(p, c, { at: round(rng() * 25), magnet })
        } else if (op === 1) {
            const id = pick(ids)
            const tRoll = rng()
            const target = tRoll < 0.5
                ? null
                : tRoll < 0.7
                    ? "new-overlay"
                    : tRoll < 0.85
                        ? "new-audio"
                        : pick(p.tracks).id
            p = moveClips(p, [id], round((rng() - 0.5) * 10), target, magnet)
        } else if (op === 2) {
            const id = pick(ids)
            const edge = rng() < 0.5 ? "start" : "end"
            const found = findClip(p, id)
            if (found) {
                p = trimClip(p, id, edge, round(found.clip.start + (rng() - 0.2) * 12), magnet)
            }
        } else if (op === 3) {
            const id = pick(ids)
            const found = findClip(p, id)
            if (found) {
                p = splitClips(p, rng() < 0.2 ? null : [id], round(found.clip.start + rng() * found.clip.duration))
            }
        } else if (op === 4) {
            p = deleteClips(p, [pick(ids)], magnet)
        } else if (op === 5) {
            p = duplicateClips(p, [pick(ids)]).project
        } else if (op === 6) {
            p = closeGaps(p)
        } else if (op === 7) {
            p = setSpeed(p, pick(ids), round(0.2 + rng() * 4), magnet)
        } else if (op === 8) {
            const id = pick(ids)
            const found = findClip(p, id)
            if (found) {
                p = setKey(p, id, "opacity", round(rng() * found.clip.duration), round(rng()), "smooth")
            }
        } else if (op === 9) {
            p = setTransition(p, pick(ids), rng() < 0.3 ? null : { name: "dissolve", duration: round(rng() * 3) })
        } else {
            p = removeEmptyTracks(p)
        }
        assertInvariants(p)
    }
})
