import { build } from "esbuild"
import { existsSync } from "node:fs"
import { cp, mkdir, readdir, readFile, rm, writeFile } from "node:fs/promises"

const read = p => readFile(p, "utf8")
await rm("dist", { recursive: true, force: true }); await mkdir("dist")
const common = { bundle: true, target: "es2022", legalComments: "none", logLevel: "warning" }
await build({ ...common, entryPoints: ["src/main.ts"], outfile: "dist/app.js", format: "iife", minify: !process.env.DEV })
// The parts that are tested by themselves
await build({ ...common, entryPoints: ["src/edit.ts", "src/captions.ts", "src/stretch.ts", "src/loudness.ts", "src/denoise.ts"].filter(f => existsSync(f)), outdir: "dist", format: "esm" })
// Only the icons that are used
const code = (await Promise.all((await readdir("src", { recursive: true })).filter(f => f.endsWith(".ts")).map(f => read("src/" + f)))).join("\n")
let icons = ""
for (const f of await readdir("node_modules/lucide-static/icons")) {
    const name = f.slice(0, -4)
    if (!f.endsWith(".svg") || !code.includes(`"${name}"`)) continue
    icons += `<symbol id="i-${name}" viewBox="0 0 24 24">${(await read("node_modules/lucide-static/icons/" + f)).replace(/^[\s\S]*?<svg[\s\S]*?>|<\/svg>\s*$/g, "").replace(/\s*\n\s*/g, "")}</symbol>`
}
const { version } = JSON.parse(await read("package.json"))
await writeFile("dist/index.html", (await read("src/index.html")).replace("/*VERSION*/", version).replace("/*ICONS*/", () => `<svg width="0" height="0" style="position:absolute" aria-hidden="true">${icons}</svg>`))
await writeFile("dist/app.css", (await Promise.all(["src/style.css", "src/ui/timeline.css", "src/ui/inspector.css"].map(read))).join("\n"))
await cp("node_modules/@fontsource-variable/inter/files/inter-latin-wght-normal.woff2", "dist/inter-latin.woff2")
await cp("node_modules/@fontsource-variable/inter/files/inter-latin-ext-wght-normal.woff2", "dist/inter-latin-ext.woff2")
console.log("dist/ ready", version)
