// The project as it is saved, and the names every part of the app shares. Types and plain constants only.

/** All times are seconds on the timeline or in the source file, rounded to a millionth. */
export type Id = string
export type TrackKind = "main" | "overlay" | "text" | "audio"
export type ClipKind = "video" | "image" | "audio" | "text"

export interface Source {
    id: Id
    kind: "video" | "image" | "audio"
    name: string
    /** Where the window program finds it: a path on this computer. */
    path: string
    duration: number // 0 for a picture
    width: number // 0 for sound; already turned the right way up
    height: number
    fps: number // 0 when unknown
    hasAudio: boolean
    size: number // bytes, to notice a changed file
}

/** Place in the picture. x and y: middle of the clip, 0 is the middle of the picture, 1 is a whole picture width or height. */
export interface Transform { x: number; y: number; scale: number; rotation: number; flipX?: boolean; flipY?: boolean }
export interface Crop { left: number; top: number; right: number; bottom: number } // parts of the source, 0 to 0.95
/** All -1 to 1 with 0 as unchanged; sharpen, blur, vignette and grain 0 to 1. */
export interface Colour {
    brightness: number; contrast: number; saturation: number; temperature: number; tint: number
    highlights: number; shadows: number; sharpen: number; blur: number; vignette: number; grain: number
}
export interface ChromaKey { colour: string; tolerance: number; softness: number } // #rrggbb, 0-1, 0-1
/** A part of the clip's visible picture with its own colours, on top of those of the clip. Places and sizes are 0-1 of that picture; x and y are the middle. */
export interface Area { id: Id; shape: "ellipse" | "rectangle"; x: number; y: number; width: number; height: number; feather: number; outside?: boolean; /** A mask: only the shape is seen. */ cut?: boolean; colour: Partial<Colour>; filter?: { id: string; strength: number } }
export type Blend = "normal" | "screen" | "multiply" | "overlay" | "add" | "darken" | "lighten"
export type AnimationName = "fade" | "slide-left" | "slide-right" | "slide-up" | "slide-down" | "zoom-in" | "zoom-out" | "spin" | "pop" | "typewriter" | "blur"
export interface Animation { name: AnimationName; duration: number }
export type TransitionName = "dissolve" | "fade-black" | "fade-white" | "slide-left" | "slide-right" | "slide-up" | "wipe-left" | "wipe-right" | "zoom" | "blur" | "circle" | "glitch"
/** Belongs to the later clip of a cut. The pictures of both clips mix, centred on the cut. */
export interface Transition { name: TransitionName; duration: number }

export type KeyProperty = "x" | "y" | "scale" | "rotation" | "opacity" | "volume"
/** at: seconds from the start of the clip on the timeline. ease: the way TO this key. */
export interface Key { at: number; value: number; ease: "linear" | "smooth" | "in" | "out" }

export interface TextStyle {
    content: string
    font: string
    size: number // part of the picture height, 0.01 to 0.5
    colour: string
    bold: boolean
    italic: boolean
    align: "left" | "center" | "right"
    lineHeight: number
    letterSpacing: number // part of the size
    outline: { colour: string; width: number } | null // width: part of the size
    shadow: { colour: string; blur: number; x: number; y: number } | null // parts of the size
    box: { colour: string; padding: number; radius: number } | null // #rrggbbaa, parts of the size
    maxWidth: number // part of the picture width where lines break
    highlight?: string // colour of the word that is being said
}
export interface Word { at: number; end: number; text: string } // from the start of the clip

export interface Clip {
    id: Id
    kind: ClipKind
    source?: Id
    name: string
    start: number
    duration: number // on the timeline, after speed
    in: number // where it starts in the source
    speed: number // 0.1 to 10
    volume: number // 0 to 2
    fadeIn: number // of the sound
    fadeOut: number
    muted?: boolean
    /** The pitch follows the speed, like a tape. Without it a faster voice keeps its height. */
    pitch?: boolean
    /** 0-1: how loud it stays while other clips are heard. */
    duck?: number
    /** 0-1: how much steady noise is taken away. */
    clean?: number
    opacity: number
    transform: Transform
    crop?: Crop
    /** How the clip fills the picture before scale: whole clip visible, or whole picture covered. */
    fit: "contain" | "cover"
    /** Fills the empty borders with a blurred copy. */
    blurBack?: boolean
    blend?: Blend
    colour?: Partial<Colour>
    filter?: { id: string; strength: number }
    chroma?: ChromaKey
    areas?: Area[]
    animIn?: Animation
    animOut?: Animation
    transition?: Transition
    keys?: Partial<Record<KeyProperty, Key[]>>
    text?: TextStyle
    words?: Word[] // for captions
    caption?: boolean // made by captions: styled together
}

export interface Track { id: Id; kind: TrackKind; clips: Clip[]; muted?: boolean; hidden?: boolean; locked?: boolean }

export interface Project {
    app: "vidiem"
    format: 1
    id: Id
    name: string
    width: number
    height: number
    fps: number
    background: string
    sources: Source[]
    /** Pictures are drawn in this order: "main" first, then overlay and text tracks. Audio tracks come last. Clips are sorted by start and never overlap in a track. */
    tracks: Track[]
    markers: { at: number; name: string }[]
    changed: number
}

export const KEY_LIMITS: Record<KeyProperty, [number, number]> = { x: [-3, 3], y: [-3, 3], scale: [0.01, 20], rotation: [-3600, 3600], opacity: [0, 1], volume: [0, 2] }
export const MIN_CLIP = 1 / 60
export const PHOTO_SECONDS = 5
export const TEXT_SECONDS = 3
export const round = (t: number): number => Math.round(t * 1e6) / 1e6
export const newId = (): Id => Array.from(crypto.getRandomValues(new Uint8Array(6)), b => b.toString(36).padStart(2, "0")).join("").slice(0, 10)
export const clipEnd = (c: Clip): number => round(c.start + c.duration)
/** The second of the source that is shown at this second of the timeline. */
export const sourceTime = (c: Clip, at: number): number => c.in + (at - c.start) * c.speed
