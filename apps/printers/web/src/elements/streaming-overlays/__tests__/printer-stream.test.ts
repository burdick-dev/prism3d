import { expect, test } from "bun:test";
import { fixture, settle } from "../../../settings/__tests__/fixture";
import { element } from "../streaming-overlays";

const fleet = "GET /api/printers/";
const printer = {
  id: "67156da3-620e-499c-889b-8359d95ddd16",
  name: "Upper bench",
  model: { name: "XL" },
  job_state: "printing",
  job_progress: 0.22,
};

test("live printer notices update an opted-in overlay builder without re-reading the fleet", async () => {
  const view = fixture("printers-streaming-overlays", element, { [fleet]: () => Response.json([printer]) });
  const first = await view.screen.findByRole("progressbar");
  expect(first.getAttribute("aria-valuenow")).toBe("22");
  const source = view.streams[0];
  if (!source) throw new Error("The builder should follow the Printers change stream");
  expect(source.url).toBe("/api/printers/events");
  source.dispatchEvent(new Event("open"));
  await settle();
  const reads = view.sent(fleet).length;
  expect(reads).toBe(2);

  source.dispatchEvent(new MessageEvent("printer", { data: "[" }));
  source.dispatchEvent(new MessageEvent("printer", { data: JSON.stringify({ ...printer, job_progress: "99%" }) }));
  source.dispatchEvent(new MessageEvent("removed", { data: JSON.stringify({ id: 42 }) }));
  await settle();
  expect(view.screen.getByRole("progressbar").getAttribute("aria-valuenow")).toBe("22");
  expect(view.sent(fleet)).toHaveLength(reads);

  source.dispatchEvent(new MessageEvent("printer", { data: JSON.stringify({ ...printer, job_progress: 0.64 }) }));
  await view.screen.findByRole("progressbar", { value: { now: 64 } });
  source.dispatchEvent(new MessageEvent("removed", { data: JSON.stringify({ id: printer.id }) }));
  await view.screen.findByText("Add a printer to create an overlay.");
  expect(view.sent(fleet)).toHaveLength(reads);

  view.element.settings = { ...view.settings, visible: false };
  await view.element.updateComplete;
  expect(source.closed).toBe(true);
});
