// Draws a text clip into a picture-sized canvas, and measures it for the handles.
import type { Clip, TextStyle } from "./types"

interface Line { text: string; width: number }
export interface TextBox { width: number; height: number } // of the text itself, in picture pixels before scale
let measure: OffscreenCanvasRenderingContext2D | null = null

const fontOf = (s: TextStyle, size: number): string => `${s.italic ? "italic " : ""}${s.bold ? 700 : 400} ${size}px "${s.font.replace(/["\\]/g, "")}", Inter, sans-serif`
function layout(g: OffscreenCanvasRenderingContext2D, s: TextStyle, content: string, w: number, h: number): { lines: Line[]; size: number; step: number; box: TextBox } {
    const size = s.size * h, max = s.maxWidth * w, lines: Line[] = []
    g.font = fontOf(s, size)
    g.letterSpacing = `${s.letterSpacing * size}px`
    for (const part of content.split("\n")) {
        let text = ""
        for (const word of part.split(/(?<=\s)/)) {
            const longer = text + word
            if (text && g.measureText(longer.trimEnd()).width > max) { lines.push({ text: text.trimEnd(), width: 0 }); text = word } else text = longer
        }
        lines.push({ text: text.trimEnd(), width: 0 })
    }
    for (const l of lines) l.width = g.measureText(l.text).width
    const step = size * s.lineHeight, pad = s.box ? s.box.padding * size : 0
    return { lines, size, step, box: { width: Math.max(size * .3, ...lines.map(l => l.width)) + pad * 2, height: step * lines.length + pad * 2 } }
}
export function textBox(s: TextStyle, w: number, h: number): TextBox {
    measure ??= new OffscreenCanvas(1, 1).getContext("2d")!
    return layout(measure, s, s.content, w, h).box
}

/** progress: 0 to 1 of the typewriter. at: seconds from the start of the clip, for highlighted words. */
export function drawText(canvas: OffscreenCanvas, clip: Clip, w: number, h: number, sharpness: number, progress: number, at: number): void {
    const s = clip.text!
    canvas.width = Math.round(w * sharpness); canvas.height = Math.round(h * sharpness)
    const g = canvas.getContext("2d")!
    g.scale(sharpness, sharpness)
    // The whole text decides the layout, so that words do not jump while they appear
    const { lines, size, step, box } = layout(g, s, s.content, w, h), pad = s.box ? s.box.padding * size : 0
    const left = (w - box.width) / 2, top = (h - box.height) / 2
    let letters = progress >= 1 ? Infinity : Math.floor(progress * [...s.content.replace(/\n/g, "")].length)
    if (s.box && letters > 0) { g.fillStyle = s.box.colour; g.beginPath(); g.roundRect(left, top, box.width, box.height, s.box.radius * size); g.fill() }
    g.textBaseline = "alphabetic"; g.lineJoin = "round"
    const said = clip.words?.filter(x => x.at <= at).length ?? 0
    let word = 0
    lines.forEach((l, i) => {
        const x = s.align === "left" ? left + pad : s.align === "right" ? left + box.width - pad - l.width : (w - l.width) / 2, y = top + pad + step * i + (step - size) / 2 + size * .8
        const all = [...l.text], text = letters >= all.length ? l.text : all.slice(0, letters).join("")
        letters -= all.length
        if (!text) return
        if (s.shadow) { g.shadowColor = s.shadow.colour; g.shadowBlur = s.shadow.blur * size * sharpness; g.shadowOffsetX = s.shadow.x * size * sharpness; g.shadowOffsetY = s.shadow.y * size * sharpness }
        if (s.outline && s.outline.width > 0) { g.strokeStyle = s.outline.colour; g.lineWidth = s.outline.width * size * 2; g.strokeText(text, x, y); g.shadowColor = "transparent" }
        g.fillStyle = s.colour; g.fillText(text, x, y); g.shadowColor = "transparent"
        if (!clip.words?.length || !s.highlight) return
        for (const m of l.text.matchAll(/\S+/g)) if (++word === said) { g.fillStyle = s.highlight; g.fillText(m[0], x + g.measureText(l.text.slice(0, m.index)).width, y) }
    })
}
