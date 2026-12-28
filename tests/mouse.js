const out = [], wait = ms => new Promise(r => setTimeout(r, ms)), v = vidiem, s = v.store
const log = x => void webkit.messageHandlers.vidiem.postMessage(JSON.stringify({ name: "log", data: String(x) }))
const say = x => { out.push(x); log(x) }
const ok = (name, good, more = "") => say((good ? "ok " : "FAIL ") + name + " " + more)
const until = async (f, ms = 8000) => { const t = performance.now(); while (!f() && performance.now() - t < ms) await wait(30); return f() }
window.addEventListener("error", e => out.push("FAIL page error " + e.message)); window.addEventListener("unhandledrejection", e => out.push("FAIL promise " + (e.reason?.stack || e.reason)))
const fire = (el, type, x, y, o = {}) => el.dispatchEvent(new (type.startsWith("pointer") ? PointerEvent : type === "wheel" ? WheelEvent : MouseEvent)(type, { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, pointerId: 1, isPrimary: true, pointerType: "mouse", button: 0, buttons: type === "pointerup" ? 0 : 1, ...o }))
Element.prototype.setPointerCapture = function () { window.held = this }; Element.prototype.releasePointerCapture = function () { }; Element.prototype.hasPointerCapture = function () { return window.held === this }
const drag = async (x, y, x2, y2, o = {}) => {
    const el = document.elementFromPoint(x, y); window.held = null; if (!el) throw new Error(`nothing at ${x},${y} in ${innerWidth}x${innerHeight}`); if (o.tell) say('at ' + el.className + ' ' + el.tagName); fire(el, "pointerdown", x, y, o); await wait(20)
    for (let i = 1; i <= 8; i++) { fire(window.held ?? document.elementFromPoint(x2, y2) ?? el, "pointermove", x + (x2 - x) * i / 8, y + (y2 - y) * i / 8, o); await wait(16) }
    if (o.look) await o.look()
    fire(window.held ?? el, "pointerup", x2, y2, o); if (window.held) fire(window.held, "lostpointercapture", x2, y2, o); fire(el, "click", x2, y2, o); window.held = null; await wait(60)
}
try {
    v.editor(v.newProject("Mouse")); await wait(200); await v.bin.pick("media")
    const id = n => s.project.sources.find(x => x.name === n).id, clips = () => s.project.tracks[0].clips
    v.bin.place(id("a.mp4"), 0, null); v.bin.place(id("d.png"), 8, null); v.bin.place(id("b.mp4"), 13, null); await wait(300)
    const box = i => { const c = clips()[i], e = [...document.querySelectorAll(".tl-clip")].find(e => e.dataset.id === c.id || e.dataset.clipId === c.id); if (!e) throw new Error("clip element " + i + " " + document.querySelector(".tl-clip")?.outerHTML.slice(0, 300)); return e.getBoundingClientRect() }
    s.select([]); let b = box(1); await drag(b.left + b.width / 2, b.top + 11, b.left + b.width / 2, b.top + 11); ok("click chooses", s.selection.size === 1 && s.selection.has(clips()[1].id))
    b = box(1); let was = clips()[1].duration; await drag(b.right - 3, b.top + 11, b.right - 3 - s.zoom * 2, b.top + 11, { altKey: true })
    ok("trim the end by dragging", Math.abs(clips()[1].duration - (was - 2)) < .15 && Math.abs(clips()[2].start - (8 + was - 2)) < .15, clips().map(c => c.start.toFixed(2) + "+" + c.duration.toFixed(2)).join(" "))
    b = box(0); await drag(b.left + 3, b.top + 40, b.left + 3 + s.zoom * 1, b.top + 40, { altKey: true })
    ok("trim the start: the gap closes", clips()[0].start === 0 && Math.abs(clips()[0].in - 1) < .15 && Math.abs(clips()[0].duration - 7) < .15, clips()[0].in + " " + clips()[0].duration)
    const names = () => clips().map(c => c.name[0]).join(""); const first = names(); b = box(0); const last = box(2); await drag(b.left + b.width / 2, b.top + 11, last.right + 60, b.top + 11)
    ok("drag to the end changes the order", names() !== first && names().endsWith("a"), first + " -> " + names())
    b = box(0); const ruler = document.querySelector(".tl-ruler").getBoundingClientRect(), ghost = {}; await drag(b.left + 30, b.top + 11, b.left + 90, ruler.bottom + 4)
    ok("drag up makes a new track", s.project.tracks.some(t => t.kind === "overlay"), s.project.tracks.map(t => t.kind + t.clips.length).join()); s.undo(); await wait(100)
    await drag(ruler.left + 200, ruler.top + 10, ruler.left + 300, ruler.top + 10); ok("ruler moves the playhead", Math.abs(s.time - 300 / s.zoom) < .1, s.time + " at " + s.zoom)
    s.view({ blade: true }); const n = clips().length; b = box(0); await drag(b.left + b.width / 2, b.top + 11, b.left + b.width / 2, b.top + 11); ok("blade cuts where clicked", clips().length === n + 1, clips().length); s.view({ blade: false })
    const z = s.zoom; fire(document.querySelector(".tl-clip"), "wheel", 600, 650, { ctrlKey: true, deltaY: -120 }); await wait(100); ok("ctrl and wheel zoom", s.zoom > z, z + " -> " + s.zoom)
    const undoable = s.project; b = box(0); b = { left: Math.max(b.left, 130), top: b.top }; const p0 = s.project; const el = document.elementFromPoint(b.left + 30, b.top + 11); fire(el, "pointerdown", b.left + 30, b.top + 11); fire(window.held ?? el, "pointermove", b.left + 200, b.top + 11); await wait(40); window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true })); document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true })); fire(window.held ?? el, "pointerup", b.left + 200, b.top + 11); await wait(60); ok("Escape cancels a drag", s.project === p0)
    // On the picture
    s.select([clips()[0].id]); s.seek(clips()[0].start + .5); await wait(400)
    const stage = document.querySelector(".stage").getBoundingClientRect(), cx = stage.left + stage.width / 2, cy = stage.top + stage.height / 2
    await drag(cx, cy, cx + 90, cy + 40); ok("drag on the picture moves the clip", clips()[0].transform.x > .05 && clips()[0].transform.y > .03, JSON.stringify(clips()[0].transform)); const steps = s.project; s.undo(); ok("one undo step for a drag", clips()[0].transform.x === 0, clips()[0].transform.x)
    await wait(100); const c = [...document.querySelectorAll(".handles circle:not(.turn)")][2].getBoundingClientRect(); await drag(c.left + 6, c.top + 6, cx + (c.left + 6 - cx) / 2, cy + (c.top + 6 - cy) / 2); ok("a corner makes it smaller", Math.abs(clips()[0].transform.scale - .5) < .05, clips()[0].transform.scale)
    // Many clips
    let p = v.newProject("Many"); p = { ...p, sources: s.project.sources, tracks: [{ ...p.tracks[0], clips: Array.from({ length: 1500 }, (_, i) => ({ ...v.edit.defaultClip("image", s.project.sources.find(x => x.kind === "image")), start: i, duration: 1 })) }] }
    s.change(p); s.view({ zoom: 60 }); await wait(500); const t = performance.now(); for (let i = 0; i < 30; i++) { s.change(v.edit.updateClips(s.project, [clips()[5].id], { opacity: i / 30 })); await new Promise(r => requestAnimationFrame(r)) }
    ok("1500 clips stay quick", (performance.now() - t) / 30 < 34, ((performance.now() - t) / 30).toFixed(1) + " ms a change, " + document.querySelectorAll(".tl-clip").length + " in the page")
} catch (e) { say("FAIL " + e.stack) }
return out.join("\n")
