import "@fontsource-variable/figtree";
import "@prism3d/shared/tokens.css";
import type { PublishedApp, PublishedElement } from "../../../shared/web/src/manifest";
import { elementLoader } from "./element-loader";
import "./bare.css";

declare const __BARE_APP__: PublishedApp;
declare const __BARE_SAMPLE__: boolean;

const app = __BARE_APP__;
const place = elementLoader();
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
    const element = await place(publication);
    if (__BARE_SAMPLE__ && publication.tag === "sample-record") {
      const { configureSample } = await import("../fixtures/sample");
      configureSample(element);
    }
    outlet.append(element);
    show.disabled = false;
  } catch {
    outlet.setAttribute("role", "alert");
    outlet.textContent = "The element could not load. Reload the page to try again.";
  }
}
