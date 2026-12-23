import { extension } from "./import-file";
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

/** A selection that cannot be reviewed; `code` names why beside the words a person reads. */
export class SelectionProblem extends Error {
  readonly code: string;

  constructor(message: string, code: string) {
    super(message);
    this.code = code;
  }
}

function checkFile(name: string, size: number, bundle = false) {
  if (!size) {
    throw new SelectionProblem(`“${name}” is empty. Wait for the download to finish and try again.`, "empty");
  }
  const suffix = extension(name);
  if ([".part", ".partial", ".crdownload", ".download"].includes(suffix)) {
    throw new SelectionProblem("Wait for the download to finish, then choose the completed file.", "unfinished");
  }
  if (!bundle && !designs.includes(suffix))
    throw new SelectionProblem(`“${name}” is not a CAD, exchange, mesh or 3MF design file.`, "not_design");
}

// Match library/bundle.rs for comparison only. Never rewrite a member path.
function comparisonKey(segment: string) {
  if (!validName(segment)) throw new Error(unsafeZip);
  const key = segment.normalize("NFKC").toLowerCase().toUpperCase().normalize("NFKC");
  const ambiguous = /[<>"|?*∕⁄∖\u200b-\u200f\u2028-\u202e\u2066-\u2069\ufeff\ufffd]/u;
  const device = /^(CON|PRN|AUX|NUL|COM[0-9]|LPT[0-9])$/;
  if (!validName(key) || ambiguous.test(key) || device.test((key.split(".")[0] ?? key).trimEnd()))
    throw new Error(unsafeZip);
  return key;
}

// Implicit parent directories must agree in both spelling and type.
function register(paths: Map<string, string>, key: string, exact: string) {
  if (paths.has(key) && paths.get(key) !== exact) throw new Error(unsafeZip);
  paths.set(key, exact);
}

function components(path: string) {
  const directory = path.endsWith("/");
  const parts = (directory ? path.slice(0, -1) : path).split("/");
  if (parts.length > 8) throw new Error(unsafeZip);
  const leaf = directory ? undefined : parts.pop();
  return { folders: parts, leaf };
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
  if (key.endsWith(".ZIP")) throw new Error("Nested ZIP bundles are not supported.");
  register(paths, key, path);
  return leaf;
}

async function bundleDesigns(file: File) {
  const paths = new Map<string, string>();
  const seen = new Set<string>();
  const entries = [];
  for (const { path, size } of await zipDirectory(file)) {
    if (seen.has(path)) throw new Error(unsafeZip);
    seen.add(path);
    const name = registerPath(paths, path);
    if (!name) continue;
    checkFile(name, size);
    entries.push({ name, size, member: path, file });
  }
  if (!entries.length) throw new Error("Choose a ZIP containing at least one design file.");
  return entries;
}

const countProblem = "Choose between 1 and 32 design files, including files inside the ZIP.";

export async function inspectSelection(files: readonly File[]): Promise<SelectedDesign[]> {
  if (!files.length || files.length > 32) throw new Error(countProblem);
  const bundles = files.filter((file) => extension(file.name) === ".zip");
  if (bundles.length > 1) throw new Error("Choose at most one ZIP together with your loose design files.");
  const selected: SelectedDesign[] = [];
  for (const file of files) {
    const { name, size } = file;
    if (!validName(name))
      throw new Error("Choose a valid file name without paths, leading or trailing dots or spaces.");
    const bundle = file === bundles[0];
    checkFile(name, size, bundle);
    if (bundle) selected.push(...(await bundleDesigns(file)));
    else selected.push({ name, size, file });
    if (selected.length > 32) throw new Error(countProblem);
  }
  return selected;
}
