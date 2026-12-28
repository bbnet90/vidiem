// The open project, undo, what is chosen and where the playhead is. The interface listens to it and never keeps its own copy.
import { newProject, projectDuration, removeEmptyTracks } from "./edit"
import type { Clip, Id, Project } from "./types"

export type Change = "project" | "selection" | "time" | "view" | "playing"
const UNDO_STEPS = 200

export class Store {
    project: Project = newProject("")
    selection: ReadonlySet<Id> = new Set()
    time = 0
    playing = false
    /** Pixels per second on the timeline. */
    zoom = 60
    magnet = true
    snap = true
    blade = false
    clipboard: Clip[] = []
    /** The area being edited on the chosen clip. */
    area: Id | null = null
    #undo: Project[] = []
    #redo: Project[] = []
    #merge = ""
    #mergedAt = 0
    #listeners = new Map<Change, Set<() => void>>()

    on(change: Change, f: () => void): () => void {
        const set = this.#listeners.get(change) ?? new Set()
        this.#listeners.set(change, set.add(f))
        return () => void set.delete(f)
    }
    /** Another screen: nobody listens any more. */
    clear(): void { this.#listeners.clear() }
    emit(change: Change): void { for (const f of [...(this.#listeners.get(change) ?? [])]) f() }

    get duration(): number { return projectDuration(this.project) }
    get canUndo(): boolean { return this.#undo.length > 0 }
    get canRedo(): boolean { return this.#redo.length > 0 }
    /** Chosen clips in timeline order. */
    get chosen(): Clip[] { return this.project.tracks.flatMap(t => t.clips).filter(c => this.selection.has(c.id)) }

    open(project: Project): void {
        this.project = project; this.#undo = []; this.#redo = []; this.#merge = ""
        this.selection = new Set(); this.area = null; this.time = 0
        this.emit("project"); this.emit("selection"); this.emit("time")
    }
    /** merge: steps with the same name within a second become one undo step, for sliders and dragging. */
    change(next: Project, merge = ""): void {
        next = removeEmptyTracks(next)
        if (next === this.project) return
        const now = Date.now()
        if (!merge || merge !== this.#merge || now - this.#mergedAt > 1000) { this.#undo.push(this.project); if (this.#undo.length > UNDO_STEPS) this.#undo.shift() }
        this.#merge = merge; this.#mergedAt = now; this.#redo = []
        this.#set({ ...next, changed: now })
    }
    endMerge(): void { this.#merge = "" }
    undo(): void { this.#step(this.#undo, this.#redo) }
    redo(): void { this.#step(this.#redo, this.#undo) }
    #step(from: Project[], to: Project[]): void {
        const p = from.pop()
        if (!p) return
        to.push(this.project); this.#merge = ""; this.#set(p)
    }
    #set(project: Project): void {
        this.project = project
        const ids = new Set(project.tracks.flatMap(t => t.clips.map(c => c.id))), kept = [...this.selection].filter(id => ids.has(id))
        this.emit("project")
        if (kept.length !== this.selection.size) this.select(kept)
    }
    pickArea(id: Id | null): void { if (id !== this.area) { this.area = id; this.emit("selection") } }
    select(ids: Iterable<Id>): void { this.selection = new Set(ids); this.area = null; this.emit("selection") }
    seek(time: number): void {
        time = Math.max(0, Math.min(time, this.duration))
        if (time !== this.time) { this.time = time; this.emit("time") }
    }
    view(change: Partial<Pick<Store, "zoom" | "magnet" | "snap" | "blade">>): void { Object.assign(this, change); this.emit("view") }
}
