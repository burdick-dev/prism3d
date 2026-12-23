import { expect, type Page, test } from "@playwright/test";
import { printerFixture, snapmakerU1 } from "../../printer-fixture";
import { required } from "../../required";
import { openWorkshop } from "./workshop-fixture";

async function workshop(page: Page) {
  const cameraChoices = { cameras: [], automatic: null };
  const printer = printerFixture({
    id: "external-jpeg",
    name: "Bench",
    status: "connected",
    model: snapmakerU1,
    job_state: "standby",
    camera_choices: { ...cameraChoices, source: "disabled" },
  });
  const saves: Record<string, unknown>[] = [];
  const external: string[] = [];
  let opens = 0;
  await page.route("**/api/printers/events", (route) => route.abort());
  await page.route("**/api/printers", (route) => route.fulfill({ json: [printer] }));
  await page.route("**/api/printers/external-jpeg", (route) => {
    const body: unknown = route.request().postDataJSON();
    if (!body || typeof body !== "object" || !("camera_kind" in body)) throw new Error("Missing fixture camera format");
    const kind = body.camera_kind;
    if (kind !== "mjpeg" && kind !== "snapshot") throw new Error("Unexpected fixture camera format");
    saves.push(body);
    printer.camera = { kind, shown: "https://camera.invalid" };
    printer.camera_config = { custom: true, kind };
    printer.camera_choices = { ...cameraChoices, source: "custom" };
    return route.fulfill({ status: 204 });
  });
  await page.route("https://camera.invalid/**", (route) => {
    external.push(route.request().url());
    return route.abort();
  });
  const jpeg = await page.evaluate(() => {
    const canvas = document.createElement("canvas");
    canvas.width = 320;
    canvas.height = 180;
    return canvas.toDataURL("image/jpeg").split(",")[1];
  });
  await page.route("**/api/printers/external-jpeg/camera/mjpeg", (route) => {
    opens++;
    return route.fulfill({ contentType: "image/jpeg", body: Buffer.from(required(jpeg, "an encoded JPEG"), "base64") });
  });
  await openWorkshop(page);
  return { saves, external, opens: () => opens };
}

for (const width of [390, 1356]) {
  test(`a JPEG camera uses only the shared relay at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 844 });
    const fixture = await workshop(page);
    const click = (name: string) => page.getByRole("button", { name, exact: true }).click();
    await click("Actions for Bench");
    await click("Edit printer");
    await page.getByRole("radio", { name: "Custom URL" }).check();
    const address = "https://camera.invalid/image?size=small";
    await page.getByRole("textbox", { name: "Camera URL" }).fill(address);
    const format = page.getByRole("combobox", { name: "Camera format" });
    await format.selectOption("snapshot");
    await expect(page.getByLabel("Snapshot URL (optional)")).toHaveCount(0);
    await expect(page.getByText(/Anyone in this workshop/)).toBeVisible();
    expect(fixture.opens()).toBe(0);
    await click("Save changes");
    await click("Camera on Bench");
    expect(fixture.saves[0]).toMatchObject({ camera_source: "custom", camera: address, camera_kind: "snapshot" });
    const picture = page.getByRole("img", { name: "Camera snapshots" });
    await expect(picture).toBeVisible();
    expect(
      await picture.evaluate((image: HTMLImageElement) => {
        const url = new URL(image.src);
        return { origin: url.origin, path: url.pathname };
      }),
    ).toEqual({ origin: new URL(page.url()).origin, path: "/api/printers/external-jpeg/camera/mjpeg" });
    await expect(page.getByText("Snapshots · ~1 s")).toBeVisible();
    await expect(page.getByText("Live", { exact: true })).toHaveCount(0);
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    await click("Camera on Bench");
    await click("Actions for Bench");
    await click("Edit printer");
    await expect(format).toHaveValue("snapshot");
    await expect(page.getByLabel("Camera URL (optional)")).toHaveValue("");
    await format.selectOption("mjpeg");
    const still = "https://camera.invalid/api/frame.jpeg";
    await page.getByLabel("Snapshot URL (optional)").fill(still);
    await click("Save changes");
    await expect(page.getByRole("heading", { name: "Printers", exact: true })).toBeVisible();
    expect(fixture.saves[1]).toMatchObject({ camera_kind: "mjpeg", snapshot_url: still });
    expect(fixture.saves[1]).not.toHaveProperty("camera");
    expect(fixture.external).toEqual([]);
  });
}
