const out = [], wait = ms => new Promise(r => setTimeout(r, ms)), v = vidiem, s = v.store
const log = x => void webkit.messageHandlers.vidiem.postMessage(JSON.stringify({ name: "log", data: String(x) }))
const say = x => { out.push(x); log(x) }
const ok = (name, good, more = "") => say((good ? "ok " : "FAIL ") + name + " " + more)
const until = async (f, ms = 8000) => { const t = performance.now(); while (!f() && performance.now() - t < ms) await wait(30); return f() }
window.addEventListener("error", e => out.push("FAIL page error " + e.message)); window.addEventListener("unhandledrejection", e => out.push("FAIL promise " + (e.reason?.stack || e.reason)))
const px = (x, y) => { const c = document.createElement("canvas"); c.width = v.player.canvas.width; c.height = v.player.canvas.height; const g = c.getContext("2d"); g.drawImage(v.player.canvas, 0, 0); return [...g.getImageData(c.width * x, c.height * y, 1, 1).data].slice(0, 3) }
const near = (a, b, d = 14) => a.every((n, i) => Math.abs(n - b[i]) <= d)
const E = v.edit, at = async t => { s.seek(t); v.player.refresh(); await wait(450) }
const RATE = 48000, rms = (x, a = 0, b = x.length) => { let q = 0; for (let i = a; i < b; i++) q += x[i] * x[i]; return Math.sqrt(q / (b - a)) }
const tone = (x, hz) => { let a = 0, b = 0; for (let i = 0; i < x.length; i++) { a += x[i] * Math.cos(2 * Math.PI * hz * i / RATE); b += x[i] * Math.sin(2 * Math.PI * hz * i / RATE) } return Math.hypot(a, b) * 2 / x.length }
const dB = x => (20 * Math.log10(x)).toFixed(1)
try {
    v.editor(v.newProject("Sound")); await wait(200); await v.bin.pick("media")
    const id = n => s.project.sources.find(x => x.name === n).id, clips = () => s.project.tracks.filter(k => k.kind === "audio").flatMap(k => k.clips), voice = () => clips().find(c => c.source === id("e.wav")), music = () => clips().find(c => c.source === id("f.wav"))
    const set = (c, change) => s.change(E.updateClips(s.project, [c.id], change)), mix = async (a, b) => (await v.mix(s.project, a, b))[0]
    s.seek(0); v.bin.place(id("e.wav"), 0, null)
    let x = await mix(2.2, 2.8); const loud = tone(x, 440); ok("the tone is there", Math.abs(loud - .3) < .01, loud)
    const one = await mix(0, 8), parts = [await mix(0, 2.5), await mix(2.5, 5.1), await mix(5.1, 8)], joined = parts.flatMap(q => [...q]); ok("blocks fit together", one.every((n, i) => Math.abs(n - joined[i]) < 1e-5), joined.length)
    // Faster, same pitch
    s.change(E.setSpeed(s.project, voice().id, 2, true)); x = await mix(1.05, 1.45); ok("twice as fast, same pitch", tone(x, 440) > .27 && tone(x, 880) < .02, `${tone(x, 440).toFixed(3)} ${tone(x, 880).toFixed(3)}`)
    const fast = await mix(0, 4), pieces = [...await mix(0, 1.23), ...await mix(1.23, 2.9), ...await mix(2.9, 4)]; ok("stretched blocks fit together", fast.every((n, i) => Math.abs(n - pieces[i]) < 1e-4), Math.max(...fast.map((n, i) => Math.abs(n - pieces[i]))))
    set(voice(), { pitch: true }); x = await mix(1.05, 1.45); ok("like a tape", tone(x, 880) > .27 && tone(x, 440) < .02, `${tone(x, 440).toFixed(3)} ${tone(x, 880).toFixed(3)}`)
    s.change(E.setSpeed(s.project, voice().id, 1, true)); set(voice(), { pitch: undefined })
    // Less noise
    const noisy = rms(await mix(3.5, 4.5)); set(voice(), { clean: 1 }); const t0 = performance.now(), clean = rms(await mix(3.5, 4.5)), kept = tone(await mix(2.3, 2.8), 440)
    ok("noise is taken away, the tone stays", clean < noisy / 5 && kept > .27, `${dB(noisy)} -> ${dB(clean)} dB, tone ${kept.toFixed(3)}, ${(performance.now() - t0).toFixed(0)} ms`)
    const c1 = await mix(1, 4), c2 = [...await mix(1, 2.21), ...await mix(2.21, 4)]; ok("clean blocks fit together", c1.every((n, i) => Math.abs(n - c2[i]) < 1e-4))
    set(voice(), { clean: undefined })
    // Music under a voice
    s.seek(0); v.bin.place(id("f.wav"), 0, null); const full = tone(await mix(.5, 1.3), 1000); set(music(), { duck: .2 })
    ok("quiet during speech, loud otherwise", Math.abs(tone(await mix(2.3, 2.8), 1000) / full - .2) < .02 && Math.abs(tone(await mix(.5, 1.3), 1000) / full - 1) < .02 && Math.abs(tone(await mix(4, 4.6), 1000) / full - 1) < .02, `${(tone(await mix(2.3, 2.8), 1000) / full).toFixed(3)} ${(tone(await mix(4, 4.6), 1000) / full).toFixed(3)}`)
    const d1 = await mix(1, 4), d2 = [...await mix(1, 1.9), ...await mix(1.9, 4)]; ok("lowered blocks fit together", d1.every((n, i) => Math.abs(n - d2[i]) < 1e-4))
    // Even loudness, through the button
    set(music(), { duck: undefined }); s.select([music().id]); await wait(80); document.querySelector("#ins-tab-sound").click(); await wait(80)
    const b = [...document.querySelectorAll(".ins-action-btn")].find(b => /Even out|dengele/.test(b.textContent)); b.click(); await until(() => music().volume !== 1, 5000)
    ok("even loudness", Math.abs(tone(await mix(.5, 1.3), 1000) - .158) < .012, `volume ${music().volume}, tone ${tone(await mix(.5, 1.3), 1000).toFixed(3)}`)
    ok("saved and opened again", JSON.stringify(E.checkProject(JSON.parse(JSON.stringify(s.project))).tracks) === JSON.stringify(s.project.tracks))
    s.select([voice().id]); await wait(50); document.querySelector("#ins-tab-speed")?.click(); await wait(50)
    set(voice(), { clean: .8, duck: undefined }); const t1 = performance.now(); await mix(0, 8); say(`note 8 s of two clips with noise removal mixed in ${(performance.now() - t1).toFixed(0)} ms`)
    document.querySelector("#ins-tab-sound").click(); await wait(80); say("untranslated: " + JSON.stringify([...v.missing]))
} catch (e) { say("FAIL " + e.stack) }
return out.join("\n")
