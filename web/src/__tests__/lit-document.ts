import { initializeLitSlice } from "../lit-slice/document";

/** Change assembly input, not the loader or runtime. Restore after a synchronous or async scenario. */
export async function inComposition(assembly: unknown, test: () => Promise<void>) {
  const script = document.getElementById("prism3d-placements");
  if (!script) throw new Error("Test document assembly is missing");
  const previous = script.textContent;
  script.textContent = assembly === undefined ? null : JSON.stringify(assembly);
  initializeLitSlice();
  try {
    await test();
  } finally {
    script.textContent = previous;
    initializeLitSlice();
  }
}
