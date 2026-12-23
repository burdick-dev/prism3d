import "@fontsource-variable/figtree";
import { elementLoader } from "@prism3d/shared/elements";
import { installRuntime } from "@prism3d/shared/runtime";
import "@prism3d/shared/tokens.css";
import "../../../shared/web/document.css";
import type { PublishedApp, PublishedElement } from "../../../shared/web/src/manifest";
import "./bare.css";

declare const __BARE_APP__: PublishedApp;
declare const __BARE_SAMPLE__: boolean;

const app = __BARE_APP__;
const sample = __BARE_SAMPLE__ ? await import("../fixtures/sample") : undefined;
// A placed route may change history before it needs its next publication.
const assetBase = new URL(".", document.baseURI);
const load = elementLoader();
const runtime = installRuntime(document, {
  installed: [{ id: app.id, apiBase: `/api/${app.id}/` }],
  placeElement(owner, tag) {
    const publication = owner === app.id && app.elements.find((entry) => entry.tag === tag);
    if (!publication) return Promise.reject(new Error(`No publication for ${tag}`));
    return load({ ...publication, stylesheet: new URL(publication.stylesheet, assetBase).href });
  },
  ...sample?.transport,
});
if (sample) runtime.setSession({ epoch: 0, access: { role: "guest" } });
const title = document.getElementById("app-title");
const placements = document.getElementById("placements");
if (!title || !placements) throw new Error("The bare host mount is missing");

title.textContent = `Prism3D ${app.id}`;
for (const publication of app.elements) {
  placements.append(placement(publication));
}

function placement(publication: PublishedElement) {
  const section = document.createElement("div");
  const show = document.createElement("button");
  const outlet = document.createElement("div");
  show.type = "button";
  show.className = "bare-place";
  show.textContent = `Show ${publication.tag}`;
  show.addEventListener("click", () => {
    show.disabled = true;
    void mount(publication, show, outlet);
  });
  section.append(show, outlet);
  return section;
}

async function mount(publication: PublishedElement, show: HTMLButtonElement, outlet: HTMLElement) {
  try {
    const element = await runtime.place(app.id, publication.tag);
    if (publication.tag === "sample-record") sample?.configureSample(element);
    outlet.append(element);
    show.disabled = false;
  } catch {
    outlet.setAttribute("role", "alert");
    outlet.textContent = "The element could not load. Reload the page to try again.";
  }
}
