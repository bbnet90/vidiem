const out = [], wait = ms => new Promise(r => setTimeout(r, ms)), v = vidiem, s = v.store
const log = x => void webkit.messageHandlers.vidiem.postMessage(JSON.stringify({ name: "log", data: String(x) }))
const say = x => { out.push(x); log(x) }
const ok = (name, good, more = "") => say((good ? "ok " : "FAIL ") + name + " " + more)
const until = async (f, ms = 8000) => { const t = performance.now(); while (!f() && performance.now() - t < ms) await wait(30); return f() }
window.addEventListener("error", e => out.push("FAIL page error " + e.message)); window.addEventListener("unhandledrejection", e => out.push("FAIL promise " + (e.reason?.stack || e.reason)))
const px = (x, y) => { const c = document.createElement("canvas"); c.width = v.player.canvas.width; c.height = v.player.canvas.height; const g = c.getContext("2d"); g.drawImage(v.player.canvas, 0, 0); return [...g.getImageData(c.width * x, c.height * y, 1, 1).data].slice(0, 3) }
const near = (a, b, d = 14) => a.every((n, i) => Math.abs(n - b[i]) <= d)
const E = v.edit, at = async t => { s.seek(t); v.player.refresh(); await wait(450) }
const drag = async (node, dx, dy) => {
    const r = node.getBoundingClientRect(), x = r.left + r.width / 2, y = r.top + r.height / 2, svg = document.querySelector("svg.handles")
    const fire = (on, type, a, b) => on.dispatchEvent(new PointerEvent(type, { bubbles: true, clientX: a, clientY: b, pointerId: 1, button: 0, buttons: 1 }))
    const real = svg.setPointerCapture; svg.setPointerCapture = () => {}
    fire(node, "pointerdown", x, y); fire(svg, "pointermove", x + dx, y + dy); fire(svg, "lostpointercapture", x + dx, y + dy); svg.setPointerCapture = real; await wait(80)
}
try {
    v.editor(v.newProject("Areas")); await wait(200); await v.bin.pick("media")
    const id = n => s.project.sources.find(x => x.name === n).id, clip = () => s.project.tracks[0].clips[0]
    v.bin.place(id("d.png"), 0, null); s.change(E.updateClips(s.project, [clip().id], { fit: "cover" })); s.select([clip().id]); await at(1)
    const red = px(.5, .5); ok("a red photo", near(red, [255, 0, 0]), red)
    const area = { id: "a1", shape: "ellipse", x: .25, y: .25, width: .3, height: .3, feather: .1, colour: { saturation: -1 } }
    const grey = p => Math.max(...p) - Math.min(...p) < 8, set = async (a, more = {}) => { s.change(E.updateClips(s.project, [clip().id], { areas: a, ...more })); await at(1); await wait(100) }
    await set([area]); ok("only the area at the top left is grey", grey(px(.25, .25)) && near(px(.75, .25), red) && near(px(.25, .75), red) && near(px(.75, .75), red), [px(.25, .25), px(.25, .75)].join(" | "))
    await set([{ ...area, outside: true }]); ok("outside the shape", near(px(.25, .25), red) && grey(px(.75, .75)), px(.75, .75))
    await set([{ ...area, shape: "rectangle", x: .5, y: .5, width: .5, height: 1, feather: 0 }]); ok("rectangle, up to its corners", grey(px(.27, .03)) && grey(px(.73, .97)) && near(px(.23, .5), red) && near(px(.77, .5), red), px(.27, .03))
    await set([area, { ...area, id: "a2", x: .75 }]); ok("two areas", grey(px(.25, .25)) && grey(px(.75, .25)) && near(px(.5, .75), red))
    await set([{ ...area, colour: { blur: 1, sharpen: 1 } }]); ok("blur and sharpen in an area", near(px(.25, .25), red), px(.25, .25))
    await set([{ ...area, colour: {}, cut: true }]); ok("a mask shows only the shape", near(px(.25, .25), red) && near(px(.75, .75), [0, 0, 0]), px(.75, .75))
    await set([{ ...area, colour: {}, cut: true, outside: true }]); ok("a mask with a hole", near(px(.25, .25), [0, 0, 0]) && near(px(.75, .75), red))
    await set([area], { transform: { x: 0, y: 0, scale: 1, rotation: 180 } }); ok("the area turns with the clip", grey(px(.75, .75)) && near(px(.25, .25), red), px(.75, .75))
    await set([area], { transform: { x: 0, y: 0, scale: 1, rotation: 0 }, opacity: .5 }); ok("half see-through", px(.25, .25)[0] < 80 && Math.abs(px(.75, .75)[0] - 128) < 5, `${px(.25, .25)} ${px(.75, .75)}`)
    await set(undefined, { opacity: 1 })
    document.querySelector("#ins-tab-areas").click(); await wait(80)
    const press = async w => { [...document.querySelectorAll(".inspector button")].find(b => w.test(b.textContent)).click(); await wait(120) }
    await press(/^(Add ellipse|Elips ekle)$/); ok("the button adds an area", clip().areas?.length === 1 && !!document.querySelector('[data-do="area-move"]'))
    const b4 = clip().areas[0], w = parseFloat(v.player.canvas.style.width)
    await drag(document.querySelector('[data-do="area-move"]'), w * .1, 0); ok("dragging moves it", Math.abs(clip().areas[0].x - b4.x) > .02 && Math.abs(clip().areas[0].y - b4.y) < .01, clip().areas[0].x)
    await drag(document.querySelector('[data-do="area-width"]'), w * .1, 0); ok("a handle makes it wider", clip().areas[0].width > b4.width + .03 && clip().areas[0].height === b4.height, clip().areas[0].width)
    ok("the clip stayed where it was", clip().transform.x === 0 && clip().transform.scale === 1)
    const back = E.checkProject(JSON.parse(JSON.stringify(s.project))); ok("saved and opened again", JSON.stringify(back.tracks[0].clips[0].areas) === JSON.stringify(clip().areas))
    await press(/Delete this area|Bu bölgeyi sil/); ok("deleting it", !clip().areas && !document.querySelector('[data-do^="area"]')); s.undo(); ok("undo brings it back", clip().areas?.length === 1); s.pickArea(clip().areas[0].id); await wait(300)
} catch (e) { say("FAIL " + e.stack) }
return out.join("\n")
