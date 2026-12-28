import type { Colour } from "./types"

export type LookGroup = "Basic" | "Film" | "Warm" | "Cold" | "Mono" | "Mood"

export interface Look {
    id: string
    name: string
    group: LookGroup
    colour: Partial<Colour>
    lift?: [number, number, number]
    gamma?: [number, number, number]
    gain?: [number, number, number]
    mono?: number
}

export const neutralColour: Colour = {
    brightness: 0,
    contrast: 0,
    saturation: 0,
    temperature: 0,
    tint: 0,
    highlights: 0,
    shadows: 0,
    sharpen: 0,
    blur: 0,
    vignette: 0,
    grain: 0,
}

export const LOOKS: Look[] = [
    // Basic
    {
        id: "vivid-day",
        name: "Vivid Day",
        group: "Basic",
        colour: { contrast: 0.14, saturation: 0.24, highlights: -0.06, shadows: 0.1, sharpen: 0.14 },
        gain: [1.03, 1.02, 1.01],
    },
    {
        id: "soft-lift",
        name: "Soft Lift",
        group: "Basic",
        colour: { brightness: 0.08, contrast: -0.1, shadows: 0.22, highlights: -0.14, saturation: -0.06 },
        lift: [0.03, 0.03, 0.035],
    },
    {
        id: "crisp-edge",
        name: "Crisp Edge",
        group: "Basic",
        colour: { contrast: 0.22, saturation: 0.06, sharpen: 0.34, highlights: 0.05, shadows: -0.08 },
    },
    {
        id: "muted-matte",
        name: "Muted Matte",
        group: "Basic",
        colour: { contrast: -0.16, saturation: -0.22, shadows: 0.16, highlights: -0.12 },
        lift: [0.045, 0.042, 0.048],
        gain: [0.94, 0.94, 0.93],
    },

    // Film
    {
        id: "grain-reel",
        name: "Grain Reel",
        group: "Film",
        colour: { contrast: 0.12, saturation: -0.08, temperature: 0.08, grain: 0.32, vignette: 0.22 },
        lift: [0.02, 0.015, 0.01],
        gamma: [1.03, 1.01, 0.97],
        gain: [1.04, 1.01, 0.95],
    },
    {
        id: "faded-print",
        name: "Faded Print",
        group: "Film",
        colour: { contrast: -0.14, saturation: -0.2, temperature: 0.12, grain: 0.22, shadows: 0.18 },
        lift: [0.05, 0.04, 0.032],
        gain: [0.96, 0.93, 0.87],
    },
    {
        id: "halide-warm",
        name: "Halide Warm",
        group: "Film",
        colour: { contrast: 0.18, saturation: 0.1, temperature: 0.18, tint: -0.04, grain: 0.2, vignette: 0.18 },
        lift: [0.015, 0.01, 0.02],
        gamma: [1.05, 1.01, 0.94],
        gain: [1.06, 1.0, 0.92],
    },
    {
        id: "celluloid-cyan",
        name: "Celluloid Cyan",
        group: "Film",
        colour: { contrast: 0.2, saturation: -0.1, temperature: -0.12, tint: -0.08, grain: 0.26, vignette: 0.24 },
        lift: [0.0, 0.028, 0.038],
        gamma: [0.96, 1.01, 1.04],
        gain: [1.02, 0.99, 0.94],
    },

    // Warm
    {
        id: "amber-hour",
        name: "Amber Hour",
        group: "Warm",
        colour: { temperature: 0.34, tint: 0.06, saturation: 0.14, highlights: 0.08, shadows: 0.08, vignette: 0.15 },
        gamma: [1.06, 1.0, 0.9],
        gain: [1.08, 1.0, 0.86],
    },
    {
        id: "apricot-glow",
        name: "Apricot Glow",
        group: "Warm",
        colour: { brightness: 0.06, temperature: 0.24, tint: 0.12, contrast: -0.06, shadows: 0.15 },
        lift: [0.03, 0.018, 0.01],
        gain: [1.07, 0.98, 0.91],
    },
    {
        id: "copper-dust",
        name: "Copper Dust",
        group: "Warm",
        colour: { temperature: 0.28, tint: 0.04, contrast: 0.16, saturation: -0.16, grain: 0.18, vignette: 0.28 },
        lift: [0.025, 0.012, 0.005],
        gamma: [1.05, 0.98, 0.91],
    },
    {
        id: "honey-fade",
        name: "Honey Fade",
        group: "Warm",
        colour: { brightness: 0.05, contrast: -0.12, temperature: 0.22, saturation: 0.04, highlights: -0.1 },
        lift: [0.04, 0.032, 0.012],
        gain: [1.05, 1.01, 0.88],
    },

    // Cold
    {
        id: "glacier-air",
        name: "Glacier Air",
        group: "Cold",
        colour: { temperature: -0.3, tint: -0.05, brightness: 0.06, contrast: 0.08, saturation: -0.1, sharpen: 0.12 },
        gamma: [0.94, 1.0, 1.08],
        gain: [0.94, 1.01, 1.08],
    },
    {
        id: "slate-mist",
        name: "Slate Mist",
        group: "Cold",
        colour: { temperature: -0.2, contrast: -0.08, saturation: -0.34, shadows: 0.14, highlights: -0.12 },
        lift: [0.02, 0.028, 0.042],
        gain: [0.92, 0.95, 1.0],
    },
    {
        id: "fjord-blue",
        name: "Fjord Blue",
        group: "Cold",
        colour: { temperature: -0.36, tint: 0.04, contrast: 0.2, saturation: 0.08, vignette: 0.2 },
        lift: [0.0, 0.014, 0.036],
        gamma: [0.92, 0.98, 1.07],
        gain: [0.95, 1.0, 1.09],
    },
    {
        id: "winter-glass",
        name: "Winter Glass",
        group: "Cold",
        colour: { temperature: -0.24, tint: -0.08, brightness: 0.08, contrast: 0.14, highlights: 0.1, sharpen: 0.18 },
        gain: [0.93, 1.0, 1.06],
    },

    // Mono
    {
        id: "silver-tone",
        name: "Silver Tone",
        group: "Mono",
        colour: { contrast: 0.16, highlights: 0.06, shadows: -0.04, grain: 0.12 },
        mono: 1,
    },
    {
        id: "ink-noir",
        name: "Ink Noir",
        group: "Mono",
        colour: { contrast: 0.42, brightness: -0.08, shadows: -0.24, highlights: 0.14, vignette: 0.36, grain: 0.24 },
        lift: [-0.02, -0.02, -0.02],
        mono: 1,
    },
    {
        id: "graphite-soft",
        name: "Graphite Soft",
        group: "Mono",
        colour: { contrast: -0.14, shadows: 0.2, highlights: -0.16, grain: 0.18 },
        lift: [0.04, 0.04, 0.045],
        gain: [0.94, 0.94, 0.96],
        mono: 1,
    },
    {
        id: "platinum-warm",
        name: "Platinum Warm",
        group: "Mono",
        colour: { contrast: 0.12, vignette: 0.18, grain: 0.16 },
        lift: [0.02, 0.015, 0.008],
        gamma: [1.03, 1.0, 0.95],
        gain: [1.04, 1.0, 0.94],
        mono: 1,
    },

    // Mood
    {
        id: "velvet-dusk",
        name: "Velvet Dusk",
        group: "Mood",
        colour: { contrast: 0.22, brightness: -0.06, temperature: -0.16, tint: 0.2, saturation: 0.12, vignette: 0.34 },
        lift: [0.02, 0.004, 0.04],
        gamma: [1.02, 0.96, 1.05],
        gain: [1.04, 0.95, 1.06],
    },
    {
        id: "moss-shade",
        name: "Moss Shade",
        group: "Mood",
        colour: { contrast: 0.14, saturation: -0.22, temperature: -0.06, tint: -0.22, shadows: -0.08, vignette: 0.3 },
        lift: [0.005, 0.022, 0.012],
        gamma: [0.96, 1.02, 0.95],
        gain: [0.94, 0.98, 0.9],
    },
    {
        id: "neon-rain",
        name: "Neon Rain",
        group: "Mood",
        colour: { contrast: 0.28, saturation: 0.28, temperature: -0.22, tint: 0.24, highlights: 0.12, vignette: 0.28 },
        lift: [0.008, 0.02, 0.045],
        gain: [1.06, 0.94, 1.12],
    },
    {
        id: "ember-night",
        name: "Ember Night",
        group: "Mood",
        colour: { brightness: -0.12, contrast: 0.3, temperature: 0.26, tint: 0.08, shadows: -0.18, vignette: 0.42, grain: 0.2 },
        lift: [0.025, 0.006, 0.0],
        gamma: [1.06, 0.96, 0.88],
        gain: [1.1, 0.95, 0.84],
    },
]

const LOOK_MAP = new Map<string, Look>(LOOKS.map(look => [look.id, look]))

export function lookById(id: string | undefined): Look | undefined {
    if (!id) return undefined
    return LOOK_MAP.get(id)
}
