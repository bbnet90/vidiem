import { type Area,
    KEY_LIMITS,
    MIN_CLIP,
    PHOTO_SECONDS,
    TEXT_SECONDS,
    clipEnd,
    newId,
    round,
} from "./types"
import type {
    Animation,
    AnimationName,
    Blend,
    ChromaKey,
    Clip,
    ClipKind,
    Colour,
    Crop,
    Id,
    Key,
    KeyProperty,
    Project,
    Source,
    TextStyle,
    Track,
    TrackKind,
    Transition,
    TransitionName,
    Word,
} from "./types"

const EPS = 1e-6
const TOUCH_EPS = 1e-5
const KEY_SAME_EPS = 1 / 120 + EPS
const MAX_TRACKS = 200
const MAX_CLIPS = 20000
const MAX_DURATION = 86400 * 10

const TRACK_KINDS: readonly TrackKind[] = ["main", "overlay", "text", "audio"]
const CLIP_KINDS: readonly ClipKind[] = ["video", "image", "audio", "text"]
const SOURCE_KINDS: readonly Source["kind"][] = ["video", "image", "audio"]
const BLEND_MODES: readonly Blend[] = ["normal", "screen", "multiply", "overlay", "add", "darken", "lighten"]
const ANIM_NAMES: readonly AnimationName[] = [
    "fade", "slide-left", "slide-right", "slide-up", "slide-down",
    "zoom-in", "zoom-out", "spin", "pop", "typewriter", "blur",
]
const TRANSITION_NAMES: readonly TransitionName[] = [
    "dissolve", "fade-black", "fade-white", "slide-left", "slide-right",
    "slide-up", "wipe-left", "wipe-right", "zoom", "blur", "circle", "glitch",
]
const KEY_PROPS: readonly KeyProperty[] = ["x", "y", "scale", "rotation", "opacity", "volume"]
const EASE_NAMES: readonly Key["ease"][] = ["linear", "smooth", "in", "out"]
const ALIGN_NAMES: readonly TextStyle["align"][] = ["left", "center", "right"]
const SIGNED_COLOUR_KEYS: readonly (keyof Colour)[] = [
    "brightness", "contrast", "saturation", "temperature", "tint", "highlights", "shadows",
]
const UNSIGNED_COLOUR_KEYS: readonly (keyof Colour)[] = ["sharpen", "blur", "vignette", "grain"]

const clamp = (v: number, lo: number, hi: number): number => v < lo ? lo : v > hi ? hi : v

const makeTrack = (kind: TrackKind, clips: Clip[] = []): Track => ({ id: newId(), kind, clips })

const sortClips = (clips: readonly Clip[]): Clip[] =>
    [...clips].sort((a, b) => a.start !== b.start ? a.start - b.start : a.id.localeCompare(b.id))

const sortKeys = (keys: readonly Key[]): Key[] =>
    [...keys].sort((a, b) => a.at - b.at)

const findSource = (p: Project, id: Id | undefined): Source | undefined =>
    id === undefined ? undefined : p.sources.find(s => s.id === id)

const compatibleTrackKind = (clipKind: ClipKind, trackKind: TrackKind): boolean => {
    if (clipKind === "video" || clipKind === "image") return trackKind === "main" || trackKind === "overlay"
    if (clipKind === "text") return trackKind === "text"
    return trackKind === "audio"
}

const preferredTrackKind = (clipKind: ClipKind): TrackKind => {
    if (clipKind === "video" || clipKind === "image") return "main"
    if (clipKind === "text") return "text"
    return "audio"
}

const fallbackTrackKind = (clipKind: ClipKind): TrackKind => {
    if (clipKind === "video" || clipKind === "image") return "overlay"
    if (clipKind === "text") return "text"
    return "audio"
}

const insertTrack = (tracks: Track[], track: Track): Track[] => {
    if (track.kind === "audio") return [...tracks, track]
    const firstAudio = tracks.findIndex(t => t.kind === "audio")
    if (firstAudio === -1) return [...tracks, track]
    return [...tracks.slice(0, firstAudio), track, ...tracks.slice(firstAudio)]
}

const hasOverlap = (
    clips: readonly Clip[],
    start: number,
    duration: number,
    ignore?: ReadonlySet<Id>,
): boolean => {
    const end = round(start + duration)
    for (const c of clips) {
        if (ignore !== undefined && ignore.has(c.id)) continue
        if (start < clipEnd(c) - EPS && end > c.start + EPS) return true
    }
    return false
}

const cloneKey = (k: Key): Key => ({ at: k.at, value: k.value, ease: k.ease })

const cloneWord = (w: Word): Word => ({ at: w.at, end: w.end, text: w.text })

const cloneKeys = (keys: Partial<Record<KeyProperty, Key[]>>): Partial<Record<KeyProperty, Key[]>> => {
    const out: Partial<Record<KeyProperty, Key[]>> = {}
    for (const prop of KEY_PROPS) {
        const list = keys[prop]
        if (list !== undefined && list.length > 0) out[prop] = list.map(cloneKey)
    }
    return out
}

const cloneText = (t: TextStyle): TextStyle => ({
    ...t,
    outline: t.outline === null ? null : { ...t.outline },
    shadow: t.shadow === null ? null : { ...t.shadow },
    box: t.box === null ? null : { ...t.box },
})

const cloneClip = (c: Clip, freshId = false): Clip => {
    const next: Clip = {
        ...c,
        id: freshId ? newId() : c.id,
        transform: { ...c.transform },
    }
    if (c.crop !== undefined) next.crop = { ...c.crop }
    if (c.colour !== undefined) next.colour = { ...c.colour }
    if (c.filter !== undefined) next.filter = { ...c.filter }
    if (c.chroma !== undefined) next.chroma = { ...c.chroma }
    if (c.areas !== undefined) next.areas = c.areas.map(a => ({ ...a, colour: { ...a.colour }, ...(a.filter && { filter: { ...a.filter } }) }))
    if (c.animIn !== undefined) next.animIn = { ...c.animIn }
    if (c.animOut !== undefined) next.animOut = { ...c.animOut }
    if (c.transition !== undefined) next.transition = { ...c.transition }
    if (c.keys !== undefined) next.keys = cloneKeys(c.keys)
    if (c.text !== undefined) next.text = cloneText(c.text)
    if (c.words !== undefined) next.words = c.words.map(cloneWord)
    return next
}

const withoutTransition = (c: Clip): Clip => {
    const { transition: _t, ...rest } = c
    return rest
}

const withoutKeys = (c: Clip): Clip => {
    const { keys: _k, ...rest } = c
    return rest
}

const withoutWords = (c: Clip): Clip => {
    const { words: _w, ...rest } = c
    return rest
}

const clampAnim = (anim: Animation | undefined, maxDur: number): Animation | undefined => {
    if (anim === undefined) return undefined
    if (anim.duration <= maxDur + EPS) return anim
    return { name: anim.name, duration: round(Math.max(0, maxDur)) }
}

const clampFadesAndAnims = (c: Clip, dur: number): Clip => {
    const fadeIn = round(Math.min(c.fadeIn, dur))
    const fadeOut = round(Math.min(c.fadeOut, dur))
    const animIn = clampAnim(c.animIn, dur)
    const animOut = clampAnim(c.animOut, dur)
    if (fadeIn === c.fadeIn && fadeOut === c.fadeOut && animIn === c.animIn && animOut === c.animOut) return c
    const next: Clip = { ...c, fadeIn, fadeOut }
    if (animIn !== undefined) next.animIn = animIn
    if (animOut !== undefined) next.animOut = animOut
    return next
}

const cleanTrackTransitions = (clips: Clip[]): Clip[] => {
    let changed = false
    const out = clips.map((c, i) => {
        if (c.transition === undefined) return c
        const prev = i > 0 ? clips[i - 1] : undefined
        if (prev === undefined || Math.abs(clipEnd(prev) - c.start) > TOUCH_EPS) {
            changed = true
            return withoutTransition(c)
        }
        const maxDur = round(Math.min(prev.duration, c.duration) / 2)
        if (maxDur <= 0) {
            changed = true
            return withoutTransition(c)
        }
        if (c.transition.duration > maxDur + EPS) {
            changed = true
            return { ...c, transition: { name: c.transition.name, duration: maxDur } }
        }
        return c
    })
    return changed ? out : clips
}

const withTracks = (p: Project, tracks: Track[]): Project => {
    if (tracks.length === p.tracks.length && tracks.every((t, i) => t === p.tracks[i])) return p
    return { ...p, tracks, changed: Date.now() }
}

const replaceTrackClips = (track: Track, clips: Clip[]): Track => {
    const cleaned = cleanTrackTransitions(sortClips(clips))
    if (cleaned.length === track.clips.length && cleaned.every((c, i) => c === track.clips[i])) return track
    return { ...track, clips: cleaned }
}

const packFromZero = (clips: readonly Clip[]): Clip[] => {
    let cursor = 0
    let changed = false
    const sorted = sortClips(clips)
    const out = sorted.map(c => {
        const start = round(cursor)
        cursor = round(start + c.duration)
        if (Math.abs(start - c.start) < EPS) return c
        changed = true
        return { ...c, start }
    })
    return changed ? out : sorted
}

const nearestCut = (clips: readonly Clip[], at: number): number => {
    if (clips.length === 0) return 0
    let best = 0
    let bestDist = Math.abs(at)
    for (const c of clips) {
        const sDist = Math.abs(c.start - at)
        if (sDist < bestDist - EPS) {
            best = c.start
            bestDist = sDist
        }
        const end = clipEnd(c)
        const eDist = Math.abs(end - at)
        if (eDist < bestDist - EPS) {
            best = end
            bestDist = eDist
        }
    }
    return round(best)
}

const insertAtNearestCut = (existing: readonly Clip[], incoming: readonly Clip[], at: number): Clip[] => {
    const cut = nearestCut(existing, at)
    const before = existing.filter(c => clipEnd(c) <= cut + EPS)
    const after = existing.filter(c => c.start >= cut - EPS)
    let cursor = cut
    const placed = incoming.map(c => {
        const start = round(cursor)
        cursor = round(start + c.duration)
        return Math.abs(start - c.start) < EPS ? c : { ...c, start }
    })
    const shift = round(cursor - cut)
    const shiftedAfter = shift === 0 ? after : after.map(c => ({ ...c, start: round(c.start + shift) }))
    return sortClips([...before, ...placed, ...shiftedAfter])
}

const sameTrackState = (a: Track, b: Track): boolean => {
    if (a.id !== b.id || a.kind !== b.kind || a.clips.length !== b.clips.length) return false
    for (let i = 0; i < a.clips.length; i++) {
        const ca = a.clips[i]
        const cb = b.clips[i]
        if (ca === undefined || cb === undefined) return false
        if (ca.id !== cb.id || ca.start !== cb.start || ca.duration !== cb.duration) return false
        const ta = ca.transition
        const tb = cb.transition
        if ((ta === undefined) !== (tb === undefined)) return false
        if (ta !== undefined && tb !== undefined && (ta.name !== tb.name || ta.duration !== tb.duration)) return false
    }
    return true
}

const plainValue = (c: Clip, prop: KeyProperty): number => {
    if (prop === "x") return c.transform.x
    if (prop === "y") return c.transform.y
    if (prop === "scale") return c.transform.scale
    if (prop === "rotation") return c.transform.rotation
    if (prop === "opacity") return c.opacity
    return c.volume
}

const applyEase = (t: number, ease: Key["ease"]): number => {
    if (ease === "smooth") return t * t * (3 - 2 * t)
    if (ease === "in") return t * t
    if (ease === "out") return 1 - (1 - t) * (1 - t)
    return t
}

const defaultTextStyle = (): TextStyle => ({
    content: "Text",
    font: "Inter",
    size: 0.08,
    colour: "#ffffff",
    bold: false,
    italic: false,
    align: "center",
    lineHeight: 1.2,
    letterSpacing: 0,
    outline: null,
    shadow: null,
    box: null,
    maxWidth: 0.9,
})

const defaultClipName = (kind: ClipKind, source?: Source): string => {
    if (source !== undefined) return source.name
    if (kind === "text") return "Text"
    if (kind === "image") return "Image"
    if (kind === "audio") return "Audio"
    return "Video"
}

export function newProject(name: string, width = 1920, height = 1080, fps = 30): Project {
    return {
        app: "vidiem",
        format: 1,
        id: newId(),
        name,
        width,
        height,
        fps,
        background: "#000000",
        sources: [],
        tracks: [makeTrack("main")],
        markers: [],
        changed: Date.now(),
    }
}

export function projectDuration(p: Project): number {
    let maxEnd = 0
    for (const track of p.tracks) {
        for (const clip of track.clips) {
            const end = clipEnd(clip)
            if (end > maxEnd) maxEnd = end
        }
    }
    return round(maxEnd)
}

export function findClip(
    p: Project,
    id: Id,
): { track: Track; clip: Clip; trackIndex: number; index: number } | null {
    for (let trackIndex = 0; trackIndex < p.tracks.length; trackIndex++) {
        const track = p.tracks[trackIndex]
        if (track === undefined) continue
        for (let index = 0; index < track.clips.length; index++) {
            const clip = track.clips[index]
            if (clip !== undefined && clip.id === id) {
                return { track, clip, trackIndex, index }
            }
        }
    }
    return null
}

export function defaultClip(kind: ClipKind, source?: Source): Clip {
    const duration = kind === "image"
        ? PHOTO_SECONDS
        : kind === "text"
            ? TEXT_SECONDS
            : source !== undefined && source.duration > 0
                ? round(source.duration)
                : PHOTO_SECONDS
    const clip: Clip = {
        id: newId(),
        kind,
        name: defaultClipName(kind, source),
        start: 0,
        duration,
        in: 0,
        speed: 1,
        volume: 1,
        fadeIn: 0,
        fadeOut: 0,
        opacity: 1,
        transform: { x: 0, y: 0, scale: 1, rotation: 0 },
        fit: "contain",
    }
    if (source !== undefined) clip.source = source.id
    if (kind === "text") clip.text = defaultTextStyle()
    return clip
}

export function addSource(p: Project, s: Source): Project {
    if (p.sources.some(existing => existing.id === s.id)) return p
    return { ...p, sources: [...p.sources, s], changed: Date.now() }
}

/** The same material from another place on the disk: every clip stays as it is. */
export const relinkSource = (p: Project, id: Id, found: Source): Project => ({ ...p, sources: p.sources.map(s => s.id === id ? { ...found, id } : s), changed: Date.now() })

const placeOnFreeTrack = (
    tracks: Track[],
    clip: Clip,
    kind: TrackKind,
    preferredIndex?: number,
): Track[] => {
    if (preferredIndex !== undefined) {
        const pref = tracks[preferredIndex]
        if (pref !== undefined && !pref.locked && pref.kind === kind && !hasOverlap(pref.clips, clip.start, clip.duration)) {
            return tracks.map((t, i) => i === preferredIndex ? replaceTrackClips(t, [...t.clips, clip]) : t)
        }
    }
    for (let i = 0; i < tracks.length; i++) {
        const t = tracks[i]
        if (t === undefined || t.locked || t.kind !== kind) continue
        if (i === preferredIndex) continue
        if (!hasOverlap(t.clips, clip.start, clip.duration)) {
            return tracks.map((tr, idx) => idx === i ? replaceTrackClips(tr, [...tr.clips, clip]) : tr)
        }
    }
    return insertTrack(tracks, makeTrack(kind, [clip]))
}

export function addClip(
    p: Project,
    clip: Clip,
    where: { track?: Id; at: number; magnet?: boolean },
): Project {
    if (!Number.isFinite(where.at) || findClip(p, clip.id) !== null) return p
    const start = round(Math.max(0, where.at))
    const duration = round(Math.max(MIN_CLIP, clip.duration))
    const placed: Clip = { ...cloneClip(clip), start, duration }
    const magnet = where.magnet === true

    if (where.track !== undefined) {
        const idx = p.tracks.findIndex(t => t.id === where.track)
        const target = idx === -1 ? undefined : p.tracks[idx]
        if (target === undefined || target.locked || !compatibleTrackKind(placed.kind, target.kind)) return p
        if (target.kind === "main" && magnet) {
            const nextClips = insertAtNearestCut(target.clips, [placed], start)
            const tracks = p.tracks.map((t, i) => i === idx ? replaceTrackClips(t, nextClips) : t)
            return withTracks(p, tracks)
        }
        if (!hasOverlap(target.clips, placed.start, placed.duration)) {
            const tracks = p.tracks.map((t, i) => i === idx ? replaceTrackClips(t, [...t.clips, placed]) : t)
            return withTracks(p, tracks)
        }
        const searchKind = target.kind === "main" ? fallbackTrackKind(placed.kind) : target.kind
        return withTracks(p, placeOnFreeTrack(p.tracks, placed, searchKind, idx))
    }

    const prefKind = preferredTrackKind(placed.kind)
    const prefIdx = p.tracks.findIndex(t => t.kind === prefKind && !t.locked)
    if (prefIdx !== -1) {
        const pref = p.tracks[prefIdx]
        if (pref !== undefined) {
            if (prefKind === "main" && magnet) {
                const nextClips = insertAtNearestCut(pref.clips, [placed], start)
                const tracks = p.tracks.map((t, i) => i === prefIdx ? replaceTrackClips(t, nextClips) : t)
                return withTracks(p, tracks)
            }
            if (!hasOverlap(pref.clips, placed.start, placed.duration)) {
                const tracks = p.tracks.map((t, i) => i === prefIdx ? replaceTrackClips(t, [...t.clips, placed]) : t)
                return withTracks(p, tracks)
            }
        }
    }

    return withTracks(p, placeOnFreeTrack(p.tracks, placed, fallbackTrackKind(placed.kind)))
}

interface MoveEntry {
    trackIndex: number
    track: Track
    clip: Clip
}

export function moveClips(
    p: Project,
    ids: Id[],
    delta: number,
    targetTrack: Id | "new-overlay" | "new-audio" | null,
    magnet: boolean,
): Project {
    if (ids.length === 0 || !Number.isFinite(delta)) return p
    const wanted = new Set(ids)
    const entries: MoveEntry[] = []
    for (let trackIndex = 0; trackIndex < p.tracks.length; trackIndex++) {
        const track = p.tracks[trackIndex]
        if (track === undefined || track.locked) continue
        for (const clip of track.clips) {
            if (wanted.has(clip.id)) entries.push({ trackIndex, track, clip })
        }
    }
    if (entries.length === 0) return p

    let destTrackIndex = -1
    let destTrack: Track | undefined
    if (targetTrack !== null && targetTrack !== "new-overlay" && targetTrack !== "new-audio") {
        destTrackIndex = p.tracks.findIndex(t => t.id === targetTrack)
        destTrack = destTrackIndex === -1 ? undefined : p.tracks[destTrackIndex]
        if (destTrack === undefined || destTrack.locked) return p
    }

    const movable = entries.filter(e => {
        if (targetTrack === null) return true
        if (targetTrack === "new-overlay") return e.clip.kind === "video" || e.clip.kind === "image"
        if (targetTrack === "new-audio") return e.clip.kind === "audio"
        return destTrack !== undefined && compatibleTrackKind(e.clip.kind, destTrack.kind)
    })
    if (movable.length === 0) return p

    const minStart = Math.min(...movable.map(e => e.clip.start))
    const effDelta = round(Math.max(round(delta), -minStart))
    const alreadyThere = targetTrack === null
        || (destTrack !== undefined && movable.every(e => e.trackIndex === destTrackIndex))
    if (effDelta === 0 && alreadyThere && !(magnet && p.tracks.some(t => t.kind === "main" && !t.locked))) {
        return p
    }

    const movingIds = new Set(movable.map(e => e.clip.id))
    let mainHadRemoval = false
    const working: Track[] = p.tracks.map(t => {
        const kept = t.clips.filter(c => !movingIds.has(c.id))
        if (kept.length !== t.clips.length) {
            if (t.kind === "main") mainHadRemoval = true
            return { ...t, clips: kept }
        }
        return t
    })

    if (magnet && mainHadRemoval) {
        for (let i = 0; i < working.length; i++) {
            const t = working[i]
            if (t !== undefined && t.kind === "main" && !t.locked) {
                working[i] = { ...t, clips: packFromZero(t.clips) }
            }
        }
    }

    const shifted = movable.map(e => ({
        entry: e,
        clip: { ...e.clip, start: round(e.clip.start + effDelta) },
    }))

    let resultTracks = working
    if (targetTrack === "new-overlay" || targetTrack === "new-audio") {
        const kind: TrackKind = targetTrack === "new-overlay" ? "overlay" : "audio"
        const created: Track[] = []
        for (const item of shifted.sort((a, b) => a.clip.start - b.clip.start)) {
            const target = created.find(tr => !hasOverlap(tr.clips, item.clip.start, item.clip.duration))
            if (target !== undefined) {
                target.clips.push(item.clip)
            } else {
                created.push(makeTrack(kind, [item.clip]))
            }
        }
        for (const tr of created) {
            resultTracks = insertTrack(resultTracks, replaceTrackClips(tr, tr.clips))
        }
    } else if (destTrack !== undefined && destTrack.kind === "main") {
        const mainIdx = destTrackIndex
        const currentMain = resultTracks[mainIdx]
        if (currentMain === undefined) return p
        const sortedIncoming = [...shifted].sort((a, b) => a.clip.start - b.clip.start).map(s => s.clip)
        if (magnet) {
            const anchor = sortedIncoming[0]?.start ?? 0
            const merged = packFromZero(insertAtNearestCut(currentMain.clips, sortedIncoming, anchor))
            resultTracks = resultTracks.map((t, i) => i === mainIdx ? replaceTrackClips(t, merged) : t)
        } else {
            const tempClips = [...currentMain.clips]
            let fits = true
            for (const c of sortedIncoming) {
                if (hasOverlap(tempClips, c.start, c.duration)) {
                    fits = false
                    break
                }
                tempClips.push(c)
            }
            if (!fits) return p
            resultTracks = resultTracks.map((t, i) => i === mainIdx ? replaceTrackClips(t, tempClips) : t)
        }
    } else {
        // Group by desired destination track index (or specified non-main dest)
        const pendingMain = new Map<number, Clip[]>()
        const pendingOther: { prefIdx: number; kind: TrackKind; clip: Clip }[] = []

        for (const item of shifted) {
            const idx = targetTrack === null ? item.entry.trackIndex : destTrackIndex
            const tr = resultTracks[idx]
            if (tr === undefined) return p
            if (tr.kind === "main") {
                const list = pendingMain.get(idx) ?? []
                list.push(item.clip)
                pendingMain.set(idx, list)
            } else {
                pendingOther.push({ prefIdx: idx, kind: tr.kind, clip: item.clip })
            }
        }

        for (const [idx, list] of pendingMain) {
            const tr = resultTracks[idx]
            if (tr === undefined) return p
            const sortedIncoming = [...list].sort((a, b) => a.start - b.start)
            if (magnet) {
                const anchor = sortedIncoming[0]?.start ?? 0
                const merged = packFromZero(insertAtNearestCut(tr.clips, sortedIncoming, anchor))
                resultTracks = resultTracks.map((t, i) => i === idx ? replaceTrackClips(t, merged) : t)
            } else {
                const tempClips = [...tr.clips]
                let fits = true
                for (const c of sortedIncoming) {
                    if (hasOverlap(tempClips, c.start, c.duration)) {
                        fits = false
                        break
                    }
                    tempClips.push(c)
                }
                if (!fits) return p
                resultTracks = resultTracks.map((t, i) => i === idx ? replaceTrackClips(t, tempClips) : t)
            }
        }

        for (const item of pendingOther.sort((a, b) => a.clip.start - b.clip.start)) {
            resultTracks = placeOnFreeTrack(resultTracks, item.clip, item.kind, item.prefIdx)
        }
    }

    const cleaned = resultTracks.map((t, i) => {
        const orig = p.tracks[i]
        const nextTrack = replaceTrackClips(t, t.clips)
        if (resultTracks.length === p.tracks.length && orig !== undefined && sameTrackState(orig, nextTrack)) {
            return orig
        }
        return nextTrack
    })
    return withTracks(p, cleaned)
}

export function trimClip(
    p: Project,
    id: Id,
    edge: "start" | "end",
    at: number,
    magnet: boolean,
): Project {
    if (!Number.isFinite(at)) return p
    const found = findClip(p, id)
    if (found === null || found.track.locked) return p
    const { track, clip, trackIndex, index } = found
    const target = round(at)
    const src = findSource(p, clip.source)
    const hasSourceLimit = (clip.kind === "video" || clip.kind === "audio") && src !== undefined && src.duration > 0
    const prev = index > 0 ? track.clips[index - 1] : undefined
    const next = index < track.clips.length - 1 ? track.clips[index + 1] : undefined
    const isMainMagnet = track.kind === "main" && magnet

    if (edge === "end") {
        const minEnd = round(clip.start + MIN_CLIP)
        let maxEnd = Number.POSITIVE_INFINITY
        if (hasSourceLimit && src !== undefined) {
            maxEnd = Math.min(maxEnd, round(clip.start + (src.duration - clip.in) / clip.speed))
        }
        if (!isMainMagnet && next !== undefined) {
            maxEnd = Math.min(maxEnd, next.start)
        }
        if (maxEnd < minEnd - EPS) return p
        const newEnd = round(clamp(target, minEnd, Math.max(minEnd, maxEnd)))
        const newDur = round(newEnd - clip.start)
        const deltaDur = round(newDur - clip.duration)
        if (newDur < MIN_CLIP - EPS || Math.abs(deltaDur) < EPS) return p

        const updated = clampFadesAndAnims({ ...clip, duration: newDur }, newDur)
        const nextClips = track.clips.map((c, i) => {
            if (i === index) return updated
            if (isMainMagnet && i > index) return { ...c, start: round(Math.max(0, c.start + deltaDur)) }
            return c
        })
        const nextTrack = replaceTrackClips(track, nextClips)
        return withTracks(p, p.tracks.map((t, i) => i === trackIndex ? nextTrack : t))
    }

    const oldEnd = clipEnd(clip)
    const maxStart = round(oldEnd - MIN_CLIP)
    let minStart = 0
    if (!isMainMagnet && prev !== undefined) {
        minStart = Math.max(minStart, clipEnd(prev))
    }
    if (hasSourceLimit) {
        minStart = Math.max(minStart, round(clip.start - clip.in / clip.speed))
    }
    if (minStart > maxStart + EPS) return p
    const newStart = round(clamp(target, Math.min(minStart, maxStart), maxStart))
    const moved = round(newStart - clip.start)
    if (Math.abs(moved) < EPS) return p

    const newDur = round(clip.duration - moved)
    if (newDur < MIN_CLIP - EPS) return p
    const newIn = (clip.kind === "video" || clip.kind === "audio")
        ? round(Math.max(0, clip.in + moved * clip.speed))
        : clip.in
    const finalStart = isMainMagnet ? clip.start : newStart
    const deltaDur = round(newDur - clip.duration)

    let updated: Clip = { ...clip, start: finalStart, duration: newDur, in: newIn }
    if (clip.keys !== undefined) {
        const nextKeys: Partial<Record<KeyProperty, Key[]>> = {}
        for (const prop of KEY_PROPS) {
            const list = clip.keys[prop]
            if (list !== undefined && list.length > 0) {
                nextKeys[prop] = list.map(k => ({ ...k, at: round(k.at - moved) }))
            }
        }
        updated.keys = nextKeys
    }
    if (clip.words !== undefined) {
        updated.words = clip.words.map(w => ({
            at: round(w.at - moved),
            end: round(w.end - moved),
            text: w.text,
        }))
    }
    updated = clampFadesAndAnims(updated, newDur)

    const nextClips = track.clips.map((c, i) => {
        if (i === index) return updated
        if (isMainMagnet && i > index) return { ...c, start: round(Math.max(0, c.start + deltaDur)) }
        return c
    })
    const nextTrack = replaceTrackClips(track, nextClips)
    return withTracks(p, p.tracks.map((t, i) => i === trackIndex ? nextTrack : t))
}

const splitClipKeys = (
    c: Clip,
    leftDur: number,
    cutAt: number,
): { leftKeys: Partial<Record<KeyProperty, Key[]>>; rightKeys: Partial<Record<KeyProperty, Key[]>> } => {
    const leftKeys: Partial<Record<KeyProperty, Key[]>> = {}
    const rightKeys: Partial<Record<KeyProperty, Key[]>> = {}
    if (c.keys === undefined) return { leftKeys, rightKeys }
    for (const prop of KEY_PROPS) {
        const raw = c.keys[prop]
        if (raw === undefined || raw.length === 0) continue
        const sorted = sortKeys(raw)
        const cutVal = round(valueAt(c, prop, cutAt))
        const firstAfter = sorted.find(k => k.at > leftDur + EPS)
        const exact = sorted.find(k => Math.abs(k.at - leftDur) <= EPS)
        const leftList = sorted.filter(k => k.at < leftDur - EPS).map(cloneKey)
        const leftEase: Key["ease"] = exact !== undefined ? exact.ease : firstAfter !== undefined ? firstAfter.ease : "linear"
        leftList.push({ at: leftDur, value: cutVal, ease: leftEase })
        const rightList = sorted
            .filter(k => k.at > leftDur + EPS)
            .map(k => ({ at: round(k.at - leftDur), value: k.value, ease: k.ease }))
        rightList.unshift({ at: 0, value: cutVal, ease: "linear" })
        leftKeys[prop] = leftList
        rightKeys[prop] = rightList
    }
    return { leftKeys, rightKeys }
}

const splitOneClip = (c: Clip, cutAt: number): [Clip, Clip] | null => {
    const leftDur = round(cutAt - c.start)
    const rightDur = round(clipEnd(c) - cutAt)
    if (leftDur < MIN_CLIP - EPS || rightDur < MIN_CLIP - EPS) return null

    const leftBase = cloneClip(c, false)
    const rightBase = cloneClip(c, true)

    let left: Clip = {
        ...leftBase,
        start: c.start,
        duration: leftDur,
        fadeIn: round(Math.min(c.fadeIn, leftDur)),
        fadeOut: 0,
    }
    delete left.animOut
    if (c.animIn !== undefined) {
        left.animIn = { name: c.animIn.name, duration: round(Math.min(c.animIn.duration, leftDur)) }
    }

    const rightIn = (c.kind === "video" || c.kind === "audio") ? round(c.in + leftDur * c.speed) : c.in
    let right: Clip = {
        ...rightBase,
        start: cutAt,
        duration: rightDur,
        in: rightIn,
        fadeIn: 0,
        fadeOut: round(Math.min(c.fadeOut, rightDur)),
    }
    delete right.animIn
    delete right.transition
    if (c.animOut !== undefined) {
        right.animOut = { name: c.animOut.name, duration: round(Math.min(c.animOut.duration, rightDur)) }
    }

    if (c.keys !== undefined) {
        const { leftKeys, rightKeys } = splitClipKeys(c, leftDur, cutAt)
        left = Object.keys(leftKeys).length > 0 ? { ...left, keys: leftKeys } : withoutKeys(left)
        right = Object.keys(rightKeys).length > 0 ? { ...right, keys: rightKeys } : withoutKeys(right)
    }

    if (c.words !== undefined) {
        const leftWords = c.words
            .filter(w => w.at < leftDur - EPS)
            .map(w => ({ at: w.at, end: round(Math.min(w.end, leftDur)), text: w.text }))
        const rightWords = c.words
            .filter(w => w.end > leftDur + EPS)
            .map(w => ({ at: round(Math.max(0, w.at - leftDur)), end: round(w.end - leftDur), text: w.text }))
        left = leftWords.length > 0 ? { ...left, words: leftWords } : withoutWords(left)
        right = rightWords.length > 0 ? { ...right, words: rightWords } : withoutWords(right)
    }

    return [left, right]
}

export function splitClips(p: Project, ids: Id[] | null, at: number): Project {
    if (!Number.isFinite(at)) return p
    const cutAt = round(at)
    const idSet = ids === null ? null : new Set(ids)
    const nextTracks = p.tracks.map(track => {
        if (track.locked) return track
        let changed = false
        const out: Clip[] = []
        for (const c of track.clips) {
            if (idSet !== null && !idSet.has(c.id)) {
                out.push(c)
                continue
            }
            const parts = splitOneClip(c, cutAt)
            if (parts === null) {
                out.push(c)
            } else {
                changed = true
                out.push(parts[0], parts[1])
            }
        }
        return changed ? replaceTrackClips(track, out) : track
    })
    return withTracks(p, nextTracks)
}

export function deleteClips(p: Project, ids: Id[], magnet: boolean): Project {
    if (ids.length === 0) return p
    const wanted = new Set(ids)
    const nextTracks = p.tracks.map(track => {
        if (track.locked) return track
        const kept = track.clips.filter(c => !wanted.has(c.id))
        if (kept.length === track.clips.length) return track
        const packed = magnet && track.kind === "main" ? packFromZero(kept) : kept
        return replaceTrackClips(track, packed)
    })
    return withTracks(p, nextTracks)
}

export function duplicateClips(p: Project, ids: Id[]): { project: Project; ids: Id[] } {
    if (ids.length === 0) return { project: p, ids: [] }
    const wanted = new Set(ids)
    const grouped = new Map<number, Clip[]>()
    for (let i = 0; i < p.tracks.length; i++) {
        const track = p.tracks[i]
        if (track === undefined || track.locked) continue
        const matches = track.clips.filter(c => wanted.has(c.id))
        if (matches.length > 0) grouped.set(i, matches)
    }
    if (grouped.size === 0) return { project: p, ids: [] }

    let nextTracks = p.tracks
    const createdIds: Id[] = []
    for (const [trackIdx, originals] of grouped) {
        const track = nextTracks[trackIdx]
        if (track === undefined) continue
        const groupStart = Math.min(...originals.map(c => c.start))
        const groupEnd = Math.max(...originals.map(clipEnd))
        const shift = round(groupEnd - groupStart)
        const clones = originals.map(c => {
            const copy = withoutTransition(cloneClip(c, true))
            copy.start = round(c.start + shift)
            createdIds.push(copy.id)
            return copy
        })
        if (track.kind === "main") {
            const merged = insertAtNearestCut(track.clips, clones, groupEnd)
            nextTracks = nextTracks.map((t, i) => i === trackIdx ? replaceTrackClips(t, merged) : t)
        } else {
            for (const copy of clones) {
                nextTracks = placeOnFreeTrack(nextTracks, copy, track.kind, trackIdx)
            }
        }
    }
    return { project: withTracks(p, nextTracks), ids: createdIds }
}

export function pasteClips(p: Project, clips: Clip[], at: number): { project: Project; ids: Id[] } {
    if (clips.length === 0 || !Number.isFinite(at)) return { project: p, ids: [] }
    const minStart = Math.min(...clips.map(c => c.start))
    const baseAt = round(Math.max(0, at))
    let nextTracks = p.tracks
    const createdIds: Id[] = []

    for (const raw of clips) {
        const copy = withoutTransition(cloneClip(raw, true))
        copy.start = round(Math.max(0, baseAt + (raw.start - minStart)))
        copy.duration = round(Math.max(MIN_CLIP, copy.duration))
        createdIds.push(copy.id)

        const prefKind = preferredTrackKind(copy.kind)
        const prefIdx = nextTracks.findIndex(t => t.kind === prefKind && !t.locked)
        if (prefIdx !== -1) {
            const pref = nextTracks[prefIdx]
            if (pref !== undefined && !hasOverlap(pref.clips, copy.start, copy.duration)) {
                nextTracks = nextTracks.map((t, i) => i === prefIdx ? replaceTrackClips(t, [...t.clips, copy]) : t)
                continue
            }
        }
        nextTracks = placeOnFreeTrack(nextTracks, copy, fallbackTrackKind(copy.kind))
    }
    return { project: withTracks(p, nextTracks), ids: createdIds }
}

export function closeGaps(p: Project): Project {
    const nextTracks = p.tracks.map(track => {
        if (track.kind !== "main" || track.locked) return track
        const packed = packFromZero(track.clips)
        if (packed === track.clips) return track
        return replaceTrackClips(track, packed)
    })
    return withTracks(p, nextTracks)
}

export function setSpeed(p: Project, id: Id, speed: number, magnet: boolean): Project {
    if (!Number.isFinite(speed)) return p
    const found = findClip(p, id)
    if (found === null || found.track.locked) return p
    const { track, clip, trackIndex, index } = found
    const newSpeed = round(clamp(speed, 0.1, 10))
    if (Math.abs(newSpeed - clip.speed) < EPS) return p

    const desiredDur = round(Math.max(MIN_CLIP, (clip.duration * clip.speed) / newSpeed))
    const next = index < track.clips.length - 1 ? track.clips[index + 1] : undefined
    const isMainMagnet = track.kind === "main" && magnet
    let newDur = desiredDur
    if (!isMainMagnet && next !== undefined) {
        const maxDur = round(next.start - clip.start)
        if (newDur > maxDur) newDur = round(Math.max(MIN_CLIP, maxDur))
    }

    const ratio = clip.speed / newSpeed
    let updated: Clip = { ...clip, speed: newSpeed, duration: newDur }
    if (clip.keys !== undefined) {
        const nextKeys: Partial<Record<KeyProperty, Key[]>> = {}
        for (const prop of KEY_PROPS) {
            const list = clip.keys[prop]
            if (list !== undefined && list.length > 0) {
                nextKeys[prop] = list.map(k => ({ ...k, at: round(k.at * ratio) }))
            }
        }
        updated.keys = nextKeys
    }
    if (clip.words !== undefined) {
        updated.words = clip.words.map(w => ({
            at: round(w.at * ratio),
            end: round(w.end * ratio),
            text: w.text,
        }))
    }
    updated = clampFadesAndAnims(updated, newDur)

    const deltaDur = round(newDur - clip.duration)
    const nextClips = track.clips.map((c, i) => {
        if (i === index) return updated
        if (isMainMagnet && i > index) return { ...c, start: round(Math.max(0, c.start + deltaDur)) }
        return c
    })
    const nextTrack = replaceTrackClips(track, nextClips)
    return withTracks(p, p.tracks.map((t, i) => i === trackIndex ? nextTrack : t))
}

export function updateClips(
    p: Project,
    ids: Id[],
    change: Partial<Clip> | ((c: Clip) => Partial<Clip>),
): Project {
    if (ids.length === 0) return p
    const wanted = new Set(ids)
    const nextTracks = p.tracks.map(track => {
        if (track.locked) return track
        let changed = false
        const out = track.clips.map(clip => {
            if (!wanted.has(clip.id)) return clip
            const patch = typeof change === "function" ? change(clip) : change
            const entries = Object.entries(patch) as [keyof Clip, Clip[keyof Clip]][]
            if (entries.length === 0) return clip
            let clipChanged = false
            const merged = { ...clip } as Record<string, unknown>
            for (const [k, v] of entries) {
                if (k === "id" || k === "start" || k === "duration") continue
                if (!Object.is(merged[k], v)) {
                    merged[k] = v
                    clipChanged = true
                }
            }
            if (!clipChanged) return clip
            changed = true
            return merged as unknown as Clip
        })
        return changed ? replaceTrackClips(track, out) : track
    })
    return withTracks(p, nextTracks)
}

export function setKey(
    p: Project,
    id: Id,
    prop: KeyProperty,
    at: number,
    value: number,
    ease?: Key["ease"],
): Project {
    if (!Number.isFinite(at) || !Number.isFinite(value)) return p
    const found = findClip(p, id)
    if (found === null || found.track.locked) return p
    const { track, clip, trackIndex, index } = found
    const t = round(clamp(at, 0, clip.duration))
    const [lo, hi] = KEY_LIMITS[prop]
    const v = round(clamp(value, lo, hi))
    const existing = clip.keys?.[prop] ?? []

    let matchIdx = -1
    let bestDist = KEY_SAME_EPS
    for (let i = 0; i < existing.length; i++) {
        const item = existing[i]
        if (item === undefined) continue
        const dist = Math.abs(item.at - t)
        if (dist <= bestDist) {
            bestDist = dist
            matchIdx = i
        }
    }

    const match = matchIdx === -1 ? undefined : existing[matchIdx]
    const nextEase: Key["ease"] = ease ?? (match !== undefined ? match.ease : "linear")
    if (match !== undefined && match.at === t && match.value === v && match.ease === nextEase) return p

    const nextKey: Key = { at: t, value: v, ease: nextEase }
    const nextList = matchIdx === -1
        ? sortKeys([...existing, nextKey])
        : sortKeys(existing.map((k, i) => i === matchIdx ? nextKey : k))
    const updated: Clip = { ...clip, keys: { ...clip.keys, [prop]: nextList } }
    const nextTrack = { ...track, clips: track.clips.map((c, i) => i === index ? updated : c) }
    return withTracks(p, p.tracks.map((tr, i) => i === trackIndex ? nextTrack : tr))
}

export function removeKey(p: Project, id: Id, prop: KeyProperty, at: number): Project {
    if (!Number.isFinite(at)) return p
    const found = findClip(p, id)
    if (found === null || found.track.locked) return p
    const { track, clip, trackIndex, index } = found
    const existing = clip.keys?.[prop]
    if (existing === undefined || existing.length === 0) return p

    let matchIdx = -1
    let bestDist = KEY_SAME_EPS
    for (let i = 0; i < existing.length; i++) {
        const item = existing[i]
        if (item === undefined) continue
        const dist = Math.abs(item.at - at)
        if (dist <= bestDist) {
            bestDist = dist
            matchIdx = i
        }
    }
    if (matchIdx === -1) return p

    const nextList = existing.filter((_, i) => i !== matchIdx)
    const nextKeys: Partial<Record<KeyProperty, Key[]>> = { ...clip.keys }
    if (nextList.length === 0) {
        delete nextKeys[prop]
    } else {
        nextKeys[prop] = nextList
    }
    const updated = Object.keys(nextKeys).length === 0 ? withoutKeys(clip) : { ...clip, keys: nextKeys }
    const nextTrack = { ...track, clips: track.clips.map((c, i) => i === index ? updated : c) }
    return withTracks(p, p.tracks.map((tr, i) => i === trackIndex ? nextTrack : tr))
}

export function valueAt(c: Clip, prop: KeyProperty, atTimeline: number): number {
    const raw = c.keys?.[prop]
    if (raw === undefined || raw.length === 0) return plainValue(c, prop)
    const list = sortKeys(raw)
    const first = list[0]
    const last = list[list.length - 1]
    if (first === undefined || last === undefined) return plainValue(c, prop)
    const local = atTimeline - c.start
    if (list.length === 1 || local <= first.at) return first.value
    if (local >= last.at) return last.value

    for (let i = 0; i < list.length - 1; i++) {
        const a = list[i]
        const b = list[i + 1]
        if (a === undefined || b === undefined) continue
        if (local >= a.at && local <= b.at) {
            const span = b.at - a.at
            if (span <= 0) return b.value
            const t = clamp((local - a.at) / span, 0, 1)
            return a.value + (b.value - a.value) * applyEase(t, b.ease)
        }
    }
    return last.value
}

export function detachAudio(p: Project, id: Id): Project {
    const found = findClip(p, id)
    if (found === null || found.track.locked) return p
    const { track, clip, trackIndex, index } = found
    if (clip.kind !== "video" || clip.source === undefined) return p
    const src = findSource(p, clip.source)
    if (src === undefined || !src.hasAudio) return p

    const mutedClip: Clip = { ...clip, muted: true }
    const audioClip: Clip = {
        id: newId(),
        kind: "audio",
        source: clip.source,
        name: clip.name,
        start: clip.start,
        duration: clip.duration,
        in: clip.in,
        speed: clip.speed,
        volume: clip.volume,
        fadeIn: clip.fadeIn,
        fadeOut: clip.fadeOut,
        opacity: 1,
        transform: { x: 0, y: 0, scale: 1, rotation: 0 },
        fit: "contain",
    }
    if (clip.keys?.volume !== undefined && clip.keys.volume.length > 0) {
        audioClip.keys = { volume: clip.keys.volume.map(cloneKey) }
    }

    const mutedTracks = p.tracks.map((tr, i) =>
        i === trackIndex ? { ...tr, clips: track.clips.map((c, j) => j === index ? mutedClip : c) } : tr,
    )
    return withTracks(p, placeOnFreeTrack(mutedTracks, audioClip, "audio"))
}

export function setTrack(
    p: Project,
    id: Id,
    change: Partial<Pick<Track, "muted" | "hidden" | "locked">>,
): Project {
    const idx = p.tracks.findIndex(t => t.id === id)
    if (idx === -1) return p
    const track = p.tracks[idx]
    if (track === undefined) return p
    const next: Track = { ...track }
    let changed = false
    if ("muted" in change && change.muted !== track.muted) {
        next.muted = change.muted
        changed = true
    }
    if ("hidden" in change && change.hidden !== track.hidden) {
        next.hidden = change.hidden
        changed = true
    }
    if ("locked" in change && change.locked !== track.locked) {
        next.locked = change.locked
        changed = true
    }
    if (!changed) return p
    return withTracks(p, p.tracks.map((t, i) => i === idx ? next : t))
}

export function removeEmptyTracks(p: Project): Project {
    const nextTracks = p.tracks.filter(t => t.kind === "main" || t.locked === true || t.clips.length > 0)
    return withTracks(p, nextTracks)
}

export function setTransition(p: Project, id: Id, t: Transition | null): Project {
    const found = findClip(p, id)
    if (found === null || found.track.locked) return p
    const { track, clip, trackIndex, index } = found
    if (t === null) {
        if (clip.transition === undefined) return p
        const nextTrack = { ...track, clips: track.clips.map((c, i) => i === index ? withoutTransition(c) : c) }
        return withTracks(p, p.tracks.map((tr, i) => i === trackIndex ? nextTrack : tr))
    }
    if (index === 0 || !Number.isFinite(t.duration) || t.duration <= 0) return p
    const prev = track.clips[index - 1]
    if (prev === undefined || Math.abs(clipEnd(prev) - clip.start) > TOUCH_EPS) return p
    const maxDur = round(Math.min(prev.duration, clip.duration) / 2)
    const dur = round(Math.min(t.duration, maxDur))
    if (dur <= 0) return p
    if (clip.transition !== undefined && clip.transition.name === t.name && Math.abs(clip.transition.duration - dur) < EPS) {
        return p
    }
    const updated: Clip = { ...clip, transition: { name: t.name, duration: dur } }
    const nextTrack = { ...track, clips: track.clips.map((c, i) => i === index ? updated : c) }
    return withTracks(p, p.tracks.map((tr, i) => i === trackIndex ? nextTrack : tr))
}

export function snapPoints(p: Project, except: Id[], playhead: number): number[] {
    const skip = new Set(except)
    const set = new Set<number>([0])
    if (Number.isFinite(playhead) && playhead >= 0) set.add(round(playhead))
    for (const m of p.markers) {
        if (Number.isFinite(m.at) && m.at >= 0) set.add(round(m.at))
    }
    for (const track of p.tracks) {
        for (const clip of track.clips) {
            if (skip.has(clip.id)) continue
            set.add(round(clip.start))
            set.add(clipEnd(clip))
        }
    }
    return [...set].sort((a, b) => a - b)
}

export function snap(t: number, points: number[], tolerance: number): number {
    if (!Number.isFinite(t) || !Number.isFinite(tolerance) || tolerance <= 0) return t
    let best = t
    let bestDist = tolerance + EPS
    for (const pt of points) {
        if (!Number.isFinite(pt)) continue
        const dist = Math.abs(pt - t)
        if (dist < bestDist) {
            bestDist = dist
            best = pt
        }
    }
    return best
}

// --- Validation helpers for checkProject ---

const isRecord = (x: unknown): x is Record<string, unknown> =>
    typeof x === "object" && x !== null && !Array.isArray(x)

const isOneOf = <T extends string>(v: unknown, allowed: readonly T[]): v is T =>
    typeof v === "string" && (allowed as readonly string[]).includes(v)

const reqString = (obj: Record<string, unknown>, key: string, label: string, nonEmpty = false): string => {
    const v = obj[key]
    if (typeof v !== "string" || (nonEmpty && v.length === 0)) {
        throw new Error(`Invalid project: ${label} must be a ${nonEmpty ? "non-empty " : ""}string`)
    }
    return v
}

const reqBool = (obj: Record<string, unknown>, key: string, label: string): boolean => {
    const v = obj[key]
    if (typeof v !== "boolean") throw new Error(`Invalid project: ${label} must be a boolean`)
    return v
}

const optBool = (obj: Record<string, unknown>, key: string, label: string): boolean | undefined => {
    const v = obj[key]
    if (v === undefined) return undefined
    if (typeof v !== "boolean") throw new Error(`Invalid project: ${label} must be a boolean`)
    return v
}

const reqFinite = (obj: Record<string, unknown>, key: string, label: string): number => {
    const v = obj[key]
    if (typeof v !== "number" || !Number.isFinite(v)) {
        throw new Error(`Invalid project: ${label} must be a finite number`)
    }
    return v
}

const checkSource = (raw: unknown, idx: number): Source => {
    if (!isRecord(raw)) throw new Error(`Invalid project: source ${idx} must be an object`)
    const id = reqString(raw, "id", `source[${idx}].id`, true)
    const kind = raw.kind
    if (!isOneOf(kind, SOURCE_KINDS)) throw new Error(`Invalid project: source[${idx}].kind is invalid`)
    const name = reqString(raw, "name", `source[${idx}].name`)
    const path = reqString(raw, "path", `source[${idx}].path`)
    const duration = kind === "image" ? 0 : round(clamp(reqFinite(raw, "duration", `source[${idx}].duration`), 0, MAX_DURATION))
    const width = Math.round(clamp(reqFinite(raw, "width", `source[${idx}].width`), 0, 16384))
    const height = Math.round(clamp(reqFinite(raw, "height", `source[${idx}].height`), 0, 16384))
    const fps = round(clamp(reqFinite(raw, "fps", `source[${idx}].fps`), 0, 240))
    const hasAudio = reqBool(raw, "hasAudio", `source[${idx}].hasAudio`)
    const size = Math.round(clamp(reqFinite(raw, "size", `source[${idx}].size`), 0, Number.MAX_SAFE_INTEGER))
    return { id, kind, name, path, duration, width, height, fps, hasAudio, size }
}

const checkCrop = (raw: unknown, label: string): Crop => {
    if (!isRecord(raw)) throw new Error(`Invalid project: ${label} must be an object`)
    return {
        left: clamp(reqFinite(raw, "left", `${label}.left`), 0, 0.95),
        top: clamp(reqFinite(raw, "top", `${label}.top`), 0, 0.95),
        right: clamp(reqFinite(raw, "right", `${label}.right`), 0, 0.95),
        bottom: clamp(reqFinite(raw, "bottom", `${label}.bottom`), 0, 0.95),
    }
}

const checkColour = (raw: unknown, label: string): Partial<Colour> => {
    if (!isRecord(raw)) throw new Error(`Invalid project: ${label} must be an object`)
    const out: Partial<Colour> = {}
    for (const k of SIGNED_COLOUR_KEYS) {
        if (raw[k] !== undefined) out[k] = clamp(reqFinite(raw, k, `${label}.${k}`), -1, 1)
    }
    for (const k of UNSIGNED_COLOUR_KEYS) {
        if (raw[k] !== undefined) out[k] = clamp(reqFinite(raw, k, `${label}.${k}`), 0, 1)
    }
    return out
}

const checkFilter = (raw: unknown, label: string): { id: string; strength: number } => {
    if (!isRecord(raw)) throw new Error(`Invalid project: ${label} must be an object`)
    return { id: reqString(raw, "id", `${label}.id`, true), strength: clamp(reqFinite(raw, "strength", `${label}.strength`), 0, 1) }
}
export const MAX_AREAS = 8
const checkAreas = (raw: unknown, label: string): Area[] => {
    if (!Array.isArray(raw) || raw.length > MAX_AREAS) throw new Error(`Invalid project: ${label} must be a list of at most ${MAX_AREAS}`)
    return raw.map((a: unknown, i) => {
        const at = `${label}[${i}]`
        if (!isRecord(a) || (a.shape !== "ellipse" && a.shape !== "rectangle")) throw new Error(`Invalid project: ${at} is invalid`)
        const n = (key: string, min: number, max: number): number => clamp(reqFinite(a, key, `${at}.${key}`), min, max)
        return {
            id: reqString(a, "id", `${at}.id`, true), shape: a.shape, x: n("x", -1, 2), y: n("y", -1, 2), width: n("width", .01, 3), height: n("height", .01, 3), feather: n("feather", 0, 1),
            ...(a.outside === true && { outside: true }), ...(a.cut === true && { cut: true }), colour: checkColour(a.colour, `${at}.colour`), ...(a.filter !== undefined && { filter: checkFilter(a.filter, `${at}.filter`) }),
        }
    })
}
const checkChroma = (raw: unknown, label: string): ChromaKey => {
    if (!isRecord(raw)) throw new Error(`Invalid project: ${label} must be an object`)
    return {
        colour: reqString(raw, "colour", `${label}.colour`, true),
        tolerance: clamp(reqFinite(raw, "tolerance", `${label}.tolerance`), 0, 1),
        softness: clamp(reqFinite(raw, "softness", `${label}.softness`), 0, 1),
    }
}

const checkAnimation = (raw: unknown, maxDur: number, label: string): Animation => {
    if (!isRecord(raw)) throw new Error(`Invalid project: ${label} must be an object`)
    if (!isOneOf(raw.name, ANIM_NAMES)) throw new Error(`Invalid project: ${label}.name is invalid`)
    return { name: raw.name, duration: round(clamp(reqFinite(raw, "duration", `${label}.duration`), 0, maxDur)) }
}

const checkTransition = (raw: unknown, label: string): Transition => {
    if (!isRecord(raw)) throw new Error(`Invalid project: ${label} must be an object`)
    if (!isOneOf(raw.name, TRANSITION_NAMES)) throw new Error(`Invalid project: ${label}.name is invalid`)
    return { name: raw.name, duration: round(clamp(reqFinite(raw, "duration", `${label}.duration`), 0, MAX_DURATION)) }
}

const checkKeys = (raw: unknown, dur: number, label: string): Partial<Record<KeyProperty, Key[]>> => {
    if (!isRecord(raw)) throw new Error(`Invalid project: ${label} must be an object`)
    const out: Partial<Record<KeyProperty, Key[]>> = {}
    for (const prop of KEY_PROPS) {
        const list = raw[prop]
        if (list === undefined) continue
        if (!Array.isArray(list)) throw new Error(`Invalid project: ${label}.${prop} must be an array`)
        const [lo, hi] = KEY_LIMITS[prop]
        const checked = list.map((item, i) => {
            if (!isRecord(item)) throw new Error(`Invalid project: ${label}.${prop}[${i}] must be an object`)
            if (!isOneOf(item.ease, EASE_NAMES)) throw new Error(`Invalid project: ${label}.${prop}[${i}].ease is invalid`)
            return {
                at: round(clamp(reqFinite(item, "at", `${label}.${prop}[${i}].at`), 0, dur)),
                value: round(clamp(reqFinite(item, "value", `${label}.${prop}[${i}].value`), lo, hi)),
                ease: item.ease,
            }
        })
        if (checked.length > 0) out[prop] = sortKeys(checked)
    }
    return out
}

const checkTextStyle = (raw: unknown, label: string): TextStyle => {
    if (!isRecord(raw)) throw new Error(`Invalid project: ${label} must be an object`)
    if (!isOneOf(raw.align, ALIGN_NAMES)) throw new Error(`Invalid project: ${label}.align is invalid`)

    let outline: TextStyle["outline"] = null
    if (raw.outline !== null && raw.outline !== undefined) {
        if (!isRecord(raw.outline)) throw new Error(`Invalid project: ${label}.outline must be an object or null`)
        outline = {
            colour: reqString(raw.outline, "colour", `${label}.outline.colour`),
            width: clamp(reqFinite(raw.outline, "width", `${label}.outline.width`), 0, 1),
        }
    }

    let shadow: TextStyle["shadow"] = null
    if (raw.shadow !== null && raw.shadow !== undefined) {
        if (!isRecord(raw.shadow)) throw new Error(`Invalid project: ${label}.shadow must be an object or null`)
        shadow = {
            colour: reqString(raw.shadow, "colour", `${label}.shadow.colour`),
            blur: clamp(reqFinite(raw.shadow, "blur", `${label}.shadow.blur`), 0, 2),
            x: clamp(reqFinite(raw.shadow, "x", `${label}.shadow.x`), -2, 2),
            y: clamp(reqFinite(raw.shadow, "y", `${label}.shadow.y`), -2, 2),
        }
    }

    let box: TextStyle["box"] = null
    if (raw.box !== null && raw.box !== undefined) {
        if (!isRecord(raw.box)) throw new Error(`Invalid project: ${label}.box must be an object or null`)
        box = {
            colour: reqString(raw.box, "colour", `${label}.box.colour`),
            padding: clamp(reqFinite(raw.box, "padding", `${label}.box.padding`), 0, 2),
            radius: clamp(reqFinite(raw.box, "radius", `${label}.box.radius`), 0, 2),
        }
    }

    return {
        content: reqString(raw, "content", `${label}.content`),
        font: reqString(raw, "font", `${label}.font`),
        size: clamp(reqFinite(raw, "size", `${label}.size`), 0.01, 0.5),
        colour: reqString(raw, "colour", `${label}.colour`),
        bold: reqBool(raw, "bold", `${label}.bold`),
        italic: reqBool(raw, "italic", `${label}.italic`),
        align: raw.align,
        lineHeight: clamp(reqFinite(raw, "lineHeight", `${label}.lineHeight`), 0.5, 5),
        letterSpacing: clamp(reqFinite(raw, "letterSpacing", `${label}.letterSpacing`), -1, 5),
        outline,
        shadow,
        box,
        maxWidth: clamp(reqFinite(raw, "maxWidth", `${label}.maxWidth`), 0.05, 1),
    }
}

const checkWords = (raw: unknown, label: string): Word[] => {
    if (!Array.isArray(raw)) throw new Error(`Invalid project: ${label} must be an array`)
    return raw.map((item, i) => {
        if (!isRecord(item)) throw new Error(`Invalid project: ${label}[${i}] must be an object`)
        const at = round(clamp(reqFinite(item, "at", `${label}[${i}].at`), 0, MAX_DURATION))
        const end = round(clamp(reqFinite(item, "end", `${label}[${i}].end`), at, MAX_DURATION))
        const text = reqString(item, "text", `${label}[${i}].text`)
        return { at, end, text }
    })
}

const checkClip = (
    raw: unknown,
    sourceMap: Map<Id, Source>,
    label: string,
    seenIds: Set<Id>,
): Clip | null => {
    if (!isRecord(raw)) throw new Error(`Invalid project: ${label} must be an object`)
    let id = reqString(raw, "id", `${label}.id`, true)
    const kind = raw.kind
    if (!isOneOf(kind, CLIP_KINDS)) throw new Error(`Invalid project: ${label}.kind is invalid`)
    const name = reqString(raw, "name", `${label}.name`)

    let sourceId: Id | undefined
    if (kind === "video" || kind === "image" || kind === "audio") {
        sourceId = reqString(raw, "source", `${label}.source`, true)
        if (!sourceMap.has(sourceId)) return null
    } else if (raw.source !== undefined) {
        sourceId = reqString(raw, "source", `${label}.source`, true)
        if (!sourceMap.has(sourceId)) return null
    }

    const start = round(clamp(reqFinite(raw, "start", `${label}.start`), 0, MAX_DURATION))
    const duration = round(clamp(reqFinite(raw, "duration", `${label}.duration`), MIN_CLIP, MAX_DURATION))
    let clipIn = round(clamp(reqFinite(raw, "in", `${label}.in`), 0, MAX_DURATION))
    const speed = round(clamp(reqFinite(raw, "speed", `${label}.speed`), 0.1, 10))
    const volume = round(clamp(reqFinite(raw, "volume", `${label}.volume`), 0, 2))
    const fadeIn = round(clamp(reqFinite(raw, "fadeIn", `${label}.fadeIn`), 0, duration))
    const fadeOut = round(clamp(reqFinite(raw, "fadeOut", `${label}.fadeOut`), 0, duration))
    const opacity = round(clamp(reqFinite(raw, "opacity", `${label}.opacity`), 0, 1))
    const fit = raw.fit
    if (fit !== "contain" && fit !== "cover") throw new Error(`Invalid project: ${label}.fit must be "contain" or "cover"`)

    const src = sourceId !== undefined ? sourceMap.get(sourceId) : undefined
    if ((kind === "video" || kind === "audio") && src !== undefined && src.duration >= MIN_CLIP) {
        clipIn = round(clamp(clipIn, 0, Math.max(0, src.duration - MIN_CLIP)))
    }

    if (!isRecord(raw.transform)) throw new Error(`Invalid project: ${label}.transform must be an object`)
    const transform: Clip["transform"] = {
        x: round(clamp(reqFinite(raw.transform, "x", `${label}.transform.x`), KEY_LIMITS.x[0], KEY_LIMITS.x[1])),
        y: round(clamp(reqFinite(raw.transform, "y", `${label}.transform.y`), KEY_LIMITS.y[0], KEY_LIMITS.y[1])),
        scale: round(clamp(reqFinite(raw.transform, "scale", `${label}.transform.scale`), KEY_LIMITS.scale[0], KEY_LIMITS.scale[1])),
        rotation: round(clamp(reqFinite(raw.transform, "rotation", `${label}.transform.rotation`), KEY_LIMITS.rotation[0], KEY_LIMITS.rotation[1])),
    }
    const flipX = optBool(raw.transform, "flipX", `${label}.transform.flipX`)
    const flipY = optBool(raw.transform, "flipY", `${label}.transform.flipY`)
    if (flipX !== undefined) transform.flipX = flipX
    if (flipY !== undefined) transform.flipY = flipY

    while (seenIds.has(id)) id = newId()
    seenIds.add(id)

    const clip: Clip = { id, kind, name, start, duration, in: clipIn, speed, volume, fadeIn, fadeOut, opacity, transform, fit }
    if (sourceId !== undefined) clip.source = sourceId
    const muted = optBool(raw, "muted", `${label}.muted`)
    const blurBack = optBool(raw, "blurBack", `${label}.blurBack`)
    const caption = optBool(raw, "caption", `${label}.caption`)
    if (muted !== undefined) clip.muted = muted
    if (blurBack !== undefined) clip.blurBack = blurBack
    if (caption !== undefined) clip.caption = caption
    if (raw.pitch === true) clip.pitch = true
    if (raw.duck !== undefined) clip.duck = clamp(reqFinite(raw, "duck", `${label}.duck`), 0, 1)
    if (raw.clean !== undefined) clip.clean = clamp(reqFinite(raw, "clean", `${label}.clean`), 0, 1)
    if (raw.crop !== undefined) clip.crop = checkCrop(raw.crop, `${label}.crop`)
    if (raw.blend !== undefined) {
        if (!isOneOf(raw.blend, BLEND_MODES)) throw new Error(`Invalid project: ${label}.blend is invalid`)
        clip.blend = raw.blend
    }
    if (raw.colour !== undefined) clip.colour = checkColour(raw.colour, `${label}.colour`)
    if (raw.filter !== undefined) {
        clip.filter = checkFilter(raw.filter, `${label}.filter`)
    }
    if (raw.chroma !== undefined) clip.chroma = checkChroma(raw.chroma, `${label}.chroma`)
    if (raw.areas !== undefined) clip.areas = checkAreas(raw.areas, `${label}.areas`)
    if (raw.animIn !== undefined) clip.animIn = checkAnimation(raw.animIn, duration, `${label}.animIn`)
    if (raw.animOut !== undefined) clip.animOut = checkAnimation(raw.animOut, duration, `${label}.animOut`)
    if (raw.transition !== undefined) clip.transition = checkTransition(raw.transition, `${label}.transition`)
    if (raw.keys !== undefined) {
        const checkedKeys = checkKeys(raw.keys, duration, `${label}.keys`)
        if (Object.keys(checkedKeys).length > 0) clip.keys = checkedKeys
    }
    if (raw.text !== undefined) clip.text = checkTextStyle(raw.text, `${label}.text`)
    if (raw.words !== undefined) clip.words = checkWords(raw.words, `${label}.words`)
    return clip
}

const repairTrackClips = (clips: Clip[]): Clip[] => {
    const sorted = sortClips(clips)
    let cursor = 0
    const out = sorted.map((c, i) => {
        if (i === 0) {
            cursor = clipEnd(c)
            return c
        }
        if (c.start < cursor - EPS) {
            const shifted: Clip = { ...c, start: round(cursor) }
            cursor = clipEnd(shifted)
            return shifted
        }
        cursor = clipEnd(c)
        return c
    })
    return cleanTrackTransitions(out)
}

export function checkProject(x: unknown): Project {
    if (!isRecord(x)) throw new Error("Invalid project: expected an object")
    if (x.app !== "vidiem") throw new Error("Invalid project: app must be \"vidiem\"")
    if (x.format !== 1) throw new Error("Invalid project: format must be 1")

    const id = reqString(x, "id", "id", true)
    const name = reqString(x, "name", "name")
    const width = Math.round(clamp(reqFinite(x, "width", "width"), 16, 16384))
    const height = Math.round(clamp(reqFinite(x, "height", "height"), 16, 16384))
    const fps = round(clamp(reqFinite(x, "fps", "fps"), 1, 240))
    const background = reqString(x, "background", "background")
    const changed = Math.round(clamp(reqFinite(x, "changed", "changed"), 0, Number.MAX_SAFE_INTEGER))

    if (!Array.isArray(x.sources)) throw new Error("Invalid project: sources must be an array")
    const sources: Source[] = []
    const sourceMap = new Map<Id, Source>()
    for (let i = 0; i < x.sources.length; i++) {
        const s = checkSource(x.sources[i], i)
        if (!sourceMap.has(s.id)) {
            sourceMap.set(s.id, s)
            sources.push(s)
        }
    }

    if (!Array.isArray(x.tracks)) throw new Error("Invalid project: tracks must be an array")
    if (x.tracks.length > MAX_TRACKS) {
        throw new Error(`Invalid project: too many tracks (maximum is ${MAX_TRACKS})`)
    }

    let totalRawClips = 0
    for (let i = 0; i < x.tracks.length; i++) {
        const tr = x.tracks[i]
        if (!isRecord(tr)) throw new Error(`Invalid project: track[${i}] must be an object`)
        if (!Array.isArray(tr.clips)) throw new Error(`Invalid project: track[${i}].clips must be an array`)
        totalRawClips += tr.clips.length
        if (totalRawClips > MAX_CLIPS) {
            throw new Error(`Invalid project: too many clips (maximum is ${MAX_CLIPS})`)
        }
    }

    const seenClipIds = new Set<Id>()
    const seenTrackIds = new Set<Id>()
    const tracks: Track[] = []
    let hasMain = false

    for (let i = 0; i < x.tracks.length; i++) {
        const rawTrack = x.tracks[i]
        if (!isRecord(rawTrack)) throw new Error(`Invalid project: track[${i}] must be an object`)
        let trackId = reqString(rawTrack, "id", `track[${i}].id`, true)
        while (seenTrackIds.has(trackId)) trackId = newId()
        seenTrackIds.add(trackId)
        const kind = rawTrack.kind
        if (!isOneOf(kind, TRACK_KINDS)) throw new Error(`Invalid project: track[${i}].kind is invalid`)
        if (kind === "main") hasMain = true
        const rawClips = rawTrack.clips as unknown[]
        const validClips: Clip[] = []
        for (let j = 0; j < rawClips.length; j++) {
            const checked = checkClip(rawClips[j], sourceMap, `track[${i}].clips[${j}]`, seenClipIds)
            if (checked !== null) validClips.push(checked)
        }
        const track: Track = { id: trackId, kind, clips: repairTrackClips(validClips) }
        const muted = optBool(rawTrack, "muted", `track[${i}].muted`)
        const hidden = optBool(rawTrack, "hidden", `track[${i}].hidden`)
        const locked = optBool(rawTrack, "locked", `track[${i}].locked`)
        if (muted !== undefined) track.muted = muted
        if (hidden !== undefined) track.hidden = hidden
        if (locked !== undefined) track.locked = locked
        tracks.push(track)
    }

    if (!hasMain) throw new Error("Invalid project: missing main track")

    if (!Array.isArray(x.markers)) throw new Error("Invalid project: markers must be an array")
    const markers = x.markers.map((m, i) => {
        if (!isRecord(m)) throw new Error(`Invalid project: marker[${i}] must be an object`)
        return {
            at: round(clamp(reqFinite(m, "at", `marker[${i}].at`), 0, MAX_DURATION)),
            name: reqString(m, "name", `marker[${i}].name`),
        }
    }).sort((a, b) => a.at - b.at)

    return {
        app: "vidiem",
        format: 1,
        id,
        name,
        width,
        height,
        fps,
        background,
        sources,
        tracks,
        markers,
        changed,
    }
}
