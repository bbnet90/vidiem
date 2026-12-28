// Timeline editor view: virtualized clip rendering, ruler, scrubbing, move/trim/fade drags, blade, transitions and drop target.
// Lucide icons used: film, layers, type, music, volume-2, volume-x, eye, eye-off, lock, unlock, arrow-left-right
import { findClip, moveClips, setTrack, snap, snapPoints, splitClips, trimClip, updateClips } from "../edit"
import { t } from "../i18n"
import { PEAKS, soundPeaks, thumbnail } from "../media"
import type { Player } from "../player"
import type { Store } from "../store"
import { clipEnd, round, sourceTime, type Clip, type Id, type Project, type Source, type Track, type TrackKind } from "../types"
import { icon } from "./dom"

export interface TimelineActions {
    openTransition(clipId: Id): void
    menu(e: MouseEvent, clipId: Id): void
    dropSource(sourceId: Id, at: number, trackId: Id | null): void
}

export interface TimelineHandle {
    fit(): void
    zoomBy(factor: number, aroundTime?: number): void
    reveal(time: number): void
}

interface TrackRow {
    track: Track
    top: number
    height: number
    headEl: HTMLElement
    laneEl: HTMLElement
    muteBtn: HTMLButtonElement | null
    hideBtn: HTMLButtonElement | null
    lockBtn: HTMLButtonElement
    hintEl: HTMLElement | null
}

interface ClipView {
    id: Id
    el: HTMLElement
    canvas: HTMLCanvasElement | null
    nameEl: HTMLElement
    speedEl: HTMLElement
    mutedEl: HTMLElement
    keysEl: HTMLElement
    fadeInEl: HTMLElement
    fadeInHandle: HTMLElement
    fadeOutEl: HTMLElement
    fadeOutHandle: HTMLElement
    trimStartEl: HTMLElement
    trimEndEl: HTMLElement
    canvasKey: string
    clip: Clip
    track: Track
    rowTop: number
    rowHeight: number
}

interface TransitionView {
    laterId: Id
    btn: HTMLButtonElement
}

interface Palette {
    bg: string
    surface: string
    raised: string
    line: string
    text: string
    muted: string
    accent: string
    onAccent: string
}

type MoveTarget = Id | "new-overlay" | "new-audio" | null

interface MoveDrag {
    kind: "move"
    pointerId: number
    startClientX: number
    startClientY: number
    lastClientX: number
    lastClientY: number
    startStageX: number
    started: boolean
    clickedId: Id
    wasSelected: boolean
    additive: boolean
    movingIds: Id[]
    originClips: Clip[]
    originTrackById: Map<Id, Track>
    minStart: number
    maxEnd: number
    points: number[]
    delta: number
    targetTrack: MoveTarget
    indicatorY: number | null
}

interface TrimDrag {
    kind: "trim"
    pointerId: number
    lastClientX: number
    lastClientY: number
    clipId: Id
    edge: "start" | "end"
    originClip: Clip
    points: number[]
    previewProject: Project
    previewClip: Clip
}

interface FadeDrag {
    kind: "fade"
    pointerId: number
    lastClientX: number
    lastClientY: number
    clipId: Id
    edge: "in" | "out"
    originClip: Clip
    value: number
}

interface MarqueeDrag {
    kind: "marquee"
    pointerId: number
    startStageX: number
    startStageY: number
    lastClientX: number
    lastClientY: number
    additive: boolean
    initialSelection: Set<Id>
    lastSelectionKey: string
}

interface RulerDrag {
    kind: "ruler"
    pointerId: number
    lastClientX: number
    lastClientY: number
    raf: number
    pendingTime: number | null
}

interface PanDrag {
    kind: "pan"
    pointerId: number
    startClientX: number
    startClientY: number
    startScrollLeft: number
    startScrollTop: number
}

type ActiveDrag = MoveDrag | TrimDrag | FadeDrag | MarqueeDrag | RulerDrag | PanDrag

const HEAD_WIDTH = 120
const RULER_HEIGHT = 28
const MIN_ZOOM = 2
const MAX_ZOOM = 2000
const SNAP_PX = 8
const VIEW_MARGIN_PX = 240
const TOUCH_EPS = 0.01
const SEAM_ZONE_PX = 7
const AUTO_SCROLL_EDGE = 40
const AUTO_SCROLL_MAX = 18
const DRAG_THRESHOLD_PX = 3
const RULER_STEPS = [0.1, 0.2, 0.5, 1, 2, 5, 10, 15, 30, 60, 120, 300, 600, 1200, 3600]

const clamp = (v: number, lo: number, hi: number): number => Math.max(lo, Math.min(hi, v))

const trackHeight = (kind: TrackKind): number => {
    if (kind === "main") return 68
    if (kind === "overlay") return 56
    if (kind === "text") return 32
    return 48
}

const displayTracks = (p: Project): Track[] => {
    const top = p.tracks.filter(tr => tr.kind === "text" || tr.kind === "overlay").reverse()
    const main = p.tracks.filter(tr => tr.kind === "main")
    const audio = p.tracks.filter(tr => tr.kind === "audio")
    return [...top, ...main, ...audio]
}

const trackIconName = (kind: TrackKind): string => {
    if (kind === "main") return "film"
    if (kind === "overlay") return "layers"
    if (kind === "text") return "type"
    return "music"
}

const trackKindLabel = (kind: TrackKind): string => {
    if (kind === "main") return t("Main track")
    if (kind === "overlay") return t("Overlay track")
    if (kind === "text") return t("Text track")
    return t("Audio track")
}

const clipKindLabel = (kind: Clip["kind"]): string => {
    if (kind === "video") return t("Video")
    if (kind === "image") return t("Image")
    if (kind === "audio") return t("Audio")
    return t("Text")
}

const pad2 = (n: number): string => String(Math.floor(Math.abs(n))).padStart(2, "0")

const formatTimeShort = (sec: number): string => {
    const total = Math.max(0, Math.floor(sec))
    const h = Math.floor(total / 3600)
    const m = Math.floor((total % 3600) / 60)
    const s = total % 60
    return h > 0 ? `${h}:${pad2(m)}:${pad2(s)}` : `${pad2(m)}:${pad2(s)}`
}

const formatTimePrecise = (sec: number): string => {
    const safe = Math.max(0, sec)
    const whole = Math.floor(safe)
    const cs = Math.floor((safe - whole) * 100 + 1e-6)
    const h = Math.floor(whole / 3600)
    const m = Math.floor((whole % 3600) / 60)
    const s = whole % 60
    const base = h > 0 ? `${h}:${pad2(m)}:${pad2(s)}` : `${pad2(m)}:${pad2(s)}`
    return `${base}.${pad2(cs)}`
}

const formatRulerTime = (sec: number, fps: number, showFrames: boolean): string => {
    const safe = Math.max(0, sec)
    if (!showFrames) return formatTimeShort(safe)
    const safeFps = fps > 0 ? fps : 30
    const totalFrames = Math.round(safe * safeFps)
    const f = totalFrames % Math.round(safeFps)
    const totalSec = Math.floor(totalFrames / Math.round(safeFps))
    const h = Math.floor(totalSec / 3600)
    const m = Math.floor((totalSec % 3600) / 60)
    const s = totalSec % 60
    return h > 0 ? `${h}:${pad2(m)}:${pad2(s)}:${pad2(f)}` : `${pad2(m)}:${pad2(s)}:${pad2(f)}`
}

const formatDelta = (delta: number): string => {
    const sign = delta >= 0 ? "+" : "-"
    return `${sign}${Math.abs(delta).toFixed(2)}s`
}

const formatSpeed = (speed: number): string => `${Number(speed.toFixed(2))}x`

const pickRulerSteps = (zoom: number, fps: number): { major: number; minor: number; showFrames: boolean } => {
    const minLabelPx = 84
    const safeFps = fps > 0 ? fps : 30
    const frameDur = 1 / safeFps
    const candidates = [
        frameDur,
        frameDur * 2,
        frameDur * 5,
        frameDur * 10,
        ...RULER_STEPS,
    ]
    let major = RULER_STEPS[RULER_STEPS.length - 1] ?? 3600
    for (const step of candidates) {
        if (step * zoom >= minLabelPx) {
            major = step
            break
        }
    }
    const showFrames = major < 1
    let minor = major / 5
    if (major <= frameDur * 1.01) {
        minor = frameDur
    } else if (major <= frameDur * 2.01) {
        minor = frameDur
    } else if (major === 2 || major === 20 || major === 0.2 || major === 120 || major === 1200) {
        minor = major / 4
    } else if (major === 15) {
        minor = 3
    } else if (major === 30) {
        minor = 5
    } else if (major === 60) {
        minor = 10
    } else if (major === 300) {
        minor = 60
    } else if (major === 600) {
        minor = 120
    }
    if (showFrames && minor < frameDur) minor = frameDur
    return { major, minor, showFrames }
}

const makeEl = <K extends keyof HTMLElementTagNameMap>(
    tag: K,
    className?: string,
): HTMLElementTagNameMap[K] => {
    const node = document.createElement(tag)
    if (className) node.className = className
    return node
}

const hasAnyClips = (p: Project): boolean => p.tracks.some(tr => tr.clips.length > 0)

const clipHasAudio = (clip: Clip, source: Source | undefined): boolean =>
    clip.kind === "audio" || (clip.kind === "video" && source?.hasAudio === true)

const clipDisplayName = (clip: Clip): string =>
    clip.kind === "text" ? (clip.text?.content || clip.name) : clip.name

const collectKeyTimes = (clip: Clip): number[] => {
    if (!clip.keys) return []
    const times = new Set<number>()
    for (const list of Object.values(clip.keys)) {
        if (!list) continue
        for (const key of list) times.add(round(key.at))
    }
    return [...times].sort((a, b) => a - b)
}

const snapWithFlag = (time: number, points: number[], tolerance: number): { value: number; snapped: boolean } => {
    const value = snap(time, points, tolerance)
    if (Math.abs(value - time) > 1e-9) return { value, snapped: true }
    return { value, snapped: points.some(pt => Math.abs(pt - time) < 1e-6) }
}

const canDropOnTrack = (clips: Clip[], track: Track): boolean => {
    if (track.locked) return false
    for (const c of clips) {
        if (c.kind === "audio" && track.kind !== "audio") return false
        if (c.kind === "text" && track.kind !== "text") return false
        if ((c.kind === "video" || c.kind === "image") && track.kind !== "main" && track.kind !== "overlay") {
            return false
        }
    }
    return true
}

const isUniformCategory = (clips: Clip[]): "audio" | "visual" | "text" | "mixed" => {
    let hasAudio = false
    let hasVisual = false
    let hasText = false
    for (const c of clips) {
        if (c.kind === "audio") hasAudio = true
        else if (c.kind === "text") hasText = true
        else hasVisual = true
    }
    if (hasAudio && !hasVisual && !hasText) return "audio"
    if (hasText && !hasAudio && !hasVisual) return "text"
    if (hasVisual && !hasAudio && !hasText) return "visual"
    return "mixed"
}

export function startTimeline(
    host: HTMLElement,
    store: Store,
    player: Player,
    actions: TimelineActions,
): TimelineHandle {
    host.textContent = ""

    const root = makeEl("div", "tl")
    const topRow = makeEl("div", "tl-top")
    const corner = makeEl("div", "tl-corner")
    const rulerWrap = makeEl("div", "tl-ruler-wrap")
    const rulerCanvas = makeEl("canvas", "tl-ruler")
    rulerCanvas.setAttribute("aria-label", t("Timeline ruler"))
    rulerWrap.append(rulerCanvas)
    topRow.append(corner, rulerWrap)

    const body = makeEl("div", "tl-body")
    const scrollEl = makeEl("div", "tl-scroll")
    const headsEl = makeEl("div", "tl-heads")
    const stageEl = makeEl("div", "tl-stage")

    const tracksEl = makeEl("div", "tl-tracks")
    tracksEl.setAttribute("role", "listbox")
    tracksEl.setAttribute("aria-multiselectable", "true")
    tracksEl.setAttribute("aria-label", t("Timeline clips"))

    const transitionsEl = makeEl("div", "tl-transitions")
    const ghostsEl = makeEl("div", "tl-ghosts")
    const marqueeEl = makeEl("div", "tl-marquee")
    const snapLineEl = makeEl("div", "tl-snap-line")
    const dropLineEl = makeEl("div", "tl-drop-line")
    const bladeGuideEl = makeEl("div", "tl-blade-guide")

    stageEl.append(tracksEl, transitionsEl, ghostsEl, dropLineEl, snapLineEl, bladeGuideEl, marqueeEl)
    scrollEl.append(headsEl, stageEl)

    const playheadFrame = makeEl("div", "tl-frame")
    const playheadEl = makeEl("div", "tl-playhead")
    playheadFrame.append(playheadEl)

    const tooltipEl = makeEl("div", "tl-tooltip")
    tooltipEl.hidden = true

    body.append(topRow, scrollEl, playheadFrame)
    root.append(body, tooltipEl)
    host.append(root)

    let rows: TrackRow[] = []
    let rowById = new Map<Id, TrackRow>()
    let trackHeightsTotal = 0
    let sourcesById = new Map<Id, Source>()
    const clipViews = new Map<Id, ClipView>()
    const transitionViews = new Map<Id, TransitionView>()
    const peaksCache = new Map<Id, Float32Array>()
    const peaksLoading = new Set<Id>()
    const dirtyCanvasIds = new Set<Id>()
    let redrawRaf = 0
    let activeDrag: ActiveDrag | null = null
    let autoScrollRaf = 0
    let dropHighlightRow: TrackRow | null = null
    let dropPendingTime: number | null = null
    let lastWidth = 0
    let lastHeight = 0

    const readPalette = (): Palette => {
        const cs = getComputedStyle(host)
        const get = (name: string): string => cs.getPropertyValue(name).trim()
        return {
            bg: get("--bg"),
            surface: get("--surface"),
            raised: get("--raised"),
            line: get("--line"),
            text: get("--text"),
            muted: get("--muted"),
            accent: get("--accent"),
            onAccent: get("--on-accent"),
        }
    }

    const viewportWidth = (): number => Math.max(1, scrollEl.clientWidth - HEAD_WIDTH)

    const stageWidthPx = (): number => {
        const vw = viewportWidth()
        const dur = Math.max(store.duration, 10)
        return Math.max(vw, Math.ceil((dur + 12) * store.zoom) + Math.round(vw * 0.5))
    }

    const pointerToStage = (clientX: number, clientY: number): { x: number; y: number } => {
        const rect = stageEl.getBoundingClientRect()
        return { x: clientX - rect.left, y: clientY - rect.top }
    }

    const showTooltip = (text: string, clientX: number, clientY: number): void => {
        tooltipEl.textContent = text
        tooltipEl.hidden = false
        const pad = 12
        const rect = tooltipEl.getBoundingClientRect()
        const x = clamp(clientX + pad, 6, window.innerWidth - rect.width - 6)
        const y = clamp(clientY - rect.height - pad, 6, window.innerHeight - rect.height - 6)
        tooltipEl.style.transform = `translate(${Math.round(x)}px, ${Math.round(y)}px)`
    }

    const hideTooltip = (): void => {
        tooltipEl.hidden = true
    }

    const showSnapLine = (time: number | null): void => {
        if (time === null) {
            snapLineEl.style.display = "none"
            return
        }
        snapLineEl.style.display = "block"
        snapLineEl.style.transform = `translateX(${Math.round(time * store.zoom)}px)`
    }

    const showDropLine = (y: number | null): void => {
        if (y === null) {
            dropLineEl.style.display = "none"
            return
        }
        dropLineEl.style.display = "block"
        dropLineEl.style.transform = `translateY(${Math.round(y)}px)`
    }

    const clearDropHighlight = (): void => {
        if (dropHighlightRow) {
            dropHighlightRow.laneEl.classList.remove("is-drop-target")
            dropHighlightRow = null
        }
        showDropLine(null)
    }

    const setDropHighlight = (row: TrackRow | null): void => {
        if (dropHighlightRow === row) return
        if (dropHighlightRow) dropHighlightRow.laneEl.classList.remove("is-drop-target")
        dropHighlightRow = row
        if (row) row.laneEl.classList.add("is-drop-target")
    }

    const updateFrameMetrics = (): void => {
        const vw = viewportWidth()
        rulerWrap.style.width = `${vw}px`
        rulerWrap.style.flex = "0 0 auto"
        playheadFrame.style.left = `${HEAD_WIDTH}px`
        playheadFrame.style.width = `${vw}px`
        stageEl.style.width = `${stageWidthPx()}px`
        stageEl.style.height = `${Math.max(trackHeightsTotal, scrollEl.clientHeight)}px`
    }

    // Playhead update only touches the playhead transform (and pages scroll while playing).
    const syncPlayhead = (): void => {
        const vw = viewportWidth()
        const headPx = store.time * store.zoom
        if (store.playing && activeDrag?.kind !== "ruler") {
            const viewLeft = scrollEl.scrollLeft
            const viewRight = viewLeft + vw
            if (headPx > viewRight - 16 || headPx < viewLeft) {
                const nextScroll = clamp(Math.max(0, headPx - 24), 0, Math.max(0, stageWidthPx() - vw))
                if (Math.abs(nextScroll - scrollEl.scrollLeft) > 0.5) {
                    scrollEl.scrollLeft = nextScroll
                }
            }
        }
        const x = Math.round(headPx - scrollEl.scrollLeft)
        playheadEl.style.transform = `translateX(${x}px)`
        playheadEl.style.visibility = x < -8 || x > vw + 8 ? "hidden" : "visible"
    }

    const drawRuler = (): void => {
        const vw = viewportWidth()
        const dpr = Math.min(window.devicePixelRatio || 1, 2)
        const targetW = Math.max(1, Math.round(vw * dpr))
        const targetH = Math.max(1, Math.round(RULER_HEIGHT * dpr))
        if (rulerCanvas.width !== targetW || rulerCanvas.height !== targetH) {
            rulerCanvas.width = targetW
            rulerCanvas.height = targetH
            rulerCanvas.style.width = `${vw}px`
            rulerCanvas.style.height = `${RULER_HEIGHT}px`
        }
        const ctx = rulerCanvas.getContext("2d")
        if (!ctx) return
        const pal = readPalette()
        ctx.setTransform(dpr, 0, 0, dpr, 0, 0)
        ctx.fillStyle = pal.surface
        ctx.fillRect(0, 0, vw, RULER_HEIGHT)

        ctx.strokeStyle = pal.line
        ctx.lineWidth = 1
        ctx.beginPath()
        ctx.moveTo(0, RULER_HEIGHT - 0.5)
        ctx.lineTo(vw, RULER_HEIGHT - 0.5)
        ctx.stroke()

        const zoom = store.zoom
        const scrollLeft = scrollEl.scrollLeft
        const fps = store.project.fps || 30
        const { major, minor, showFrames } = pickRulerSteps(zoom, fps)
        const startT = Math.max(0, scrollLeft / zoom)
        const endT = (scrollLeft + vw) / zoom

        const firstMinor = Math.floor(startT / minor) * minor
        ctx.strokeStyle = pal.line
        ctx.beginPath()
        for (let tSec = firstMinor; tSec <= endT + minor; tSec += minor) {
            if (tSec < -1e-6) continue
            const x = Math.round(tSec * zoom - scrollLeft) + 0.5
            if (x < -1 || x > vw + 1) continue
            ctx.moveTo(x, RULER_HEIGHT - 6)
            ctx.lineTo(x, RULER_HEIGHT)
        }
        ctx.stroke()

        ctx.font = "11px ui-monospace, SFMono-Regular, Menlo, monospace"
        ctx.textBaseline = "top"
        ctx.textAlign = "left"
        const firstMajor = Math.floor(startT / major) * major
        ctx.strokeStyle = pal.muted
        ctx.fillStyle = pal.muted
        ctx.beginPath()
        for (let tSec = firstMajor; tSec <= endT + major; tSec += major) {
            if (tSec < -1e-6) continue
            const x = Math.round(tSec * zoom - scrollLeft) + 0.5
            if (x < -40 || x > vw + 4) continue
            ctx.moveTo(x, RULER_HEIGHT - 12)
            ctx.lineTo(x, RULER_HEIGHT)
            ctx.fillText(formatRulerTime(tSec, fps, showFrames), x + 4, 4)
        }
        ctx.stroke()

        if (store.project.markers.length > 0) {
            ctx.fillStyle = pal.accent
            for (const m of store.project.markers) {
                const x = m.at * zoom - scrollLeft
                if (x < -6 || x > vw + 6) continue
                ctx.beginPath()
                ctx.moveTo(x, 0)
                ctx.lineTo(x + 4, 5)
                ctx.lineTo(x, 10)
                ctx.lineTo(x - 4, 5)
                ctx.closePath()
                ctx.fill()
            }
        }
    }

    const rebuildSourcesMap = (): void => {
        sourcesById = new Map(store.project.sources.map(s => [s.id, s]))
    }

    const scheduleCanvasRedraw = (clipId: Id): void => {
        dirtyCanvasIds.add(clipId)
        if (redrawRaf) return
        redrawRaf = requestAnimationFrame(() => {
            redrawRaf = 0
            const ids = [...dirtyCanvasIds]
            dirtyCanvasIds.clear()
            for (const id of ids) {
                const view = clipViews.get(id)
                if (!view) continue
                redrawClipCanvas(view, true)
            }
        })
    }

    const ensurePeaks = (source: Source, clipId: Id): Float32Array | null => {
        const cached = peaksCache.get(source.id)
        if (cached) return cached
        if (peaksLoading.has(source.id)) return null
        peaksLoading.add(source.id)
        soundPeaks(source)
            .then(data => {
                peaksCache.set(source.id, data)
                peaksLoading.delete(source.id)
                // Redraw all mounted clips referencing this source.
                for (const view of clipViews.values()) {
                    if (view.clip.source === source.id) scheduleCanvasRedraw(view.id)
                }
            })
            .catch(() => {
                peaksLoading.delete(source.id)
                void clipId
            })
        return null
    }

    const drawWaveform = (
        ctx: CanvasRenderingContext2D,
        clip: Clip,
        peaks: Float32Array,
        visStartPx: number,
        visWidthPx: number,
        topY: number,
        areaH: number,
        centered: boolean,
        pal: Palette,
        muted: boolean,
    ): void => {
        const zoom = store.zoom
        const vol = clamp(clip.volume, 0, 2)
        const totalSamples = peaks.length
        if (totalSamples === 0 || areaH < 4) return

        if (!centered) {
            ctx.save()
            ctx.globalAlpha = 0.35
            ctx.fillStyle = pal.bg
            ctx.fillRect(0, topY, visWidthPx, areaH)
            ctx.restore()
        }

        ctx.save()
        ctx.fillStyle = muted ? pal.muted : pal.text
        ctx.globalAlpha = muted ? 0.4 : 0.78
        const step = 2
        const barW = 1.5
        const midY = topY + areaH / 2
        const maxBar = Math.max(1, areaH - 2)
        for (let lx = 0; lx < visWidthPx; lx += step) {
            const clipPx0 = visStartPx + lx
            const clipPx1 = clipPx0 + step
            const s0 = sourceTime(clip, clip.start + clipPx0 / zoom) * PEAKS
            const s1 = sourceTime(clip, clip.start + clipPx1 / zoom) * PEAKS
            const i0 = clamp(Math.floor(s0), 0, totalSamples - 1)
            const i1 = clamp(Math.ceil(s1), i0 + 1, totalSamples)
            let peak = 0
            for (let i = i0; i < i1; i++) {
                const v = peaks[i] ?? 0
                if (v > peak) peak = v
            }
            const h = clamp(peak * vol, 0, 1) * maxBar
            if (h < 1) continue
            if (centered) {
                ctx.fillRect(lx, midY - h / 2, barW, h)
            } else {
                ctx.fillRect(lx, topY + areaH - h, barW, h)
            }
        }
        ctx.restore()
    }

    const redrawClipCanvas = (view: ClipView, force = false): void => {
        const clip = view.clip
        const source = clip.source ? sourcesById.get(clip.source) : undefined
        const wantThumbs = (clip.kind === "video" || clip.kind === "image") && source !== undefined
        const wantWave = clipHasAudio(clip, source) && source !== undefined
        if (!wantThumbs && !wantWave) {
            if (view.canvas) {
                view.canvas.remove()
                view.canvas = null
                view.canvasKey = ""
            }
            return
        }

        const zoom = store.zoom
        const clipStartPx = clip.start * zoom
        const clipWidthPx = Math.max(2, clip.duration * zoom)
        const viewLeft = scrollEl.scrollLeft - 80
        const viewRight = scrollEl.scrollLeft + viewportWidth() + 80
        const visLeft = Math.max(0, Math.floor(viewLeft - clipStartPx))
        const visRight = Math.min(Math.ceil(clipWidthPx), Math.ceil(viewRight - clipStartPx))
        const visW = Math.max(0, visRight - visLeft)
        const clipH = Math.max(8, view.rowHeight - 4)

        if (visW < 1) {
            if (view.canvas) view.canvas.style.display = "none"
            return
        }

        const isMuted = clip.muted === true || view.track.muted === true
        const hasPeaks = source ? peaksCache.has(source.id) : false
        const key = [
            visLeft,
            visW,
            clipH,
            zoom.toFixed(2),
            clip.in.toFixed(4),
            clip.start.toFixed(4),
            clip.duration.toFixed(4),
            clip.speed.toFixed(3),
            clip.volume.toFixed(3),
            isMuted ? 1 : 0,
            hasPeaks ? 1 : 0,
            source?.id ?? "",
        ].join("|")

        if (!force && view.canvas && view.canvasKey === key) return

        let canvas = view.canvas
        if (!canvas) {
            canvas = makeEl("canvas", "tl-clip-canvas")
            canvas.setAttribute("aria-hidden", "true")
            view.el.prepend(canvas)
            view.canvas = canvas
        }
        canvas.style.display = "block"
        canvas.style.left = `${visLeft}px`
        canvas.style.width = `${visW}px`
        canvas.style.height = `${clipH}px`

        const dpr = Math.min(window.devicePixelRatio || 1, 2)
        const targetW = Math.max(1, Math.round(visW * dpr))
        const targetH = Math.max(1, Math.round(clipH * dpr))
        if (canvas.width !== targetW || canvas.height !== targetH) {
            canvas.width = targetW
            canvas.height = targetH
        }
        const ctx = canvas.getContext("2d")
        if (!ctx) return
        ctx.setTransform(dpr, 0, 0, dpr, 0, 0)
        ctx.clearRect(0, 0, visW, clipH)
        view.canvasKey = key

        if (wantThumbs && source) {
            const rawAspect = source.width > 0 && source.height > 0 ? source.width / source.height : 16 / 9
            const aspect = clamp(rawAspect, 0.4, 3.5)
            const tileW = Math.max(24, Math.round(clipH * aspect))
            const firstTile = Math.floor(visLeft / tileW)
            const lastTile = Math.floor((visLeft + visW - 1) / tileW)
            for (let i = firstTile; i <= lastTile; i++) {
                const tileX = i * tileW
                const sec = clip.kind === "image"
                    ? 0
                    : clamp(
                        sourceTime(clip, clip.start + (tileX + tileW * 0.5) / zoom),
                        0,
                        source.duration > 0 ? Math.max(0, source.duration - 0.01) : Number.MAX_SAFE_INTEGER,
                    )
                const frame = thumbnail(source, sec, () => {
                    scheduleCanvasRedraw(view.id)
                })
                if (frame) {
                    ctx.drawImage(frame, tileX - visLeft, 0, tileW, clipH)
                }
            }
        }

        if (wantWave && source) {
            const peaks = ensurePeaks(source, view.id)
            if (peaks) {
                const pal = readPalette()
                if (clip.kind === "audio") {
                    const topY = 14
                    drawWaveform(ctx, clip, peaks, visLeft, visW, topY, Math.max(8, clipH - topY - 2), true, pal, isMuted)
                } else {
                    const waveH = Math.min(18, Math.round(clipH * 0.34))
                    drawWaveform(ctx, clip, peaks, visLeft, visW, clipH - waveH, waveH, false, pal, isMuted)
                }
            }
        }
    }

    const syncFadeVisuals = (
        view: ClipView,
        fadeIn: number,
        fadeOut: number,
        clipWidthPx: number,
        showFades: boolean,
    ): void => {
        const usable = showFades && clipWidthPx >= 28
        view.el.classList.toggle("has-fades", usable)
        if (!usable) {
            view.fadeInEl.style.display = "none"
            view.fadeInHandle.style.display = "none"
            view.fadeOutEl.style.display = "none"
            view.fadeOutHandle.style.display = "none"
            return
        }
        const zoom = store.zoom
        const inPx = clamp(fadeIn * zoom, 0, clipWidthPx)
        const outPx = clamp(fadeOut * zoom, 0, clipWidthPx)

        view.fadeInEl.style.display = inPx > 0.5 ? "block" : "none"
        view.fadeInEl.style.width = `${inPx}px`
        view.fadeInHandle.style.display = "block"
        view.fadeInHandle.style.left = `${clamp(inPx, 4, clipWidthPx - 4)}px`
        view.fadeInHandle.classList.toggle("is-active", fadeIn > 0.001)

        view.fadeOutEl.style.display = outPx > 0.5 ? "block" : "none"
        view.fadeOutEl.style.width = `${outPx}px`
        view.fadeOutHandle.style.display = "block"
        view.fadeOutHandle.style.left = `${clamp(clipWidthPx - outPx, 4, clipWidthPx - 4)}px`
        view.fadeOutHandle.classList.toggle("is-active", fadeOut > 0.001)
    }

    const syncKeyDiamonds = (view: ClipView, clip: Clip): void => {
        const times = collectKeyTimes(clip)
        const zoom = store.zoom
        const existing = view.keysEl.children
        while (existing.length > times.length) {
            const last = view.keysEl.lastElementChild
            if (last) last.remove()
        }
        for (let i = 0; i < times.length; i++) {
            const at = times[i] ?? 0
            let node = existing[i] as HTMLElement | undefined
            if (!node) {
                node = makeEl("span", "tl-key")
                view.keysEl.append(node)
            }
            node.style.left = `${at * zoom}px`
        }
    }

    const createTrackHead = (track: Track): {
        headEl: HTMLElement
        muteBtn: HTMLButtonElement | null
        hideBtn: HTMLButtonElement | null
        lockBtn: HTMLButtonElement
    } => {
        const headEl = makeEl("div", `tl-head tl-head-${track.kind}`)
        headEl.dataset.trackId = track.id

        const kindWrap = makeEl("span", "tl-head-icon")
        kindWrap.setAttribute("title", trackKindLabel(track.kind))
        kindWrap.append(icon(trackIconName(track.kind)))
        headEl.append(kindWrap)

        const actionsWrap = makeEl("div", "tl-head-actions")

        let muteBtn: HTMLButtonElement | null = null
        if (track.kind !== "text") {
            muteBtn = makeEl("button", "tl-head-btn")
            muteBtn.type = "button"
            muteBtn.addEventListener("click", () => {
                const tr = rowById.get(track.id)?.track
                if (!tr) return
                store.change(setTrack(store.project, tr.id, { muted: !tr.muted }))
            })
            actionsWrap.append(muteBtn)
        } else {
            actionsWrap.append(makeEl("span", "tl-head-spacer"))
        }

        let hideBtn: HTMLButtonElement | null = null
        if (track.kind !== "audio") {
            hideBtn = makeEl("button", "tl-head-btn")
            hideBtn.type = "button"
            hideBtn.addEventListener("click", () => {
                const tr = rowById.get(track.id)?.track
                if (!tr) return
                store.change(setTrack(store.project, tr.id, { hidden: !tr.hidden }))
            })
            actionsWrap.append(hideBtn)
        } else {
            actionsWrap.append(makeEl("span", "tl-head-spacer"))
        }

        const lockBtn = makeEl("button", "tl-head-btn")
        lockBtn.type = "button"
        lockBtn.addEventListener("click", () => {
            const tr = rowById.get(track.id)?.track
            if (!tr) return
            store.change(setTrack(store.project, tr.id, { locked: !tr.locked }))
        })
        actionsWrap.append(lockBtn)

        headEl.append(actionsWrap)
        return { headEl, muteBtn, hideBtn, lockBtn }
    }

    const setButtonIcon = (btn: HTMLButtonElement, iconName: string, label: string, active: boolean): void => {
        if (btn.dataset.icon !== iconName) {
            btn.textContent = ""
            btn.append(icon(iconName))
            btn.dataset.icon = iconName
        }
        btn.setAttribute("aria-label", label)
        btn.setAttribute("aria-pressed", active ? "true" : "false")
        btn.setAttribute("title", label)
        btn.classList.toggle("is-active", active)
    }

    const syncTracks = (): void => {
        const ordered = displayTracks(store.project)
        const nextById = new Map<Id, TrackRow>()
        const nextRows: TrackRow[] = []
        const projectEmpty = !hasAnyClips(store.project)
        let top = 0

        for (const track of ordered) {
            const height = trackHeight(track.kind)
            let row = rowById.get(track.id)
            if (!row) {
                const { headEl, muteBtn, hideBtn, lockBtn } = createTrackHead(track)
                const laneEl = makeEl("div", `tl-lane tl-lane-${track.kind}`)
                laneEl.dataset.trackId = track.id
                laneEl.setAttribute("role", "presentation")
                let hintEl: HTMLElement | null = null
                if (track.kind === "main") {
                    hintEl = makeEl("div", "tl-empty-hint")
                    hintEl.textContent = t("Drag videos and photos here")
                    laneEl.append(hintEl)
                }
                row = { track, top, height, headEl, laneEl, muteBtn, hideBtn, lockBtn, hintEl }
            }
            row.track = track
            row.top = top
            row.height = height
            row.headEl.style.height = `${height}px`
            row.laneEl.style.top = `${top}px`
            row.laneEl.style.height = `${height}px`
            row.headEl.classList.toggle("is-locked", track.locked === true)
            row.headEl.classList.toggle("is-hidden", track.hidden === true)
            row.laneEl.classList.toggle("is-locked", track.locked === true)
            row.laneEl.classList.toggle("is-hidden", track.hidden === true)
            if (row.muteBtn) {
                setButtonIcon(
                    row.muteBtn,
                    track.muted ? "volume-x" : "volume-2",
                    track.muted ? t("Unmute track") : t("Mute track"),
                    track.muted === true,
                )
            }
            if (row.hideBtn) {
                setButtonIcon(
                    row.hideBtn,
                    track.hidden ? "eye-off" : "eye",
                    track.hidden ? t("Show track") : t("Hide track"),
                    track.hidden === true,
                )
            }
            setButtonIcon(
                row.lockBtn,
                track.locked ? "lock" : "unlock",
                track.locked ? t("Unlock track") : t("Lock track"),
                track.locked === true,
            )
            if (row.hintEl) {
                row.hintEl.style.display = projectEmpty ? "flex" : "none"
            }

            const n = nextRows.length
            if (headsEl.children[n] !== row.headEl) headsEl.insertBefore(row.headEl, headsEl.children[n] ?? null)
            if (tracksEl.children[n] !== row.laneEl) tracksEl.insertBefore(row.laneEl, tracksEl.children[n] ?? null)
            nextById.set(track.id, row)
            nextRows.push(row)
            top += height
        }

        for (const [id, oldRow] of rowById) {
            if (!nextById.has(id)) {
                oldRow.headEl.remove()
                oldRow.laneEl.remove()
            }
        }

        rows = nextRows
        rowById = nextById
        trackHeightsTotal = top
        updateFrameMetrics()
    }

    const createClipView = (clip: Clip, track: Track, rowTop: number, rowHeight: number): ClipView => {
        const el = makeEl("div", `tl-clip tl-clip-${clip.kind}`)
        el.dataset.clipId = clip.id
        el.setAttribute("role", "option")

        const head = makeEl("div", "tl-clip-head")
        const nameEl = makeEl("span", "tl-clip-name")
        const badges = makeEl("span", "tl-clip-badges")
        const speedEl = makeEl("span", "tl-clip-badge tl-clip-speed")
        const mutedEl = makeEl("span", "tl-clip-muted")
        mutedEl.setAttribute("aria-label", t("Muted"))
        mutedEl.append(icon("volume-x"))
        badges.append(speedEl, mutedEl)
        head.append(nameEl, badges)

        const keysEl = makeEl("div", "tl-clip-keys")
        keysEl.setAttribute("aria-hidden", "true")

        const fadeInEl = makeEl("div", "tl-fade tl-fade-in")
        const fadeOutEl = makeEl("div", "tl-fade tl-fade-out")
        const fadeInHandle = makeEl("div", "tl-fade-handle tl-fade-handle-in")
        fadeInHandle.setAttribute("aria-label", t("Fade in"))
        fadeInHandle.setAttribute("title", t("Fade in"))
        const fadeOutHandle = makeEl("div", "tl-fade-handle tl-fade-handle-out")
        fadeOutHandle.setAttribute("aria-label", t("Fade out"))
        fadeOutHandle.setAttribute("title", t("Fade out"))

        const trimStartEl = makeEl("div", "tl-trim tl-trim-start")
        trimStartEl.setAttribute("aria-label", t("Trim start"))
        const trimEndEl = makeEl("div", "tl-trim tl-trim-end")
        trimEndEl.setAttribute("aria-label", t("Trim end"))

        el.append(head, keysEl, fadeInEl, fadeOutEl, fadeInHandle, fadeOutHandle, trimStartEl, trimEndEl)

        const view: ClipView = {
            id: clip.id,
            el,
            canvas: null,
            nameEl,
            speedEl,
            mutedEl,
            keysEl,
            fadeInEl,
            fadeInHandle,
            fadeOutEl,
            fadeOutHandle,
            trimStartEl,
            trimEndEl,
            canvasKey: "",
            clip,
            track,
            rowTop,
            rowHeight,
        }

        el.addEventListener("pointerdown", e => onClipPointerDown(e, view))
        el.addEventListener("contextmenu", e => {
            if (view.track.locked) return
            e.preventDefault()
            if (!store.selection.has(view.id)) store.select([view.id])
            el.focus({ preventScroll: true })
            actions.menu(e, view.id)
        })
        el.addEventListener("keydown", e => {
            if (view.track.locked) return
            if (e.key === "Enter" || e.key === " ") {
                e.preventDefault()
                if (e.ctrlKey || e.metaKey || e.shiftKey) {
                    const next = new Set(store.selection)
                    if (next.has(view.id)) next.delete(view.id)
                    else next.add(view.id)
                    store.select(next)
                } else {
                    store.select([view.id])
                }
            }
        })

        fadeInHandle.addEventListener("pointerdown", e => startFadeDrag(e, view, "in"))
        fadeOutHandle.addEventListener("pointerdown", e => startFadeDrag(e, view, "out"))
        trimStartEl.addEventListener("pointerdown", e => startTrimDrag(e, view, "start"))
        trimEndEl.addEventListener("pointerdown", e => startTrimDrag(e, view, "end"))

        tracksEl.append(el)
        return view
    }

    const syncClipView = (view: ClipView, clip: Clip, track: Track, rowTop: number, rowHeight: number): void => {
        view.clip = clip
        view.track = track
        view.rowTop = rowTop
        view.rowHeight = rowHeight

        const zoom = store.zoom
        const leftPx = clip.start * zoom
        const widthPx = Math.max(2, clip.duration * zoom)
        const locked = track.locked === true
        const selected = !locked && store.selection.has(clip.id)
        const isMoving = activeDrag?.kind === "move" && activeDrag.started && activeDrag.movingIds.includes(clip.id)

        view.el.style.left = `${leftPx}px`
        view.el.style.top = `${rowTop + 2}px`
        view.el.style.width = `${widthPx}px`
        view.el.style.height = `${Math.max(8, rowHeight - 4)}px`
        view.el.classList.toggle("is-selected", selected)
        view.el.classList.toggle("is-locked", locked)
        view.el.classList.toggle("is-muted", clip.muted === true || track.muted === true)
        view.el.classList.toggle("is-moving", isMoving)
        view.el.setAttribute("aria-selected", selected ? "true" : "false")
        view.el.setAttribute("aria-disabled", locked ? "true" : "false")
        view.el.tabIndex = locked ? -1 : 0

        const label = clipDisplayName(clip)
        if (view.nameEl.textContent !== label) view.nameEl.textContent = label
        view.el.setAttribute(
            "aria-label",
            t("{0} {1}, {2} to {3}", clipKindLabel(clip.kind), label, formatTimeShort(clip.start), formatTimeShort(clipEnd(clip))),
        )

        const showSpeed = Math.abs(clip.speed - 1) > 1e-4
        view.speedEl.style.display = showSpeed ? "inline-flex" : "none"
        if (showSpeed) view.speedEl.textContent = formatSpeed(clip.speed)

        const showMuted = clip.muted === true && (clip.kind === "audio" || clip.kind === "video")
        view.mutedEl.style.display = showMuted ? "inline-flex" : "none"

        const source = clip.source ? sourcesById.get(clip.source) : undefined
        syncFadeVisuals(view, clip.fadeIn, clip.fadeOut, widthPx, clipHasAudio(clip, source) && !locked)
        syncKeyDiamonds(view, clip)
        redrawClipCanvas(view, false)
    }

    const syncTransitions = (minTime: number, maxTime: number, visTop: number, visBottom: number): void => {
        const keep = new Set<Id>()
        const zoom = store.zoom

        for (const row of rows) {
            if (row.track.kind !== "main" && row.track.kind !== "overlay") continue
            if (row.top + row.height < visTop || row.top > visBottom) continue
            const clips = row.track.clips
            for (let i = 1; i < clips.length; i++) {
                const prev = clips[i - 1]
                const next = clips[i]
                if (!prev || !next) continue
                if (Math.abs(clipEnd(prev) - next.start) > TOUCH_EPS) continue
                if (next.start < minTime || next.start > maxTime) continue
                keep.add(next.id)

                let tv = transitionViews.get(next.id)
                if (!tv) {
                    const btn = makeEl("button", "tl-transition")
                    btn.type = "button"
                    btn.append(icon("arrow-left-right"))
                    const laterId = next.id
                    btn.addEventListener("pointerdown", e => e.stopPropagation())
                    btn.addEventListener("click", e => {
                        e.stopPropagation()
                        const found = findClip(store.project, laterId)
                        if (!found || found.track.locked) return
                        actions.openTransition(laterId)
                    })
                    transitionsEl.append(btn)
                    tv = { laterId, btn }
                    transitionViews.set(next.id, tv)
                }

                const hasTransition = next.transition !== undefined
                tv.btn.style.left = `${next.start * zoom}px`
                tv.btn.style.top = `${row.top + row.height / 2}px`
                tv.btn.classList.toggle("is-active", hasTransition)
                tv.btn.disabled = row.track.locked === true
                const trLabel = hasTransition
                    ? t("Edit transition")
                    : t("Add transition")
                tv.btn.setAttribute("aria-label", trLabel)
                tv.btn.setAttribute(
                    "title",
                    next.transition ? `${next.transition.name} (${next.transition.duration.toFixed(2)}s)` : trLabel,
                )
            }
        }

        for (const [id, tv] of transitionViews) {
            if (!keep.has(id)) {
                tv.btn.remove()
                transitionViews.delete(id)
            }
        }
    }

    const syncVisible = (): void => {
        const vw = viewportWidth()
        const vh = Math.max(1, scrollEl.clientHeight)
        const zoom = store.zoom
        const minTime = Math.max(0, (scrollEl.scrollLeft - VIEW_MARGIN_PX) / zoom)
        const maxTime = (scrollEl.scrollLeft + vw + VIEW_MARGIN_PX) / zoom
        const visTop = scrollEl.scrollTop - 120
        const visBottom = scrollEl.scrollTop + vh + 120
        const activeTrim = activeDrag?.kind === "trim" ? activeDrag : null
        const activeFade = activeDrag?.kind === "fade" ? activeDrag : null

        const mounted = new Set<Id>()
        for (const row of rows) {
            if (row.top + row.height < visTop || row.top > visBottom) continue
            for (const clip of row.track.clips) {
                const effClip = activeTrim && activeTrim.clipId === clip.id
                    ? activeTrim.previewClip
                    : activeFade && activeFade.clipId === clip.id
                        ? {
                            ...clip,
                            fadeIn: activeFade.edge === "in" ? activeFade.value : clip.fadeIn,
                            fadeOut: activeFade.edge === "out" ? activeFade.value : clip.fadeOut,
                        }
                        : clip
                const end = clipEnd(effClip)
                if (end < minTime || effClip.start > maxTime) continue
                mounted.add(clip.id)
                let view = clipViews.get(clip.id)
                if (!view) {
                    view = createClipView(effClip, row.track, row.top, row.height)
                    clipViews.set(clip.id, view)
                }
                syncClipView(view, effClip, row.track, row.top, row.height)
            }
        }

        for (const [id, view] of clipViews) {
            if (!mounted.has(id)) {
                view.el.remove()
                clipViews.delete(id)
            }
        }

        syncTransitions(minTime, maxTime, visTop, visBottom)
    }

    const syncSelectionOnly = (): void => {
        for (const view of clipViews.values()) {
            const selected = !view.track.locked && store.selection.has(view.id)
            view.el.classList.toggle("is-selected", selected)
            view.el.setAttribute("aria-selected", selected ? "true" : "false")
        }
    }

    const fullSync = (): void => {
        rebuildSourcesMap()
        syncTracks()
        drawRuler()
        syncVisible()
        syncPlayhead()
    }

    // Auto-scroll loop during active pointer drags near the borders of scrollEl.
    const stopAutoScroll = (): void => {
        if (autoScrollRaf) {
            cancelAnimationFrame(autoScrollRaf)
            autoScrollRaf = 0
        }
    }

    const getDragClientPos = (drag: ActiveDrag): { x: number; y: number } | null => {
        if (drag.kind === "pan") return null
        return { x: drag.lastClientX, y: drag.lastClientY }
    }

    const stepAutoScroll = (): void => {
        autoScrollRaf = 0
        if (!activeDrag) return
        const pos = getDragClientPos(activeDrag)
        if (!pos) return
        const rect = scrollEl.getBoundingClientRect()
        const leftBound = rect.left + HEAD_WIDTH
        const rightBound = rect.right
        const topBound = rect.top
        const bottomBound = rect.bottom
        let dx = 0
        let dy = 0

        if (pos.x < leftBound + AUTO_SCROLL_EDGE) {
            const ratio = clamp((leftBound + AUTO_SCROLL_EDGE - pos.x) / AUTO_SCROLL_EDGE, 0, 1)
            dx = -Math.ceil(ratio * AUTO_SCROLL_MAX)
        } else if (pos.x > rightBound - AUTO_SCROLL_EDGE) {
            const ratio = clamp((pos.x - (rightBound - AUTO_SCROLL_EDGE)) / AUTO_SCROLL_EDGE, 0, 1)
            dx = Math.ceil(ratio * AUTO_SCROLL_MAX)
        }
        if (activeDrag.kind !== "ruler") {
            if (pos.y < topBound + AUTO_SCROLL_EDGE) {
                const ratio = clamp((topBound + AUTO_SCROLL_EDGE - pos.y) / AUTO_SCROLL_EDGE, 0, 1)
                dy = -Math.ceil(ratio * AUTO_SCROLL_MAX)
            } else if (pos.y > bottomBound - AUTO_SCROLL_EDGE) {
                const ratio = clamp((pos.y - (bottomBound - AUTO_SCROLL_EDGE)) / AUTO_SCROLL_EDGE, 0, 1)
                dy = Math.ceil(ratio * AUTO_SCROLL_MAX)
            }
        }

        if (dx !== 0 || dy !== 0) {
            const prevL = scrollEl.scrollLeft
            const prevT = scrollEl.scrollTop
            scrollEl.scrollLeft = Math.max(0, prevL + dx)
            scrollEl.scrollTop = Math.max(0, prevT + dy)
            if (scrollEl.scrollLeft !== prevL || scrollEl.scrollTop !== prevT) {
                refreshActiveDrag()
                autoScrollRaf = requestAnimationFrame(stepAutoScroll)
            }
        }
    }

    const ensureAutoScroll = (): void => {
        if (!activeDrag || autoScrollRaf) return
        autoScrollRaf = requestAnimationFrame(stepAutoScroll)
    }

    const resolveDropTarget = (
        stageY: number,
        clips: Clip[],
        originTrack: Track | null,
    ): { targetTrack: MoveTarget; indicatorY: number | null; highlightRow: TrackRow | null } => {
        if (rows.length === 0) return { targetTrack: null, indicatorY: null, highlightRow: null }
        const category = isUniformCategory(clips)
        if (category === "mixed") {
            return { targetTrack: null, indicatorY: null, highlightRow: null }
        }

        const firstRow = rows[0]
        const lastRow = rows[rows.length - 1]
        if (!firstRow || !lastRow) return { targetTrack: null, indicatorY: null, highlightRow: null }

        if (category === "visual" || category === "text") {
            if (stageY < SEAM_ZONE_PX) {
                return { targetTrack: "new-overlay", indicatorY: 0, highlightRow: null }
            }
            for (const row of rows) {
                if (row.track.kind === "audio") break
                const nearTop = Math.abs(stageY - row.top) <= SEAM_ZONE_PX
                if (nearTop && row.top > 0) {
                    return { targetTrack: "new-overlay", indicatorY: row.top, highlightRow: null }
                }
                const nearMainBottom = row.track.kind === "main" && Math.abs(stageY - (row.top + row.height)) <= SEAM_ZONE_PX
                if (nearMainBottom) {
                    return { targetTrack: null, indicatorY: null, highlightRow: row.track.locked ? null : row }
                }
                if (stageY >= row.top && stageY <= row.top + row.height) {
                    if (originTrack && row.track.id === originTrack.id) {
                        return { targetTrack: null, indicatorY: null, highlightRow: null }
                    }
                    if (canDropOnTrack(clips, row.track)) {
                        return { targetTrack: row.track.id, indicatorY: null, highlightRow: row }
                    }
                    return { targetTrack: null, indicatorY: null, highlightRow: null }
                }
            }
            return { targetTrack: null, indicatorY: null, highlightRow: null }
        }

        // Audio-only clips
        if (stageY > trackHeightsTotal - SEAM_ZONE_PX) {
            return { targetTrack: "new-audio", indicatorY: trackHeightsTotal, highlightRow: null }
        }
        for (const row of rows) {
            if (stageY >= row.top && stageY <= row.top + row.height) {
                if (originTrack && row.track.id === originTrack.id) {
                    return { targetTrack: null, indicatorY: null, highlightRow: null }
                }
                if (canDropOnTrack(clips, row.track)) {
                    return { targetTrack: row.track.id, indicatorY: null, highlightRow: row }
                }
                return { targetTrack: "new-audio", indicatorY: trackHeightsTotal, highlightRow: null }
            }
        }
        return { targetTrack: "new-audio", indicatorY: trackHeightsTotal, highlightRow: null }
    }

    const renderGhosts = (drag: MoveDrag): void => {
        ghostsEl.textContent = ""
        if (!drag.started) return
        const zoom = store.zoom
        for (const clip of drag.originClips) {
            const ghost = makeEl("div", `tl-ghost tl-clip-${clip.kind}`)
            const leftPx = (clip.start + drag.delta) * zoom
            const widthPx = Math.max(2, clip.duration * zoom)
            ghost.style.left = `${leftPx}px`
            ghost.style.width = `${widthPx}px`

            if (drag.targetTrack === "new-overlay" || drag.targetTrack === "new-audio") {
                const baseTop = drag.indicatorY ?? 0
                const ghostH = 26
                ghost.style.top = `${Math.max(2, baseTop - ghostH / 2)}px`
                ghost.style.height = `${ghostH}px`
                ghost.classList.add("is-new-track")
            } else {
                const targetRow = drag.targetTrack
                    ? rowById.get(drag.targetTrack)
                    : rowById.get(drag.originTrackById.get(clip.id)?.id ?? "")
                const top = targetRow ? targetRow.top + 2 : 2
                const h = targetRow ? Math.max(8, targetRow.height - 4) : 40
                ghost.style.top = `${top}px`
                ghost.style.height = `${h}px`
            }
            const name = makeEl("span", "tl-ghost-name")
            name.textContent = clipDisplayName(clip)
            ghost.append(name)
            ghostsEl.append(ghost)
        }
    }

    const updateMoveDrag = (drag: MoveDrag, altKey: boolean): void => {
        const dx = drag.lastClientX - drag.startClientX
        const dy = drag.lastClientY - drag.startClientY
        if (!drag.started) {
            if (Math.hypot(dx, dy) < DRAG_THRESHOLD_PX) return
            drag.started = true
            root.classList.add("is-dragging")
            for (const id of drag.movingIds) {
                clipViews.get(id)?.el.classList.add("is-moving")
            }
        }

        const stagePt = pointerToStage(drag.lastClientX, drag.lastClientY)
        const rawDelta = Math.max(-drag.minStart, (stagePt.x - drag.startStageX) / store.zoom)
        let finalDelta = rawDelta
        let snappedAt: number | null = null

        if (store.snap && !altKey) {
            const tol = SNAP_PX / store.zoom
            const lead = snapWithFlag(drag.minStart + rawDelta, drag.points, tol)
            const trail = snapWithFlag(drag.maxEnd + rawDelta, drag.points, tol)
            const leadDist = lead.snapped ? Math.abs(lead.value - (drag.minStart + rawDelta)) : Infinity
            const trailDist = trail.snapped ? Math.abs(trail.value - (drag.maxEnd + rawDelta)) : Infinity
            if (leadDist <= trailDist && lead.snapped) {
                finalDelta = Math.max(-drag.minStart, lead.value - drag.minStart)
                snappedAt = lead.value
            } else if (trail.snapped) {
                finalDelta = Math.max(-drag.minStart, trail.value - drag.maxEnd)
                snappedAt = trail.value
            }
        }

        const originTrack = drag.originTrackById.get(drag.clickedId) ?? null
        const target = resolveDropTarget(stagePt.y, drag.originClips, originTrack)

        drag.delta = round(finalDelta)
        drag.targetTrack = target.targetTrack
        drag.indicatorY = target.indicatorY

        setDropHighlight(target.highlightRow)
        showDropLine(target.indicatorY)
        showSnapLine(snappedAt)
        renderGhosts(drag)
        showTooltip(
            `${formatTimePrecise(drag.minStart + drag.delta)}  (${formatDelta(drag.delta)})`,
            drag.lastClientX,
            drag.lastClientY,
        )
    }

    const updateTrimDrag = (drag: TrimDrag, altKey: boolean): void => {
        const stagePt = pointerToStage(drag.lastClientX, drag.lastClientY)
        const rawAt = Math.max(0, stagePt.x / store.zoom)
        let at = rawAt
        let snappedAt: number | null = null
        if (store.snap && !altKey) {
            const res = snapWithFlag(rawAt, drag.points, SNAP_PX / store.zoom)
            if (res.snapped) {
                at = Math.max(0, res.value)
                snappedAt = at
            }
        }
        const previewProject = trimClip(store.project, drag.clipId, drag.edge, at, store.magnet)
        const found = findClip(previewProject, drag.clipId)
        const previewClip = found ? found.clip : drag.originClip
        drag.previewProject = previewProject
        drag.previewClip = previewClip

        const view = clipViews.get(drag.clipId)
        if (view) {
            syncClipView(view, previewClip, view.track, view.rowTop, view.rowHeight)
        }
        showSnapLine(snappedAt)
        const edgeTime = drag.edge === "start" ? previewClip.start : clipEnd(previewClip)
        const deltaDur = previewClip.duration - drag.originClip.duration
        showTooltip(
            `${formatTimePrecise(edgeTime)}  (${formatDelta(deltaDur)})`,
            drag.lastClientX,
            drag.lastClientY,
        )
    }

    const updateFadeDrag = (drag: FadeDrag): void => {
        const found = findClip(store.project, drag.clipId)
        if (!found) return
        const clip = found.clip
        const stagePt = pointerToStage(drag.lastClientX, drag.lastClientY)
        const localT = stagePt.x / store.zoom - clip.start
        const maxVal = drag.edge === "in"
            ? Math.max(0, clip.duration - clip.fadeOut)
            : Math.max(0, clip.duration - clip.fadeIn)
        const rawVal = drag.edge === "in" ? localT : clip.duration - localT
        drag.value = round(clamp(rawVal, 0, maxVal))

        const view = clipViews.get(drag.clipId)
        if (view) {
            const fadeIn = drag.edge === "in" ? drag.value : clip.fadeIn
            const fadeOut = drag.edge === "out" ? drag.value : clip.fadeOut
            syncFadeVisuals(view, fadeIn, fadeOut, Math.max(2, clip.duration * store.zoom), true)
        }
        showTooltip(
            `${drag.edge === "in" ? t("Fade in") : t("Fade out")}: ${drag.value.toFixed(2)}s`,
            drag.lastClientX,
            drag.lastClientY,
        )
    }

    const updateMarqueeDrag = (drag: MarqueeDrag): void => {
        const pt = pointerToStage(drag.lastClientX, drag.lastClientY)
        const x0 = Math.min(drag.startStageX, pt.x)
        const x1 = Math.max(drag.startStageX, pt.x)
        const y0 = Math.min(drag.startStageY, pt.y)
        const y1 = Math.max(drag.startStageY, pt.y)

        marqueeEl.style.display = "block"
        marqueeEl.style.left = `${x0}px`
        marqueeEl.style.top = `${y0}px`
        marqueeEl.style.width = `${Math.max(1, x1 - x0)}px`
        marqueeEl.style.height = `${Math.max(1, y1 - y0)}px`

        const t0 = x0 / store.zoom
        const t1 = x1 / store.zoom
        const hit = new Set<Id>(drag.additive ? drag.initialSelection : [])
        for (const row of rows) {
            if (row.track.locked) continue
            if (row.top + row.height < y0 || row.top > y1) continue
            for (const clip of row.track.clips) {
                if (clipEnd(clip) < t0 || clip.start > t1) continue
                if (drag.additive && drag.initialSelection.has(clip.id)) {
                    hit.delete(clip.id)
                } else {
                    hit.add(clip.id)
                }
            }
        }
        const selKey = [...hit].sort().join(",")
        if (selKey !== drag.lastSelectionKey) {
            drag.lastSelectionKey = selKey
            store.select(hit)
        }
    }

    const scheduleRulerJump = (drag: RulerDrag, clientX: number): void => {
        const rect = rulerWrap.getBoundingClientRect()
        const rawTime = (clientX - rect.left + scrollEl.scrollLeft) / store.zoom
        drag.pendingTime = clamp(rawTime, 0, Math.max(0, store.duration))
        if (drag.raf) return
        drag.raf = requestAnimationFrame(() => {
            drag.raf = 0
            if (activeDrag !== drag || drag.pendingTime === null) return
            const tSec = drag.pendingTime
            drag.pendingTime = null
            player.jump(tSec)
        })
    }

    const refreshActiveDrag = (altKey = false): void => {
        if (!activeDrag) return
        if (activeDrag.kind === "move") updateMoveDrag(activeDrag, altKey)
        else if (activeDrag.kind === "trim") updateTrimDrag(activeDrag, altKey)
        else if (activeDrag.kind === "fade") updateFadeDrag(activeDrag)
        else if (activeDrag.kind === "marquee") updateMarqueeDrag(activeDrag)
        else if (activeDrag.kind === "ruler") scheduleRulerJump(activeDrag, activeDrag.lastClientX)
    }

    const clearDragVisuals = (): void => {
        ghostsEl.textContent = ""
        marqueeEl.style.display = "none"
        showSnapLine(null)
        clearDropHighlight()
        hideTooltip()
        root.classList.remove("is-dragging", "is-panning", "is-trimming")
        for (const view of clipViews.values()) {
            view.el.classList.remove("is-moving")
        }
    }

    const cancelDrag = (): void => {
        if (!activeDrag) return
        const drag = activeDrag
        activeDrag = null
        stopAutoScroll()
        if (drag.kind === "ruler" && drag.raf) cancelAnimationFrame(drag.raf)
        clearDragVisuals()
        if (drag.kind === "marquee") {
            store.select(drag.initialSelection)
        } else if (drag.kind === "trim" || drag.kind === "fade") {
            syncVisible()
        }
    }

    const finishDrag = (): void => {
        if (!activeDrag) return
        const drag = activeDrag
        activeDrag = null
        stopAutoScroll()
        if (drag.kind === "ruler") {
            if (drag.raf) cancelAnimationFrame(drag.raf)
            if (drag.pendingTime !== null) player.jump(drag.pendingTime)
        }
        clearDragVisuals()

        if (drag.kind === "move") {
            if (!drag.started) {
                if (drag.additive) {
                    const next = new Set(store.selection)
                    if (drag.wasSelected) next.delete(drag.clickedId)
                    else next.add(drag.clickedId)
                    store.select(next)
                } else {
                    store.select([drag.clickedId])
                }
                return
            }
            if (Math.abs(drag.delta) > 1e-6 || drag.targetTrack !== null) {
                store.change(moveClips(store.project, drag.movingIds, drag.delta, drag.targetTrack, store.magnet))
            }
            return
        }

        if (drag.kind === "trim") {
            if (drag.previewProject !== store.project) {
                store.change(drag.previewProject)
            }
            return
        }

        if (drag.kind === "fade") {
            const orig = drag.edge === "in" ? drag.originClip.fadeIn : drag.originClip.fadeOut
            if (Math.abs(drag.value - orig) > 1e-6) {
                const patch = drag.edge === "in" ? { fadeIn: drag.value } : { fadeOut: drag.value }
                store.change(updateClips(store.project, [drag.clipId], patch))
            }
            return
        }
    }

    const handleBladeClick = (e: PointerEvent, view: ClipView): void => {
        const pt = pointerToStage(e.clientX, e.clientY)
        let at = pt.x / store.zoom
        if (store.snap && !e.altKey) {
            const pts = snapPoints(store.project, [], store.time)
            at = snap(at, pts, SNAP_PX / store.zoom)
        }
        store.change(splitClips(store.project, [view.id], at))
    }

    const onClipPointerDown = (e: PointerEvent, view: ClipView): void => {
        if (e.button === 1) {
            startPan(e)
            return
        }
        if (e.button !== 0) return
        if (view.track.locked) return
        e.stopPropagation()

        if (store.blade) {
            e.preventDefault()
            handleBladeClick(e, view)
            return
        }

        const wasSelected = store.selection.has(view.id)
        const additive = e.ctrlKey || e.metaKey || e.shiftKey
        if (!wasSelected && !additive) {
            store.select([view.id])
        } else if (!wasSelected && additive) {
            const next = new Set(store.selection)
            next.add(view.id)
            store.select(next)
        }
        view.el.focus({ preventScroll: true })

        const movingSet = new Set<Id>(wasSelected || additive ? store.selection : [view.id])
        if (!additive || !wasSelected) movingSet.add(view.id)

        const originClips: Clip[] = []
        const originTrackById = new Map<Id, Track>()
        let minStart = Infinity
        let maxEnd = -Infinity
        for (const tr of store.project.tracks) {
            if (tr.locked) continue
            for (const c of tr.clips) {
                if (!movingSet.has(c.id)) continue
                originClips.push(c)
                originTrackById.set(c.id, tr)
                if (c.start < minStart) minStart = c.start
                const ce = clipEnd(c)
                if (ce > maxEnd) maxEnd = ce
            }
        }
        if (originClips.length === 0) return

        const movingIds = originClips.map(c => c.id)
        const pt = pointerToStage(e.clientX, e.clientY)
        activeDrag = {
            kind: "move",
            pointerId: e.pointerId,
            startClientX: e.clientX,
            startClientY: e.clientY,
            lastClientX: e.clientX,
            lastClientY: e.clientY,
            startStageX: pt.x,
            started: false,
            clickedId: view.id,
            wasSelected,
            additive,
            movingIds,
            originClips,
            originTrackById,
            minStart,
            maxEnd,
            points: snapPoints(store.project, movingIds, store.time),
            delta: 0,
            targetTrack: null,
            indicatorY: null,
        }
        try {
            root.setPointerCapture(e.pointerId)
        } catch {
            // Pointer capture may fail for synthetic events.
        }
    }

    const startTrimDrag = (e: PointerEvent, view: ClipView, edge: "start" | "end"): void => {
        if (e.button !== 0 || view.track.locked || store.blade) return
        e.stopPropagation()
        e.preventDefault()
        if (!store.selection.has(view.id)) store.select([view.id])
        view.el.focus({ preventScroll: true })
        root.classList.add("is-trimming")
        activeDrag = {
            kind: "trim",
            pointerId: e.pointerId,
            lastClientX: e.clientX,
            lastClientY: e.clientY,
            clipId: view.id,
            edge,
            originClip: view.clip,
            points: snapPoints(store.project, [view.id], store.time),
            previewProject: store.project,
            previewClip: view.clip,
        }
        try {
            root.setPointerCapture(e.pointerId)
        } catch {
            // Pointer capture may fail for synthetic events.
        }
    }

    const startFadeDrag = (e: PointerEvent, view: ClipView, edge: "in" | "out"): void => {
        if (e.button !== 0 || view.track.locked || store.blade) return
        e.stopPropagation()
        e.preventDefault()
        activeDrag = {
            kind: "fade",
            pointerId: e.pointerId,
            lastClientX: e.clientX,
            lastClientY: e.clientY,
            clipId: view.id,
            edge,
            originClip: view.clip,
            value: edge === "in" ? view.clip.fadeIn : view.clip.fadeOut,
        }
        try {
            root.setPointerCapture(e.pointerId)
        } catch {
            // Pointer capture may fail for synthetic events.
        }
    }

    const startMarquee = (e: PointerEvent): void => {
        const pt = pointerToStage(e.clientX, e.clientY)
        const additive = e.ctrlKey || e.metaKey || e.shiftKey
        const initialSelection = new Set(store.selection)
        if (!additive && store.selection.size > 0) store.select([])
        activeDrag = {
            kind: "marquee",
            pointerId: e.pointerId,
            startStageX: pt.x,
            startStageY: pt.y,
            lastClientX: e.clientX,
            lastClientY: e.clientY,
            additive,
            initialSelection,
            lastSelectionKey: additive ? [...initialSelection].sort().join(",") : "",
        }
        try {
            root.setPointerCapture(e.pointerId)
        } catch {
            // Pointer capture may fail for synthetic events.
        }
    }

    const startPan = (e: PointerEvent): void => {
        e.preventDefault()
        e.stopPropagation()
        root.classList.add("is-panning")
        activeDrag = {
            kind: "pan",
            pointerId: e.pointerId,
            startClientX: e.clientX,
            startClientY: e.clientY,
            startScrollLeft: scrollEl.scrollLeft,
            startScrollTop: scrollEl.scrollTop,
        }
        try {
            root.setPointerCapture(e.pointerId)
        } catch {
            // Pointer capture may fail for synthetic events.
        }
    }

    rulerWrap.addEventListener("pointerdown", e => {
        if (e.button === 1) {
            startPan(e)
            return
        }
        if (e.button !== 0) return
        e.preventDefault()
        const drag: RulerDrag = {
            kind: "ruler",
            pointerId: e.pointerId,
            lastClientX: e.clientX,
            lastClientY: e.clientY,
            raf: 0,
            pendingTime: null,
        }
        activeDrag = drag
        try {
            root.setPointerCapture(e.pointerId)
        } catch {
            // Pointer capture may fail for synthetic events.
        }
        const rect = rulerWrap.getBoundingClientRect()
        const tSec = clamp((e.clientX - rect.left + scrollEl.scrollLeft) / store.zoom, 0, Math.max(0, store.duration))
        player.jump(tSec)
    })

    stageEl.addEventListener("pointerdown", e => {
        if (e.button === 1) {
            startPan(e)
            return
        }
        if (e.button !== 0 || store.blade) return
        startMarquee(e)
    })

    stageEl.addEventListener("pointermove", e => {
        if (!store.blade || activeDrag) {
            bladeGuideEl.style.display = "none"
            return
        }
        const pt = pointerToStage(e.clientX, e.clientY)
        let at = Math.max(0, pt.x / store.zoom)
        if (store.snap && !e.altKey) {
            at = Math.max(0, snap(at, snapPoints(store.project, [], store.time), SNAP_PX / store.zoom))
        }
        bladeGuideEl.style.display = "block"
        bladeGuideEl.style.transform = `translateX(${Math.round(at * store.zoom)}px)`
    })

    stageEl.addEventListener("pointerleave", () => {
        bladeGuideEl.style.display = "none"
    })

    root.addEventListener("pointermove", e => {
        if (!activeDrag || e.pointerId !== activeDrag.pointerId) return
        if (activeDrag.kind === "pan") {
            scrollEl.scrollLeft = Math.max(0, activeDrag.startScrollLeft - (e.clientX - activeDrag.startClientX))
            scrollEl.scrollTop = Math.max(0, activeDrag.startScrollTop - (e.clientY - activeDrag.startClientY))
            return
        }
        activeDrag.lastClientX = e.clientX
        activeDrag.lastClientY = e.clientY
        refreshActiveDrag(e.altKey)
        ensureAutoScroll()
    })

    const onPointerEnd = (e: PointerEvent): void => {
        if (!activeDrag || e.pointerId !== activeDrag.pointerId) return
        try {
            if (root.hasPointerCapture(e.pointerId)) root.releasePointerCapture(e.pointerId)
        } catch {
            // Ignore capture release errors.
        }
        finishDrag()
    }

    root.addEventListener("pointerup", onPointerEnd)
    root.addEventListener("pointercancel", e => {
        if (!activeDrag || e.pointerId !== activeDrag.pointerId) return
        cancelDrag()
    })

    window.addEventListener("keydown", e => {
        if (e.key === "Escape" && activeDrag) {
            e.preventDefault()
            e.stopPropagation()
            cancelDrag()
        }
    })

    const zoomByAt = (factor: number, clientX?: number, aroundTime?: number): void => {
        const prevZoom = store.zoom
        const nextZoom = clamp(prevZoom * factor, MIN_ZOOM, MAX_ZOOM)
        if (Math.abs(nextZoom - prevZoom) < 1e-6) return
        const rect = rulerWrap.getBoundingClientRect()
        const anchorPx = clientX !== undefined
            ? clamp(clientX - rect.left, 0, viewportWidth())
            : aroundTime !== undefined
                ? clamp(aroundTime * prevZoom - scrollEl.scrollLeft, 0, viewportWidth())
                : clamp(store.time * prevZoom - scrollEl.scrollLeft, 0, viewportWidth())
        const anchorTime = aroundTime !== undefined && clientX === undefined
            ? aroundTime
            : (scrollEl.scrollLeft + anchorPx) / prevZoom

        store.view({ zoom: nextZoom })
        const nextScroll = Math.max(0, anchorTime * nextZoom - anchorPx)
        scrollEl.scrollLeft = nextScroll
        syncPlayhead()
    }

    const onWheel = (e: WheelEvent): void => {
        if (e.ctrlKey || e.metaKey) {
            e.preventDefault()
            const factor = Math.exp(-e.deltaY * 0.0025)
            zoomByAt(factor, e.clientX)
            return
        }
        if (e.shiftKey) {
            e.preventDefault()
            const delta = Math.abs(e.deltaY) >= Math.abs(e.deltaX) ? e.deltaY : e.deltaX
            scrollEl.scrollLeft = Math.max(0, scrollEl.scrollLeft + delta)
            return
        }
        if (e.currentTarget === rulerWrap) {
            e.preventDefault()
            scrollEl.scrollLeft = Math.max(0, scrollEl.scrollLeft + e.deltaX)
            scrollEl.scrollTop = Math.max(0, scrollEl.scrollTop + e.deltaY)
        }
    }

    scrollEl.addEventListener("wheel", onWheel, { passive: false })
    rulerWrap.addEventListener("wheel", onWheel, { passive: false })

    scrollEl.addEventListener("scroll", () => {
        drawRuler()
        syncVisible()
        syncPlayhead()
    })

    // Drag and drop sources from media bin.
    const isSourceDrag = (e: DragEvent): boolean =>
        e.dataTransfer !== null && e.dataTransfer.types.includes("application/x-vidiem-source")

    stageEl.addEventListener("dragover", e => {
        if (!isSourceDrag(e)) return
        e.preventDefault()
        if (e.dataTransfer) e.dataTransfer.dropEffect = "copy"
        const pt = pointerToStage(e.clientX, e.clientY)
        let at = Math.max(0, pt.x / store.zoom)
        let snappedAt: number | null = null
        if (store.snap && !e.altKey) {
            const res = snapWithFlag(at, snapPoints(store.project, [], store.time), SNAP_PX / store.zoom)
            if (res.snapped) {
                at = Math.max(0, res.value)
                snappedAt = at
            }
        }
        dropPendingTime = at
        showSnapLine(snappedAt)

        const hitRow = rows.find(r => pt.y >= r.top && pt.y <= r.top + r.height) ?? null
        setDropHighlight(hitRow && !hitRow.track.locked ? hitRow : null)
    })

    stageEl.addEventListener("dragleave", e => {
        if (e.relatedTarget instanceof Node && stageEl.contains(e.relatedTarget)) return
        clearDropHighlight()
        showSnapLine(null)
        dropPendingTime = null
    })

    stageEl.addEventListener("drop", e => {
        if (!isSourceDrag(e)) return
        e.preventDefault()
        const sourceId = e.dataTransfer?.getData("application/x-vidiem-source") ?? ""
        const pt = pointerToStage(e.clientX, e.clientY)
        const at = dropPendingTime !== null ? dropPendingTime : Math.max(0, pt.x / store.zoom)
        const hitRow = rows.find(r => pt.y >= r.top && pt.y <= r.top + r.height) ?? null
        const trackId = hitRow && !hitRow.track.locked ? hitRow.track.id : null
        clearDropHighlight()
        showSnapLine(null)
        dropPendingTime = null
        if (sourceId) actions.dropSource(sourceId, round(at), trackId)
    })

    const ro = new ResizeObserver(() => {
        const w = scrollEl.clientWidth
        const h = scrollEl.clientHeight
        if (w === lastWidth && h === lastHeight) return
        lastWidth = w
        lastHeight = h
        updateFrameMetrics()
        drawRuler()
        syncVisible()
        syncPlayhead()
    })
    ro.observe(scrollEl)

    store.on("project", () => {
        if (activeDrag && activeDrag.kind !== "ruler" && activeDrag.kind !== "pan") {
            cancelDrag()
        }
        fullSync()
    })
    store.on("selection", syncSelectionOnly)
    store.on("time", syncPlayhead)
    store.on("view", () => {
        root.classList.toggle("is-blade", store.blade)
        if (!store.blade) bladeGuideEl.style.display = "none"
        updateFrameMetrics()
        drawRuler()
        syncVisible()
        syncPlayhead()
    })

    root.classList.toggle("is-blade", store.blade)
    fullSync()

    return {
        fit(): void {
            const vw = viewportWidth()
            const dur = Math.max(store.duration, 5)
            const nextZoom = clamp((vw - 40) / dur, MIN_ZOOM, MAX_ZOOM)
            store.view({ zoom: nextZoom })
            scrollEl.scrollLeft = 0
            syncPlayhead()
        },
        zoomBy(factor: number, aroundTime?: number): void {
            zoomByAt(factor, undefined, aroundTime)
        },
        reveal(time: number): void {
            const vw = viewportWidth()
            const x = time * store.zoom
            const pad = Math.min(48, vw * 0.15)
            if (x < scrollEl.scrollLeft + pad || x > scrollEl.scrollLeft + vw - pad) {
                scrollEl.scrollLeft = clamp(x - vw * 0.35, 0, Math.max(0, stageWidthPx() - vw))
                drawRuler()
                syncVisible()
                syncPlayhead()
            }
        },
    }
}
