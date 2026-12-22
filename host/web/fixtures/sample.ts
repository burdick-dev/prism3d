import type { RuntimeOptions } from "@prism3d/shared/runtime";

export const transport: Pick<RuntimeOptions, "fetch" | "openChanges"> = {
  async fetch(url) {
    if (url === "/api/sample/records/demo") return Response.json({ name: "Demo record" });
    return new Response(null, { status: 404 });
  },
  openChanges: () => undefined,
};

export function configureSample(element: HTMLElement) {
  element.setAttribute("record-id", "demo");
}
