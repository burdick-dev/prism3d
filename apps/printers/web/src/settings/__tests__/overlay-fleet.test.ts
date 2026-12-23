import { expect, test } from "bun:test";
import type { RequestContext } from "@prism3d/shared/runtime";
import { printerFixture } from "../../fleet-data/__tests__/printer-fixture";
import { noDetails } from "../../fleet-data/details";
import { printersResource } from "../../fleet-data/resources";

const atlas = printerFixture({
  toolheads: [
    { label: "T0", active: true, temperature: 218, target: 220 },
    { label: "T1", active: false, temperature: null, target: null },
  ],
  chamber_temp: null,
  details: { ...noDetails, preparing: "heating", layer: null, total_layers: 100 },
  camera: {
    kind: "rtsp",
    shown: "Bench camera",
    mjpeg_fallback: true,
    revision: "camera",
    orientation: {
      rotation: 90,
      flip_horizontal: false,
      flip_vertical: false,
      revision: "discovery",
      aspect_ratio: null,
    },
  },
  overlay_revision: ["connection", "camera", "still", "discovery"],
});

function notice(type: "printer" | "removed", value: unknown) {
  return printersResource.updates?.[type]?.(new MessageEvent(type, { data: JSON.stringify(value) }));
}

test("the overlay reads the Printers collection root and keeps camera revision and orientation", async () => {
  const paths: string[] = [];
  const context: RequestContext = {
    session: { epoch: 0, access: { role: "admin", profile: "ada", version: 1 } },
    signal: new AbortController().signal,
    request: async (path) => {
      paths.push(path);
      return Response.json([atlas]);
    },
  };
  expect(await printersResource.read(context)).toEqual([atlas]);
  expect(printersResource.owner.id).toBe("printers");
  expect(paths).toEqual([""]);
});

test("a new printer notice joins the existing snapshot in display order", () => {
  const bench = { ...atlas, id: "bench", name: "Bench Three", camera: null };
  const initial = [bench];
  const added = notice("printer", atlas);
  if (!added) throw new Error("A valid printer should be admitted");
  expect(added.apply(initial)).toEqual([atlas, bench]);
  expect(initial).toEqual([bench]);
  expect(notice("removed", { id: atlas.id })?.apply(added.apply(initial))).toEqual([bench]);
});

test("malformed telemetry does not replace a valid camera or other printer details", () => {
  for (const value of [
    { ...atlas, id: "" },
    { ...atlas, model: {} },
    { ...atlas, status: 1 },
    { ...atlas, toolheads: [{ temperature: 37 }] },
    { ...atlas, details: { layer: "one" } },
    { ...atlas, overlay_revision: ["camera", null] },
    { ...atlas, camera: { kind: "rtsp", orientation: { rotation: "right" } } },
    { ...atlas, camera: { kind: "other" } },
  ]) {
    expect(notice("printer", value)).toBeUndefined();
  }
  expect(notice("removed", null)).toBeUndefined();
  expect(notice("removed", { id: "" })).toBeUndefined();
});
