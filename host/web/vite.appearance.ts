import { readFileSync } from "node:fs";
import type { Plugin } from "vite";
import {
  appearanceKey,
  asAppearance,
  colorScheme,
  darkPreference,
  storedAppearance,
} from "../../shared/web/src/appearance.ts";

/** All three HTML entry points establish the canvas before their app assets load. */
export function appearanceHead(): Plugin {
  const canvas = readFileSync(new URL("../../shared/web/appearance-canvas.css", import.meta.url), "utf8");
  const chooseScheme = `(() => {
    if (window.location.pathname === "/overlay") {
      document.documentElement.dataset.overlay = "";
      return;
    }
    const read = ${storedAppearance.toString()};
    const normalize = ${asAppearance.toString()};
    const resolve = ${colorScheme.toString()};
    const choice = normalize(read(${JSON.stringify(appearanceKey)}));
    document.documentElement.dataset.colorScheme =
      resolve(choice, window.matchMedia(${JSON.stringify(darkPreference)}).matches);
  })();`;

  return {
    name: "prism3d-appearance-head",
    transformIndexHtml: {
      order: "pre",
      handler: () => [
        { tag: "script", children: chooseScheme, injectTo: "head" },
        { tag: "style", children: canvas, injectTo: "head" },
      ],
    },
  };
}
