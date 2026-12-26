import { resolve } from "node:path";
import { readDocs } from "./docs.ts";

// Astro runs in the site workspace. No app build artifacts are needed.
export const groups = readDocs(resolve(".."));
export const articles = groups.flatMap(({ label, pages }) => pages.map((page) => ({ ...page, label })));

export const install = { title: "Install", label: "General", href: "/docs/install/", sections: [] };
export const firstWorkshop = { title: "Your first workshop", label: "General", href: "/docs/first-workshop/" };
export const releaseNotes = {
  title: "Release notes",
  description: "See what changed in Prism3D releases and find help for the version installed in your workshop.",
  label: "General",
  href: "/docs/release-notes/",
  sections: [],
};

// Keep the converter's order intact. Install follows the introductory General
// page, and counts as one destination whichever product tab is showing.
const [first, ...rest] = groups.find(({ app }) => app === "help")?.pages ?? [];
export const navigation = [
  { label: install.label, pages: [...(first ? [first] : []), install, firstWorkshop, ...rest, releaseNotes] },
  ...groups.filter(({ app }) => app !== "help"),
];
export const docsHome = first ?? install;
