// Lucide icons used: sliders-horizontal, palette, volume-2, volume-x, gauge, sparkles, type, chevron-left, chevron-right, diamond, rotate-ccw, rotate-cw, flip-horizontal-2, flip-vertical-2, pipette, scissors, snowflake, align-left, align-center, align-right, bold, italic, maximize-2, unfold-horizontal

import { MAX_AREAS, detachAudio, findClip, setKey, setSpeed, removeKey, updateClips, valueAt } from "../edit"
import { t } from "../i18n"
import { LOOKS } from "../looks"
import type { Player } from "../player"
import type { Store } from "../store"
import {
    KEY_LIMITS,
    MIN_CLIP,
    clipEnd,
    round,
    type Animation,
    type AnimationName,
    type Area,
    type Blend,
    type ChromaKey,
    type Clip,
    type ClipKind,
    type Colour,
    type Crop,
    type Id,
    type Key,
    type KeyProperty,
    type Project,
    type Source,
    type TextStyle,
} from "../types"
import { icon } from "./dom"

export interface InspectorActions {
    fonts(): string[]
    pickColour?(): Promise<string | null>
    freeze(clipId: Id): void
    /** Sets the volume so that the clip is as loud as speech should be. */
    even(id: Id): Promise<void>
    projectSettings(): { width: number; height: number; fps: number }
    setProject(change: Partial<Pick<Project, "width" | "height" | "fps" | "background" | "name">>): void
}

type TabId = "picture" | "colour" | "areas" | "sound" | "speed" | "animation" | "text"
type CaptionTextStyle = TextStyle & { highlight?: string }
type SyncFn = () => void

interface RatioPreset {
    label: string
    width: number
    height: number
}

interface ColourFieldSpec {
    key: keyof Colour
    label: string
    min: number
    max: number
}

interface TextPreset {
    id: string
    name: string
    style: Partial<CaptionTextStyle>
}

interface SliderOptions {
    label: string
    min: number
    max: number
    step: number
    defaultValue: number
    unit?: string
    precision?: number
    read: () => number | null
    write: (value: number, commit: boolean) => void
    toSlider?: (value: number) => number
    fromSlider?: (sliderValue: number) => number
    keyProp?: KeyProperty
    getClip?: () => Clip
    disabled?: () => boolean
    formatText?: (value: number) => string
}

const RATIOS: RatioPreset[] = [
    { label: "16:9", width: 1920, height: 1080 },
    { label: "9:16", width: 1080, height: 1920 },
    { label: "1:1", width: 1080, height: 1080 },
    { label: "4:5", width: 1080, height: 1350 },
    { label: "4:3", width: 1440, height: 1080 },
    { label: "21:9", width: 2520, height: 1080 },
]

const FRAME_RATES = [24, 25, 30, 50, 60]
const SPEED_PRESETS = [0.5, 1, 1.5, 2, 4]
const BLENDS: { value: Blend; label: string }[] = [
    { value: "normal", label: "Normal" },
    { value: "screen", label: "Screen" },
    { value: "multiply", label: "Multiply" },
    { value: "overlay", label: "Overlay" },
    { value: "add", label: "Add" },
    { value: "darken", label: "Darken" },
    { value: "lighten", label: "Lighten" },
]

const BASE_ANIMATIONS: { value: AnimationName; label: string }[] = [
    { value: "fade", label: "Fade" },
    { value: "slide-left", label: "Slide left" },
    { value: "slide-right", label: "Slide right" },
    { value: "slide-up", label: "Slide up" },
    { value: "slide-down", label: "Slide down" },
    { value: "zoom-in", label: "Zoom in" },
    { value: "zoom-out", label: "Zoom out" },
    { value: "spin", label: "Spin" },
    { value: "pop", label: "Pop" },
    { value: "blur", label: "Blur" },
]

const TEXT_ANIMATIONS: { value: AnimationName; label: string }[] = [
    ...BASE_ANIMATIONS,
    { value: "typewriter", label: "Typewriter" },
]

const COLOUR_LIGHT: ColourFieldSpec[] = [
    { key: "brightness", label: "Brightness", min: -100, max: 100 },
    { key: "contrast", label: "Contrast", min: -100, max: 100 },
    { key: "highlights", label: "Highlights", min: -100, max: 100 },
    { key: "shadows", label: "Shadows", min: -100, max: 100 },
]

const COLOUR_TONE: ColourFieldSpec[] = [
    { key: "saturation", label: "Saturation", min: -100, max: 100 },
    { key: "temperature", label: "Temperature", min: -100, max: 100 },
    { key: "tint", label: "Tint", min: -100, max: 100 },
]

const COLOUR_EFFECTS: ColourFieldSpec[] = [
    { key: "sharpen", label: "Sharpen", min: 0, max: 100 },
    { key: "blur", label: "Blur", min: 0, max: 100 },
    { key: "vignette", label: "Vignette", min: 0, max: 100 },
    { key: "grain", label: "Grain", min: 0, max: 100 },
]

const DEFAULT_CROP: Crop = { left: 0, top: 0, right: 0, bottom: 0 }
const DEFAULT_CHROMA: ChromaKey = { colour: "#00b140", tolerance: 0.3, softness: 0.1 }
const DEFAULT_OUTLINE = { colour: "#000000", width: 0.08 }
const DEFAULT_SHADOW = { colour: "#000000", blur: 0.12, x: 0.04, y: 0.06 }
const DEFAULT_BOX = { colour: "#000000aa", padding: 0.2, radius: 0.18 }
const KEY_MATCH_EPS = 0.01

const TEXT_PRESETS: TextPreset[] = [
    {
        id: "clean",
        name: "Clean",
        style: {
            colour: "#f7f8fa",
            bold: false,
            italic: false,
            letterSpacing: 0,
            outline: null,
            shadow: { colour: "#000000", blur: 0.18, x: 0, y: 0.05 },
            box: null,
        },
    },
    {
        id: "pop",
        name: "Bold Pop",
        style: {
            colour: "#ffd84d",
            bold: true,
            italic: false,
            letterSpacing: 0.01,
            outline: { colour: "#111318", width: 0.1 },
            shadow: { colour: "#000000", blur: 0.06, x: 0.04, y: 0.06 },
            box: null,
        },
    },
    {
        id: "cinema",
        name: "Cinema",
        style: {
            colour: "#fff2d6",
            bold: false,
            italic: true,
            letterSpacing: 0.08,
            outline: null,
            shadow: { colour: "#000000", blur: 0.22, x: 0, y: 0.04 },
            box: null,
        },
    },
    {
        id: "pill",
        name: "Pill",
        style: {
            colour: "#111318",
            bold: true,
            italic: false,
            letterSpacing: 0,
            outline: null,
            shadow: null,
            box: { colour: "#f5f7faee", padding: 0.28, radius: 0.5 },
        },
    },
    {
        id: "glow",
        name: "Glow",
        style: {
            colour: "#7ef9ff",
            bold: true,
            italic: false,
            letterSpacing: 0.03,
            outline: null,
            shadow: { colour: "#00b7d4", blur: 0.32, x: 0, y: 0 },
            box: { colour: "#06141aaa", padding: 0.2, radius: 0.2 },
        },
    },
    {
        id: "editorial",
        name: "Editorial",
        style: {
            colour: "#ffffff",
            bold: true,
            italic: false,
            align: "left",
            letterSpacing: 0.02,
            outline: null,
            shadow: null,
            box: { colour: "#12141bdd", padding: 0.26, radius: 0.06 },
        },
    },
]

const TAB_META: Record<TabId, { label: string; icon: string }> = {
    picture: { label: "Picture", icon: "sliders-horizontal" },
    colour: { label: "Colour", icon: "palette" },
    areas: { label: "Areas", icon: "scan" },
    sound: { label: "Sound", icon: "volume-2" },
    speed: { label: "Speed", icon: "gauge" },
    animation: { label: "Animation", icon: "sparkles" },
    text: { label: "Text", icon: "type" },
}

let idCounter = 0
const uid = (prefix: string): string => `${prefix}-${++idCounter}`

const clamp = (value: number, min: number, max: number): number => Math.min(max, Math.max(min, value))

const almost = (a: number, b: number, eps = 0.0005): boolean => Math.abs(a - b) <= eps

const formatNum = (value: number, precision: number): string => {
    const rounded = precision <= 0 ? Math.round(value) : Number(value.toFixed(precision))
    return Object.is(rounded, -0) ? "0" : String(rounded)
}

const formatSeconds = (seconds: number): string => {
    const safe = Math.max(0, seconds)
    if (safe < 60) return `${safe.toFixed(2)} s`
    const mins = Math.floor(safe / 60)
    const rest = safe - mins * 60
    return `${mins}:${rest.toFixed(2).padStart(5, "0")}`
}

const speedToSlider = (speed: number): number => {
    const clamped = clamp(speed, 0.1, 10)
    return Math.round(((Math.log10(clamped) + 1) / 2) * 1000)
}

const sliderToSpeed = (slider: number): number => {
    const raw = Math.pow(10, (clamp(slider, 0, 1000) / 1000) * 2 - 1)
    return round(clamp(Math.round(raw * 100) / 100, 0.1, 10))
}

const normalizeHex6 = (value: string, fallback = "#000000"): string => {
    const trimmed = value.trim()
    if (/^#[0-9a-fA-F]{6}$/.test(trimmed)) return trimmed.toLowerCase()
    if (/^#[0-9a-fA-F]{8}$/.test(trimmed)) return trimmed.slice(0, 7).toLowerCase()
    return fallback
}

const splitHexAlpha = (value: string, fallback = "#000000"): { hex: string; alpha: number } => {
    const trimmed = value.trim()
    if (/^#[0-9a-fA-F]{8}$/.test(trimmed)) {
        const alpha = parseInt(trimmed.slice(7, 9), 16) / 255
        return { hex: trimmed.slice(0, 7).toLowerCase(), alpha: clamp(alpha, 0, 1) }
    }
    return { hex: normalizeHex6(trimmed, fallback), alpha: 1 }
}

const joinHexAlpha = (hex: string, alpha: number): string => {
    const byte = Math.round(clamp(alpha, 0, 1) * 255).toString(16).padStart(2, "0")
    return `${normalizeHex6(hex)}${byte}`
}

const mixedOr = (values: number[], eps = 0.0005): number | null => {
    const first = values[0]
    if (first === undefined) return null
    for (let i = 1; i < values.length; i++) {
        const current = values[i]
        if (current === undefined || !almost(first, current, eps)) return null
    }
    return first
}

const colourValue = (clip: Clip, key: keyof Colour): number => clip.colour?.[key] ?? 0

const sourceOf = (project: Project, clip: Clip): Source | undefined =>
    clip.source === undefined ? undefined : project.sources.find(s => s.id === clip.source)

const clipHasAudio = (project: Project, clip: Clip): boolean => {
    if (clip.kind === "audio") return true
    if (clip.kind !== "video") return false
    return sourceOf(project, clip)?.hasAudio === true
}

const tabsForClip = (project: Project, clip: Clip): TabId[] => {
    if (clip.kind === "audio") return ["sound", "speed"]
    if (clip.kind === "text") return ["text", "picture", "animation"]
    if (clip.kind === "image") return ["picture", "colour", "areas", "animation"]
    return clipHasAudio(project, clip)
        ? ["picture", "colour", "areas", "sound", "speed", "animation"]
        : ["picture", "colour", "areas", "speed", "animation"]
}

const defaultTextStyle = (): CaptionTextStyle => ({
    content: "",
    font: "sans-serif",
    size: 0.07,
    colour: "#ffffff",
    bold: false,
    italic: false,
    align: "center",
    lineHeight: 1.2,
    letterSpacing: 0,
    outline: null,
    shadow: null,
    box: null,
    maxWidth: 0.85,
})

const getTextStyle = (clip: Clip): CaptionTextStyle => ({
    ...defaultTextStyle(),
    ...(clip.text as CaptionTextStyle | undefined),
})

const propPatch = (clip: Clip, prop: KeyProperty, value: number): Partial<Clip> => {
    const [min, max] = KEY_LIMITS[prop]
    const safe = round(clamp(value, min, max))
    if (prop === "x" || prop === "y" || prop === "scale" || prop === "rotation") {
        return { transform: { ...clip.transform, [prop]: safe } }
    }
    if (prop === "opacity") return { opacity: safe }
    return { volume: safe }
}

const sortedKeys = (clip: Clip, prop: KeyProperty): Key[] =>
    [...(clip.keys?.[prop] ?? [])].sort((a, b) => a.at - b.at)

const localPlayhead = (clip: Clip, time: number): number =>
    round(clamp(time - clip.start, 0, clip.duration))

const findKeyAt = (clip: Clip, prop: KeyProperty, time: number): Key | undefined => {
    const local = localPlayhead(clip, time)
    return sortedKeys(clip, prop).find(k => Math.abs(k.at - local) <= KEY_MATCH_EPS)
}

const h = <K extends keyof HTMLElementTagNameMap>(
    tag: K,
    attrs?: Record<string, string | boolean | number | undefined>,
    ...children: (Node | string | null | undefined)[]
): HTMLElementTagNameMap[K] => {
    const el = document.createElement(tag)
    if (attrs) {
        for (const [key, value] of Object.entries(attrs)) {
            if (value === undefined || value === false) continue
            if (key === "class") el.className = String(value)
            else if (value === true) el.setAttribute(key, "")
            else el.setAttribute(key, String(value))
        }
    }
    for (const child of children) {
        if (child !== null && child !== undefined) el.append(child)
    }
    return el
}

const iconEl = (name: string): Node => {
    const el = icon(name)
    if (el instanceof Element) el.setAttribute("aria-hidden", "true")
    return el
}

const applySampleStyle = (sample: HTMLElement, style: Partial<CaptionTextStyle>): void => {
    sample.style.color = style.colour ?? "#ffffff"
    sample.style.fontWeight = style.bold ? "700" : "400"
    sample.style.fontStyle = style.italic ? "italic" : "normal"
    sample.style.letterSpacing = `${(style.letterSpacing ?? 0) * 0.6}em`
    if (style.box) {
        sample.style.background = style.box.colour
        sample.style.padding = `2px ${Math.round(4 + style.box.padding * 18)}px`
        sample.style.borderRadius = `${Math.round(style.box.radius * 18)}px`
    } else {
        sample.style.background = "transparent"
        sample.style.padding = "2px 6px"
        sample.style.borderRadius = "4px"
    }
    const shadows: string[] = []
    if (style.outline) {
        const c = style.outline.colour
        shadows.push(`-1px -1px 0 ${c}`, `1px -1px 0 ${c}`, `-1px 1px 0 ${c}`, `1px 1px 0 ${c}`)
    }
    if (style.shadow) {
        const sx = Math.round(style.shadow.x * 16)
        const sy = Math.round(style.shadow.y * 16)
        const sb = Math.max(1, Math.round(style.shadow.blur * 22))
        shadows.push(`${sx}px ${sy}px ${sb}px ${style.shadow.colour}`)
    }
    sample.style.textShadow = shadows.length > 0 ? shadows.join(", ") : "none"
}

export function startInspector(
    host: HTMLElement,
    store: Store,
    player: Player,
    actions: InspectorActions,
): { show(tab: string): void } {
    host.classList.add("inspector")

    let activeTab: TabId = "picture"
    let lastKind: ClipKind | "none" | "multi" = "none"
    let lastSelectionKey = ""
    let useForAllCaptions = false
    let syncs: SyncFn[] = []

    const getChosen = (): Clip[] => store.chosen

    const getSingleClip = (id: Id): Clip | undefined => findClip(store.project, id)?.clip

    const applyUpdate = (
        ids: Id[],
        change: Partial<Clip> | ((clip: Clip) => Partial<Clip>),
        mergeKey: string,
        commit = false,
    ): void => {
        const next = updateClips(store.project, ids, change)
        store.change(next, `inspector-${mergeKey}`)
        if (commit) store.endMerge()
    }

    const applyProp = (
        clipId: Id,
        prop: KeyProperty,
        value: number,
        mergeKey: string,
        commit = false,
    ): void => {
        const clip = getSingleClip(clipId)
        if (!clip) return
        const [min, max] = KEY_LIMITS[prop]
        const safe = round(clamp(value, min, max))
        const existing = clip.keys?.[prop]
        if (existing && existing.length > 0) {
            const local = localPlayhead(clip, store.time)
            const next = setKey(store.project, clip.id, prop, local, safe)
            store.change(next, `inspector-${mergeKey}`)
        } else {
            const next = updateClips(store.project, [clip.id], c => propPatch(c, prop, safe))
            store.change(next, `inspector-${mergeKey}`)
        }
        if (commit) store.endMerge()
    }

    const allCaptionIds = (fallback: Id): Id[] => {
        if (!useForAllCaptions) return [fallback]
        const ids = store.project.tracks.flatMap(tr => tr.clips.filter(c => c.caption === true).map(c => c.id))
        return ids.length > 0 ? ids : [fallback]
    }

    const syncCaptionsFrom = (sourceClip: Clip): void => {
        const targetIds = store.project.tracks.flatMap(tr =>
            tr.clips.filter(c => c.caption === true && c.id !== sourceClip.id).map(c => c.id),
        )
        if (targetIds.length === 0) return
        const srcStyle = getTextStyle(sourceClip)
        const next = updateClips(store.project, targetIds, c => ({
            transform: { ...sourceClip.transform },
            text: {
                ...srcStyle,
                content: c.text?.content ?? "",
            } as TextStyle,
        }))
        store.change(next, "inspector-caption-all")
        store.endMerge()
    }

    const applyTextPatch = (clipId: Id, patch: Partial<CaptionTextStyle>, mergeKey: string, commit = false): void => {
        const clip = getSingleClip(clipId)
        if (!clip) return
        const applyContentOnly = "content" in patch && Object.keys(patch).length === 1
        const ids = clip.caption && !applyContentOnly ? allCaptionIds(clipId) : [clipId]
        const next = updateClips(store.project, ids, c => {
            const current = getTextStyle(c)
            const merged = { ...current, ...patch }
            if (c.id !== clipId) merged.content = current.content
            return { text: merged as TextStyle }
        })
        store.change(next, `inspector-${mergeKey}`)
        if (commit) store.endMerge()
    }

    const applyCaptionTransform = (
        clipId: Id,
        prop: KeyProperty,
        value: number,
        mergeKey: string,
        commit = false,
    ): void => {
        const clip = getSingleClip(clipId)
        if (!clip) return
        if (clip.caption && useForAllCaptions && (prop === "x" || prop === "y" || prop === "scale" || prop === "rotation")) {
            const ids = allCaptionIds(clipId)
            applyProp(clipId, prop, value, mergeKey, false)
            const updated = getSingleClip(clipId)
            if (updated) {
                const others = ids.filter(id => id !== clipId)
                if (others.length > 0) {
                    applyUpdate(others, c => propPatch(c, prop, value), mergeKey, false)
                }
            }
            if (commit) store.endMerge()
            return
        }
        applyProp(clipId, prop, value, mergeKey, commit)
    }

    const toggleKey = (clipId: Id, prop: KeyProperty): void => {
        const clip = getSingleClip(clipId)
        if (!clip) return
        const local = localPlayhead(clip, store.time)
        const existing = findKeyAt(clip, prop, store.time)
        const next = existing
            ? removeKey(store.project, clip.id, prop, existing.at)
            : setKey(store.project, clip.id, prop, local, round(valueAt(clip, prop, store.time)))
        store.change(next, `inspector-key-${prop}`)
        store.endMerge()
    }

    const jumpKey = (clipId: Id, prop: KeyProperty, direction: -1 | 1): void => {
        const clip = getSingleClip(clipId)
        if (!clip) return
        const keys = sortedKeys(clip, prop)
        if (keys.length === 0) return
        const local = localPlayhead(clip, store.time)
        const target = direction < 0
            ? [...keys].reverse().find(k => k.at < local - KEY_MATCH_EPS)
            : keys.find(k => k.at > local + KEY_MATCH_EPS)
        if (target) player.jump(round(clip.start + target.at))
    }

    const addSection = (parent: HTMLElement, title: string, onReset?: () => void): HTMLElement => {
        const body = h("div", { class: "ins-section-body" })
        const header = h("div", { class: "ins-section-head" }, h("h3", { class: "ins-section-title" }, t(title)))
        if (onReset) {
            const resetBtn = h(
                "button",
                { type: "button", class: "ins-icon-btn", "aria-label": t("Reset {0}", t(title)), title: t("Reset {0}", t(title)) },
                iconEl("rotate-ccw"),
            )
            resetBtn.addEventListener("click", () => {
                onReset()
                store.endMerge()
            })
            header.append(resetBtn)
        }
        parent.append(h("section", { class: "ins-section" }, header, body))
        return body
    }

    const addSliderControl = (parent: HTMLElement, opts: SliderOptions): HTMLElement => {
        const rangeId = uid("ins-r")
        const numId = uid("ins-n")
        const precision = opts.precision ?? (opts.step < 0.1 ? 2 : opts.step < 1 ? 1 : 0)
        const toSlider = opts.toSlider ?? ((v: number) => v)
        const fromSlider = opts.fromSlider ?? ((s: number) => s)
        const sliderMin = opts.toSlider ? 0 : opts.min
        const sliderMax = opts.toSlider ? 1000 : opts.max
        const sliderStep = opts.toSlider ? 1 : opts.step

        const label = h(
            "label",
            { class: "ins-label ins-scrub-label", for: rangeId, title: t("Double-click to reset") },
            t(opts.label),
        )

        const topRow = h("div", { class: "ins-row-top" }, label)
        let prevBtn: HTMLButtonElement | null = null
        let keyBtn: HTMLButtonElement | null = null
        let nextBtn: HTMLButtonElement | null = null

        if (opts.keyProp && opts.getClip) {
            const prop = opts.keyProp
            const getClip = opts.getClip
            prevBtn = h(
                "button",
                { type: "button", class: "ins-key-btn", "aria-label": t("Previous keyframe for {0}", t(opts.label)) },
                iconEl("chevron-left"),
            )
            keyBtn = h(
                "button",
                { type: "button", class: "ins-key-btn ins-key-diamond", "aria-label": t("Toggle keyframe for {0}", t(opts.label)), "aria-pressed": "false" },
                iconEl("diamond"),
            )
            nextBtn = h(
                "button",
                { type: "button", class: "ins-key-btn", "aria-label": t("Next keyframe for {0}", t(opts.label)) },
                iconEl("chevron-right"),
            )
            prevBtn.addEventListener("click", () => jumpKey(getClip().id, prop, -1))
            keyBtn.addEventListener("click", () => toggleKey(getClip().id, prop))
            nextBtn.addEventListener("click", () => jumpKey(getClip().id, prop, 1))
            topRow.append(h("div", { class: "ins-key-group" }, prevBtn, keyBtn, nextBtn))
        }

        const range = h("input", {
            id: rangeId,
            type: "range",
            class: "ins-range",
            min: sliderMin,
            max: sliderMax,
            step: sliderStep,
            "aria-label": t(opts.label),
        })

        const num = h("input", {
            id: numId,
            type: "text",
            inputmode: "decimal",
            class: "ins-num",
            "aria-label": t("{0} value", t(opts.label)),
        })

        const controls = h("div", { class: "ins-slider-row" }, range, num)
        if (opts.unit) controls.append(h("span", { class: "ins-unit", "aria-hidden": "true" }, opts.unit))

        const row = h("div", { class: "ins-control" }, topRow, controls)
        parent.append(row)

        const reset = (): void => {
            if (opts.disabled?.()) return
            opts.write(opts.defaultValue, true)
        }

        // Double-click resets, dragging past a small threshold scrubs with pointer capture.
        let scrubStartX = 0
        let scrubStartVal = opts.defaultValue
        let scrubbing = false
        let scrubActive = false

        label.addEventListener("dblclick", e => {
            e.preventDefault()
            reset()
        })

        label.addEventListener("pointerdown", e => {
            if (e.button !== 0 || opts.disabled?.()) return
            scrubActive = true
            scrubbing = false
            scrubStartX = e.clientX
            scrubStartVal = opts.read() ?? opts.defaultValue
            label.setPointerCapture(e.pointerId)
        })

        label.addEventListener("pointermove", e => {
            if (!scrubActive) return
            const dx = e.clientX - scrubStartX
            if (!scrubbing && Math.abs(dx) < 4) return
            scrubbing = true
            const scale = e.shiftKey ? 0.25 : 1
            const sStart = toSlider(scrubStartVal)
            const sDelta = ((dx * scale) / 160) * (sliderMax - sliderMin)
            const raw = fromSlider(clamp(sStart + sDelta, sliderMin, sliderMax))
            const snapped = opts.toSlider ? raw : Math.round(raw / opts.step) * opts.step
            opts.write(clamp(snapped, opts.min, opts.max), false)
        })

        const endScrub = (e: PointerEvent): void => {
            if (!scrubActive) return
            scrubActive = false
            if (label.hasPointerCapture(e.pointerId)) label.releasePointerCapture(e.pointerId)
            if (scrubbing) {
                scrubbing = false
                store.endMerge()
            }
        }
        label.addEventListener("pointerup", endScrub)
        label.addEventListener("pointercancel", endScrub)

        range.addEventListener("input", () => {
            const val = fromSlider(Number(range.value))
            opts.write(val, false)
        })
        range.addEventListener("change", () => store.endMerge())

        const commitNum = (): void => {
            const cleaned = num.value.replace(",", ".").replace(/[^\d.+-]/g, "")
            if (cleaned === "" || cleaned === "-" || cleaned === "+") {
                sync()
                return
            }
            const parsed = Number(cleaned)
            if (!Number.isFinite(parsed)) {
                sync()
                return
            }
            opts.write(parsed, true)
        }

        num.addEventListener("keydown", e => {
            if (e.key === "Enter") {
                e.preventDefault()
                commitNum()
                num.blur()
            } else if (e.key === "Escape") {
                e.preventDefault()
                sync()
                num.blur()
            } else if (e.key === "ArrowUp" || e.key === "ArrowDown") {
                e.preventDefault()
                const base = opts.read() ?? opts.defaultValue
                const delta = (e.key === "ArrowUp" ? 1 : -1) * opts.step * (e.shiftKey ? 10 : 1)
                opts.write(clamp(round(base + delta), opts.min, opts.max), false)
            }
        })
        num.addEventListener("keyup", e => {
            if (e.key === "ArrowUp" || e.key === "ArrowDown") store.endMerge()
        })
        num.addEventListener("change", commitNum)
        num.addEventListener("blur", commitNum)

        const sync: SyncFn = () => {
            const isDisabled = opts.disabled?.() === true
            range.disabled = isDisabled
            num.disabled = isDisabled
            row.classList.toggle("is-disabled", isDisabled)

            const val = opts.read()
            if (val === null) {
                range.classList.add("is-mixed")
                range.setAttribute("aria-valuetext", t("Mixed"))
                if (document.activeElement !== num) num.value = "–"
            } else {
                range.classList.remove("is-mixed")
                const sliderPos = clamp(toSlider(clamp(val, opts.min, opts.max)), sliderMin, sliderMax)
                if (document.activeElement !== range) range.value = String(sliderPos)
                const text = opts.formatText ? opts.formatText(val) : formatNum(val, precision)
                range.setAttribute("aria-valuetext", opts.unit ? `${text} ${opts.unit}` : text)
                if (document.activeElement !== num) num.value = text
            }

            if (opts.keyProp && opts.getClip && prevBtn && keyBtn && nextBtn) {
                const clip = opts.getClip()
                const keys = sortedKeys(clip, opts.keyProp)
                const local = localPlayhead(clip, store.time)
                const onKey = keys.some(k => Math.abs(k.at - local) <= KEY_MATCH_EPS)
                const hasPrev = keys.some(k => k.at < local - KEY_MATCH_EPS)
                const hasNext = keys.some(k => k.at > local + KEY_MATCH_EPS)
                keyBtn.classList.toggle("is-active", onKey)
                keyBtn.classList.toggle("has-keys", keys.length > 0)
                keyBtn.setAttribute("aria-pressed", String(onKey))
                prevBtn.disabled = !hasPrev
                nextBtn.disabled = !hasNext
            }
        }

        syncs.push(sync)
        sync()
        return row
    }

    const addToggleControl = (
        parent: HTMLElement,
        labelText: string,
        read: () => boolean,
        write: (value: boolean) => void,
    ): HTMLElement => {
        const inputId = uid("ins-t")
        const input = h("input", { id: inputId, type: "checkbox", class: "ins-switch-input" })
        const label = h("label", { class: "ins-switch-row", for: inputId },
            h("span", { class: "ins-label" }, t(labelText)),
            input,
            h("span", { class: "ins-switch-track", "aria-hidden": "true" }, h("span", { class: "ins-switch-thumb" })),
        )
        input.addEventListener("change", () => {
            write(input.checked)
            store.endMerge()
        })
        const sync: SyncFn = () => {
            input.checked = read()
        }
        syncs.push(sync)
        sync()
        parent.append(label)
        return label
    }

    const addSelectControl = (
        parent: HTMLElement,
        labelText: string,
        options: { value: string; label: string }[],
        read: () => string,
        write: (value: string) => void,
    ): HTMLSelectElement => {
        const selId = uid("ins-s")
        const select = h("select", { id: selId, class: "ins-select", "aria-label": t(labelText) })
        for (const opt of options) {
            select.append(h("option", { value: opt.value }, opt.label))
        }
        select.addEventListener("change", () => {
            write(select.value)
            store.endMerge()
        })
        const row = h("div", { class: "ins-control ins-inline-row" },
            h("label", { class: "ins-label", for: selId }, t(labelText)),
            select,
        )
        const sync: SyncFn = () => {
            const val = read()
            if (document.activeElement !== select) select.value = val
        }
        syncs.push(sync)
        sync()
        parent.append(row)
        return select
    }

    const addColourControl = (
        parent: HTMLElement,
        labelText: string,
        read: () => string,
        write: (value: string, commit: boolean) => void,
        withAlpha = false,
    ): HTMLElement => {
        const pickerId = uid("ins-c")
        const hexId = uid("ins-h")
        const picker = h("input", { id: pickerId, type: "color", class: "ins-colour-swatch", "aria-label": t(labelText) })
        const hex = h("input", { id: hexId, type: "text", class: "ins-hex", "aria-label": t("{0} hex colour", t(labelText)) })
        const pickRow = h("div", { class: "ins-colour-inputs" }, picker, hex)

        if (actions.pickColour) {
            const pipette = h(
                "button",
                { type: "button", class: "ins-icon-btn", "aria-label": t("Pick {0} from picture", t(labelText)), title: t("Pick colour") },
                iconEl("pipette"),
            )
            pipette.addEventListener("click", async () => {
                const chosen = await actions.pickColour?.()
                if (!chosen) return
                const current = splitHexAlpha(read())
                write(withAlpha ? joinHexAlpha(chosen, current.alpha) : normalizeHex6(chosen), true)
            })
            pickRow.append(pipette)
        }

        picker.addEventListener("input", () => {
            const current = splitHexAlpha(read())
            write(withAlpha ? joinHexAlpha(picker.value, current.alpha) : normalizeHex6(picker.value), false)
        })
        picker.addEventListener("change", () => store.endMerge())

        const commitHex = (): void => {
            const raw = hex.value.trim()
            if (/^#[0-9a-fA-F]{6}([0-9a-fA-F]{2})?$/.test(raw)) {
                write(withAlpha ? (raw.length === 9 ? raw.toLowerCase() : joinHexAlpha(raw, splitHexAlpha(read()).alpha)) : raw.slice(0, 7).toLowerCase(), true)
            } else {
                sync()
            }
        }
        hex.addEventListener("keydown", e => {
            if (e.key === "Enter") {
                e.preventDefault()
                commitHex()
                hex.blur()
            }
        })
        hex.addEventListener("change", commitHex)

        const row = h("div", { class: "ins-control ins-inline-row" },
            h("label", { class: "ins-label", for: pickerId }, t(labelText)),
            pickRow,
        )
        parent.append(row)

        const sync: SyncFn = () => {
            const val = read()
            const { hex: h6 } = splitHexAlpha(val)
            if (document.activeElement !== picker) picker.value = h6
            if (document.activeElement !== hex) hex.value = withAlpha ? joinHexAlpha(h6, splitHexAlpha(val).alpha) : h6
        }
        syncs.push(sync)
        sync()

        if (withAlpha) {
            addSliderControl(parent, {
                label: "Box opacity",
                min: 0,
                max: 100,
                step: 1,
                defaultValue: 67,
                unit: "%",
                precision: 0,
                read: () => round(splitHexAlpha(read()).alpha * 100),
                write: (v, commit) => {
                    const { hex: h6 } = splitHexAlpha(read())
                    write(joinHexAlpha(h6, clamp(v / 100, 0, 1)), commit)
                },
            })
        }
        return row
    }

    const buildProjectView = (container: HTMLElement): void => {
        const general = addSection(container, "Project")
        const nameId = uid("ins-proj-name")
        const nameInput = h("input", { id: nameId, type: "text", class: "ins-text-input", "aria-label": t("Project name") })
        nameInput.addEventListener("input", () => actions.setProject({ name: nameInput.value }))
        nameInput.addEventListener("change", () => store.endMerge())
        nameInput.addEventListener("keydown", e => {
            if (e.key === "Enter") {
                e.preventDefault()
                nameInput.blur()
            }
        })
        general.append(h("div", { class: "ins-control" },
            h("label", { class: "ins-label", for: nameId }, t("Name")),
            nameInput,
        ))
        syncs.push(() => {
            if (document.activeElement !== nameInput) nameInput.value = store.project.name
        })

        const sizeInfo = h("span", { class: "ins-meta" })
        const ratioGrid = h("div", { class: "ins-btn-grid ins-cols-3" })
        const ratioBtns = RATIOS.map(r => {
            const btn = h("button", { type: "button", class: "ins-chip-btn", "aria-pressed": "false" },
                h("span", { class: "ins-ratio-label" }, r.label),
                h("span", { class: "ins-ratio-size" }, `${r.width}×${r.height}`),
            )
            btn.addEventListener("click", () => {
                actions.setProject({ width: r.width, height: r.height })
                store.endMerge()
            })
            ratioGrid.append(btn)
            return { ratio: r, btn }
        })
        const picture = addSection(container, "Picture size")
        picture.append(ratioGrid, sizeInfo)
        syncs.push(() => {
            const s = actions.projectSettings()
            sizeInfo.textContent = `${s.width} × ${s.height}`
            for (const item of ratioBtns) {
                const active = s.width === item.ratio.width && s.height === item.ratio.height
                item.btn.classList.toggle("is-active", active)
                item.btn.setAttribute("aria-pressed", String(active))
            }
        })

        const fpsGrid = h("div", { class: "ins-btn-grid ins-cols-5" })
        const fpsBtns = FRAME_RATES.map(fps => {
            const btn = h("button", { type: "button", class: "ins-chip-btn", "aria-pressed": "false" }, String(fps))
            btn.addEventListener("click", () => {
                actions.setProject({ fps })
                store.endMerge()
            })
            fpsGrid.append(btn)
            return { fps, btn }
        })
        const rate = addSection(container, "Frame rate")
        rate.append(fpsGrid)
        syncs.push(() => {
            const s = actions.projectSettings()
            for (const item of fpsBtns) {
                const active = s.fps === item.fps
                item.btn.classList.toggle("is-active", active)
                item.btn.setAttribute("aria-pressed", String(active))
            }
        })

        const bg = addSection(container, "Background")
        addColourControl(
            bg,
            "Colour",
            () => store.project.background,
            (val, commit) => {
                actions.setProject({ background: val })
                if (commit) store.endMerge()
            },
        )
    }

    const addPositionControls = (
        section: HTMLElement,
        clipId: Id,
        writeProp: (prop: KeyProperty, value: number, mergeKey: string, commit: boolean) => void,
    ): void => {
        const getClip = (): Clip => getSingleClip(clipId)!
        addSliderControl(section, {
            label: "Position X",
            min: -300,
            max: 300,
            step: 0.5,
            defaultValue: 0,
            unit: "%",
            precision: 1,
            keyProp: "x",
            getClip,
            read: () => round(valueAt(getClip(), "x", store.time) * 100),
            write: (v, commit) => writeProp("x", v / 100, "x", commit),
        })
        addSliderControl(section, {
            label: "Position Y",
            min: -300,
            max: 300,
            step: 0.5,
            defaultValue: 0,
            unit: "%",
            precision: 1,
            keyProp: "y",
            getClip,
            read: () => round(valueAt(getClip(), "y", store.time) * 100),
            write: (v, commit) => writeProp("y", v / 100, "y", commit),
        })
        addSliderControl(section, {
            label: "Scale",
            min: 1,
            max: 1000,
            step: 1,
            defaultValue: 100,
            unit: "%",
            precision: 0,
            keyProp: "scale",
            getClip,
            read: () => round(valueAt(getClip(), "scale", store.time) * 100),
            write: (v, commit) => writeProp("scale", v / 100, "scale", commit),
        })
        addSliderControl(section, {
            label: "Rotation",
            min: -180,
            max: 180,
            step: 0.5,
            defaultValue: 0,
            unit: "°",
            precision: 1,
            keyProp: "rotation",
            getClip,
            read: () => round(valueAt(getClip(), "rotation", store.time)),
            write: (v, commit) => writeProp("rotation", v, "rotation", commit),
        })
        addSliderControl(section, {
            label: "Opacity",
            min: 0,
            max: 100,
            step: 1,
            defaultValue: 100,
            unit: "%",
            precision: 0,
            keyProp: "opacity",
            getClip,
            read: () => round(valueAt(getClip(), "opacity", store.time) * 100),
            write: (v, commit) => writeProp("opacity", v / 100, "opacity", commit),
        })
    }

    const buildPictureTab = (container: HTMLElement, clipId: Id, placeOnly: boolean): void => {
        const getClip = (): Clip => getSingleClip(clipId)!

        const transformSec = addSection(container, "Transform", () => {
            const clip = getClip()
            if (clip.caption && useForAllCaptions) {
                const ids = allCaptionIds(clipId)
                applyUpdate(ids, c => ({
                    transform: { ...c.transform, x: 0, y: 0, scale: 1, rotation: 0 },
                    opacity: 1,
                }), "transform-reset", true)
            } else {
                applyUpdate([clipId], c => ({
                    transform: { ...c.transform, x: 0, y: 0, scale: 1, rotation: 0 },
                    opacity: 1,
                }), "transform-reset", true)
            }
        })
        addPositionControls(transformSec, clipId, (prop, val, key, commit) => {
            if (placeOnly) applyCaptionTransform(clipId, prop, val, key, commit)
            else applyProp(clipId, prop, val, key, commit)
        })

        if (placeOnly) return

        const frameSec = addSection(container, "Framing", () => {
            applyUpdate([clipId], c => ({
                fit: "contain",
                blurBack: false,
                blend: "normal",
                transform: { ...c.transform, flipX: false, flipY: false },
            }), "framing-reset", true)
        })

        const containBtn = h("button", { type: "button", class: "ins-chip-btn", "aria-pressed": "false" },
            iconEl("maximize-2"), h("span", undefined, t("Whole clip")),
        )
        const coverBtn = h("button", { type: "button", class: "ins-chip-btn", "aria-pressed": "false" },
            iconEl("unfold-horizontal"), h("span", undefined, t("Fill picture")),
        )
        containBtn.addEventListener("click", () => applyUpdate([clipId], { fit: "contain" }, "fit", true))
        coverBtn.addEventListener("click", () => applyUpdate([clipId], { fit: "cover" }, "fit", true))
        frameSec.append(h("div", { class: "ins-control" },
            h("span", { class: "ins-label" }, t("Fit")),
            h("div", { class: "ins-btn-grid ins-cols-2" }, containBtn, coverBtn),
        ))

        const flipXBtn = h("button", { type: "button", class: "ins-chip-btn", "aria-pressed": "false" },
            iconEl("flip-horizontal-2"), h("span", undefined, t("Flip X")),
        )
        const flipYBtn = h("button", { type: "button", class: "ins-chip-btn", "aria-pressed": "false" },
            iconEl("flip-vertical-2"), h("span", undefined, t("Flip Y")),
        )
        const turnBtn = h("button", { type: "button", class: "ins-chip-btn" },
            iconEl("rotate-cw"), h("span", undefined, t("Turn 90°")),
        )
        flipXBtn.addEventListener("click", () =>
            applyUpdate([clipId], c => ({ transform: { ...c.transform, flipX: !c.transform.flipX } }), "flip-x", true),
        )
        flipYBtn.addEventListener("click", () =>
            applyUpdate([clipId], c => ({ transform: { ...c.transform, flipY: !c.transform.flipY } }), "flip-y", true),
        )
        turnBtn.addEventListener("click", () => {
            const c = getClip()
            let next = round(valueAt(c, "rotation", store.time) + 90)
            while (next > 180) next -= 360
            while (next < -180) next += 360
            applyProp(clipId, "rotation", next, "turn-90", true)
        })
        frameSec.append(h("div", { class: "ins-btn-grid ins-cols-3" }, flipXBtn, flipYBtn, turnBtn))

        addToggleControl(frameSec, "Blurred background", () => getClip().blurBack === true, val =>
            applyUpdate([clipId], { blurBack: val }, "blur-back", true),
        )
        addSelectControl(
            frameSec,
            "Blend mode",
            BLENDS.map(b => ({ value: b.value, label: t(b.label) })),
            () => getClip().blend ?? "normal",
            val => applyUpdate([clipId], { blend: val as Blend }, "blend", true),
        )

        syncs.push(() => {
            const c = getClip()
            containBtn.classList.toggle("is-active", c.fit === "contain")
            containBtn.setAttribute("aria-pressed", String(c.fit === "contain"))
            coverBtn.classList.toggle("is-active", c.fit === "cover")
            coverBtn.setAttribute("aria-pressed", String(c.fit === "cover"))
            flipXBtn.classList.toggle("is-active", c.transform.flipX === true)
            flipXBtn.setAttribute("aria-pressed", String(c.transform.flipX === true))
            flipYBtn.classList.toggle("is-active", c.transform.flipY === true)
            flipYBtn.setAttribute("aria-pressed", String(c.transform.flipY === true))
        })

        const cropSec = addSection(container, "Crop", () => {
            applyUpdate([clipId], { crop: undefined }, "crop-reset", true)
        })
        const sides: { key: keyof Crop; opp: keyof Crop; label: string }[] = [
            { key: "left", opp: "right", label: "Left" },
            { key: "top", opp: "bottom", label: "Top" },
            { key: "right", opp: "left", label: "Right" },
            { key: "bottom", opp: "top", label: "Bottom" },
        ]
        for (const side of sides) {
            addSliderControl(cropSec, {
                label: side.label,
                min: 0,
                max: 95,
                step: 0.5,
                defaultValue: 0,
                unit: "%",
                precision: 1,
                read: () => round((getClip().crop?.[side.key] ?? 0) * 100),
                write: (v, commit) => {
                    applyUpdate([clipId], c => {
                        const base: Crop = { ...DEFAULT_CROP, ...c.crop }
                        const maxSide = round(Math.max(0, 0.95 - base[side.opp]))
                        base[side.key] = round(clamp(v / 100, 0, maxSide))
                        return { crop: base }
                    }, `crop-${side.key}`, commit)
                },
            })
        }
    }

    const addColourSliders = (section: HTMLElement, specs: ColourFieldSpec[], ids: () => Id[]): void => {
        for (const spec of specs) {
            addSliderControl(section, {
                label: spec.label,
                min: spec.min,
                max: spec.max,
                step: 1,
                defaultValue: 0,
                precision: 0,
                read: () => {
                    const targetIds = ids()
                    const clips = targetIds.map(id => getSingleClip(id)).filter((c): c is Clip => c !== undefined)
                    const m = mixedOr(clips.map(c => colourValue(c, spec.key) * 100), 0.1)
                    return m === null ? null : round(m)
                },
                write: (v, commit) => {
                    const val = round(clamp(v / 100, spec.min / 100, spec.max / 100))
                    applyUpdate(ids(), c => ({ colour: { ...c.colour, [spec.key]: val } }), `colour-${spec.key}`, commit)
                },
            })
        }
    }

    const buildColourTab = (container: HTMLElement, clipId: Id): void => {
        const getClip = (): Clip => getSingleClip(clipId)!
        const resetKeys = (keys: (keyof Colour)[], mergeKey: string): void => {
            applyUpdate([clipId], c => {
                const next: Partial<Colour> = { ...c.colour }
                for (const k of keys) next[k] = 0
                return { colour: next }
            }, mergeKey, true)
        }

        const light = addSection(container, "Light", () => resetKeys(COLOUR_LIGHT.map(s => s.key), "light-reset"))
        addColourSliders(light, COLOUR_LIGHT, () => [clipId])

        const tone = addSection(container, "Colour", () => resetKeys(COLOUR_TONE.map(s => s.key), "tone-reset"))
        addColourSliders(tone, COLOUR_TONE, () => [clipId])

        const fx = addSection(container, "Effects", () => resetKeys(COLOUR_EFFECTS.map(s => s.key), "fx-reset"))
        addColourSliders(fx, COLOUR_EFFECTS, () => [clipId])

        const looksSec = addSection(container, "Looks", () =>
            applyUpdate([clipId], { filter: undefined }, "look-reset", true),
        )
        const groups = new Map<string, typeof LOOKS>()
        for (const look of LOOKS) {
            const list = groups.get(look.group) ?? []
            list.push(look)
            groups.set(look.group, list)
        }
        const lookButtons: { id: string; btn: HTMLButtonElement }[] = []
        const noneBtn = h("button", { type: "button", class: "ins-chip-btn", "aria-pressed": "false" }, t("None"))
        noneBtn.addEventListener("click", () => applyUpdate([clipId], { filter: undefined }, "look", true))
        looksSec.append(noneBtn)

        for (const [groupName, items] of groups.entries()) {
            const grid = h("div", { class: "ins-btn-grid ins-cols-3" })
            for (const item of items) {
                const btn = h("button", { type: "button", class: "ins-chip-btn ins-look-btn", "aria-pressed": "false" }, item.name)
                btn.addEventListener("click", () => {
                    const current = getClip().filter
                    if (current?.id === item.id) {
                        applyUpdate([clipId], { filter: undefined }, "look", true)
                    } else {
                        applyUpdate([clipId], { filter: { id: item.id, strength: current?.strength ?? 1 } }, "look", true)
                    }
                })
                lookButtons.push({ id: item.id, btn })
                grid.append(btn)
            }
            looksSec.append(h("div", { class: "ins-subgroup" }, h("span", { class: "ins-subhead" }, t(groupName)), grid))
        }

        addSliderControl(looksSec, {
            label: "Strength",
            min: 0,
            max: 100,
            step: 1,
            defaultValue: 100,
            unit: "%",
            precision: 0,
            disabled: () => getClip().filter === undefined,
            read: () => round((getClip().filter?.strength ?? 1) * 100),
            write: (v, commit) => {
                const current = getClip().filter
                if (!current) return
                applyUpdate([clipId], { filter: { ...current, strength: round(clamp(v / 100, 0, 1)) } }, "look-strength", commit)
            },
        })

        syncs.push(() => {
            const activeId = getClip().filter?.id
            noneBtn.classList.toggle("is-active", activeId === undefined)
            noneBtn.setAttribute("aria-pressed", String(activeId === undefined))
            for (const lb of lookButtons) {
                const active = lb.id === activeId
                lb.btn.classList.toggle("is-active", active)
                lb.btn.setAttribute("aria-pressed", String(active))
            }
        })

        const chromaSec = addSection(container, "Green screen", () =>
            applyUpdate([clipId], { chroma: undefined }, "chroma-reset", true),
        )
        const chromaBody = h("div", { class: "ins-section-body" })
        addToggleControl(chromaSec, "Remove background colour", () => getClip().chroma !== undefined, on =>
            applyUpdate([clipId], { chroma: on ? { ...DEFAULT_CHROMA } : undefined }, "chroma-on", true),
        )
        addColourControl(
            chromaBody,
            "Key colour",
            () => getClip().chroma?.colour ?? DEFAULT_CHROMA.colour,
            (val, commit) => applyUpdate([clipId], c => ({ chroma: { ...(c.chroma ?? DEFAULT_CHROMA), colour: val } }), "chroma-colour", commit),
        )
        addSliderControl(chromaBody, {
            label: "Tolerance",
            min: 0,
            max: 100,
            step: 1,
            defaultValue: 30,
            unit: "%",
            precision: 0,
            read: () => round((getClip().chroma?.tolerance ?? DEFAULT_CHROMA.tolerance) * 100),
            write: (v, commit) => applyUpdate([clipId], c => ({
                chroma: { ...(c.chroma ?? DEFAULT_CHROMA), tolerance: round(clamp(v / 100, 0, 1)) },
            }), "chroma-tolerance", commit),
        })
        addSliderControl(chromaBody, {
            label: "Softness",
            min: 0,
            max: 100,
            step: 1,
            defaultValue: 10,
            unit: "%",
            precision: 0,
            read: () => round((getClip().chroma?.softness ?? DEFAULT_CHROMA.softness) * 100),
            write: (v, commit) => applyUpdate([clipId], c => ({
                chroma: { ...(c.chroma ?? DEFAULT_CHROMA), softness: round(clamp(v / 100, 0, 1)) },
            }), "chroma-softness", commit),
        })
        chromaSec.append(chromaBody)
        syncs.push(() => {
            chromaBody.hidden = getClip().chroma === undefined
        })
    }

    const buildAreasTab = (container: HTMLElement, clipId: Id): void => {
        const list = (): Area[] => getSingleClip(clipId)?.areas ?? []
        const write = (areas: Area[], key: string, commit: boolean): void => applyUpdate([clipId], { areas: areas.length ? areas : undefined }, key, commit)
        const add = (shape: Area["shape"]): void => {
            const id = crypto.randomUUID()
            write([...list(), { id, shape, x: 0.5, y: 0.5, width: 0.5, height: 0.5, feather: 0.3, colour: { brightness: 0.3 } }], "area-add", true)
            store.pickArea(id)
        }
        const sec = addSection(container, "Areas")
        sec.append(h("p", { class: "ins-hint" }, t("Change the colours of only one part of the picture. Drag the shape on the picture to place it.")))
        const addRow = h("div", { class: "ins-btn-grid ins-cols-2" })
        for (const [shape, label] of [["ellipse", "Add ellipse"], ["rectangle", "Add rectangle"]] as const) {
            const btn = h("button", { type: "button", class: "ins-chip-btn" }, t(label))
            btn.addEventListener("click", () => add(shape))
            syncs.push(() => { btn.disabled = list().length >= MAX_AREAS })
            btn.disabled = list().length >= MAX_AREAS
            addRow.append(btn)
        }
        sec.append(addRow)
        const areas = list()
        if (areas.length === 0) return
        const current = areas.find(a => a.id === store.area) ?? null
        const rows = h("div", { class: "ins-btn-grid ins-cols-2" })
        areas.forEach((a, i) => {
            const btn = h("button", { type: "button", class: a === current ? "ins-chip-btn is-active" : "ins-chip-btn", "aria-pressed": String(a === current) }, t("Area {0}", i + 1))
            btn.addEventListener("click", () => store.pickArea(a.id))
            rows.append(btn)
        })
        sec.append(rows)
        if (!current) return
        const id = current.id
        const get = (): Area => list().find(a => a.id === id) ?? current
        const patch = (change: Partial<Area>, key: string, commit: boolean): void => write(list().map(a => a.id === id ? { ...a, ...change } : a), `area-${key}`, commit)
        addSliderControl(sec, {
            label: "Soft edge", min: 0, max: 100, step: 1, defaultValue: 30, unit: "%", precision: 0,
            read: () => round(get().feather * 100), write: (v, commit) => patch({ feather: round(clamp(v / 100, 0, 1)) }, "feather", commit),
        })
        addToggleControl(sec, "Outside the shape", () => get().outside === true, on => patch({ outside: on || undefined }, "outside", true))
        addToggleControl(sec, "Show only this area (mask)", () => get().cut === true, on => patch({ cut: on || undefined }, "cut", true))
        const remove = h("button", { type: "button", class: "ins-chip-btn" }, t("Delete this area"))
        remove.addEventListener("click", () => { write(list().filter(a => a.id !== id), "area-delete", true); store.pickArea(null) })
        sec.append(remove)
        const look = addSection(container, "Looks", () => patch({ filter: undefined }, "look", true))
        addSelectControl(look, "Look", [{ value: "", label: t("None") }, ...LOOKS.map(l => ({ value: l.id, label: l.name }))], () => get().filter?.id ?? "",
            v => patch({ filter: v ? { id: v, strength: get().filter?.strength ?? 1 } : undefined }, "look", true))
        addSliderControl(look, {
            label: "Strength", min: 0, max: 100, step: 1, defaultValue: 100, unit: "%", precision: 0, disabled: () => !get().filter,
            read: () => round((get().filter?.strength ?? 1) * 100), write: (v, commit) => { const f = get().filter; if (f) patch({ filter: { ...f, strength: round(clamp(v / 100, 0, 1)) } }, "strength", commit) },
        })
        for (const [title, specs] of [["Light", COLOUR_LIGHT], ["Colour", COLOUR_TONE], ["Effects", COLOUR_EFFECTS.filter(s => s.key !== "vignette")]] as const) {
            const part = addSection(container, title, () => patch({ colour: { ...get().colour, ...Object.fromEntries(specs.map(s => [s.key, 0])) } }, "colour-reset", true))
            for (const spec of specs) addSliderControl(part, {
                label: spec.label, min: spec.min, max: spec.max, step: 1, defaultValue: 0, precision: 0,
                read: () => round((get().colour[spec.key] ?? 0) * 100), write: (v, commit) => patch({ colour: { ...get().colour, [spec.key]: round(clamp(v / 100, spec.min / 100, spec.max / 100)) } }, `colour-${spec.key}`, commit),
            })
        }
    }

    const buildSoundTab = (container: HTMLElement, clipId: Id): void => {
        const getClip = (): Clip => getSingleClip(clipId)!
        const sec = addSection(container, "Sound", () =>
            applyUpdate([clipId], { volume: 1, muted: false, fadeIn: 0, fadeOut: 0, duck: undefined, clean: undefined }, "sound-reset", true),
        )

        addSliderControl(sec, {
            label: "Volume",
            min: 0,
            max: 200,
            step: 1,
            defaultValue: 100,
            unit: "%",
            precision: 0,
            keyProp: "volume",
            getClip,
            read: () => round(valueAt(getClip(), "volume", store.time) * 100),
            write: (v, commit) => applyProp(clipId, "volume", v / 100, "volume", commit),
        })
        addToggleControl(sec, "Mute", () => getClip().muted === true, val =>
            applyUpdate([clipId], { muted: val }, "muted", true),
        )
        addSliderControl(sec, {
            label: "Fade in",
            min: 0,
            max: 10,
            step: 0.1,
            defaultValue: 0,
            unit: "s",
            precision: 1,
            read: () => round(getClip().fadeIn),
            write: (v, commit) => applyUpdate([clipId], { fadeIn: round(clamp(v, 0, 10)) }, "fade-in", commit),
        })
        addSliderControl(sec, {
            label: "Fade out",
            min: 0,
            max: 10,
            step: 0.1,
            defaultValue: 0,
            unit: "s",
            precision: 1,
            read: () => round(getClip().fadeOut),
            write: (v, commit) => applyUpdate([clipId], { fadeOut: round(clamp(v, 0, 10)) }, "fade-out", commit),
        })

        addToggleControl(sec, "Quieter while others speak", () => getClip().duck !== undefined, on => applyUpdate([clipId], { duck: on ? 0.25 : undefined }, "duck", true))
        addSliderControl(sec, {
            label: "Loudness while others speak", min: 0, max: 100, step: 1, defaultValue: 25, unit: "%", precision: 0, disabled: () => getClip().duck === undefined,
            read: () => round((getClip().duck ?? 0.25) * 100), write: (v, commit) => { if (getClip().duck !== undefined) applyUpdate([clipId], { duck: round(clamp(v / 100, 0, 1)) }, "duck-level", commit) },
        })
        addSliderControl(sec, {
            label: "Remove noise", min: 0, max: 100, step: 1, defaultValue: 0, unit: "%", precision: 0,
            read: () => round((getClip().clean ?? 0) * 100), write: (v, commit) => applyUpdate([clipId], { clean: v > 0 ? round(clamp(v / 100, 0, 1)) : undefined }, "clean", commit),
        })
        const evenBtn = h("button", { type: "button", class: "ins-action-btn" }, iconEl("audio-lines"), h("span", undefined, t("Even out the loudness")))
        evenBtn.addEventListener("click", () => { evenBtn.disabled = true; void actions.even(clipId).finally(() => { evenBtn.disabled = false }) })
        sec.append(evenBtn)

        if (getClip().kind === "video") {
            const detachBtn = h("button", { type: "button", class: "ins-action-btn" },
                iconEl("scissors"), h("span", undefined, t("Separate the sound")),
            )
            detachBtn.addEventListener("click", () => {
                store.change(detachAudio(store.project, clipId), "inspector-detach-audio")
                store.endMerge()
            })
            sec.append(detachBtn)
        }
    }

    const buildSpeedTab = (container: HTMLElement, clipId: Id): void => {
        const getClip = (): Clip => getSingleClip(clipId)!
        const sec = addSection(container, "Speed", () => {
            store.change(setSpeed(store.project, clipId, 1, store.magnet), "inspector-speed-reset")
            store.endMerge()
        })

        addSliderControl(sec, {
            label: "Playback speed",
            min: 0.1,
            max: 10,
            step: 0.05,
            defaultValue: 1,
            unit: "×",
            precision: 2,
            toSlider: speedToSlider,
            fromSlider: sliderToSpeed,
            read: () => round(getClip().speed),
            write: (v, commit) => {
                store.change(setSpeed(store.project, clipId, clamp(v, 0.1, 10), store.magnet), "inspector-speed")
                if (commit) store.endMerge()
            },
        })

        const presetGrid = h("div", { class: "ins-btn-grid ins-cols-5" })
        const presetBtns = SPEED_PRESETS.map(sp => {
            const btn = h("button", { type: "button", class: "ins-chip-btn", "aria-pressed": "false" }, `${sp}×`)
            btn.addEventListener("click", () => {
                store.change(setSpeed(store.project, clipId, sp, store.magnet), "inspector-speed")
                store.endMerge()
            })
            presetGrid.append(btn)
            return { sp, btn }
        })
        sec.append(presetGrid)

        addToggleControl(sec, "The pitch follows the speed", () => getClip().pitch === true, on => applyUpdate([clipId], { pitch: on || undefined }, "pitch", true))

        const lenLine = h("div", { class: "ins-meta" })
        sec.append(lenLine)

        syncs.push(() => {
            const clip = getClip()
            lenLine.textContent = t("Length: {0}", formatSeconds(clip.duration))
            for (const item of presetBtns) {
                const active = almost(clip.speed, item.sp, 0.005)
                item.btn.classList.toggle("is-active", active)
                item.btn.setAttribute("aria-pressed", String(active))
            }
        })

        if (getClip().kind === "video") {
            const freezeBtn = h("button", { type: "button", class: "ins-action-btn" },
                iconEl("snowflake"), h("span", undefined, t("Freeze frame at the playhead")),
            )
            freezeBtn.addEventListener("click", () => actions.freeze(clipId))
            sec.append(freezeBtn)
        }
    }

    const buildAnimationBlock = (
        container: HTMLElement,
        clipId: Id,
        slot: "animIn" | "animOut",
        title: string,
        allowTypewriter: boolean,
    ): void => {
        const getClip = (): Clip => getSingleClip(clipId)!
        const options = allowTypewriter ? TEXT_ANIMATIONS : BASE_ANIMATIONS
        const sec = addSection(container, title, () =>
            applyUpdate([clipId], { [slot]: undefined }, `${slot}-reset`, true),
        )
        const grid = h("div", { class: "ins-btn-grid ins-cols-3" })
        const noneBtn = h("button", { type: "button", class: "ins-chip-btn", "aria-pressed": "false" }, t("None"))
        noneBtn.addEventListener("click", () => applyUpdate([clipId], { [slot]: undefined }, slot, true))
        grid.append(noneBtn)

        const animBtns = options.map(opt => {
            const btn = h("button", { type: "button", class: "ins-chip-btn", "aria-pressed": "false" }, t(opt.label))
            btn.addEventListener("click", () => {
                const clip = getClip()
                const maxDur = round(Math.max(MIN_CLIP, clip.duration / 2))
                const prev = clip[slot]
                const nextDur = prev ? clamp(prev.duration, MIN_CLIP, maxDur) : round(Math.min(0.5, maxDur))
                const anim: Animation = { name: opt.value, duration: nextDur }
                applyUpdate([clipId], { [slot]: anim }, slot, true)
            })
            grid.append(btn)
            return { value: opt.value, btn }
        })
        sec.append(grid)

        const durMax = (): number => round(Math.max(MIN_CLIP, getClip().duration / 2))
        addSliderControl(sec, {
            label: "Duration",
            min: 0.05,
            max: 10,
            step: 0.05,
            defaultValue: 0.5,
            unit: "s",
            precision: 2,
            disabled: () => getClip()[slot] === undefined,
            read: () => {
                const anim = getClip()[slot]
                return anim ? round(Math.min(anim.duration, durMax())) : 0
            },
            write: (v, commit) => {
                const current = getClip()[slot]
                if (!current) return
                const clamped = round(clamp(v, MIN_CLIP, durMax()))
                applyUpdate([clipId], { [slot]: { ...current, duration: clamped } }, `${slot}-dur`, commit)
            },
            formatText: v => formatNum(v, 2),
        })

        syncs.push(() => {
            const active = getClip()[slot]?.name
            noneBtn.classList.toggle("is-active", active === undefined)
            noneBtn.setAttribute("aria-pressed", String(active === undefined))
            for (const item of animBtns) {
                const on = item.value === active
                item.btn.classList.toggle("is-active", on)
                item.btn.setAttribute("aria-pressed", String(on))
            }
        })
    }

    const buildAnimationTab = (container: HTMLElement, clipId: Id, allowTypewriter: boolean): void => {
        buildAnimationBlock(container, clipId, "animIn", "In", allowTypewriter)
        buildAnimationBlock(container, clipId, "animOut", "Out", allowTypewriter)
    }

    const buildTextTab = (container: HTMLElement, clipId: Id): void => {
        const getClip = (): Clip => getSingleClip(clipId)!
        const getStyle = (): CaptionTextStyle => getTextStyle(getClip())

        const contentSec = addSection(container, "Content")
        const taId = uid("ins-ta")
        const textarea = h("textarea", { id: taId, class: "ins-textarea", rows: 3, "aria-label": t("Text content") })
        textarea.addEventListener("input", () => applyTextPatch(clipId, { content: textarea.value }, "text-content"))
        textarea.addEventListener("change", () => store.endMerge())
        textarea.addEventListener("blur", () => store.endMerge())
        contentSec.append(h("div", { class: "ins-control" },
            h("label", { class: "ins-label", for: taId }, t("Text")),
            textarea,
        ))
        syncs.push(() => {
            if (document.activeElement !== textarea) textarea.value = getStyle().content
        })

        if (getClip().caption === true) {
            addToggleControl(contentSec, "Use for all captions", () => useForAllCaptions, on => {
                useForAllCaptions = on
                if (on) syncCaptionsFrom(getClip())
            })
        }

        const presetsSec = addSection(container, "Style presets")
        const presetGrid = h("div", { class: "ins-btn-grid ins-cols-3" })
        for (const preset of TEXT_PRESETS) {
            const sample = h("span", { class: "ins-preset-sample" }, "Aa")
            applySampleStyle(sample, preset.style)
            const btn = h("button", { type: "button", class: "ins-preset-btn", "aria-label": t(preset.name) },
                sample,
                h("span", { class: "ins-preset-name" }, t(preset.name)),
            )
            btn.addEventListener("click", () => applyTextPatch(clipId, preset.style, "text-preset", true))
            presetGrid.append(btn)
        }
        presetsSec.append(presetGrid)

        const fontSec = addSection(container, "Font", () =>
            applyTextPatch(clipId, {
                size: 0.07,
                bold: false,
                italic: false,
                align: "center",
                colour: "#ffffff",
                lineHeight: 1.2,
                letterSpacing: 0,
                maxWidth: 0.85,
            }, "text-font-reset", true),
        )

        const availableFonts = actions.fonts()
        const fontList = availableFonts.length > 0 ? [...availableFonts] : [getStyle().font]
        if (!fontList.includes(getStyle().font)) fontList.unshift(getStyle().font)
        addSelectControl(
            fontSec,
            "Font",
            fontList.map(f => ({ value: f, label: f })),
            () => getStyle().font,
            val => applyTextPatch(clipId, { font: val }, "text-font", true),
        )

        addSliderControl(fontSec, {
            label: "Size",
            min: 1,
            max: 50,
            step: 0.5,
            defaultValue: 7,
            unit: "%",
            precision: 1,
            read: () => round(getStyle().size * 100),
            write: (v, commit) => applyTextPatch(clipId, { size: round(clamp(v / 100, 0.01, 0.5)) }, "text-size", commit),
        })

        const boldBtn = h("button", { type: "button", class: "ins-chip-btn", "aria-label": t("Bold"), "aria-pressed": "false" }, iconEl("bold"))
        const italicBtn = h("button", { type: "button", class: "ins-chip-btn", "aria-label": t("Italic"), "aria-pressed": "false" }, iconEl("italic"))
        const alignLeft = h("button", { type: "button", class: "ins-chip-btn", "aria-label": t("Align left"), "aria-pressed": "false" }, iconEl("align-left"))
        const alignCenter = h("button", { type: "button", class: "ins-chip-btn", "aria-label": t("Align center"), "aria-pressed": "false" }, iconEl("align-center"))
        const alignRight = h("button", { type: "button", class: "ins-chip-btn", "aria-label": t("Align right"), "aria-pressed": "false" }, iconEl("align-right"))

        boldBtn.addEventListener("click", () => applyTextPatch(clipId, { bold: !getStyle().bold }, "text-bold", true))
        italicBtn.addEventListener("click", () => applyTextPatch(clipId, { italic: !getStyle().italic }, "text-italic", true))
        alignLeft.addEventListener("click", () => applyTextPatch(clipId, { align: "left" }, "text-align", true))
        alignCenter.addEventListener("click", () => applyTextPatch(clipId, { align: "center" }, "text-align", true))
        alignRight.addEventListener("click", () => applyTextPatch(clipId, { align: "right" }, "text-align", true))

        fontSec.append(h("div", { class: "ins-btn-grid ins-cols-5" }, boldBtn, italicBtn, alignLeft, alignCenter, alignRight))

        addColourControl(fontSec, "Colour", () => getStyle().colour, (val, commit) =>
            applyTextPatch(clipId, { colour: val }, "text-colour", commit),
        )

        if (getClip().caption === true) {
            addColourControl(fontSec, "Highlight colour", () => getStyle().highlight ?? "#ffd84d", (val, commit) =>
                applyTextPatch(clipId, { highlight: val }, "text-highlight", commit),
            )
        }

        addSliderControl(fontSec, {
            label: "Line height",
            min: 0.8,
            max: 3,
            step: 0.05,
            defaultValue: 1.2,
            precision: 2,
            read: () => round(getStyle().lineHeight),
            write: (v, commit) => applyTextPatch(clipId, { lineHeight: round(clamp(v, 0.8, 3)) }, "text-line-height", commit),
        })
        addSliderControl(fontSec, {
            label: "Letter spacing",
            min: -20,
            max: 100,
            step: 1,
            defaultValue: 0,
            unit: "%",
            precision: 0,
            read: () => round(getStyle().letterSpacing * 100),
            write: (v, commit) => applyTextPatch(clipId, { letterSpacing: round(clamp(v / 100, -0.2, 1)) }, "text-spacing", commit),
        })
        addSliderControl(fontSec, {
            label: "Line width",
            min: 10,
            max: 100,
            step: 1,
            defaultValue: 85,
            unit: "%",
            precision: 0,
            read: () => round(getStyle().maxWidth * 100),
            write: (v, commit) => applyTextPatch(clipId, { maxWidth: round(clamp(v / 100, 0.1, 1)) }, "text-width", commit),
        })

        syncs.push(() => {
            const st = getStyle()
            boldBtn.classList.toggle("is-active", st.bold)
            boldBtn.setAttribute("aria-pressed", String(st.bold))
            italicBtn.classList.toggle("is-active", st.italic)
            italicBtn.setAttribute("aria-pressed", String(st.italic))
            alignLeft.classList.toggle("is-active", st.align === "left")
            alignLeft.setAttribute("aria-pressed", String(st.align === "left"))
            alignCenter.classList.toggle("is-active", st.align === "center")
            alignCenter.setAttribute("aria-pressed", String(st.align === "center"))
            alignRight.classList.toggle("is-active", st.align === "right")
            alignRight.setAttribute("aria-pressed", String(st.align === "right"))
        })

        const outlineSec = addSection(container, "Outline", () => applyTextPatch(clipId, { outline: null }, "outline-reset", true))
        const outlineBody = h("div", { class: "ins-section-body" })
        addToggleControl(outlineSec, "Show outline", () => getStyle().outline !== null, on =>
            applyTextPatch(clipId, { outline: on ? { ...DEFAULT_OUTLINE } : null }, "outline-on", true),
        )
        addColourControl(outlineBody, "Colour", () => getStyle().outline?.colour ?? DEFAULT_OUTLINE.colour, (val, commit) =>
            applyTextPatch(clipId, { outline: { ...(getStyle().outline ?? DEFAULT_OUTLINE), colour: val } }, "outline-colour", commit),
        )
        addSliderControl(outlineBody, {
            label: "Width",
            min: 0,
            max: 30,
            step: 0.5,
            defaultValue: 8,
            unit: "%",
            precision: 1,
            read: () => round((getStyle().outline?.width ?? DEFAULT_OUTLINE.width) * 100),
            write: (v, commit) => applyTextPatch(clipId, {
                outline: { ...(getStyle().outline ?? DEFAULT_OUTLINE), width: round(clamp(v / 100, 0, 0.3)) },
            }, "outline-width", commit),
        })
        outlineSec.append(outlineBody)

        const shadowSec = addSection(container, "Shadow", () => applyTextPatch(clipId, { shadow: null }, "shadow-reset", true))
        const shadowBody = h("div", { class: "ins-section-body" })
        addToggleControl(shadowSec, "Show shadow", () => getStyle().shadow !== null, on =>
            applyTextPatch(clipId, { shadow: on ? { ...DEFAULT_SHADOW } : null }, "shadow-on", true),
        )
        addColourControl(shadowBody, "Colour", () => getStyle().shadow?.colour ?? DEFAULT_SHADOW.colour, (val, commit) =>
            applyTextPatch(clipId, { shadow: { ...(getStyle().shadow ?? DEFAULT_SHADOW), colour: val } }, "shadow-colour", commit),
        )
        addSliderControl(shadowBody, {
            label: "Blur",
            min: 0,
            max: 60,
            step: 1,
            defaultValue: 12,
            unit: "%",
            precision: 0,
            read: () => round((getStyle().shadow?.blur ?? DEFAULT_SHADOW.blur) * 100),
            write: (v, commit) => applyTextPatch(clipId, {
                shadow: { ...(getStyle().shadow ?? DEFAULT_SHADOW), blur: round(clamp(v / 100, 0, 0.6)) },
            }, "shadow-blur", commit),
        })
        addSliderControl(shadowBody, {
            label: "Offset X",
            min: -50,
            max: 50,
            step: 1,
            defaultValue: 4,
            unit: "%",
            precision: 0,
            read: () => round((getStyle().shadow?.x ?? DEFAULT_SHADOW.x) * 100),
            write: (v, commit) => applyTextPatch(clipId, {
                shadow: { ...(getStyle().shadow ?? DEFAULT_SHADOW), x: round(clamp(v / 100, -0.5, 0.5)) },
            }, "shadow-x", commit),
        })
        addSliderControl(shadowBody, {
            label: "Offset Y",
            min: -50,
            max: 50,
            step: 1,
            defaultValue: 6,
            unit: "%",
            precision: 0,
            read: () => round((getStyle().shadow?.y ?? DEFAULT_SHADOW.y) * 100),
            write: (v, commit) => applyTextPatch(clipId, {
                shadow: { ...(getStyle().shadow ?? DEFAULT_SHADOW), y: round(clamp(v / 100, -0.5, 0.5)) },
            }, "shadow-y", commit),
        })
        shadowSec.append(shadowBody)

        const boxSec = addSection(container, "Box", () => applyTextPatch(clipId, { box: null }, "box-reset", true))
        const boxBody = h("div", { class: "ins-section-body" })
        addToggleControl(boxSec, "Show box", () => getStyle().box !== null, on =>
            applyTextPatch(clipId, { box: on ? { ...DEFAULT_BOX } : null }, "box-on", true),
        )
        addColourControl(
            boxBody,
            "Colour",
            () => getStyle().box?.colour ?? DEFAULT_BOX.colour,
            (val, commit) => applyTextPatch(clipId, { box: { ...(getStyle().box ?? DEFAULT_BOX), colour: val } }, "box-colour", commit),
            true,
        )
        addSliderControl(boxBody, {
            label: "Padding",
            min: 0,
            max: 100,
            step: 1,
            defaultValue: 20,
            unit: "%",
            precision: 0,
            read: () => round((getStyle().box?.padding ?? DEFAULT_BOX.padding) * 100),
            write: (v, commit) => applyTextPatch(clipId, {
                box: { ...(getStyle().box ?? DEFAULT_BOX), padding: round(clamp(v / 100, 0, 1)) },
            }, "box-padding", commit),
        })
        addSliderControl(boxBody, {
            label: "Roundness",
            min: 0,
            max: 100,
            step: 1,
            defaultValue: 18,
            unit: "%",
            precision: 0,
            read: () => round((getStyle().box?.radius ?? DEFAULT_BOX.radius) * 100),
            write: (v, commit) => applyTextPatch(clipId, {
                box: { ...(getStyle().box ?? DEFAULT_BOX), radius: round(clamp(v / 100, 0, 1)) },
            }, "box-radius", commit),
        })
        boxSec.append(boxBody)

        syncs.push(() => {
            const st = getStyle()
            outlineBody.hidden = st.outline === null
            shadowBody.hidden = st.shadow === null
            boxBody.hidden = st.box === null
        })
    }

    const buildMultiView = (container: HTMLElement): void => {
        const currentClips = (): Clip[] => getChosen()
        const visualClips = (): Clip[] => currentClips().filter(c => c.kind !== "audio")
        const colourClips = (): Clip[] => currentClips().filter(c => c.kind === "video" || c.kind === "image")
        const audioClips = (): Clip[] => currentClips().filter(c => clipHasAudio(store.project, c))
        const speedClips = (): Clip[] => currentClips().filter(c => c.kind === "video" || c.kind === "audio")

        const head = h("div", { class: "ins-multi-head" }, t("{0} clips selected", currentClips().length))
        container.append(head)

        if (visualClips().length > 0) {
            const pic = addSection(container, "Picture", () =>
                applyUpdate(visualClips().map(c => c.id), { opacity: 1 }, "multi-opacity", true),
            )
            addSliderControl(pic, {
                label: "Opacity",
                min: 0,
                max: 100,
                step: 1,
                defaultValue: 100,
                unit: "%",
                precision: 0,
                read: () => {
                    const m = mixedOr(visualClips().map(c => c.opacity * 100), 0.1)
                    return m === null ? null : round(m)
                },
                write: (v, commit) => applyUpdate(visualClips().map(c => c.id), { opacity: round(clamp(v / 100, 0, 1)) }, "multi-opacity", commit),
            })
        }

        if (audioClips().length > 0) {
            const snd = addSection(container, "Sound", () =>
                applyUpdate(audioClips().map(c => c.id), { volume: 1 }, "multi-volume", true),
            )
            addSliderControl(snd, {
                label: "Volume",
                min: 0,
                max: 200,
                step: 1,
                defaultValue: 100,
                unit: "%",
                precision: 0,
                read: () => {
                    const m = mixedOr(audioClips().map(c => c.volume * 100), 0.1)
                    return m === null ? null : round(m)
                },
                write: (v, commit) => applyUpdate(audioClips().map(c => c.id), { volume: round(clamp(v / 100, 0, 2)) }, "multi-volume", commit),
            })
        }

        if (speedClips().length > 0) {
            const setAllSpeed = (val: number, commit: boolean): void => {
                let next = store.project
                for (const c of speedClips()) {
                    next = setSpeed(next, c.id, clamp(val, 0.1, 10), store.magnet)
                }
                store.change(next, "inspector-multi-speed")
                if (commit) store.endMerge()
            }
            const spd = addSection(container, "Speed", () => setAllSpeed(1, true))
            addSliderControl(spd, {
                label: "Playback speed",
                min: 0.1,
                max: 10,
                step: 0.05,
                defaultValue: 1,
                unit: "×",
                precision: 2,
                toSlider: speedToSlider,
                fromSlider: sliderToSpeed,
                read: () => {
                    const m = mixedOr(speedClips().map(c => c.speed), 0.005)
                    return m === null ? null : round(m)
                },
                write: (v, commit) => setAllSpeed(v, commit),
            })
            const presetGrid = h("div", { class: "ins-btn-grid ins-cols-5" })
            const btns = SPEED_PRESETS.map(sp => {
                const btn = h("button", { type: "button", class: "ins-chip-btn", "aria-pressed": "false" }, `${sp}×`)
                btn.addEventListener("click", () => setAllSpeed(sp, true))
                presetGrid.append(btn)
                return { sp, btn }
            })
            spd.append(presetGrid)
            syncs.push(() => {
                const m = mixedOr(speedClips().map(c => c.speed), 0.005)
                for (const item of btns) {
                    const active = m !== null && almost(m, item.sp, 0.005)
                    item.btn.classList.toggle("is-active", active)
                    item.btn.setAttribute("aria-pressed", String(active))
                }
            })
        }

        if (colourClips().length > 0) {
            const ids = (): Id[] => colourClips().map(c => c.id)
            const reset = (keys: (keyof Colour)[], key: string): void =>
                applyUpdate(ids(), c => {
                    const next: Partial<Colour> = { ...c.colour }
                    for (const k of keys) next[k] = 0
                    return { colour: next }
                }, key, true)
            const light = addSection(container, "Light", () => reset(COLOUR_LIGHT.map(s => s.key), "multi-light-reset"))
            addColourSliders(light, COLOUR_LIGHT, ids)
            const tone = addSection(container, "Colour", () => reset(COLOUR_TONE.map(s => s.key), "multi-tone-reset"))
            addColourSliders(tone, COLOUR_TONE, ids)
            const fx = addSection(container, "Effects", () => reset(COLOUR_EFFECTS.map(s => s.key), "multi-fx-reset"))
            addColourSliders(fx, COLOUR_EFFECTS, ids)
        }
    }

    const selectionKeyOf = (): string => {
        const chosen = getChosen()
        if (chosen.length === 0) return "none"
        return `${store.area}|` + chosen.map(c => `${(c.areas ?? []).map(a => a.id).join()}:${c.id}:${c.kind}:${clipHasAudio(store.project, c) ? 1 : 0}:${c.caption ? 1 : 0}`).join("|")
    }

    const render = (): void => {
        syncs = []
        const chosen = getChosen()
        lastSelectionKey = selectionKeyOf()
        host.replaceChildren()

        if (chosen.length === 0) {
            lastKind = "none"
            const body = h("div", { class: "ins-body" })
            host.append(h("header", { class: "ins-header" }, h("h2", { class: "ins-title" }, t("Project"))), body)
            buildProjectView(body)
            return
        }

        if (chosen.length > 1) {
            lastKind = "multi"
            const body = h("div", { class: "ins-body" })
            host.append(h("header", { class: "ins-header" }, h("h2", { class: "ins-title" }, t("Selection"))), body)
            buildMultiView(body)
            return
        }

        const clip = chosen[0]!
        const tabs = tabsForClip(store.project, clip)
        if (clip.kind !== lastKind || !tabs.includes(activeTab)) {
            activeTab = tabs[0]!
        }
        lastKind = clip.kind

        const titleEl = h("h2", { class: "ins-title" }, clip.name)
        const timeMeta = h("span", { class: "ins-clip-meta" })
        const header = h("header", { class: "ins-header" }, titleEl, timeMeta)
        syncs.push(() => {
            const latest = getSingleClip(clip.id)
            if (!latest) return
            titleEl.textContent = latest.name
            timeMeta.textContent = `${formatSeconds(latest.start)} – ${formatSeconds(clipEnd(latest))}`
        })

        const tabBar = h("div", { class: "ins-tabs", role: "tablist", "aria-label": t("Inspector tabs") })
        for (const tabId of tabs) {
            const meta = TAB_META[tabId]
            const selected = tabId === activeTab
            const btn = h(
                "button",
                {
                    type: "button",
                    role: "tab",
                    id: `ins-tab-${tabId}`,
                    class: selected ? "ins-tab is-active" : "ins-tab",
                    "aria-selected": String(selected),
                    "aria-controls": `ins-panel-${tabId}`,
                    tabindex: selected ? 0 : -1,
                    title: t(meta.label),
                },
                iconEl(meta.icon),
                h("span", { class: "ins-tab-label" }, t(meta.label)),
            )
            btn.addEventListener("click", () => {
                if (activeTab !== tabId) {
                    activeTab = tabId
                    render()
                }
            })
            btn.addEventListener("keydown", e => {
                const idx = tabs.indexOf(tabId)
                if (e.key === "ArrowRight" || e.key === "ArrowLeft") {
                    e.preventDefault()
                    const nextIdx = (idx + (e.key === "ArrowRight" ? 1 : tabs.length - 1)) % tabs.length
                    activeTab = tabs[nextIdx]!
                    render()
                    host.querySelector<HTMLButtonElement>(`#ins-tab-${activeTab}`)?.focus()
                }
            })
            tabBar.append(btn)
        }

        const panel = h("div", {
            class: "ins-body",
            role: "tabpanel",
            id: `ins-panel-${activeTab}`,
            "aria-labelledby": `ins-tab-${activeTab}`,
        })

        host.append(header, tabBar, panel)

        if (activeTab === "picture") buildPictureTab(panel, clip.id, clip.kind === "text")
        else if (activeTab === "colour") buildColourTab(panel, clip.id)
        else if (activeTab === "areas") buildAreasTab(panel, clip.id)
        else if (activeTab === "sound") buildSoundTab(panel, clip.id)
        else if (activeTab === "speed") buildSpeedTab(panel, clip.id)
        else if (activeTab === "animation") buildAnimationTab(panel, clip.id, clip.kind === "text")
        else if (activeTab === "text") buildTextTab(panel, clip.id)
    }

    const syncAll = (): void => {
        for (const fn of syncs) fn()
    }

    store.on("selection", () => render())
    store.on("project", () => {
        if (selectionKeyOf() !== lastSelectionKey) {
            render()
            return
        }
        syncAll()
    })
    store.on("time", () => syncAll())

    render()

    return {
        show(tab: string): void {
            const candidate = tab.toLowerCase() as TabId
            const chosen = getChosen()
            if (chosen.length !== 1) return
            const tabs = tabsForClip(store.project, chosen[0]!)
            if (tabs.includes(candidate) && candidate !== activeTab) {
                activeTab = candidate
                render()
            }
        },
    }
}
