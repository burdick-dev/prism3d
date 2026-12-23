import { extension, SelectionProblem } from "./file-problems";
import { unsafeZip, zipDirectory } from "./zip-directory";

export type SelectedDesign = { name: string; size: number; member?: string; file: File };

// library/upload.rs design_name: source, exchange, mesh and print only.
const designs = ".fcstd .f3d .scad .sldprt .sldasm .ipt .cad .step .stp .iges .igs .stl .obj .ply .3mf".split(" ");
export const designAccept = [...designs, ".zip"].join(",");

function validName(name: string) {
  return (
    name.length > 0 &&
    new TextEncoder().encode(name).length <= 255 &&
    !/^[.\p{White_Space}]|[.\p{White_Space}]$|[/\\:\p{Cc}]/u.test(name)
  );
}

function checkFile(name: string, size: number, bundle = false) {
  if (!size) throw new SelectionProblem(`“${name}” is empty. Wait for the download to finish and try again.`, "empty");
  const suffix = extension(name);
  if ([".part", ".partial", ".crdownload", ".download"].includes(suffix)) {
    throw new SelectionProblem("Wait for the download to finish, then choose the completed file.", "unfinished");
  }
  if (!bundle && !designs.includes(suffix)) {
    throw new SelectionProblem(`“${name}” is not a CAD, exchange, mesh or 3MF design file.`, "not_design");
  }
}

// Match the service's comparison without rewriting an original member path.
function comparisonKey(segment: string) {
  if (!validName(segment)) throw unsafeZip();
  const key = segment.normalize("NFKC").toLowerCase().toUpperCase().normalize("NFKC");
  const ambiguous = /[<>"|?*∕⁄∖\u200b-\u200f\u2028-\u202e\u2066-\u2069\ufeff\ufffd]/u;
  const device = /^(CON|PRN|AUX|NUL|COM[0-9]|LPT[0-9])$/;
  if (!validName(key) || ambiguous.test(key) || device.test((key.split(".")[0] ?? key).trimEnd())) {
    throw unsafeZip();
  }
  return key;
}

function register(paths: Map<string, string>, key: string, exact: string) {
  if (paths.has(key) && paths.get(key) !== exact) throw unsafeZip();
  paths.set(key, exact);
}

function components(path: string) {
  const directory = path.endsWith("/");
  const parts = (directory ? path.slice(0, -1) : path).split("/");
  if (parts.length > 8) throw unsafeZip();
  return { folders: parts, leaf: directory ? undefined : parts.pop() };
}

function registerPath(paths: Map<string, string>, path: string) {
  const { folders, leaf } = components(path);
  let exact = "";
  let key = "";
  for (const segment of folders) {
    key += comparisonKey(segment);
    exact += `${segment}/`;
    register(paths, key, exact);
    key += "/";
  }
  if (leaf === undefined) return;
  key += comparisonKey(leaf);
  if (key.endsWith(".ZIP")) throw new SelectionProblem("Nested ZIP bundles are not supported.", "nested_archive");
  register(paths, key, path);
  return leaf;
}

async function bundleDesigns(file: File, signal?: AbortSignal) {
  const paths = new Map<string, string>();
  const seen = new Set<string>();
  const entries = [];
  for (const { path, size } of await zipDirectory(file, signal)) {
    if (seen.has(path)) throw unsafeZip();
    seen.add(path);
    const name = registerPath(paths, path);
    if (!name) continue;
    checkFile(name, size);
    entries.push({ name, size, member: path, file });
  }
  if (!entries.length) throw new SelectionProblem("Choose a ZIP containing at least one design file.", "empty_archive");
  return entries;
}

const countProblem = "Choose between 1 and 32 design files, including files inside the ZIP.";

export async function inspectSelection(files: readonly File[], signal?: AbortSignal): Promise<SelectedDesign[]> {
  if (!files.length || files.length > 32) throw new SelectionProblem(countProblem, "design_count");
  const bundles = files.filter((file) => extension(file.name) === ".zip");
  if (bundles.length > 1)
    throw new SelectionProblem("Choose at most one ZIP together with your loose design files.", "archive_count");
  const selected: SelectedDesign[] = [];
  for (const file of files) {
    signal?.throwIfAborted();
    const { name, size } = file;
    if (!validName(name))
      throw new SelectionProblem(
        "Choose a valid file name without paths, leading or trailing dots or spaces.",
        "invalid_name",
      );
    const bundle = file === bundles[0];
    checkFile(name, size, bundle);
    if (bundle) selected.push(...(await bundleDesigns(file, signal)));
    else selected.push({ name, size, file });
    if (selected.length > 32) throw new SelectionProblem(countProblem, "design_count");
  }
  return selected;
}
