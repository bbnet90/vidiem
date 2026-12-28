// The panel at the top left: files, texts, captions, transitions and looks
import { cuesToClips, chunkPlan, makeCues, parseSubtitles, readAnswer, requestBody, toBase64, toSRT, wavFile, type Cue } from "../captions"
import { mix, RATE, soundClips } from "../audio"
import { addClip, addSource, defaultClip, findClip, relinkSource, setTransition, updateClips } from "../edit"
import { call, type PickedFile, type Settings } from "../host"
import { t } from "../i18n"
import { LOOKS } from "../looks"
import { readSource, thumbnail } from "../media"
import type { Store } from "../store"
import type { Clip, Id, Project, Source, TextStyle, TransitionName } from "../types"
import { button, clock, el, icon, toast } from "./dom"

export type Tab = "media" | "audio" | "text" | "captions" | "transitions" | "looks"
export interface Bin { show(tab: Tab): void; add(files: PickedFile[], toTimeline?: boolean): Promise<void>; pick(kind: "media" | "audio"): Promise<void>; place(source: Id, at: number, track: Id | null): void; addText(): void }
const TABS: [Tab, string, string][] = [["media", "film", "Media"], ["audio", "music", "Audio"], ["text", "type", "Text"], ["captions", "captions", "Captions"], ["transitions", "blend", "Transitions"], ["looks", "palette", "Filters"]]
export const TRANSITIONS: [TransitionName, string][] = [["dissolve", "Dissolve"], ["fade-black", "Through black"], ["fade-white", "Through white"], ["slide-left", "Slide left"], ["slide-right", "Slide right"], ["slide-up", "Slide up"], ["wipe-left", "Wipe left"], ["wipe-right", "Wipe right"], ["zoom", "Zoom"], ["blur", "Blur"], ["circle", "Circle"], ["glitch", "Glitch"]]
const MODELS = ["openai/whisper-large-v3-turbo", "openai/whisper-large-v3", "openai/whisper-1"]
const LANGUAGES: [string, string][] = [["", "Detect by itself"], ["tr", "Türkçe"], ["en", "English"], ["de", "Deutsch"], ["fr", "Français"], ["es", "Español"], ["it", "Italiano"], ["ar", "العربية"], ["ru", "Русский"], ["az", "Azərbaycanca"], ["nl", "Nederlands"], ["pt", "Português"], ["ja", "日本語"], ["ko", "한국어"], ["zh", "中文"]]
const TEXTS: { name: string; content: string; y: number; style: Partial<TextStyle> }[] = [
    { name: "Title", content: "Your title", y: 0, style: { size: .13, bold: true } },
    { name: "Small line", content: "A few words more", y: .16, style: { size: .05 } },
    { name: "Name tag", content: "Name\nWhat they do", y: .33, style: { size: .045, bold: true, align: "left", box: { colour: "#101114d9", padding: .5, radius: .25 } } },
    { name: "Bright note", content: "Look at this!", y: -.3, style: { size: .07, bold: true, colour: "#1b1204", box: { colour: "#f2a33aff", padding: .35, radius: .5 } } },
    { name: "Outlined", content: "WOW", y: 0, style: { size: .2, bold: true, outline: { colour: "#101114", width: .05 }, shadow: { colour: "#000000", blur: .15, x: 0, y: .05 } } }
]
const CAPTION: Partial<TextStyle> = { size: .055, bold: true, outline: { colour: "#000000", width: .06 }, maxWidth: .84 }

export function startBin(host: HTMLElement, store: Store, settings: Settings, save: () => void, reopen: (p: Project) => void, beforeReopen: () => Promise<void>): Bin {
    let tab: Tab = "media", busy: AbortController | null = null, status = ""
    const nav = el("nav", { role: "tablist", label: t("Panels") }), body = el("div", { class: "body", role: "tabpanel" })
    host.append(nav, body)
    const tabs = TABS.map(([id, i, name]) => { const b = button({ icon: i, text: name, run: () => show(id) }); b.setAttribute("role", "tab"); nav.append(b); return [id, b] as const })
    const show = (to: Tab): void => { tab = to; draw() }

    async function add(files: PickedFile[], toTimeline = false): Promise<void> {
        for (const file of files) {
            try {
                if (/\.(srt|vtt)$/i.test(file.name)) { await subtitles(file); continue }
                const known = store.project.sources.find(s => s.path === file.path), source = known ?? await readSource(file)
                if (!known) store.change(addSource(store.project, source), "import")
                if (toTimeline) place(source.id, store.duration, null)
            } catch (error) { toast((error as Error).message, true) }
        }
    }
    const pick = async (kind: "media" | "audio"): Promise<void> => add(await call("pick", { kind, multiple: true }))
    function place(id: Id, at: number, track: Id | null): void {
        const source = store.project.sources.find(s => s.id === id)
        if (!source) return
        // The first video decides the size of the picture
        let p = store.project
        if (source.kind === "video" && source.width > 0 && source.height > 0 && !p.tracks.some(k => k.clips.some(c => c.kind !== "audio"))) {
            const f = 1080 / Math.min(source.width, source.height), even = (n: number): number => Math.round(n * f / 2) * 2
            p = { ...p, width: even(source.width), height: even(source.height), fps: source.fps > 45 ? 60 : source.fps > 0 && source.fps < 24.5 ? 24 : source.fps === 25 ? 25 : 30 }
        }
        const clip = defaultClip(source.kind, source)
        store.change(addClip(p, clip, { at, ...(track ? { track } : {}), magnet: store.magnet }))
        store.select([clip.id])
    }
    const addStyled = (preset: (typeof TEXTS)[number]): void => {
        const clip = defaultClip("text")
        clip.text = { ...clip.text!, ...preset.style, content: t(preset.content) }; clip.transform = { ...clip.transform, y: preset.y }; clip.name = t(preset.name)
        store.change(addClip(store.project, clip, { at: store.time })); store.select([clip.id])
    }
    const captionClips = (): Clip[] => store.project.tracks.flatMap(k => k.clips).filter(c => c.caption)
    function putCues(cues: Cue[]): void {
        const style = { ...defaultClip("text").text!, ...CAPTION, ...(captionClips()[0]?.text ?? {}) }, clips = cuesToClips(cues, style, 0)
        // New captions take the place of the old ones, on one track of their own
        const tracks = store.project.tracks.map(k => ({ ...k, clips: k.clips.filter(c => !c.caption) })), at = tracks.findIndex(k => k.kind === "audio")
        tracks.splice(at < 0 ? tracks.length : at, 0, { id: clips[0]?.id + "t", kind: "text", clips })
        if (clips.length) store.change({ ...store.project, tracks })
        toast(clips.length ? t("{0} captions added", clips.length) : t("No speech was found"), !clips.length)
    }
    async function subtitles(file: PickedFile): Promise<void> { putCues(parseSubtitles(await call("readText", { path: file.path }))); show("captions") }

    async function listen(): Promise<void> {
        if (busy) return
        const p = store.project, end = store.duration
        if (!soundClips(p, 0, end).length) return toast(t("There is no sound on the timeline yet"), true)
        busy = new AbortController()
        const stop = busy.signal, model = settings.captionModel || MODELS[0]!, cues: Cue[] = [], tell = (words: string): void => { status = words; draw() }
        try {
            tell(t("Preparing the sound…"))
            // 16 kHz and one channel are enough for speech
            const rate = 16000, samples = new Float32Array(Math.ceil(end * rate))
            for (let at = 0; at < end; at += 5) {
                if (stop.aborted) return
                const [l, r] = await mix(p, at, Math.min(end, at + 5)), first = Math.round(at * rate)
                for (let i = 0; i * 3 + 2 < l.length && first + i < samples.length; i++) { let v = 0; for (let k = 0; k < 3; k++) v += l[i * 3 + k]! + r[i * 3 + k]!; samples[first + i] = v / 6 }
            }
            const parts = chunkPlan(samples, RATE / 3, 300)
            for (const [n, part] of parts.entries()) {
                tell(t("Listening… {0} of {1}", n + 1, parts.length))
                const sound = toBase64(wavFile(samples.subarray(Math.round(part.from * rate), Math.round(part.to * rate)), rate))
                let reply = await call("transcribe", { body: requestBody(sound, model, settings.captionLanguage || null) }), answer = readAnswer(reply.status, reply.body)
                if (stop.aborted) return
                if (!answer.ok && answer.reason === "format") {
                    const { response_format: _a, timestamp_granularities: _b, ...plain } = requestBody(sound, model, settings.captionLanguage || null)
                    reply = await call("transcribe", { body: plain }); answer = readAnswer(reply.status, reply.body)
                }
                if (stop.aborted) return
                if (!answer.ok) throw new Error({ key: t("The OpenRouter key is missing or wrong"), credit: t("There is not enough credit on the OpenRouter account"), limit: t("Too many requests. Try again in a minute."), format: t("This model cannot do captions"), server: t("OpenRouter did not answer: {0}", answer.message) }[answer.reason])
                cues.push(...makeCues(answer.result, part.from, { maxChars: 42, maxSeconds: 5, duration: part.to - part.from }))
            }
            if (!stop.aborted && store.project.id === p.id) putCues(cues)
        } catch (error) { toast((error as Error).message, true) } finally { busy = null; status = ""; draw() }
    }

    function tile(name: string, face: Node, run: () => void, extra: Partial<Record<string, unknown>> = {}): HTMLButtonElement {
        return el("button", { type: "button", class: "tile", title: name, on: { click: run }, ...extra }, el("span", { class: "face" }, face), el("span", { class: "name" }, name))
    }
    const picture = (canvas: HTMLCanvasElement, id: Id): void => {
        const s = store.project.sources.find(x => x.id === id), small = s && thumbnail(s, Math.min(1, s.duration / 2), () => canvas.isConnected && picture(canvas, id))
        if (small) { canvas.width = small.width; canvas.height = small.height; canvas.getContext("2d")!.drawImage(small, 0, 0) }
    }
    const DRAW: Record<Tab, () => (Node | null)[]> = {
        media: () => files(false), audio: () => files(true),
        text: () => [button({ icon: "plus", text: "Add text", class: "main wide", run: () => addText() }), el("div", { class: "tiles" }, ...TEXTS.map(x => tile(t(x.name), el("b", { style: { fontSize: "15px", padding: "3px 8px", borderRadius: "6px", color: x.style.colour ?? "#fff", background: x.style.box?.colour ?? "none" } }, "Aa"), () => addStyled(x))))],
        captions,
        transitions: () => [el("p", {}, t("Choose a clip that touches the one before it, then a transition.")), el("div", { class: "tiles" }, ...TRANSITIONS.map(([id, name]) => tile(t(name), icon("blend"), () => {
            const ids = store.chosen.map(c => c.id)
            let p = store.project
            for (const c of ids) p = setTransition(p, c, { name: id, duration: .6 })
            if (p === store.project) toast(t("Choose a clip that touches the one before it, then a transition."), true); else store.change(p)
        }))), button({ icon: "x", text: "Remove transition", class: "quiet wide", run: () => { let p = store.project; for (const c of store.chosen) p = setTransition(p, c.id, null); store.change(p) } })],
        looks: () => [el("p", {}, t("A click puts the filter on the chosen clips.")), button({ icon: "x", text: "No filter", class: "quiet wide", run: () => look(null) }), ...[...new Set(LOOKS.map(l => l.group))].flatMap(g => [el("h3", {}, t(g)), el("div", { class: "tiles" }, ...LOOKS.filter(l => l.group === g).map(l => {
            const c = l.colour, face = el("span", { style: { width: "100%", height: "100%", background: "linear-gradient(120deg,#27445f,#d98b4b 55%,#f3dfb8)", filter: `brightness(${1 + (c.brightness ?? 0)}) contrast(${1 + (c.contrast ?? 0)}) saturate(${l.mono ? 1 - l.mono : 1 + (c.saturation ?? 0)}) sepia(${Math.max(0, c.temperature ?? 0) * .5})` } })
            return tile(t(l.name), face, () => look(l.id))
        }))])]
    }
    const look = (id: string | null): void => {
        const ids = store.chosen.filter(c => c.kind === "video" || c.kind === "image").map(c => c.id)
        if (!ids.length) return toast(t("Choose a video or photo on the timeline first"), true)
        store.change(updateClips(store.project, ids, { filter: id ? { id, strength: 1 } : undefined }))
    }
    function files(audio: boolean): (Node | null)[] {
        const list = store.project.sources.filter(s => (s.kind === "audio") === audio)
        return [button({ icon: "plus", text: audio ? "Import music or sound" : "Import videos and photos", key: "Ctrl+I", hint: audio ? "Import music or sound" : "Import videos and photos", class: "main wide", run: () => void pick(audio ? "audio" : "media") }),
            list.length ? null : el("p", {}, t("You can also drop files on the window. They stay where they are and are never changed.")),
            el("div", { class: "tiles" }, ...list.map(s => {
                const canvas = el("canvas")
                if (!audio) queueMicrotask(() => picture(canvas, s.id))
                const b = tile(s.name, audio ? icon("music") : canvas, () => lost.has(s.id) ? void relink(s).catch((x: Error) => toast(x.message, true)) : place(s.id, store.magnet && !audio ? store.duration : store.time, null), { draggable: "true", title: s.name + "\n" + t("Click or drag it to the timeline") })
                b.addEventListener("dragstart", e => { e.dataTransfer!.setData("application/x-vidiem-source", s.id); e.dataTransfer!.effectAllowed = "copy" })
                if (s.duration) b.append(el("span", { class: "length" }, clock(s.duration)))
                if (lost.has(s.id)) { b.classList.add("lost"); b.title = t("The file is not where it was: {0}", s.path) + "\n" + t("Click to find it") }
                return b
            }))]
    }
    /** The person shows where one file is now; the other missing ones are looked for in the same folder. */
    async function relink(s: Source): Promise<void> {
        const [file] = await call("pick", { kind: s.kind === "audio" ? "audio" : "media", multiple: false })
        if (!file) return
        await beforeReopen()
        const others = store.project.sources.filter(x => x.id !== s.id && lost.has(x.id)), beside = await call("beside", { path: file.path, names: others.map(x => x.path.split("/").pop()!) })
        let p = store.project
        for (const [old, now] of [[s, file] as const, ...others.map((x, i) => [x, beside[i]] as const)]) {
            if (!now) continue
            const found = await readSource(now).catch((error: Error) => { if (old === s) throw error; return null })
            if (!found) continue
            if (found.kind !== old.kind) { if (old === s) throw new Error(t("This is another kind of file")); continue }
            p = relinkSource(p, old.id, found)
        }
        reopen(p)
    }
    let cueList: HTMLElement | null = null
    function captions(): (Node | null)[] {
        const choose = (name: "captionLanguage" | "captionModel", options: [string, string][]): HTMLSelectElement => {
            const s = el("select", { on: { change: () => { settings[name] = s.value; save() } } }, ...options.map(([v, n]) => el("option", { value: v }, n)))
            s.value = settings[name] ?? options[0]![0]
            return s
        }
        const list = captionClips()
        cueList = el("div", { class: "cues" }, ...list.slice(0, 400).map(c => {
            const box = el("textarea", { rows: "1", label: t("Caption at {0}", clock(c.start)), on: { focus: () => { store.select([c.id]); store.seek(c.start + .01) }, input: () => store.change(updateClips(store.project, [c.id], x => ({ words: undefined, text: { ...x.text!, content: box.value } })), "cue-" + c.id), change: () => store.endMerge() } })
            box.value = c.text!.content; box.dataset.id = c.id
            return el("label", {}, clock(c.start), box)
        }))
        return [
            busy ? el("div", {}, el("p", { role: "status" }, status), button({ text: "Stop", class: "quiet wide", run: () => busy?.abort() })) : button({ icon: "captions", text: "Make captions from the speech", class: "main wide", run: () => void begin() }),
            el("p", {}, t("The sound is sent to OpenRouter with your own key. Videos and pictures are not sent.")),
            el("label", { class: "field" }, el("span", {}, t("Spoken language")), choose("captionLanguage", LANGUAGES.map(([v, n]) => [v, v ? n : t(n)]))),
            el("label", { class: "field" }, el("span", {}, t("Model")), choose("captionModel", MODELS.map(m => [m, m]))),
            button({ icon: "key-round", text: "OpenRouter key", class: "quiet wide", run: () => void askKey() }),
            el("h3", {}, t("Caption files")), button({ icon: "file-up", text: "Open an SRT file", class: "quiet wide", run: () => void call("pick", { kind: "subtitles", multiple: false }).then(f => f[0] && subtitles(f[0])).catch((x: Error) => toast(x.message, true)) }),
            list.length ? button({ icon: "file-down", text: "Save as SRT", class: "quiet wide", run: () => void saveSrt() }) : null, cueList]
    }
    async function saveSrt(): Promise<void> {
        try {
            const path = await call("saveAs", { name: store.project.name || "vidiem", kind: "srt" })
            if (!path) return
            await call("writeText", { path, text: toSRT(captionClips().map(c => ({ start: c.start, end: c.start + c.duration, text: c.text!.content }))) }); toast(t("Saved"))
        } catch (error) { toast((error as Error).message, true) }
    }
    const begin = async (): Promise<void> => { if (!busy && (await call("keyState", null) || await askKey())) await listen() }
    async function askKey(): Promise<boolean> {
        const has = await call("keyState", null), input = el("input", { type: "password", autocomplete: "off", spellcheck: "false", placeholder: has ? "••••••••" : "sk-or-…" })
        return new Promise(done => {
            const box: HTMLDialogElement = el("dialog", { on: { close: () => { box.remove(); done(ok) } } }, el("h2", {}, t("OpenRouter key")), el("p", {}, t("It is kept in this computer's password store and only used for captions. You pay OpenRouter for what you use.")),
                el("form", { on: { submit: (e: SubmitEvent) => { e.preventDefault(); const key = input.value.trim(); if (key) void call("keySave", { key }).then(() => { ok = true; box.close() }, (x: Error) => toast(x.message, true)); else box.close() } } }, el("label", { class: "field" }, el("span", {}, t("Key")), input),
                    el("div", { class: "row" }, has ? button({ text: "Delete key", run: () => void call("keySave", { key: null }).then(() => box.close()) }) : null, button({ text: "Cancel", run: () => box.close() }), el("button", { class: "main" }, t("Save")))))
            let ok = false
            document.body.append(box); box.showModal()
        })
    }
    const lost = new Set<Id>()
    function draw(): void {
        for (const [id, b] of tabs) b.setAttribute("aria-selected", String(id === tab))
        const at = body.scrollTop
        body.replaceChildren(el("h2", {}, t(TABS.find(x => x[0] === tab)![2])), ...DRAW[tab]().filter(x => x !== null)); body.scrollTop = at
    }
    const addText = (): void => addStyled({ name: "Text", content: "Your text", y: 0, style: {} })
    let sources = store.project.sources, cues = ""
    store.on("project", () => {
        const same = captionClips().map(c => c.id + c.start).join()
        if (store.project.sources !== sources || same !== cues) {
            const other = store.project.sources !== sources
            sources = store.project.sources; cues = same
            const asked = sources
            if (other) void call("look", { paths: asked.map(s => s.path) }).then(found => {
                if (asked !== sources) return
                const before = [...lost].join(), many = lost.size
                lost.clear(); found.forEach((f, i) => { if (!f && asked[i]) lost.add(asked[i].id) })
                if ([...lost].join() !== before) { draw(); if (lost.size > many) toast(t("{0} files are not where they were", lost.size), true) }
            }, () => undefined)
            if (tab === "captions" || other) draw()
        } else if (tab === "captions" && cueList) for (const b of cueList.querySelectorAll("textarea")) { const c = findClip(store.project, b.dataset.id!)?.clip; if (c && document.activeElement !== b) b.value = c.text!.content }
    })
    draw()
    return { show, add, pick, place, addText }
}
