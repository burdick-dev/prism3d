import { expect, type Page } from "@playwright/test";
import { isLibrary } from "../apps/printers/web/src/elements/timelapses/library";
import { machines, ownerRows } from "./owner-database";
import { test } from "./owner-session";
import { printerProtocol } from "./printers-protocol";
import { required } from "./required";

const api = "/api/printers/timelapses";

async function sample(page: Page, layer: number) {
  const response = await page.request.post(`${printerProtocol()}/fixtures/layer/${layer}`);
  expect(response.status()).toBe(200);
}

async function clips(page: Page) {
  const response = await page.request.get(api);
  expect(response.status()).toBe(200);
  const library: unknown = await response.json();
  if (!isLibrary(library)) throw new Error("Invalid timelapse library");
  return library.clips;
}

// The gallery lists media even for unrecorded attempts. The physical history
// view has no HTTP endpoint; verify the clip belongs to a qualifying job.
function printHistory() {
  return ownerRows(
    machines,
    (uuid) => `
    select ${uuid("t.id")} as clip, ${uuid("p.printer_id")} as printer, p.printer_name, p.name,
           p.recording_threshold, case when p.ended_at is null then 0 else 1 end as ended
    from recorded_prints p left join timelapses t on p.id = t.job_id and t.kind = 'layers'
    where p.printer_name = 'Timelapse fixture'`,
  );
}

test("physical print history and playable layer capture survive reload and rendering an edited copy", async ({
  page,
}) => {
  test.setTimeout(90000);
  await page.goto("/");
  await sample(page, 0);
  const { devices } = await (await page.request.get("/api/printers/usb-cameras")).json();
  expect(devices[0]).toMatchObject({ name: "USB test pattern" });
  const created = await page.request.post("/api/printers", {
    data: {
      name: "Timelapse fixture",
      address: "127.0.0.1:9090",
      token: "layer-fixture",
      model: "snapmaker-u1",
      camera_source: `usb:${devices[0].id}`,
      camera_rotation: 90,
    },
  });
  expect(created.status()).toBe(201);
  await page.goto("/settings?category=printers");
  await page.getByRole("link", { name: "Timelapse capture settings" }).click();
  await page.getByRole("combobox", { name: /Timelapse fixture/ }).selectOption("layers");
  await page.getByRole("button", { name: "Apply to new prints" }).click();
  await expect(page.getByRole("status").filter({ visible: true })).toHaveAttribute("data-result", "settings_saved");
  for (const layer of [1, 2, 3, 4]) {
    await sample(page, layer);
    await expect.poll(async () => (await clips(page))[0]?.layers, { timeout: 12000 }).toBe(layer);
    if (layer === 1) expect(printHistory()).toEqual([]);
  }
  await sample(page, 5);
  await expect.poll(async () => (await clips(page))[0]?.state, { timeout: 16000 }).toBe("ready");
  const original = required((await clips(page))[0], "original layer capture");
  const recording = {
    clip: original.id.replaceAll("-", ""),
    printer: original.printer_id.replaceAll("-", ""),
    printer_name: "Timelapse fixture",
    name: "Vase.gcode",
    recording_threshold: "first_flow",
    ended: 1,
  };
  expect(printHistory()).toEqual([recording]);
  const bytes = await page.request.get(`${api}/${original.id}/video`, { headers: { Range: "bytes=0-7" } });
  expect(bytes.status()).toBe(206);
  expect((await bytes.body()).subarray(4).toString()).toBe("ftyp");
  await page.goto("/timelapses");
  const thumbnail = page.getByRole("button", { name: "Watch Vase.gcode" });
  await expect(thumbnail).toBeVisible();
  await page.reload();
  await expect
    .poll(() => thumbnail.locator("video").evaluate((v: HTMLVideoElement) => v.videoWidth))
    .toBeGreaterThan(0);
  await page
    .getByRole("button", { name: /View print/ })
    .first()
    .click();
  const video = page.getByLabel(/Vase.gcode/).first();
  await expect.poll(() => video.evaluate((v: HTMLVideoElement) => v.videoHeight > v.videoWidth)).toBe(true);
  await page.getByRole("combobox", { name: "Playback speed" }).selectOption("2");
  await expect(page.getByRole("link", { name: "Download MP4" })).toBeVisible();
  await page.getByRole("button", { name: "Edit timelapse" }).click();
  await page.getByRole("combobox", { name: "Video speed" }).selectOption("0.5");
  await page.getByRole("button", { name: "Render copy" }).click();
  await expect
    .poll(async () => (await clips(page)).map((clip) => clip.kind), { timeout: 16000 })
    .toEqual(["edited", "layers"]);
  await sample(page, 0);
  await page.reload();
  expect(await clips(page)).toEqual([expect.objectContaining({ kind: "edited", state: "ready" }), original]);
  expect(printHistory()).toEqual([recording]);
  await verifyIndependentCopy(page, original.id);
});

async function verifyIndependentCopy(page: Page, originalId: string) {
  const retained = () =>
    ownerRows(
      machines,
      () => `select t.kind, case when t.video is null and m.retirement = 0 then 1 else 0 end as managed
             from timelapses t join timelapse_media m on m.object_id = t.media_id
             where t.printer_name = 'Timelapse fixture' order by t.kind`,
    );
  expect(retained()).toEqual([
    { kind: "edited", managed: 1 },
    { kind: "layers", managed: 1 },
  ]);
  expect((await page.request.delete(`${api}/${originalId}`)).status()).toBe(204);
  await expect
    .poll(() => ownerRows(machines, () => "select retirement from timelapse_media where purpose = 'capture'"), {
      timeout: 30000,
    })
    .toEqual([{ retirement: 2 }]);
  expect(retained()).toEqual([{ kind: "edited", managed: 1 }]);
  const copy = required((await clips(page))[0], "retained edit");
  expect((await page.request.get(`${api}/${copy.id}/video?download=true`)).status()).toBe(200);
}
