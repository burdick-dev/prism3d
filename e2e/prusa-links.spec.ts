import { expect, type Page, test } from "@playwright/test";
import { signIn } from "./sign-in";

const base = "/api/printers/prusa-connect";
const target = {
  id: "2c42175d-9859-40bf-8db1-a82893fad617",
  account_id: "7855e38b-aca9-4274-9dde-48fc3b2f477a",
  revision: "829ce57d-3071-4355-815a-e4ba1014b763",
};
const local = {
  id: "fbe3208a-86ec-47b0-8fd8-5e355a506652",
  connection_revision: "4a401490-1927-4210-ba0a-b14ecabe8035",
  model: { id: "prusa-core-one-l", name: "Prusa CORE One L", protocol: "prusalink", drawing: "enclosed" },
  name: "Workshop Core",
  address: "http://printer.local",
  job_state: "printing",
  job_name: "Fixture.gcode",
  job_progress: 0.39,
  toolheads: [],
  light_on: null,
  has_token: true,
};

async function setup(page: Page) {
  let linked = false;
  let online = true;
  let polls = 0;
  let saves = 0;
  const key = crypto.randomUUID();
  await page.route("**/api/printers/events", (route) => route.abort());
  await page.route("**/api/printers", (route) =>
    route.fulfill({ json: linked ? [{ ...local, status: online ? "connected" : "unavailable" }] : [] }),
  );
  await page.route(`**${base}`, (route) =>
    route.fulfill({
      json: {
        printers: [
          {
            ...target,
            name: "Personal Core",
            location: "Private room",
            model: "CORE One L",
            connection: "Private account",
            state: "PRINTING",
            online: true,
            checked_at: new Date().toISOString(),
            telemetry: { progress_percent: polls ? 64 : 35 },
            can_add_local: !linked,
            can_manage_camera: true,
            camera: { kind: "rtsp", id: "4e22b563-cd4c-406b-96a7-fd5cd6025fc2", shown: "rtsp://192.168.1.72/live" },
            ...(linked && { local_id: local.id, local_revision: local.connection_revision }),
          },
        ],
      },
    }),
  );
  await page.route(`**${base}/add-local`, (route) => {
    expect(route.request().postDataJSON()).toEqual({
      ...target,
      name: local.name,
      location: null,
      model: local.model.id,
      token: key,
      address: "printer.local",
      share_with_workshop: true,
    });
    saves++;
    linked = true;
    return route.fulfill({ status: 201, json: { id: local.id } });
  });
  await page.route(`**${base}/poll`, (route) => {
    expect(route.request().postDataJSON()).toEqual({ account_id: target.account_id, revision: target.revision });
    if (linked) {
      expect(online).toBe(false);
      polls++;
    }
    return route.fulfill({ status: 204 });
  });
  await signIn(page);
  return {
    key,
    saves: () => saves,
    setOnline: (next: boolean) => {
      online = next;
    },
    polls: () => polls,
  };
}

for (const width of [390, 1356]) {
  test(`Connect fills missing readings without replacing live PrusaLink values at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 844 });
    const now = Date.now();
    await page.clock.install({ time: new Date(now) });
    const shared = {
      ...local,
      status: "connected",
      job_started_at: now / 1000 - 300,
      remaining_seconds: null,
      bed_temp: 56,
      toolheads: [{ label: "T1", temperature: 212, target: 215, active: false }],
    };
    let polls = 0;
    await page.route("**/api/printers/events", (route) => route.abort());
    await page.route("**/api/printers", (route) => route.fulfill({ json: [shared] }));
    await page.route(`**${base}`, (route) =>
      route.fulfill({
        json: {
          printers: [
            {
              ...target,
              local_id: local.id,
              local_revision: local.connection_revision,
              name: "Private Core",
              location: null,
              model: "CORE One L",
              connection: "Private account",
              online: true,
              state: "PRINTING",
              checked_at: new Date(polls ? now : now - 120_000).toISOString(),
              observed_at: new Date(polls ? now - 500 : now - 120_500).toISOString(),
              stale: !polls,
              supplement_due: !polls,
              telemetry: {
                firmware: "6.4.1",
                nozzle_diameter_mm: 0.4,
                progress_percent: 75,
                time_remaining_seconds: 1800,
                estimated_end: new Date(now + 1_800_000).toISOString(),
                nozzle_temperature_c: 250,
                nozzle_target_temperature_c: 260,
                bed_temperature_c: 85,
                bed_target_temperature_c: 60,
              },
            },
          ],
        },
      }),
    );
    await page.route(`**${base}/poll`, (route) => {
      expect(route.request().postDataJSON()).toEqual({ account_id: target.account_id, revision: target.revision });
      polls++;
      return route.fulfill({ status: 204 });
    });
    await signIn(page);
    const card = page.getByRole("article", { name: local.name });
    await expect(card).toContainText("Firmware 6.4.1");
    const sync = card.getByRole("button", { name: /PrusaLink \+ Prusa Connect · synced/ });
    await expect(sync.locator("svg")).toHaveCount(1);
    await expect(card.locator(".temps svg, .job-block svg")).toHaveCount(0);
    await expect(sync.locator("time")).toHaveAttribute("datetime", new Date(now).toISOString());
    await sync.click();
    const sources = page.getByRole("dialog", { name: "Reading sources" });
    await expect(sources).toContainText("Bed target");
    await expect(sources).toContainText("Progress");
    await sources.getByRole("button", { name: "Close" }).click();
    await expect(sync).toBeFocused();
    await expect(card).toContainText("39%");
    await expect(card).toContainText("30 m left");
    await expect(card).toContainText("Est. finish");
    await expect(card).not.toContainText(/75%|Private account|250°|260°|85°/);
    await expect(card.getByRole("button", { name: "Pause" })).toBeEnabled();
    const bed = card.getByRole("button", { name: /Bed.*56°.*60°/ });
    await expect(bed).toBeVisible();
    await bed.click();
    await expect(page.getByText("Target from Prusa Connect", { exact: true })).toBeVisible();
    await page.keyboard.press("Escape");
    await page.clock.fastForward(30_000);
    await expect(card).toContainText("Prusa Connect last synced");
    await expect(card).toContainText("Firmware 6.4.1");
    await expect(card).toContainText("39%");
    await expect(card).not.toContainText(/30 m left|Est. finish|60°/);
    expect(polls).toBe(1);
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  });

  test(`PrusaLink sharing, private fallback and recovery at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 844 });
    const state = await setup(page);
    await page.getByRole("button", { name: "Actions for Personal Core" }).click();
    await page.getByRole("button", { name: "Edit printer" }).click();
    await page.getByRole("dialog").getByRole("button", { name: "Add local connection" }).click();
    const form = page.getByRole("dialog", { name: "Add PrusaLink" });
    await expect(form.getByLabel("Shared name")).toHaveValue("");
    await expect(form.getByLabel("Model")).toHaveValue(local.model.id);
    await form.getByLabel("Address").fill("printer.local");
    await form.getByLabel("PrusaLink API key").fill(state.key);
    await form.getByLabel("Shared name").fill(local.name);
    await form.getByRole("button", { name: "Review sharing" }).click();
    const preview = page.getByRole("dialog", { name: "Share with the workshop?" });
    await expect(preview).not.toContainText(/Personal Core|Private room|Private account/);
    await expect(preview).not.toContainText(state.key);
    const save = preview.getByRole("button", { name: "Connect and share" });
    await expect(save).toBeDisabled();
    expect(state.saves()).toBe(0);
    await preview.getByRole("checkbox").check();
    await save.click();
    const card = page.getByRole("article", { name: local.name });
    await expect(card).toContainText("PrusaLink + Prusa Connect · synced");
    await expect(page.getByRole("article")).toHaveCount(1);
    await expect(card).toContainText("39%");
    expect(state.saves()).toBe(1);
    state.setOnline(false);
    await expect(card).toContainText("Prusa Connect only · synced");
    await expect(card).toContainText("64%");
    await expect(card.getByRole("button", { name: "Pause" })).toBeDisabled();
    await expect(card.getByRole("button", { name: "Stop" })).toBeDisabled();
    await expect(card.getByRole("button", { name: "Camera on Workshop Core" })).toBeVisible();
    state.setOnline(true);
    await expect(card).toContainText("PrusaLink + Prusa Connect · synced");
    await expect(card.getByRole("button", { name: "Pause" })).toBeEnabled();
    expect(state.polls()).toBe(1);
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  });
}
