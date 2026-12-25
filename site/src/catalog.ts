import { resolve } from "node:path";
import { readDocs } from "./docs.ts";

// Astro runs in the site workspace. No app build artifacts are needed.
export const groups = readDocs(resolve(".."));
export const articles = groups.flatMap(({ label, pages }) => pages.map((page) => ({ ...page, label })));
