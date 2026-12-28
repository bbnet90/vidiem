// The picture, and moving, sizing and turning the chosen clip on it
import { layerCorners, type Layer } from "../compositor"
import { findClip, setKey, updateClips, valueAt } from "../edit"
import { t } from "../i18n"
import type { Player } from "../player"
import type { Store } from "../store"
import { textBox } from "../text"
import { clipEnd, type Area, type Clip, type KeyProperty, type Transform } from "../types"
import { el } from "./dom"

const NS = "http://www.w3.org/2000/svg"
const shape = (tag: string, a: Record<string, string | number>): SVGElement => { const e = document.createElementNS(NS, tag); for (const [k, v] of Object.entries(a)) e.setAttribute(k, String(v)); return e }

export function startStage(host: HTMLElement, store: Store, player: Player): void {
    const svg = shape("svg", { class: "handles", role: "application", "aria-label": t("Picture") }) as SVGSVGElement
    host.append(player.canvas, svg)
    let scale = 1, left = 0, top = 0
    const fit = (): void => {
        const { width, height } = store.project, room = host.getBoundingClientRect()
        if (!room.width || !room.height) return
        scale = Math.min((room.width - 28) / width, (room.height - 28) / height)
        left = (room.width - width * scale) / 2; top = (room.height - height * scale) / 2
        const long = Math.max(width, height) * scale * devicePixelRatio
        player.size([640, 960, 1280].find(n => n >= long) ?? 1920)
        Object.assign(player.canvas.style, { left: left + "px", top: top + "px", width: width * scale + "px", height: height * scale + "px" })
        draw()
    }
    /** The visible size of a clip before it is placed, in picture pixels. */
    const sizeOf = (c: Clip): [number, number] | null => {
        const p = store.project
        if (c.kind === "text") { const b = textBox(c.text!, p.width, p.height); return [b.width, b.height] }
        const s = p.sources.find(x => x.id === c.source)
        return s?.width ? [s.width, s.height] : null
    }
    const placeOf = (c: Clip): Transform => ({ ...c.transform, x: valueAt(c, "x", store.time), y: valueAt(c, "y", store.time), scale: valueAt(c, "scale", store.time), rotation: valueAt(c, "rotation", store.time) })
    const corners = (c: Clip, place = placeOf(c)): [number, number][] | null => {
        const size = sizeOf(c), { width, height } = store.project
        if (!size) return null
        if (c.kind === "text") {
            const r = place.rotation * Math.PI / 180, w = size[0] * place.scale / 2, h = size[1] * place.scale / 2, x = width * (.5 + place.x), y = height * (.5 + place.y)
            return [[-w, -h], [w, -h], [w, h], [-w, h]].map(([a, b]) => [x + a! * Math.cos(r) - b! * Math.sin(r), y + a! * Math.sin(r) + b! * Math.cos(r)])
        }
        return layerCorners({ image: null, key: "", version: 0, width: size[0], height: size[1], clip: c, transform: place, opacity: 1, progressIn: 1, progressOut: 0 } satisfies Layer, width, height)
    }
    const seen = (c: Clip): boolean => store.time >= c.start - 1e-6 && store.time <= clipEnd(c)
    const chosen = (): Clip | null => { const c = store.chosen; return c.length === 1 && c[0]!.kind !== "audio" && seen(c[0]!) && !findClip(store.project, c[0]!.id)?.track.locked ? c[0]! : null }
    const screen = ([x, y]: [number, number]): [number, number] => [left + x * scale, top + y * scale]
    let guides: SVGElement[] = []
    function draw(): void {
        svg.replaceChildren(...guides)
        const c = store.playing ? null : chosen(), points = c && corners(c)
        if (!c || !points) return
        const area = c.areas?.find(a => a.id === store.area)
        if (area) return drawArea(area, points.map(screen))
        const p = points.map(screen), middle: [number, number] = [(p[0]![0] + p[2]![0]) / 2, (p[0]![1] + p[2]![1]) / 2]
        const edge: [number, number] = [(p[0]![0] + p[1]![0]) / 2, (p[0]![1] + p[1]![1]) / 2], long = Math.hypot(edge[0] - middle[0], edge[1] - middle[1]) || 1
        const turn: [number, number] = [edge[0] + (edge[0] - middle[0]) / long * 24, edge[1] + (edge[1] - middle[1]) / long * 24]
        svg.append(shape("polygon", { points: p.map(x => x.join()).join(" "), "data-do": "move" }), shape("line", { x1: edge[0], y1: edge[1], x2: turn[0], y2: turn[1] }), shape("circle", { cx: turn[0], cy: turn[1], r: 6, class: "turn", "data-do": "turn" }), ...p.map(x => shape("circle", { cx: x[0], cy: x[1], r: 6, "data-do": "scale" })))
    }
    /** An area moves and stretches inside the clip's four corners. */
    function drawArea(a: Area, p: [number, number][]): void {
        const at = (u: number, v: number): [number, number] => [0, 1].map(i => p[0]![i]! + (p[1]![i]! - p[0]![i]!) * u + (p[3]![i]! - p[0]![i]!) * v) as [number, number]
        const w = a.width / 2, h = a.height / 2, line = a.shape === "ellipse" ? Array.from({ length: 48 }, (_, i) => at(a.x + w * Math.cos(i * Math.PI / 24), a.y + h * Math.sin(i * Math.PI / 24))) : [at(a.x - w, a.y - h), at(a.x + w, a.y - h), at(a.x + w, a.y + h), at(a.x - w, a.y + h)]
        svg.append(shape("polygon", { points: p.map(x => x.join()).join(" "), class: "frame" }), shape("polygon", { points: line.map(x => x.join()).join(" "), "data-do": "area-move" }),
            ...([[1, 0, "area-width"], [-1, 0, "area-width"], [0, 1, "area-height"], [0, -1, "area-height"], [1, 1, "area-both"]] as const).map(([u, v, job]) => { const [cx, cy] = at(a.x + w * u, a.y + h * v); return shape("circle", { cx, cy, r: 6, "data-do": job }) }))
    }
    /** With keys on a value, a change makes a key at the playhead. */
    const apply = (c: Clip, change: Partial<Transform>): void => {
        let p = store.project
        const plain: Partial<Transform> = {}
        for (const [k, v] of Object.entries(change) as [KeyProperty & keyof Transform, number][]) {
            if (c.keys?.[k]?.length) p = setKey(p, c.id, k, store.time - c.start, v); else plain[k] = v
        }
        if (Object.keys(plain).length) p = updateClips(p, [c.id], x => ({ transform: { ...x.transform, ...plain } }))
        store.change(p, "place-" + c.id)
    }
    const inside = (x: number, y: number, c: [number, number][]): boolean => {
        let sign = 0
        for (let i = 0; i < 4; i++) { const a = c[i]!, b = c[(i + 1) % 4]!, v = (b[0] - a[0]) * (y - a[1]) - (b[1] - a[1]) * (x - a[0]); if (sign && v * sign < 0) return false; sign ||= Math.sign(v) }
        return true
    }
    const picture = (e: PointerEvent): [number, number] => { const r = host.getBoundingClientRect(); return [(e.clientX - r.left - left) / scale, (e.clientY - r.top - top) / scale] }
    svg.addEventListener("pointerdown", e => {
        if (e.button) return
        if (store.playing) return player.pause()
        const [x, y] = picture(e), job = (e.target as Element).getAttribute("data-do")
        let c = chosen()
        if (!job) {
            c = [...store.project.tracks].filter(k => k.kind !== "audio" && !k.hidden && !k.locked).flatMap(k => k.clips).filter(seen).reverse().find(k => { const q = corners(k); return q && inside(x, y, q) }) ?? null
            store.select(c ? [c.id] : [])
        }
        if (!c) return
        const clip = c, from = placeOf(clip), { width, height } = store.project, cx = width * (.5 + from.x), cy = height * (.5 + from.y)
        const angle = Math.atan2(y - cy, x - cx), far = Math.hypot(x - cx, y - cy) || 1
        svg.setPointerCapture(e.pointerId)
        const area = job?.startsWith("area-") ? clip.areas?.find(a => a.id === store.area) : undefined, box = area && corners(clip)
        // From the picture to 0-1 inside the clip, also when it is turned
        const local = ([px, py]: [number, number]): [number, number] => {
            const [o, r, , d] = box!, ax = r![0] - o![0], ay = r![1] - o![1], bx = d![0] - o![0], by = d![1] - o![1], det = ax * by - ay * bx || 1
            return [((px - o![0]) * by - (py - o![1]) * bx) / det, ((py - o![1]) * ax - (px - o![0]) * ay) / det]
        }
        const first = area && local([x, y])
        const move = (m: PointerEvent): void => {
            const [a, b] = picture(m), now = findClip(store.project, clip.id)?.clip
            if (!now) return
            guides = []
            if (area && first) {
                const [u, w] = local([a, b]), size = (n: number): number => Math.max(.02, Math.min(3, Math.abs(n) * 2)), change: Partial<Area> = {}
                if (job === "area-move") { change.x = Math.max(-1, Math.min(2, area.x + u - first[0])); change.y = Math.max(-1, Math.min(2, area.y + w - first[1])) }
                if (job === "area-width" || job === "area-both") change.width = size(u - area.x)
                if (job === "area-height" || job === "area-both") change.height = size(w - area.y)
                store.change(updateClips(store.project, [clip.id], k => ({ areas: k.areas?.map(q => q.id === area.id ? { ...q, ...change } : q) })), "area-" + area.id)
            } else if (job === "scale") apply(now, { scale: Math.max(.01, Math.min(20, from.scale * Math.hypot(a - cx, b - cy) / far)) })
            else if (job === "turn") {
                let r = from.rotation + (Math.atan2(b - cy, a - cx) - angle) * 180 / Math.PI
                if (!m.altKey && Math.abs(r - Math.round(r / 45) * 45) < 3) r = Math.round(r / 45) * 45
                apply(now, { rotation: Math.round(r * 10) / 10 })
            } else {
                let nx = from.x + (a - x) / width, ny = from.y + (b - y) / height
                const near = 7 / scale
                if (!m.altKey && Math.abs(nx * width) < near) { nx = 0; guides.push(shape("line", { x1: left + width * scale / 2, x2: left + width * scale / 2, y1: top, y2: top + height * scale, class: "guide" })) }
                if (!m.altKey && Math.abs(ny * height) < near) { ny = 0; guides.push(shape("line", { y1: top + height * scale / 2, y2: top + height * scale / 2, x1: left, x2: left + width * scale, class: "guide" })) }
                apply(now, { x: nx, y: ny })
            }
        }
        const end = (): void => { svg.removeEventListener("pointermove", move); guides = []; store.endMerge(); draw() }
        svg.addEventListener("pointermove", move); svg.addEventListener("lostpointercapture", end, { once: true })
    })
    new ResizeObserver(fit).observe(host)
    let size = ""
    store.on("project", () => { const s = store.project.width + "x" + store.project.height; if (s !== size) { size = s; fit() } else draw() })
    for (const c of ["selection", "time", "playing"] as const) store.on(c, () => { if (!store.playing || c === "playing") draw() })
    host.append(el("span"))
}
