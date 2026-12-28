// Small helpers for building the interface
import { t } from "../i18n"
type Child = Node | string | null | undefined | false
type Props = { class?: string; title?: string; label?: string; on?: Record<string, (e: never) => void>; style?: Partial<CSSStyleDeclaration>; data?: Record<string, string>; [attribute: string]: unknown }

export function el<K extends keyof HTMLElementTagNameMap>(tag: K, props: Props = {}, ...children: Child[]): HTMLElementTagNameMap[K] {
    const e = document.createElement(tag)
    for (const [k, v] of Object.entries(props)) {
        if (v === undefined || v === false || v === null) continue
        if (k === "class") e.className = String(v)
        else if (k === "label") e.setAttribute("aria-label", String(v))
        else if (k === "on") for (const [name, f] of Object.entries(props.on!)) e.addEventListener(name, f as unknown as EventListener)
        else if (k === "style") Object.assign(e.style, v)
        else if (k === "data") Object.assign(e.dataset, v)
        else e.setAttribute(k, v === true ? "" : String(v))
    }
    e.append(...children.filter((c): c is Node | string => c !== null && c !== undefined && c !== false))
    return e
}
export function icon(name: string): SVGSVGElement {
    const s = document.createElementNS("http://www.w3.org/2000/svg", "svg"), u = document.createElementNS("http://www.w3.org/2000/svg", "use")
    s.setAttribute("class", "icon"); s.setAttribute("aria-hidden", "true"); u.setAttribute("href", "#i-" + name); s.append(u)
    return s
}
/** A button with an icon, a text or both. The hint is translated and also names it for screen readers. */
export function button(o: { icon?: string; text?: string; hint?: string; key?: string; class?: string; pressed?: boolean; disabled?: boolean; run: (e: MouseEvent) => void }): HTMLButtonElement {
    const hint = o.hint ? t(o.hint) : ""
    const b = el("button", { type: "button", class: o.class ?? "", title: hint ? hint + (o.key ? ` (${o.key})` : "") : undefined, label: hint || undefined, "aria-pressed": o.pressed === undefined ? undefined : String(o.pressed), on: { click: o.run } }, o.icon ? icon(o.icon) : null, o.text ? el("span", {}, t(o.text)) : null)
    b.disabled = !!o.disabled
    return b
}
export const clock = (s: number, fps = 0): string => {
    const f = fps ? Math.floor((s % 1) * fps + 1e-6) : 0, n = Math.floor(s + 1e-6), two = (x: number): string => String(x).padStart(2, "0")
    return `${n >= 3600 ? Math.floor(n / 3600) + ":" : ""}${two(Math.floor(n / 60) % 60)}:${two(n % 60)}${fps ? ":" + two(f) : ""}`
}
let toastTimer = 0
export function toast(message: string, problem = false): void {
    let box = document.querySelector<HTMLElement>("#toast")
    if (!box) document.body.append(box = el("div", { id: "toast", role: "status" }))
    box.textContent = message; box.classList.toggle("problem", problem); box.classList.add("on")
    clearTimeout(toastTimer); toastTimer = window.setTimeout(() => box!.classList.remove("on"), problem ? 7000 : 3500)
}
