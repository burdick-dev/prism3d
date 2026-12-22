import type { SampleInput, SampleResult } from "@prism3d/shared/sample-api";
import { fakeSampleApi } from "../../../shared/web/__tests__/sample-api";

const demo: SampleResult = { status: "ready", name: "Demo record" };

export function configureSample(element: HTMLElement) {
  const input: SampleInput = { api: fakeSampleApi(new Map([["demo", demo]])) };
  Object.assign(element, input);
  element.setAttribute("record-id", "demo");
}
