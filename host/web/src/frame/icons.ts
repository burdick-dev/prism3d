import { svg } from "lit";
import { nozzle, spectrum } from "../../../../shared/web/src/brand-mark";
import { helpBook } from "../../../../shared/web/src/help-icon";

export const destinationIcons: Readonly<Record<string, string>> = {
  "/": "M3.5 2.5h13v15h-13zM3.5 5.5h13M6 5.5v2l4 3 4-3v-2M6 15.5v-2h8v2H6Zm-2.5 0h13",
  "/filament":
    "M18 10a8 8 0 1 1-16 0 8 8 0 0 1 16 0Zm-5.5 0a2.5 2.5 0 1 1-5 0 2.5 2.5 0 0 1 5 0ZM10 4.5v3m0 5v3M4.5 10h3m5 0h3M10 18h8",
  "/library":
    "M2 6V4.5A1.5 1.5 0 0 1 3.5 3H8l2 2h6.5A1.5 1.5 0 0 1 18 6.5v8A1.5 1.5 0 0 1 16.5 16h-13A1.5 1.5 0 0 1 2 14.5V6ZM2 8h16",
  "/workspace": "m2 6 8-4 8 4-8 4-8-4Zm0 4 8 4 8-4M2 14l8 4 8-4",
  "/production": "M4 5h12M4 10h12M4 15h8",
  "/help": helpBook,
  "/settings":
    "m8 2-.5 2.2-1.2.7-2.2-.7-1.8 3.1L4 8.8v1.4l-1.7 1.5 1.8 3.1 2.2-.7 1.2.7L8 17h3.6l.5-2.2 1.2-.7 2.2.7 1.8-3.1-1.7-1.5V8.8l1.7-1.5-1.8-3.1-2.2.7-1.2-.7-.5-2.2H8Zm4.5 7.5a2.7 2.7 0 1 1-5.4 0 2.7 2.7 0 0 1 5.4 0Z",
};

export function sidebarIcon(path: string) {
  return svg`<svg viewBox="0 0 20 20" aria-hidden="true" focusable="false"><path d=${path} /></svg>`;
}

export const mark = svg`
  <svg class="sidebar-mark" viewBox="0 0 48 49" fill="none" aria-hidden="true" focusable="false">
    ${spectrum.map(([color, path]) => svg`<path d=${path} style=${`fill: var(--spectrum-${color})`} />`)}
    <path d=${nozzle} fill="currentColor" />
    <rect x="18.225" width="11.55" height="6.3" rx="1.68" fill="currentColor" />
  </svg>`;

export const github = svg`
  <svg viewBox="0 0 16 16" aria-hidden="true" focusable="false">
    <path d="M8 0a8 8 0 0 0-2.53 15.59c.4.07.55-.17.55-.38v-1.49c-2.23.48-2.7-.95-2.7-.95-.36-.92-.89-1.17-.89-1.17-.73-.5.05-.49.05-.49.8.06 1.23.83 1.23.83.72 1.23 1.88.87 2.34.66.07-.52.28-.87.51-1.07-1.78-.2-3.65-.89-3.65-3.96 0-.88.31-1.59.82-2.15-.08-.2-.36-1.02.08-2.12 0 0 .67-.21 2.2.82a7.6 7.6 0 0 1 4 0c1.53-1.04 2.2-.82 2.2-.82.44 1.1.16 1.92.08 2.12.51.56.82 1.27.82 2.15 0 3.08-1.87 3.75-3.65 3.95.29.25.54.73.54 1.48v2.21c0 .21.14.46.55.38A8 8 0 0 0 8 0Z" />
  </svg>`;
