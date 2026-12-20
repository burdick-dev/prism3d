import type { Project } from "./library-api";
import { storedWebUrl } from "./web-url";

const siteNames = new Map([
  ["makerworld.com", "MakerWorld"],
  ["printables.com", "Printables"],
  ["thingiverse.com", "Thingiverse"],
  ["myminifactory.com", "MyMiniFactory"],
  ["space.snapmaker.com", "Snapmaker Space"],
]);

// Older Library responses always described a 3MF and omitted the kind.
export function isPrintProject({ kind = "print" }: Project) {
  return kind === "print";
}

export function presentProject(project: Project): Project {
  if (!isPrintProject(project)) return { ...project, details: null, details_pending: false, discovery: null };
  return project.source_url === null ? { ...project, discovery: null } : project;
}

const labels = { source: "Source", mesh: "Mesh", exchange: "Exchange", print: "3MF" };

export function projectKind({ kind = "print" }: Project) {
  return labels[kind];
}

export function projectSource(source: string | null) {
  if (source === null) return { name: "Local file", href: undefined };
  const url = storedWebUrl(source);
  const host = url?.hostname.replace(/^www\./, "");
  return { href: url?.href, name: host ? (siteNames.get(host) ?? host) : source };
}

export function projectDescription({ details, discovery }: Project) {
  if (details?.description?.trim()) return details.description;
  return discovery?.snippet?.trim() ? discovery.snippet : undefined;
}

export function projectPlates(count: number | null | undefined) {
  return count == null ? undefined : `${count} ${count === 1 ? "plate" : "plates"}`;
}

export function fileCount(count = 1) {
  return `${count} ${count === 1 ? "file" : "files"}`;
}

const decimal = new Intl.NumberFormat("en", { maximumFractionDigits: 1 });

export function projectSize(bytes: number | null | undefined) {
  if (bytes == null) return undefined;
  if (bytes >= 1e9) return `${decimal.format(bytes / 1e9)} GB`;
  if (bytes >= 1e6) return `${decimal.format(bytes / 1e6)} MB`;
  if (bytes >= 1e3) return `${decimal.format(bytes / 1e3)} kB`;
  return `${bytes} B`;
}
