import { resolve } from "node:path";
import { readDocs } from "./docs.ts";

// Astro runs in the site workspace. No app build artifacts are needed.
export const groups = readDocs(resolve(".."));
export const articles = groups.flatMap(({ label, pages }) => pages.map((page) => ({ ...page, label })));

export const install = { title: "Install", label: "General", href: "/docs/install/", sections: [] };
export const releaseNotes = { title: "Release notes", label: "General", href: "/docs/release-notes/", sections: [] };
export const products = [
  { slug: undefined, name: "Prism3D" },
  { slug: "filament", name: "Filament by Prism3D" },
  { slug: "projects", name: "Projects by Prism3D" },
];

// Keep the converter's order intact. Install follows the introductory General
// page, and counts as one destination whichever product tab is showing.
const [first, ...rest] = groups.find(({ app }) => app === "help")?.pages ?? [];
export const navigation = [
  { label: install.label, pages: first ? [first, install, ...rest, releaseNotes] : [install, releaseNotes] },
  ...groups.filter(({ app }) => app !== "help"),
];
export const docsHome = first ?? install;
