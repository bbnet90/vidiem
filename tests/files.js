const out = [], wait = ms => new Promise(r => setTimeout(r, ms)), v = vidiem, s = v.store
const log = x => void webkit.messageHandlers.vidiem.postMessage(JSON.stringify({ name: "log", data: String(x) }))
const say = x => { out.push(x); log(x) }
const ok = (name, good, more = "") => say((good ? "ok " : "FAIL ") + name + " " + more)
const until = async (f, ms = 8000) => { const t = performance.now(); while (!f() && performance.now() - t < ms) await wait(30); return f() }
window.addEventListener("error", e => out.push("FAIL page error " + e.message)); window.addEventListener("unhandledrejection", e => out.push("FAIL promise " + (e.reason?.stack || e.reason)))
const px = (x, y) => { const c = document.createElement("canvas"); c.width = v.player.canvas.width; c.height = v.player.canvas.height; const g = c.getContext("2d"); g.drawImage(v.player.canvas, 0, 0); return [...g.getImageData(c.width * x, c.height * y, 1, 1).data].slice(0, 3) }
const near = (a, b, d = 14) => a.every((n, i) => Math.abs(n - b[i]) <= d)
const E = v.edit, at = async t => { s.seek(t); v.player.refresh(); await wait(450) }
const press = b => { if (!b) throw new Error("no button"); b.click() }
try {
    v.editor(v.newProject("Files")); await wait(200); await v.bin.pick("media")
    const id = n => s.project.sources.find(x => x.name === n).id
    v.bin.place(id("b.mp4"), 0, null); v.bin.place(id("d.png"), 5, null)
    // Recording
    s.select([]); s.seek(1); const mic = document.querySelector(".tools .mic"); press(mic)
    ok("recording starts and the video plays", await until(() => mic.classList.contains("recording") && s.playing, 3000)); await wait(1600); press(mic)
    const voice = () => s.project.tracks.filter(k => k.kind === "audio").flatMap(k => k.clips)
    ok("the recording is on the timeline", await until(() => voice().length === 1, 5000) && voice()[0].start === 1 && voice()[0].duration > .8 && voice()[0].duration < 3, JSON.stringify(voice().map(c => [c.start, c.duration, c.name])))
    // Export of a part, of the sound, of one picture
    await v.doExport({ height: 480, fps: 30, quality: "small", from: 4, to: 6 }); ok("a part", /hazır|ready/.test([...document.querySelectorAll("dialog")].map(d => d.textContent).join())); document.querySelectorAll("dialog").forEach(d => d.close())
    s.change({ ...s.project, name: "Ses" }); await v.doExport({ height: 480, fps: 30, quality: "small", only: "sound" }); ok("only the sound", /hazır|ready/.test([...document.querySelectorAll("dialog")].map(d => d.textContent).join())); document.querySelectorAll("dialog").forEach(d => d.close())
    s.change({ ...s.project, name: "Kare" }); s.seek(1); press([...document.querySelectorAll(".transport .right button")][0]); ok("one picture", await until(() => /Kaydedildi|Saved/.test(document.body.textContent), 5000))
    // Finding moved files again
    s.change({ ...s.project, sources: s.project.sources.map(x => x.name === "b.mp4" || x.name === "d.png" ? { ...x, path: "/tmp/nowhere/" + x.name } : x) }); await wait(400)
    ok("missing files are marked", document.querySelectorAll(".tile.lost").length === 2)
    const clips = JSON.stringify(s.project.tracks); press(document.querySelector(".tile.lost")); await until(() => document.querySelectorAll(".tile.lost").length === 0 && s.project.sources.filter(x => x.path.includes("/moved/")).length === 2, 5000); await wait(500)
    ok("both were found, the clips are the same", s.project.sources.filter(x => x.path.includes("/moved/")).length === 2 && !document.querySelector(".tile.lost") && JSON.stringify(s.project.tracks) === clips, JSON.stringify(s.project.sources.map(x => x.path.slice(-14))))
    await at(1); ok("the picture is back", near(px(.5, .5), [23, 91, 195]), px(.5, .5))
    say("untranslated: " + JSON.stringify([...v.missing]))
} catch (e) { say("FAIL " + e.stack) }
return out.join("\n")
