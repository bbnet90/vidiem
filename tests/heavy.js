const out = [], wait = ms => new Promise(r => setTimeout(r, ms)), v = vidiem, s = v.store
const log = x => void webkit.messageHandlers.vidiem.postMessage(JSON.stringify({ name: "log", data: String(x) }))
const say = x => { out.push(x); log(x) }
const ok = (name, good, more = "") => say((good ? "ok " : "FAIL ") + name + " " + more)
const until = async (f, ms = 8000) => { const t = performance.now(); while (!f() && performance.now() - t < ms) await wait(30); return f() }
window.addEventListener("error", e => out.push("FAIL page error " + e.message)); window.addEventListener("unhandledrejection", e => out.push("FAIL promise " + (e.reason?.stack || e.reason)))
const px = (x, y) => { const c = document.createElement("canvas"); c.width = v.player.canvas.width; c.height = v.player.canvas.height; const g = c.getContext("2d"); g.drawImage(v.player.canvas, 0, 0); return [...g.getImageData(c.width * x, c.height * y, 1, 1).data].slice(0, 3) }
const near = (a, b, d = 14) => a.every((n, i) => Math.abs(n - b[i]) <= d)
const E = v.edit, at = async t => { s.seek(t); v.player.refresh(); await wait(450) }
try {
    v.editor(v.newProject("Heavy")); await wait(200); await v.bin.pick("media"); const src = s.project.sources[0]
    v.bin.place(src.id, 0, null); await wait(500)
    ok("a light copy is made and used", await until(() => v.media.light(src) !== src, 20000)); await wait(300)
    for (const x of [3, 7, 1.5]) { const t = performance.now(); s.seek(x); v.player.refresh(); const q = JSON.stringify(px(.5, .5)); await wait(30); say(`note seek ${x}`) }
    s.seek(0); await wait(400); ok("the picture is the light one", v.media.light(src).path.includes("vidiem")); const d0 = v.player.drawn, l0 = v.player.late, t0 = performance.now(); await v.player.play(); await wait(6000); v.player.pause()
    say(`note ${src.width}x${src.height} ${src.fps} fps: in ${((performance.now() - t0) / 1000).toFixed(1)} s the clock moved ${s.time.toFixed(2)} s, drawn ${v.player.drawn - d0}, late ${v.player.late - l0}`)
    // The same moment from the copy and from the original
    const { FrameReader } = v.media, look = async src => { const r = new FrameReader(src); await r.still(4.51); const c = document.createElement("canvas"); c.width = 64; c.height = 36; c.getContext("2d").drawImage(r.image, 0, 0, 64, 36); const d = c.getContext("2d").getImageData(0, 0, 64, 36).data, at = r.shown; r.dispose(); return [d, at] }
    const [[a, ta], [b, tb]] = [await look(src), await look(v.media.light(src))]; let sum = 0; for (let i = 0; i < a.length; i++) sum += Math.abs(a[i] - b[i]); ok("copy and original show the same moment", Math.abs(ta - tb) < .002 && sum / a.length < 6, `${ta} ${tb} ${(sum / a.length).toFixed(2)}`)
} catch (e) { say("FAIL " + e.stack) }
return out.join("\n")
