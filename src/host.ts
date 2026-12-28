// Everything outside the page: files, saved projects, settings. The window program answers; in a plain browser (tests) a small stand-in does.
import type { Id, Project } from "./types"

export interface PickedFile { path: string; name: string; size: number }
export interface ProjectCard { id: Id; name: string; changed: number; duration: number; picture: string }
export interface Settings { language?: "en" | "tr"; captionModel?: string; captionLanguage?: string; magnet?: boolean; snap?: boolean; [name: string]: unknown }

interface Calls {
    pick: [{ kind: "media" | "image" | "audio" | "subtitles" | "project"; multiple: boolean }, PickedFile[]]
    look: [{ paths: string[] }, (PickedFile | null)[]]
    readText: [{ path: string }, string]
    saveAs: [{ name: string; kind: string }, string | null]
    writeText: [{ path: string; text: string }, null]
    writeOpen: [{ path: string }, string]
    writeClose: [{ id: string; keep: boolean }, null]
    show: [{ path: string }, null]
    projects: [null, ProjectCard[]]
    projectLoad: [{ id: Id }, Project]
    projectSave: [{ project: Project; duration: number; picture: string }, null]
    projectDelete: [{ id: Id }, null]
    settings: [null, Settings]
    settingsSave: [Settings, null]
    keyState: [null, boolean]
    keySave: [{ key: string | null }, null]
    transcribe: [{ body: object }, { status: number; body: unknown }]
    fonts: [null, string[]]
    /** A light copy of a heavy video, or null when it cannot be made. Takes a while. */
    smallCopy: [{ path: string }, PickedFile | null]
    recordStart: [{ project: Id }, null]
    recordStop: [{ keep: boolean }, PickedFile | null]
    beside: [{ path: string; names: string[] }, (PickedFile | null)[]]
    keepPicture: [{ project: Id; data: string }, PickedFile]
    started: [null, null]
}
type Handler = { postMessage(text: string): Promise<string> }

const w = globalThis as unknown as { webkit?: { messageHandlers?: { vidiem?: Handler } }; fakeHost?: Record<string, (data: unknown) => unknown>; vidiemEvent?: (name: string, data: unknown) => void }
const handler = w.webkit?.messageHandlers?.vidiem

export async function call<K extends keyof Calls>(name: K, data: Calls[K][0]): Promise<Calls[K][1]> {
    if (!handler) {
        const f = w.fakeHost?.[name]
        if (!f) throw new Error(`Not available in a browser: ${name}`)
        return await f(data) as Calls[K][1]
    }
    const answer = JSON.parse(await handler.postMessage(JSON.stringify({ name, data }))) as { ok: boolean; value: Calls[K][1]; problem?: string }
    if (!answer.ok) throw new Error(answer.problem || "The window program could not do that")
    return answer.value
}

const address = (what: string, values: Record<string, string | number>): string => `/${what}?${new URLSearchParams(Object.entries(values).map(([k, v]) => [k, String(v)]))}`

export async function readPart(path: string, from: number, to: number): Promise<Uint8Array> {
    const answer = await fetch(address("media", { path, from, to }))
    if (!answer.ok) throw new Error(`Cannot read ${path}`)
    return new Uint8Array(await answer.arrayBuffer())
}
export const imageAddress = (path: string): string => address("media", { path })

export async function writePart(id: string, position: number, data: Uint8Array<ArrayBuffer>): Promise<void> {
    const answer = await fetch(address("write", { id, position }), { method: "POST", body: data })
    if (!answer.ok) throw new Error((await answer.text()) || "Writing the file failed")
}

const listeners = new Map<string, ((data: never) => void)[]>()
/** "drop": files were dropped on the window; "close": the window wants to close. */
export function onHost<T>(name: "drop" | "close", f: (data: T) => void): void { listeners.set(name, [...(listeners.get(name) ?? []), f as (data: never) => void]) }
w.vidiemEvent = (name, data) => { for (const f of listeners.get(name) ?? []) f(data as never) }
