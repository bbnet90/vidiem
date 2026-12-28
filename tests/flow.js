const out = [], wait = ms => new Promise(r => setTimeout(r, ms)), v = vidiem, s = v.store
const log = x => void webkit.messageHandlers.vidiem.postMessage(JSON.stringify({ name: "log", data: String(x) }))
const say = x => { out.push(x); log(x) }
const ok = (name, good, more = "") => say((good ? "ok " : "FAIL ") + name + " " + more)
const until = async (f, ms = 8000) => { const t = performance.now(); while (!f() && performance.now() - t < ms) await wait(30); return f() }
window.addEventListener("error", e => out.push("FAIL page error " + e.message)); window.addEventListener("unhandledrejection", e => out.push("FAIL promise " + (e.reason?.stack || e.reason)))
try {
    v.editor(v.newProject("Test")); await wait(200)
    await v.bin.pick("media")
    ok("import", s.project.sources.length === 4, s.project.sources.map(x => [x.name, x.kind, x.width, x.height, x.fps, x.duration.toFixed(2)].join(":")).join(" "))
    const id = n => s.project.sources.find(x => x.name === n).id
    v.bin.place(id("a.mp4"), 0, null); v.bin.place(id("b.mp4"), 8, null)
    ok("two clips on the main track", s.project.tracks[0].clips.length === 2 && s.project.width === 1920, s.project.width + "x" + s.project.height + "@" + s.project.fps)
    s.seek(3); v.act.split(); s.seek(5); v.act.split(); s.select([s.project.tracks[0].clips[1].id]); v.act.remove()
    ok("cut out the middle", s.project.tracks[0].clips.length === 3 && Math.abs(s.duration - 11) < .01, String(s.duration))
    s.seek(1); v.bin.addText(); v.bin.place(id("c.mp3"), 0, null)
    ok("text and music", s.project.tracks.map(t => t.kind).join() === "main,text,audio", s.project.tracks.map(t => t.kind).join())
    const px = (x, y) => { const c = document.createElement("canvas"); c.width = v.player.canvas.width; c.height = v.player.canvas.height; const g = c.getContext("2d"); g.drawImage(v.player.canvas, 0, 0); return [...g.getImageData(c.width * x, c.height * y, 1, 1).data].slice(0, 3) }
    s.seek(8); await wait(700)
    const blue = px(.5, .5); ok("the blue video is drawn in the middle", blue[2] > 150 && blue[0] < 70, String(blue)); ok("black beside it", Math.max(...px(.05, .5)) < 8, String(px(.05, .5)))
    s.seek(0); await wait(300); await v.player.play(); await wait(2500)
    ok("plays in step with the clock", s.time > 1.8 && s.time < 2.7, `${s.time.toFixed(2)} s, ${v.player.drawn} frames, ${v.player.late} late`)
    v.player.pause()
    const t = performance.now(); await v.doExport({ height: 1080, fps: 30, quality: "normal" })
    const words = document.querySelector("dialog[open]")?.textContent ?? "", problem = document.querySelector("#toast.on.problem")?.textContent ?? ""
    ok("export", /out-Test\.mp4/.test(words), `${((performance.now() - t) / 1000).toFixed(1)} s for 11 s ${problem}`)
    document.querySelector("dialog[open]")?.close(); s.select([s.project.tracks[0].clips[0].id]); s.seek(1.5); await wait(1200)
} catch (e) { out.push("FAIL " + e.stack) }
return out.join("\n")
