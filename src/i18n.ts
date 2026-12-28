// English is the key, Turkish is looked up. {0}, {1} are filled in.
import { TURKISH } from "./turkish"
let language: "en" | "tr" = (globalThis.navigator?.language ?? "en").startsWith("tr") ? "tr" : "en"
export const setLanguage = (l: "en" | "tr"): void => { language = l; if (globalThis.document) document.documentElement.lang = l }
export const getLanguage = (): "en" | "tr" => language
/** English texts that were shown without a Turkish word; read by the tests. */
export const missing = new Set<string>()
export const t = (text: string, ...values: (string | number)[]): string => (language === "tr" && !(text in TURKISH) && missing.add(text), (language === "tr" && TURKISH[text]) || text).replace(/\{(\d)\}/g, (_, n: string) => String(values[Number(n)] ?? ""))
