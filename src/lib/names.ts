/** File names for renaming: the stem is edited, the extension stays. The rules mirror `files.rs` (Windows' rules, everywhere). */

const RESERVED = /[<>:"/\\|?*]/;
const CONTROL = /[\u0000-\u001f\u007f]/;
const DEVICES = /^(CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9])$/i;

/** `clip.final.mp4` is `clip.final` and `.mp4`. A name without a dot, or only a leading one, has no extension. */
export function splitName(name: string): { stem: string; ext: string } {
  const dot = name.lastIndexOf(".");
  return dot > 0 ? { stem: name.slice(0, dot), ext: name.slice(dot) } : { stem: name, ext: "" };
}

/** Why `name` cannot be a file name, or null when it can. */
export function nameProblem(name: string): string | null {
  if (name.trim() === "") return "The name is empty";
  const bad = RESERVED.exec(name)?.[0];
  if (bad) return `A name cannot contain ${bad}`;
  if (CONTROL.test(name)) return "The name has a control character";
  if (/[. ]$/.test(name)) return "A name cannot end with a dot or a space";
  if (name.startsWith(" ")) return "A name cannot start with a space";
  const base = name.split(".")[0].trimEnd();
  if (DEVICES.test(base)) return `${base.toUpperCase()} is reserved by Windows`;
  return [...name].length > 255 ? "The name is too long" : null;
}

/** The full name for an edited stem, or the reason it is not allowed. */
export function renamed(from: string, stem: string): { name: string } | { problem: string } {
  if (stem.trim() === "") return { problem: "The name is empty" };
  const name = stem + splitName(from).ext;
  const problem = nameProblem(name);
  return problem ? { problem } : { name };
}

/** The last part of a path, either separator. */
export const fileName = (path: string): string => path.split(/[\\/]/).filter(Boolean).pop() ?? path;

/** The path of `name` beside `path`. */
export function sibling(path: string, name: string): string {
  const cut = Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\"));
  return path.slice(0, cut + 1) + name;
}

/** The folder part of a path, without a trailing separator; "" for a bare name. */
export function parentOf(path: string): string {
  const cut = Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\"));
  return cut <= 0 ? path.slice(0, Math.max(cut, 0)) : path.slice(0, cut);
}

/** Where `path` lands when moved into `dir`, with the separator `dir` uses. */
export function inFolder(path: string, dir: string): string {
  const sep = dir.includes("\\") && !dir.includes("/") ? "\\" : "/";
  return dir.replace(/[\\/]+$/, "") + sep + fileName(path);
}
