// Which pictures are visible at a moment, with their values. Preview and export both use it.
import type { Item, Layer } from "./compositor"
import { valueAt } from "./edit"
import type { FrameReader } from "./media"
import { drawText } from "./text"
import { clipEnd, sourceTime, type Clip, type Id, type Project, type Source } from "./types"

export interface Visible { clip: Clip; source: Source | undefined; time: number }

/** Clips that are seen at a moment, bottom first. In a transition both sides are there. */
export function pairsAt(p: Project, time: number): { clip: Clip; next?: Clip; progress: number }[] {
    const out: { clip: Clip; next?: Clip; progress: number }[] = []
    for (const track of p.tracks) {
        if (track.kind === "audio" || track.hidden) continue
        for (let i = 0; i < track.clips.length; i++) {
            const c = track.clips[i]!, next = track.clips[i + 1]
            const half = next?.transition && Math.abs(next.start - clipEnd(c)) < 1e-3 ? Math.min(next.transition.duration, c.duration, next.duration) / 2 : 0
            if (half && next && time >= next.start - half && time < next.start + half) { out.push({ clip: c, next, progress: (time - next.start + half) / (half * 2) }); break }
            if (time >= c.start && time < clipEnd(c)) { out.push({ clip: c, progress: 0 }); break }
        }
    }
    return out
}
const lastMoment = (s: Source): number => Math.max(0, s.duration - 1 / Math.max(10, s.fps || 30))
/** The second of the file for a clip, also a little before and after it, for transitions. */
export const frameTime = (c: Clip, s: Source, time: number): number => s.kind === "image" ? 0 : Math.max(0, Math.min(lastMoment(s), sourceTime(c, time)))

interface TextPicture { canvas: OffscreenCanvas; state: string; style: unknown; version: number }
export class Scene {
    #texts = new Map<Id, TextPicture>()
    /** width, height: of the canvas that is drawn into, which may be smaller than the project. */
    items(p: Project, time: number, width: number, height: number, reader: (c: Clip) => FrameReader | null): Item[] {
        const layer = (c: Clip): Layer | null => {
            const at = Math.max(c.start, Math.min(time, clipEnd(c))), value = (k: "x" | "y" | "scale" | "rotation" | "opacity"): number => valueAt(c, k, at)
            const into = at - c.start, left = clipEnd(c) - at
            const base = {
                clip: c, transform: { ...c.transform, x: value("x"), y: value("y"), scale: value("scale"), rotation: value("rotation") }, opacity: value("opacity"),
                progressIn: c.animIn ? Math.min(1, into / c.animIn.duration) : 1, progressOut: c.animOut ? Math.max(0, 1 - left / c.animOut.duration) : 0
            }
            if (c.kind === "text") {
                const typed = c.animIn?.name === "typewriter" ? base.progressIn : c.animOut?.name === "typewriter" ? 1 - base.progressOut : 1
                const t = this.#text(c, width, height, base.transform.scale, typed, into)
                return { ...base, image: t.canvas, key: c.id, version: t.version, width: t.canvas.width, height: t.canvas.height }
            }
            const r = reader(c), image = r?.image
            if (!r || !image) return null
            const [w, h] = "displayWidth" in image ? [image.displayWidth, image.displayHeight] : [image.width, image.height]
            return { ...base, image: image as TexImageSource, key: c.id, version: r.version, width: w, height: h }
        }
        return pairsAt(p, time).flatMap((x): Item[] => {
            const from = layer(x.clip)
            if (x.next) return [{ pair: { from, to: layer(x.next), name: x.next.transition!.name, progress: x.progress } }]
            return from ? [{ layer: from }] : []
        })
    }
    #text(c: Clip, w: number, h: number, scale: number, typed: number, at: number): TextPicture {
        // Sharp when enlarged, in steps so that a zoom does not draw it anew for every frame
        const sharpness = Math.min(4096 / Math.max(w, h), scale <= 1 ? 1 : 2 ** Math.ceil(Math.log2(scale)))
        const letters = typed >= 1 ? 1 : Math.floor(typed * c.text!.content.length) / c.text!.content.length + 1e-6
        const said = c.words && c.text!.highlight ? c.words.filter(x => x.at <= at).length : 0
        const state = [w, h, sharpness, letters, said].join()
        let t = this.#texts.get(c.id)
        if (!t) this.#texts.set(c.id, t = { canvas: new OffscreenCanvas(1, 1), state: "", style: null, version: 0 })
        if (t.state !== state || t.style !== c.text) { drawText(t.canvas, c, w, h, sharpness, letters, at); t.state = state; t.style = c.text; t.version++ }
        if (this.#texts.size > 60) this.#texts.delete(this.#texts.keys().next().value!)
        return t
    }
    /** After fonts have loaded. */
    forgetTexts(): void { this.#texts.clear() }
}
