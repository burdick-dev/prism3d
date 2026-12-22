import "@fontsource-variable/figtree";
import "@prism3d/shared/tokens.css";
import type { SampleInput } from "@prism3d/shared/sample-api";
import { fakeSampleApi } from "../../../shared/web/__tests__/sample-api";
import type { PublishedElement } from "../../../shared/web/manifest";
import "./bare.css";

declare const __PUBLICATION__: PublishedElement;

const show = document.getElementById("show-sample");
const slot = document.getElementById("sample");
if (!(show instanceof HTMLButtonElement) || !slot) throw new Error("The bare host mount is missing");

show.addEventListener("click", () => {
  show.disabled = true;
  void placeSample(slot);
});

async function placeSample(slot: HTMLElement) {
  const publication = __PUBLICATION__;
  const style = document.createElement("link");
  style.rel = "stylesheet";
  style.href = `./${publication.stylesheet}`;
  try {
    await new Promise<void>((resolve, reject) => {
      style.addEventListener("load", () => resolve(), { once: true });
      style.addEventListener("error", () => reject(new Error("Sample stylesheet unavailable")), { once: true });
      document.head.append(style);
    });
    await import(/* @vite-ignore */ publication.module);
    if (!customElements.get(publication.tag)) throw new Error(`Missing registration: ${publication.tag}`);
    const input: SampleInput = { api: fakeSampleApi(new Map([["demo", { status: "ready", name: "Demo record" }]])) };
    const sample = Object.assign(document.createElement(publication.tag), input);
    sample.setAttribute("record-id", "demo");
    slot.replaceChildren(sample);
  } catch {
    style.remove();
    slot.setAttribute("role", "alert");
    slot.textContent = "The sample could not load. Reload the page to try again.";
  }
}
