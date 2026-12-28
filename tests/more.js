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
    v.editor(v.newProject("More")); await wait(200); await v.bin.pick("media")
    const id = n => s.project.sources.find(x => x.name === n).id, main = () => s.project.tracks[0].clips
    v.bin.place(id("b.mp4"), 0, null); v.bin.place(id("d.png"), 5, null)
    ok("tall project from a tall video", s.project.width === 1080 && s.project.height === 1920, s.project.fps)
    s.change(E.updateClips(s.project, main().map(c => c.id), { fit: "cover" }))
    await at(1); ok("blue", near(px(.5, .5), [23, 91, 195]), px(.5, .5)); await at(7); ok("red photo", near(px(.5, .5), [255, 0, 0]), px(.5, .5))
    for (const [name] of [["dissolve"], ["fade-black"], ["fade-white"], ["slide-left"], ["slide-right"], ["slide-up"], ["wipe-left"], ["wipe-right"], ["zoom"], ["blur"], ["circle"], ["glitch"]]) {
        s.change(E.setTransition(s.project, main()[1].id, { name, duration: 1 }))
        await at(4.55); const a = [px(.02, .5), px(.98, .5)]; await at(5.45); const b = [px(.02, .5), px(.98, .5)]
        await at(5); const m = px(.5, .5)
        ok("transition " + name, a.some(p => near(p, [23, 91, 195], 60)) && b.some(p => near(p, [255, 0, 0], 60)), `${a[0]} | ${m} | ${b[0]}`)
    }
    s.change(E.setTransition(s.project, main()[1].id, null))
    const photo = () => main()[1].id, change = c => s.change(E.updateClips(s.project, [photo()], c))
    change({ colour: { saturation: -1 } }); await at(7); const g = px(.5, .5); ok("no saturation is grey", Math.max(...g) - Math.min(...g) < 6, g)
    change({ colour: undefined, opacity: .5 }); await at(7); ok("half see-through", near(px(.5, .5), [128, 0, 0], 4), px(.5, .5))
    change({ opacity: 1, chroma: { colour: "#ff0000", tolerance: .4, softness: .1 } }); await at(7); ok("green screen takes red away", near(px(.5, .5), [0, 0, 0], 6), px(.5, .5))
    change({ chroma: undefined, crop: { left: .5, top: 0, right: 0, bottom: 0 }, fit: "contain" }); await at(7); ok("crop", near(px(.5, .5), [255, 0, 0]), px(.5, .5))
    change({ crop: undefined, transform: { x: .25, y: 0, scale: .5, rotation: 0 } }); await at(7); ok("moved and smaller", near(px(.75, .5), [255, 0, 0]) && near(px(.4, .5), [0, 0, 0]), `${px(.75, .5)} ${px(.4, .5)}`)
    change({ blurBack: true, transform: { x: 0, y: 0, scale: 1, rotation: 0 } }); await at(7); ok("blurred background fills the borders", px(.5, .05)[0] > 60, px(.5, .05))
    change({ blurBack: undefined }); let p = E.setKey(s.project, photo(), "opacity", 0, 0); p = E.setKey(p, photo(), "opacity", 2, 1, "linear"); s.change(p); await at(6); ok("keys: half way", Math.abs(px(.5, .5)[0] - 128) < 25, px(.5, .5))
    s.change(E.setSpeed(s.project, main()[0].id, 2, true)); ok("speed 2x closes the gap", Math.abs(main()[1].start - 2.5) < .01 && Math.abs(main()[0].duration - 2.5) < .01, main()[1].start)
    const before = s.project; s.undo(); ok("undo", main()[1].start === 5); s.redo(); ok("redo", s.project === before)
    s.select([main()[0].id]); await at(1); const n = main().length
    document.querySelector(".tl-clip")?.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, clientX: 300, clientY: 600 })); await wait(100)
    const still = [...document.querySelectorAll(".menu button")].find(b => /Freeze|dondur/i.test(b.textContent)); ok("right-click menu", !!still); still?.click()
    ok("freeze frame", await until(() => main().length === n + 2, 5000), main().map(c => c.kind + ":" + c.duration.toFixed(2)).join(" ")); await at(main()[1].start + 1); ok("the still is blue", near(px(.5, .5), [23, 91, 195], 20), px(.5, .5))
    // Captions through a stand-in for OpenRouter
    v.bin.place(id("c.mp3"), 0, null); v.bin.show("captions")
    ;[...document.querySelectorAll(".bin button")].find(b => /speech|Konuşmadan/.test(b.textContent)).click()
    ok("captions from speech", await until(() => s.project.tracks.some(t => t.kind === "text" && t.clips.some(c => c.caption)), 9000), JSON.stringify(s.project.tracks.flatMap(t => t.clips).filter(c => c.caption).slice(0, 3).map(c => [c.start, c.duration, c.text.content])))
    const box = () => [...document.querySelectorAll(".cues textarea")]
    ok("captions panel", document.querySelectorAll(".bin select").length === 2)
    const first = box()[0]; first.focus(); first.value = "Düzeltildi"; first.dispatchEvent(new Event("input", { bubbles: true })); ok("a caption can be corrected", s.project.tracks.flatMap(t => t.clips).some(c => c.text?.content === "Düzeltildi")); first.blur()
    // Saving and opening again
    s.change({ ...s.project, name: "Kaydet ığüşö" }); await wait(1500)
    const ask = async (name, data) => JSON.parse(await webkit.messageHandlers.vidiem.postMessage(JSON.stringify({ name, data })))
    const cards = (await ask("projects", null)).value; ok("saved by itself", cards.length === 1 && cards[0].name === "Kaydet ığüşö" && cards[0].picture.startsWith("data:image/jpeg"), JSON.stringify(cards.map(c => c.name)))
    const again = (await ask("projectLoad", { id: s.project.id })).value; const diff = (a, b, at = "") => a && b && typeof a === "object" && typeof b === "object" ? [...new Set([...Object.keys(a), ...Object.keys(b)])].map(k => diff(a[k], b[k], at + "." + k)).find(Boolean) : a === b ? undefined : `${at}: ${JSON.stringify(a)} / ${JSON.stringify(b)}`; ok("the saved project is the same", !diff(E.checkProject(again).tracks, s.project.tracks), diff(E.checkProject(again).tracks, s.project.tracks) ?? ""); 0 && ok("", JSON.stringify(E.checkProject(again).tracks) === JSON.stringify(s.project.tracks))
    ok("files that were not chosen are refused", (await fetch("/media?path=/etc/passwd&from=0&to=9")).status === 403)
    document.querySelector(".top button[aria-label]").click(); await wait(500); ok("start screen", document.querySelectorAll(".card").length === 1)
    document.querySelector(".card button").click(); await wait(1200); ok("opened again", s.duration > 5 && !!document.querySelector(".editor"), s.duration)
    for (const tab of ["audio", "text", "captions", "transitions", "looks", "media"]) v.bin.show(tab)
    for (const c of s.project.tracks.flatMap(t => t.clips)) { s.select([c.id]); await wait(60); for (const b of document.querySelectorAll(".ins-tab")) { b.click(); await wait(30) } }
    document.querySelector('.top button[title*="hortcut"], .top button[title*="ısayol"]')?.click(); await wait(50); document.querySelector("dialog")?.close()
    say("untranslated: " + JSON.stringify([...v.missing]))
    s.select([main()[2].id]); await at(main()[2].start + 1.5)
} catch (e) { say("FAIL " + e.stack) }
return out.join("\n")
