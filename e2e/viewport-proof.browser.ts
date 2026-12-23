import { expect, type Page, test } from "@playwright/test";

const viewport = (page: Page) => page.getByRole("status", { name: "Viewport state" });
const inspector = (page: Page) => page.getByRole("status", { name: "Inspector state" });
const rotate = (page: Page) => page.getByRole("button", { name: "Rotate model" });
const work = (page: Page) => page.getByRole("button", { name: "Start synthetic work" });
const cube = (page: Page) => page.getByRole("img", { name: "Wireframe cube" });

async function observe(page: Page) {
  const view = await viewport(page).elementHandle();
  const turn = await rotate(page).elementHandle();
  return page.evaluateHandle(
    ({ view, turn }) => {
      const samples = { idleMs: [] as number[], busyMs: [] as number[], frameGapsMs: [] as number[] };
      if (!(view instanceof HTMLElement) || !turn) throw new Error("Fixture controls are missing");
      let pending: number | undefined;
      let previousTurn = view.dataset["turn"];
      let previousFrame: number | undefined;
      let measuring = false;
      function frame(now: number) {
        if (!measuring) return;
        if (previousFrame !== undefined) samples.frameGapsMs.push(now - previousFrame);
        previousFrame = now;
        requestAnimationFrame(frame);
      }
      turn.addEventListener("click", (event) => {
        pending = event.timeStamp;
      });
      new MutationObserver(() => {
        const busy = view.dataset["busy"] === "true";
        if (busy && !measuring) requestAnimationFrame(frame);
        measuring = busy;
        const current = view.dataset["turn"];
        if (pending !== undefined && current !== previousTurn) {
          (busy ? samples.busyMs : samples.idleMs).push(performance.now() - pending);
          pending = undefined;
        }
        previousTurn = current;
      }).observe(view, { attributes: true, attributeFilter: ["data-turn", "data-busy"] });
      return samples;
    },
    { view, turn },
  );
}

for (const fixture of [
  { path: "/plate", context: "Plate fixture", region: "Build plate" },
  { path: "/project", context: "Project fixture", region: "Preview inspector" },
]) {
  test(`${fixture.context} places the published viewer and handles commands during worker work`, async ({
    page,
    browser,
  }, info) => {
    const publication = page.waitForResponse("**/built/proof/elements/proof-viewport.js");
    await page.goto(fixture.path);
    expect((await publication).ok()).toBe(true);
    await expect(page.getByRole("heading", { name: fixture.context })).toBeVisible();
    await expect(
      page.getByRole(fixture.path === "/plate" ? "region" : "complementary", { name: fixture.region }),
    ).toBeVisible();
    await expect(cube(page)).toHaveAttribute("data-renderer", "worker");
    await expect(viewport(page)).toHaveAttribute("data-turn", "0");
    const sample = await observe(page);

    for (const turn of [1, 2, 3]) {
      await rotate(page).click();
      await expect(viewport(page)).toHaveAttribute("data-turn", `${turn}`);
    }
    const idleImage = await cube(page).screenshot();
    await work(page).click();
    await expect(viewport(page)).toHaveAttribute("data-busy", "true");
    for (const turn of [4, 5, 6]) {
      await rotate(page).click();
      await expect(viewport(page)).toHaveAttribute("data-turn", `${turn}`);
      await expect(inspector(page)).toHaveAttribute("data-turn", `${turn}`);
      await expect(viewport(page)).toHaveAttribute("data-busy", "true");
    }
    await expect.poll(async () => idleImage.equals(await cube(page).screenshot())).toBe(false);
    await expect(viewport(page)).toHaveAttribute("data-busy", "true");
    await expect(work(page)).toBeEnabled();

    const timings = await sample.jsonValue();
    expect(timings.idleMs).toHaveLength(3);
    expect(timings.busyMs).toHaveLength(3);
    expect(timings.frameGapsMs.length).toBeGreaterThan(0);
    const result = {
      fixture: fixture.path,
      chromium: browser.version(),
      workMs: Number(await inspector(page).getAttribute("data-work-ms")),
      idleMs: timings.idleMs,
      busyMs: timings.busyMs,
      frames: timings.frameGapsMs.length,
      maxFrameGapMs: Math.max(...timings.frameGapsMs),
    };
    console.log(JSON.stringify(result));
    await info.attach("viewport-timings", {
      body: JSON.stringify({ ...result, frameGapsMs: timings.frameGapsMs }, null, 2),
      contentType: "application/json",
    });
  });
}

for (const renderer of ["worker", "fallback"]) {
  test(`the ${renderer} canvas changes pixels after the worker accepts a turn`, async ({ page }) => {
    if (renderer === "fallback") {
      await page.addInitScript(() => {
        Object.defineProperty(HTMLCanvasElement.prototype, "transferControlToOffscreen", { value: undefined });
      });
    }
    await page.goto("/project");
    await expect(cube(page)).toHaveAttribute("data-renderer", renderer);
    await expect(viewport(page)).toHaveAttribute("data-turn", "0");
    const before = await cube(page).screenshot();
    await rotate(page).click();
    await expect(viewport(page)).toHaveAttribute("data-turn", "1");
    await expect.poll(async () => before.equals(await cube(page).screenshot())).toBe(false);
  });
}

test("reattaching the viewer transfers a fresh canvas without resetting the model", async ({ page }) => {
  await page.goto("/project");
  await rotate(page).click();
  await expect(viewport(page)).toHaveAttribute("data-turn", "1");

  const previousCanvas = await cube(page).elementHandle();
  await previousCanvas.evaluate((canvas) => {
    const viewer = canvas.closest("proof-viewport");
    const parent = viewer?.parentElement;
    if (!viewer || !parent) throw new Error("Viewer publication is not mounted");
    viewer.remove();
    parent.prepend(viewer);
  });
  await expect(cube(page)).toHaveAttribute("data-renderer", "worker");
  expect(await previousCanvas.evaluate((canvas) => canvas.isConnected)).toBe(false);
  await expect(viewport(page)).toHaveAttribute("data-turn", "1");
  await rotate(page).click();
  await expect(viewport(page)).toHaveAttribute("data-turn", "2");
});

test("an unavailable worker leaves the layout standing and reload creates a fresh session", async ({ page }) => {
  await page.route("**/engine.worker-*.js", (route) => route.abort(), { times: 1 });
  await page.goto("/plate");
  await expect(page.getByRole("alert")).toHaveAttribute("data-error", "engine");
  await expect(rotate(page)).toBeDisabled();
  await expect(page.getByRole("heading", { name: "Plate fixture" })).toBeVisible();

  await page.reload();
  await expect(viewport(page)).toHaveAttribute("data-turn", "0");
  await rotate(page).click();
  await expect(viewport(page)).toHaveAttribute("data-turn", "1");
});
