// Puts the parts together: start screen, editor, shortcuts, saving, export
import { deleteClips, detachAudio, duplicateClips, findClip, newProject, checkProject, pasteClips, setTransition, splitClips, trimClip, updateClips, addClip, addSource, defaultClip } from "./edit"
import * as edit from "./edit"
import { evenVolume, forgetSounds, mix } from "./audio"
import { exportPicture, exportSize, exportVideo, Stopped, type ExportOptions } from "./export"
import { call, onHost, writePart, type PickedFile, type Settings } from "./host"
import { getLanguage, missing, setLanguage, t } from "./i18n"
import { closeAll, FrameReader, heavy, lighten, localFiles, readSource } from "./media"
import * as media from "./media"
import { Player } from "./player"
import { frameTime } from "./scene"
import { Store } from "./store"
import { clipEnd, MIN_CLIP, round, type Id, type Project } from "./types"
import { startBin, TRANSITIONS, type Bin } from "./ui/bin"
import { button, clock, el, icon, toast } from "./ui/dom"
import { startInspector } from "./ui/inspector"
import { startStage } from "./ui/stage"
import { startTimeline } from "./ui/timeline"

const app = document.querySelector<HTMLElement>("#app")!
const store = new Store()
let settings: Settings = {}, player: Player | null = null, bin: Bin | null = null, editing = false, exporting: AbortController | null = null
const saveSettings = (): void => void call("settingsSave", settings).catch(() => undefined)
const fail = (error: unknown): void => toast((error as Error).message || String(error), true)

// Saving: a moment after every change, and before closing
let saved: Project | null = null, timer = 0, saving: Promise<void> | null = null
function smallPicture(): string {
    if (!player?.canvas.width) return ""
    const c = document.createElement("canvas"), f = 240 / player.canvas.width
    c.width = 240; c.height = Math.round(player.canvas.height * f)
    c.getContext("2d")!.drawImage(player.canvas, 0, 0, c.width, c.height)
    return c.toDataURL("image/jpeg", .75)
}
async function save(): Promise<void> {
    clearTimeout(timer)
    while (saving) await saving.catch(() => undefined) // one after the other, so that an older state never lands last
    const p = store.project
    if (!editing || p === saved || (!p.sources.length && !store.duration)) return
    saving = call("projectSave", { project: p, duration: store.duration, picture: smallPicture() }).then(() => { saved = p })
    try { await saving } finally { saving = null }
}

function dialog(title: string, ...content: (Node | null)[]): HTMLDialogElement {
    const d = el("dialog", { label: title, on: { close: () => d.remove() } }, el("h2", {}, title), ...content)
    document.body.append(d); d.showModal()
    return d
}
function menu(e: MouseEvent, items: ([string, string, string, () => void] | null)[]): void {
    document.querySelector(".menu")?.remove()
    const m = el("div", { class: "menu", role: "menu" }, ...items.map(i => i && el("button", { type: "button", role: "menuitem", on: { click: () => { m.remove(); i[3]() } } }, icon(i[0]), t(i[1]), el("small", {}, i[2]))))
    document.body.append(m)
    m.style.left = Math.min(e.clientX, innerWidth - m.offsetWidth - 6) + "px"; m.style.top = Math.min(e.clientY, innerHeight - m.offsetHeight - 6) + "px"
    m.querySelector("button")?.focus()
    const away = (x: Event): void => { if (x instanceof KeyboardEvent ? x.key === "Escape" : !m.contains(x.target as Node)) { m.remove(); removeEventListener("pointerdown", away, true); removeEventListener("keydown", away, true) } }
    addEventListener("pointerdown", away, true); addEventListener("keydown", away, true)
}

// What can be done with the chosen clips
const ids = (): Id[] => [...store.selection]
const under = (): Id[] => { const at = store.time; const all = store.project.tracks.filter(k => !k.locked).flatMap(k => k.clips).filter(c => at > c.start && at < clipEnd(c)); const chosen = all.filter(c => store.selection.has(c.id)); return (chosen.length ? chosen : all.filter(c => store.project.tracks[0]!.clips.includes(c))).map(c => c.id) }
const act = {
    split: () => { const c = under(); if (c.length) store.change(splitClips(store.project, c, store.time)); else toast(t("Put the playhead on a clip first")) },
    splitAll: () => store.change(splitClips(store.project, null, store.time)),
    trim: (edge: "start" | "end") => {
        let p = store.project
        const at = store.time, clips = under(), first = clips[0] && findClip(p, clips[0])
        for (const id of clips) p = trimClip(p, id, edge, at, store.magnet)
        const moved = edge === "start" && store.magnet && first && first.track.kind === "main"
        store.change(p); if (moved) player!.jump(first.clip.start)
    },
    remove: () => store.change(deleteClips(store.project, ids(), store.magnet)),
    copy: () => { store.clipboard = store.chosen },
    cut: () => { act.copy(); act.remove() },
    paste: () => { if (!store.clipboard.length) return; const r = pasteClips(store.project, store.clipboard, store.time); store.change(r.project); store.select(r.ids) },
    duplicate: () => { if (!store.selection.size) return; const r = duplicateClips(store.project, ids()); store.change(r.project); store.select(r.ids) },
    detach: () => { let p = store.project; for (const id of ids()) p = detachAudio(p, id); store.change(p) },
    mute: () => { const c = store.chosen; if (c.length) store.change(updateClips(store.project, c.map(x => x.id), { muted: !c.every(x => x.muted) || undefined })) },
    all: () => store.select(store.project.tracks.filter(k => !k.locked).flatMap(k => k.clips.map(c => c.id))),
    step: (frames: number) => { player!.pause(); store.seek(Math.round(store.time * store.project.fps + frames) / store.project.fps) }
}
async function even(id: Id): Promise<void> {
    const c = findClip(store.project, id)?.clip, source = c && store.project.sources.find(s => s.id === c.source)
    if (!c || !source) return
    try {
        const volume = Math.round(await evenVolume(c, source) * 100) / 100
        if (!findClip(store.project, id)) return
        store.change(updateClips(store.project, [id], x => { const { volume: _old, ...keys } = x.keys ?? {}; return { volume, keys: Object.keys(keys).length ? keys : undefined } })); toast(t("Volume: {0}%", Math.round(volume * 100)))
    } catch (error) { fail(error) }
}
/** The picture under the playhead becomes a photo of 2 seconds between the two halves. */
async function freeze(id: Id): Promise<void> {
    const found = findClip(store.project, id), source = found && store.project.sources.find(s => s.id === found.clip.source)
    if (!found || source?.kind !== "video") return
    const project = store.project.id, at = Math.max(found.clip.start, Math.min(store.time, clipEnd(found.clip))), reader = new FrameReader(source)
    try {
        await reader.still(frameTime(found.clip, source, at))
        const image = reader.image
        if (!image) throw new Error("No picture")
        const [w, h] = "displayWidth" in image ? [image.displayWidth, image.displayHeight] : [image.width, image.height]
        const c = document.createElement("canvas"); c.width = w; c.height = h; c.getContext("2d")!.drawImage(image as CanvasImageSource, 0, 0)
        const blob = await new Promise<Blob>((ok, no) => c.toBlob(b => b ? ok(b) : no(new Error("No picture")), "image/jpeg", .95))
        if (store.project.id !== project || !findClip(store.project, id)) return
        const file = await call("keepPicture", { project, data: btoaBytes(new Uint8Array(await blob.arrayBuffer())) })
        const photo = await readSource(file)
        photo.name = t("Still of {0}", source.name)
        if (store.project.id !== project || !findClip(store.project, id)) return
        let p = addSource(store.project, photo)
        if (at > found.clip.start + MIN_CLIP && at < clipEnd(found.clip) - MIN_CLIP) p = splitClips(p, [id], at)
        const { id: _new, ...look } = found.clip, still = { ...look, ...defaultClip("image", photo), duration: 2, transform: found.clip.transform, fit: found.clip.fit, ...(found.clip.crop ? { crop: found.clip.crop } : {}), ...(found.clip.colour ? { colour: found.clip.colour } : {}), ...(found.clip.filter ? { filter: found.clip.filter } : {}) }
        delete still.keys; delete still.animIn; delete still.animOut; delete still.transition
        store.change(addClip(p, still, { track: found.track.id, at, magnet: true })); store.select([still.id])
    } catch (error) { fail(error) } finally { reader.dispose() }
}
function btoaBytes(b: Uint8Array): string { let s = ""; for (let i = 0; i < b.length; i += 32768) s += String.fromCharCode(...b.subarray(i, i + 32768)); return btoa(s) }

/** Saves the picture under the playhead in the size of the project. */
async function savePicture(): Promise<void> {
    if (!store.duration) return toast(t("The timeline is empty"), true)
    let id = ""
    try {
        player!.pause()
        const p = store.project, blob = await exportPicture(p, Math.max(0, Math.min(store.time, store.duration - .5 / p.fps)), Math.min(p.width, p.height)), path = await call("saveAs", { name: `${p.name || "vidiem"} ${clock(store.time).replaceAll(":", "-")}`, kind: "png" })
        if (!path) return
        id = await call("writeOpen", { path })
        await writePart(id, 0, new Uint8Array(await blob.arrayBuffer()))
        await call("writeClose", { id, keep: true }); id = ""; toast(t("Saved"))
    } catch (error) { fail(error) } finally { if (id) await call("writeClose", { id, keep: false }).catch(() => undefined) }
}
// Recording a voice while the video plays
let recording: { at: number; project: Id } | null = null, working: Promise<void> | null = null
function record(b: HTMLButtonElement): Promise<void> {
    if (working) return working
    b.disabled = true
    return working = (recording ? endRecording() : startRecording()).catch(error => { recording = null; fail(error) }).finally(() => { working = null; b.disabled = false; b.classList.toggle("recording", !!recording); b.setAttribute("aria-pressed", String(!!recording)) })
}
async function startRecording(): Promise<void> {
    const project = store.project.id, at = store.time >= store.duration - .02 ? store.duration : store.time
    await call("recordStart", { project })
    if (!editing || store.project.id !== project) { await call("recordStop", { keep: false }); return }
    recording = { at, project }
    if (at < store.duration) void player?.play()
}
async function endRecording(): Promise<void> {
    const { at, project } = recording!
    recording = null; player?.pause()
    const file = await call("recordStop", { keep: true })
    if (!file || store.project.id !== project) return
    const source = await readSource(file); source.name = t("Voice recording")
    const clip = defaultClip("audio", source)
    store.change(addClip(addSource(store.project, source), clip, { at, magnet: false })); store.select([clip.id])
}
/** Before the project is left: the recording belongs to it. */
async function finishRecording(): Promise<void> {
    if (working) await working
    const b = app.querySelector<HTMLButtonElement>(".tools .mic")
    if (recording && b) await record(b)
}

// The finished video
function askExport(): void {
    if (!store.duration) return toast(t("The timeline is empty"), true)
    player!.pause()
    const p = store.project, pick = (options: [string, string][], value: string): HTMLSelectElement => { const s = el("select", {}, ...options.map(([v, n]) => el("option", { value: v }, n))); s.value = value; return s }
    const size = pick([480, 720, 1080, 1440, 2160].map(h => { const [w, k] = exportSize(p, h); return [String(h), `${h}p (${w} × ${k})`] }), "1080"), fps = pick([24, 25, 30, 50, 60].map(f => [String(f), String(f)]), String(p.fps)), quality = pick([["small", t("Small file")], ["normal", t("Normal")], ["high", t("High")]], "normal"), kind = pick([["mp4", t("Video (MP4)")], ["m4a", t("Only the sound (M4A)")]], "mp4")
    const chosen = store.chosen, range = chosen.length ? { from: Math.min(...chosen.map(c => c.start)), to: Math.max(...chosen.map(clipEnd)) } : {}
    const part = pick([["all", t("Everything")], ...(chosen.length ? [["chosen", t("Only the chosen clips")] as [string, string]] : [])], "all")
    kind.addEventListener("change", () => { for (const x of [size, fps, quality]) x.disabled = kind.value === "m4a" })
    const field = (name: string, e: Node): HTMLElement => el("label", { class: "field" }, el("span", {}, t(name)), e)
    const d = dialog(t("Export video"), field("File", kind), field("Part", part), field("Size", size), field("Frames per second", fps), field("Quality", quality), el("p", {}, t("MP4 with H.264 picture and AAC sound. It plays almost everywhere.")),
        el("div", { class: "row" }, button({ text: "Cancel", run: () => d.close() }), button({ text: "Export", class: "main", run: () => { d.close(); void doExport({ height: +size.value, fps: +fps.value, quality: quality.value as ExportOptions["quality"], ...(kind.value === "m4a" && { only: "sound" as const }), ...(part.value === "chosen" && range) }) } })))
}
export async function doExport(o: ExportOptions): Promise<void> {
    if (exporting) return
    const stop = exporting = new AbortController()
    let id = ""
    try {
        const path = await call("saveAs", { name: store.project.name || "vidiem", kind: o.only ? "m4a" : "mp4" })
        if (!path) return
        id = await call("writeOpen", { path })
        const bar = el("progress", { max: "1", value: "0", label: t("Progress") }), words = el("p", { role: "status" }, t("Preparing…")), began = performance.now()
        const d = dialog(t("Export video"), bar, words, el("div", { class: "row" }, button({ text: "Stop", class: "quiet", run: () => stop.abort() })))
        d.addEventListener("cancel", e => e.preventDefault())
        try {
            await exportVideo(store.project, o, { write: (at, data) => writePart(id, at, data) }, part => {
                bar.value = part
                const left = (performance.now() - began) / 1000 * (1 - part) / part
                words.textContent = t("{0} percent, about {1} left", Math.floor(part * 100), clock(left))
            }, stop.signal)
            await call("writeClose", { id, keep: true }); id = ""
        } finally { d.close() }
        const done = dialog(t(o.only ? "Your sound is ready" : "Your video is ready"), el("p", {}, path), el("p", {}, t("Made in {0}", clock((performance.now() - began) / 1000))), el("div", { class: "row" }, button({ icon: "folder-open", text: "Show in folder", run: () => void call("show", { path }).catch(fail) }), button({ text: "Close", class: "main", run: () => done.close() })))
    } catch (error) { if (error instanceof Stopped || stop.signal.aborted) toast(t("Export stopped")); else fail(error) } finally {
        if (id) await call("writeClose", { id, keep: false }).catch(() => undefined)
        exporting = null
    }
}

const SHORTCUTS: [string, string][] = [["Space", "Play or pause"], ["J / K / L", "Back 5 seconds / pause / play"], ["← / →", "One frame back or forward"], ["Shift+← / →", "One second back or forward"], ["Home / End", "Start or end"], ["Ctrl+B", "Split at the playhead"], ["Ctrl+Shift+B", "Split all tracks"], ["Q / W", "Cut off everything left or right of the playhead"], ["B / A", "Blade / choose"], ["Delete", "Delete"], ["Ctrl+Z / Ctrl+Shift+Z", "Undo or redo"], ["Ctrl+C / X / V / D", "Copy, cut, paste, duplicate"], ["Ctrl+Shift+S", "Separate the sound"], ["M", "Mute"], ["P / N", "Close gaps / snapping"], ["Ctrl++ / Ctrl+- / Shift+Z", "Zoom the timeline in, out, fit"], ["Ctrl+T", "Add text"], ["R", "Record your voice from the playhead"], ["Ctrl+I", "Import"], ["Ctrl+E", "Export"], ["Ctrl+S", "Save now"]]
const showShortcuts = (): void => { const d = dialog(t("Shortcuts"), el("table", {}, ...SHORTCUTS.map(([k, n]) => el("tr", {}, el("td", {}, t(n)), el("td", {}, k)))), el("div", { class: "row" }, button({ text: "Close", class: "main", run: () => d.close() }))) }

function transition(id: Id): void {
    const c = findClip(store.project, id)?.clip
    if (!c) return
    const name = el("select", {}, ...TRANSITIONS.map(([v, n]) => el("option", { value: v }, t(n)))), length = el("input", { type: "number", min: "0.1", max: "5", step: "0.1", value: String(c.transition?.duration ?? .6) })
    name.value = c.transition?.name ?? "dissolve"
    const d = dialog(t("Transition"), el("label", { class: "field" }, el("span", {}, t("Kind")), name), el("label", { class: "field" }, el("span", {}, t("Length in seconds")), length), el("div", { class: "row" },
        c.transition ? button({ text: "Remove", run: () => { store.change(setTransition(store.project, id, null)); d.close() } }) : null, button({ text: "Cancel", run: () => d.close() }),
        button({ text: "Apply", class: "main", run: () => { store.change(setTransition(store.project, id, { name: name.value as (typeof TRANSITIONS)[number][0], duration: Number(length.value) || .6 })); d.close() } })))
}

function editor(project: Project): void {
    editing = false; player?.dispose(); closeAll(); forgetSounds(); store.clear()
    const stage = el("div", { class: "stage" }), canvas = el("canvas"), lines = el("section", { class: "lines", label: t("Timeline") }), side = el("aside", { class: "inspector", label: t("Settings of the chosen clip") }), left = el("aside", { class: "bin", label: t("Things to add") })
    const name = el("input", { type: "text", label: t("Project name"), maxlength: "80", on: { change: () => store.change({ ...store.project, name: name.value.trim() || t("Untitled") }), keydown: (e: KeyboardEvent) => { if (e.key === "Enter") name.blur() } } })
    const undo = button({ icon: "undo-2", hint: "Undo", key: "Ctrl+Z", run: () => store.undo() }), redo = button({ icon: "redo-2", hint: "Redo", key: "Ctrl+Shift+Z", run: () => store.redo() })
    const time = el("span", { class: "time" }), play = button({ icon: "play", hint: "Play or pause", key: "Space", run: () => player!.toggle() })
    const toggle = (o: { icon: string; hint: string; key: string; name: "magnet" | "snap" | "blade" }): HTMLButtonElement => {
        const b = button({ ...o, pressed: store[o.name], run: () => { store.view({ [o.name]: !store[o.name] }); if (o.name !== "blade") { settings[o.name] = store[o.name]; saveSettings() } } })
        store.on("view", () => b.setAttribute("aria-pressed", String(store[o.name])))
        return b
    }
    const empty = el("div", { class: "empty" }, icon("clapperboard"), el("span", {}, t("Drop a video here, or choose one")), button({ icon: "plus", text: "Import videos and photos", class: "main", run: () => void bin!.pick("media") }))
    const divider = el("div", { class: "divider", role: "separator", tabindex: "0", label: t("Height of the timeline"), "aria-orientation": "horizontal" }), root = el("div", { class: "editor" })
    const height = (h: number): void => { h = Math.max(140, Math.min(innerHeight - 320, h)); root.style.setProperty("--timeline", h + "px"); settings.timelineHeight = h }
    divider.addEventListener("pointerdown", e => { divider.setPointerCapture(e.pointerId); const move = (m: PointerEvent): void => height(innerHeight - m.clientY - 43); divider.addEventListener("pointermove", move); divider.addEventListener("lostpointercapture", () => { divider.removeEventListener("pointermove", move); saveSettings() }, { once: true }) })
    divider.addEventListener("keydown", e => { if (e.key === "ArrowUp" || e.key === "ArrowDown") { e.stopPropagation(); height(lines.offsetHeight + (e.key === "ArrowUp" ? 20 : -20)) } })
    const mic: HTMLButtonElement = button({ class: "mic", icon: "mic", hint: "Record your voice from the playhead", key: "R", pressed: false, run: () => void record(mic) })
    const zoom = el("input", { type: "range", min: "0", max: "100", label: t("Zoom of the timeline"), style: { width: "110px" }, on: { input: () => view.zoomBy(2 * Math.pow(1000, +zoom.value / 100) / store.zoom, store.time) } })
    root.append(
        el("header", { class: "top" }, el("span", { class: "brand" }, "ViDiem"), button({ icon: "house", hint: "All projects", run: () => void home() }), undo, redo, name, button({ icon: "keyboard", hint: "Shortcuts", run: showShortcuts }), button({ text: getLanguage() === "tr" ? "English" : "Türkçe", hint: "Change the language", run: () => { if (exporting || recording || working) return; player?.pause(); settings.language = getLanguage() === "tr" ? "en" : "tr"; setLanguage(settings.language); saveSettings(); void save().then(() => editor(store.project), fail) } }), button({ icon: "upload", text: "Export", hint: "Export", key: "Ctrl+E", class: "main", run: askExport })),
        left, el("section", { class: "player", label: t("Player") }, stage, el("div", { class: "transport" }, time, button({ icon: "step-back", hint: "One frame back", key: "←", run: () => act.step(-1) }), play, button({ icon: "step-forward", hint: "One frame forward", key: "→", run: () => act.step(1) }), el("span", { class: "right" }, button({ icon: "camera", hint: "Save this picture", run: () => void savePicture() }), button({ icon: "maximize", hint: "Full screen", key: "F", run: () => void full() })))), side, divider,
        el("div", { class: "tools", role: "toolbar", label: t("Editing tools") }, toggle({ icon: "slice", hint: "Blade", key: "B", name: "blade" }), button({ icon: "scissors", hint: "Split at the playhead", key: "Ctrl+B", run: act.split }), button({ icon: "arrow-left-to-line", hint: "Cut off the left side", key: "Q", run: () => act.trim("start") }), button({ icon: "arrow-right-to-line", hint: "Cut off the right side", key: "W", run: () => act.trim("end") }), button({ icon: "trash-2", hint: "Delete", key: "Delete", run: act.remove }), el("i"), button({ icon: "copy", hint: "Duplicate", key: "Ctrl+D", run: act.duplicate }), button({ icon: "audio-lines", hint: "Separate the sound", key: "Ctrl+Shift+S", run: act.detach }), button({ icon: "type", hint: "Add text", key: "Ctrl+T", run: () => bin!.addText() }), mic,
            el("span", { class: "right" }, toggle({ icon: "fold-horizontal", hint: "Close gaps on the main track", key: "P", name: "magnet" }), toggle({ icon: "magnet", hint: "Snapping", key: "N", name: "snap" }), el("i"), button({ icon: "zoom-out", hint: "Zoom out", key: "Ctrl+-", run: () => view.zoomBy(1 / 1.4) }), zoom, button({ icon: "zoom-in", hint: "Zoom in", key: "Ctrl++", run: () => view.zoomBy(1.4) }), button({ icon: "scan", hint: "Show everything", key: "Shift+Z", run: () => view.fit() }))), lines)
    const full = (): Promise<void> => document.fullscreenElement ? document.exitFullscreen() : stage.requestFullscreen()
    app.replaceChildren(root)
    if (typeof settings.timelineHeight === "number") height(settings.timelineHeight)
    player = new Player(store, canvas)
    startStage(stage, store, player); stage.append(empty)
    bin = startBin(left, store, settings, saveSettings, p => {
        if (exporting) return toast(t("The video is still being made. Stop it first."), true)
        editor(p); saved = null; void save().catch(fail)
    }, finishRecording)
    startInspector(side, store, player, { fonts: () => fonts, freeze: id => void freeze(id), even, projectSettings: () => store.project, setProject: change => store.change({ ...store.project, ...change }, "project") })
    const view = startTimeline(lines, store, player, {
        openTransition: transition, dropSource: (id, at, track) => bin!.place(id, at, track),
        menu: (e, id) => { const c = findClip(store.project, id)?.clip; menu(e, [["scissors", "Split at the playhead", "Ctrl+B", act.split], ["copy", "Copy", "Ctrl+C", act.copy], ["copy", "Duplicate", "Ctrl+D", act.duplicate], c?.kind === "video" ? ["audio-lines", "Separate the sound", "Ctrl+Shift+S", act.detach] : null, c?.kind === "video" ? ["snowflake", "Freeze this picture", "", () => void freeze(id)] : null, ["volume-x", "Mute", "M", act.mute], ["trash-2", "Delete", "Del", act.remove]]) }
    })
    timeline = view
    const tick = (): void => { time.replaceChildren(el("b", {}, clock(store.time, store.project.fps)), " / " + clock(store.duration, store.project.fps)) }
    store.on("time", tick)
    store.on("project", () => { undo.disabled = !store.canUndo; redo.disabled = !store.canRedo; if (document.activeElement !== name) name.value = store.project.name; empty.hidden = store.project.sources.length > 0 || store.duration > 0; empty.style.display = empty.hidden ? "none" : ""; tick() })
    store.on("playing", () => play.replaceChildren(icon(store.playing ? "pause" : "play")))
    store.on("view", () => { zoom.value = String(Math.log(store.zoom / 2) / Math.log(1000) * 100) })
    store.on("project", () => { if (!editing || store.project === saved) return; clearTimeout(timer); timer = window.setTimeout(() => void save().catch(fail), 800) })
    // Heavy videos get a light copy for the preview, one after the other
    const asked = new Set<Id>()
    store.on("project", () => {
        for (const s of store.project.sources) {
            if (asked.has(s.id) || !heavy(s)) continue
            asked.add(s.id)
            const now = player, slow = setTimeout(() => toast(t("Making a light copy of {0}, so that it plays smoothly", s.name)), 700)
            void lighten(s).then(yes => { if (yes && player === now) now?.renew(s.id) }, () => undefined).finally(() => clearTimeout(slow))
        }
    })
    saved = project; editing = true; store.open(project)
    if (store.duration) requestAnimationFrame(() => view.fit())
}
let timeline: ReturnType<typeof startTimeline> | null = null, fonts: string[] = ["Inter"]

async function home(): Promise<void> {
    if (exporting) return
    await finishRecording()
    player?.pause()
    try { await save() } catch (error) { return fail(error) } // stay: the work is still only here
    editing = false; player?.dispose(); closeAll(); forgetSounds(); store.clear(); player = null; bin = null; timeline = null
    const cards = await call("projects", null).catch(() => [])
    app.replaceChildren(el("div", { class: "start" }, el("h1", {}, "ViDiem"), el("p", {}, t("Cut videos on your own computer. No account, no upload.")), button({ icon: "plus", text: "New project", class: "main", run: () => editor(newProject(t("Untitled"))) }),
        el("div", { class: "cards" }, ...cards.map(c => el("div", { class: "card" }, el("button", { type: "button", on: { click: () => void call("projectLoad", { id: c.id }).then(p => editor(checkProject(p))).catch(fail) } }, c.picture.startsWith("data:image/jpeg;") ? el("img", { src: c.picture, alt: "" }) : el("span", { class: "none" }), el("strong", {}, c.name), el("small", {}, `${clock(c.duration)} · ${new Date(c.changed).toLocaleDateString(getLanguage())}`)),
            button({ icon: "trash-2", hint: "Move to the wastebasket", class: "remove", run: () => { const d = dialog(t("Move this project to the wastebasket?"), el("p", {}, c.name), el("p", {}, t("Your videos and photos stay where they are.")), el("div", { class: "row" }, button({ text: "Cancel", run: () => d.close() }), button({ text: "Move to the wastebasket", class: "main", run: () => void call("projectDelete", { id: c.id }).then(() => { d.close(); return home() }).catch(fail) }))) } }))))))
}

addEventListener("keydown", e => {
    if (!editing || !player || document.querySelector("dialog[open]")) return
    const target = e.target as HTMLElement, typing = target.matches("textarea, select, input:not([type=range]):not([type=checkbox])"), ctrl = e.ctrlKey || e.metaKey, key = e.key.length === 1 ? e.key.toLowerCase() : e.key
    const run = (f: () => void): void => { e.preventDefault(); f() }
    if (ctrl) {
        if (key === "s" && !e.shiftKey) return run(() => void save().then(() => toast(t("Saved")), fail))
        if (key === "e") return run(askExport)
        if (key === "i") return run(() => void bin!.pick("media").catch(fail))
        if (typing) return
        const f: Record<string, () => void> = { b: e.shiftKey ? act.splitAll : act.split, z: () => e.shiftKey ? store.redo() : store.undo(), y: () => store.redo(), c: act.copy, x: act.cut, v: act.paste, d: act.duplicate, a: act.all, s: act.detach, t: () => bin!.addText(), "+": () => timeline!.zoomBy(1.4), "=": () => timeline!.zoomBy(1.4), "-": () => timeline!.zoomBy(1 / 1.4), "0": () => timeline!.fit() }
        if (f[key]) run(f[key])
        return
    }
    if (typing || e.altKey) return
    if (key === " ") { if (!(target.matches("button") && target.closest("dialog"))) run(() => { if (!e.repeat) player!.toggle() }); return }
    if (target.matches("input[type=range]") && key.startsWith("Arrow")) return
    const go = (seconds: number): void => player!.jump(store.time + seconds)
    const f: Record<string, () => void> = { ArrowLeft: () => e.shiftKey ? go(-1) : act.step(-1), ArrowRight: () => e.shiftKey ? go(1) : act.step(1), Home: () => player!.jump(0), End: () => player!.jump(store.duration), Delete: act.remove, Backspace: act.remove, q: () => act.trim("start"), w: () => act.trim("end"), b: () => store.view({ blade: true }), a: () => store.view({ blade: false }), p: () => store.view({ magnet: !store.magnet }), n: () => store.view({ snap: !store.snap }), m: act.mute, j: () => go(-5), k: () => player!.pause(), l: () => void player!.play(), Escape: () => { store.view({ blade: false }); store.select([]) }, f: () => app.querySelector<HTMLButtonElement>(".transport .right button:last-child")?.click(), r: () => app.querySelector<HTMLButtonElement>(".tools .mic")?.click(), z: () => { if (e.shiftKey) timeline!.fit() } }
    if (f[key]) run(f[key])
})
onHost<PickedFile[]>("drop", files => { if (!editing) editor(newProject(t("Untitled"))); void bin!.add(files, true) })
Object.assign(window, { vidiemClose: async () => { if (exporting) { toast(t("The video is still being made. Stop it first."), true); return "stay" } try { await finishRecording(); await save(); return "ok" } catch (error) { fail(error); return "stay" } } })

async function start(): Promise<void> {
    settings = await call("settings", null).catch(() => ({}))
    if (settings.language) setLanguage(settings.language)
    document.documentElement.lang = getLanguage()
    store.magnet = settings.magnet ?? true; store.snap = settings.snap ?? true
    await Promise.all([document.fonts.load('400 20px Inter', "ağ"), document.fonts.load('700 20px Inter', "ağ")])
    fonts = [...new Set(["Inter", ...await call("fonts", null).catch(() => [])])]
    await home()
    document.documentElement.dataset.ready = "yes"
    void call("started", null).catch(() => undefined)
}
// For tests
Object.assign(window, { vidiem: { missing, mix, media, edit, store, act, localFiles, get player() { return player }, get bin() { return bin }, doExport, exportVideo, editor, newProject, round } })
void start()
