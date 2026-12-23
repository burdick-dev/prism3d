import { expect, type Page, test } from "@playwright/test";
import { signIn } from "./sign-in";

const api = "/api/printers/timelapses";

for (const width of [390, 1356]) {
  test(`timelapse capture is opt-in and a Bambu file must be explicitly selected at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    await signIn(page);
    const printer = { id: "one", name: "Atlas", bambu: true, mode: "off" };
    const clip = {
      id: "clip",
      revision: "first",
      incomplete: false,
      printer_id: printer.id,
      printer_name: printer.name,
      name: "Case.3mf",
      kind: "bambu",
      created_at: 1800000000,
      layers: null,
      duration: null,
      state: "review",
      error: null,
      render: null,
      choices: [
        { id: "a", name: "one.mp4" },
        { id: "b", name: "two.avi" },
      ],
    };
    await page.route(`**${api}`, (route) => route.fulfill({ json: { printers: [printer], clips: [clip] } }));
    await page.route(`**${api}/settings`, (route) => {
      const body = route.request().postDataJSON();
      expect(body).toEqual({ printers: [{ id: "one", mode: "bambu", expected: "off" }] });
      printer.mode = "bambu";
      return route.fulfill({ status: 204 });
    });
    await page.route(`**${api}/clip/attach`, (route) => {
      expect(route.request().postDataJSON()).toEqual({ choice_id: "b" });
      clip.state = "processing";
      return route.fulfill({ status: 202 });
    });
    await page.getByRole("link", { name: "Timelapses", exact: true }).click();
    await page.getByRole("link", { name: "Capture settings" }).click();
    const mode = page.getByRole("combobox", { name: /Atlas/ });
    await expect(mode).toHaveValue("off");
    await mode.selectOption("bambu");
    await page.getByRole("button", { name: "Apply to new prints" }).click();
    await expect(page.getByText("Capture settings saved.")).toBeVisible();
    await page.getByRole("link", { name: "Timelapses", exact: true }).click();
    await page.getByRole("button", { name: /Review files/ }).click();
    const attach = page.getByRole("button", { name: "Attach to print" });
    await expect(attach).toBeDisabled();
    await page.getByRole("radio", { name: /two.avi/ }).check();
    await attach.click();
    await expect(attach).toHaveCount(0);
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  });
}

const mocksPort = process.env["PRISM3D_E2E_MOCKS_PORT"] ?? "9090";

async function sample(page: Page, layer: number) {
  const response = await page.request.post(`http://127.0.0.1:${mocksPort}/fixtures/layer/${layer}`);
  expect(response.ok()).toBe(true);
}

if (process.env["PRISM3D_E2E_USB_PATTERN"] === "true") {
  test("real layer capture, playback, range download and background render with the USB test pattern", async ({
    page,
  }) => {
    test.setTimeout(90000);
    await signIn(page);
    await sample(page, 0);
    const { devices } = await (await page.request.get("/api/printers/usb-cameras")).json();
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
    await expect(page.getByText("Capture settings saved.")).toBeVisible();
    const clips = async () => (await (await page.request.get(api)).json()).clips;
    for (const layer of [1, 2, 3, 4]) {
      await sample(page, layer);
      await expect.poll(async () => (await clips())[0]?.layers, { timeout: 12000 }).toBe(layer);
    }
    await sample(page, 5);
    await expect.poll(async () => (await clips())[0]?.state, { timeout: 16000 }).toBe("ready");
    const original = (await clips())[0];
    const bytes = await page.request.get(`${api}/${original.id}/video`, { headers: { Range: "bytes=0-7" } });
    expect(bytes.status()).toBe(206);
    expect((await bytes.body()).subarray(4).toString()).toBe("ftyp");
    await page.goto("/timelapses");
    const thumbnail = page.getByRole("button", { name: "Watch Vase.gcode" });
    await expect(thumbnail).toBeVisible();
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
      .poll(async () => (await clips()).map((clip: { kind: string }) => clip.kind), { timeout: 16000 })
      .toEqual(["edited", "layers"]);
    await sample(page, 0);
  });
}
