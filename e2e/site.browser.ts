import { expect, type Locator, test } from "@playwright/test";

const beta = process.env["PRISM3D_SITE_STAGE"] === "beta";
const publishedGuides = beta && !!process.env["PRISM3D_SITE_GUIDES"] && process.env["CF_PAGES"] !== "1";

async function expectFourCards(cards: Locator, columns: number) {
  await expect(cards).toHaveCount(4);
  const positions = await cards.evaluateAll((items) => items.map((card) => card.getBoundingClientRect().x));
  expect(new Set(positions).size).toBe(columns);
}

for (const width of [1440, 864, 390, 320]) {
  test(`at ${width}px supported printers have equal cards and local logos`, async ({ page, baseURL }, info) => {
    await page.setViewportSize({ width, height: 844 });
    await page.goto("/");
    await page.evaluate(() => document.fonts.ready);
    const section = page.locator("section").filter({ has: page.getByRole("heading", { name: "Supported printers" }) });
    const cards = section.getByRole("article");
    await expect(cards).toHaveCount(3);
    const boxes = await cards.evaluateAll((items) =>
      items.map((item) => {
        const { width, height } = item.getBoundingClientRect();
        return [Math.round(width), Math.round(height)];
      }),
    );
    expect(boxes[1]).toEqual(boxes[0]);
    expect(boxes[2]).toEqual(boxes[0]);
    for (const name of ["Bambu Lab", "Klipper", "Prusa"]) {
      const card = cards.filter({ has: page.getByRole("heading", { name, exact: true }) });
      const logo = card.locator("img");
      await expect(logo).toHaveAttribute("alt", "");
      await expect(logo).toBeVisible();
      expect(
        await logo.evaluate(async (image: HTMLImageElement) => {
          await image.decode();
          return new URL(image.currentSrc).origin;
        }),
      ).toBe(baseURL);
    }
    await section.screenshot({ path: info.outputPath("printers.png") });
  });
}

for (const [width, jobColumns, appColumns, capture] of [
  [1440, 2, 2, "desk"],
  [390, 1, 1, "phone"],
  [320, 1, 1, "phone"],
] as const) {
  test(`the product at ${width}px keeps screenshots and markers visible and links to the model list`, async ({
    page,
  }, info) => {
    await page.setViewportSize({ width, height: 844 });
    await page.emulateMedia({ colorScheme: "light" });
    await page.goto("/");
    await page.evaluate(() => document.fonts.ready);
    const main = page.getByRole("main");
    await expectFourCards(main.locator(".jobs article"), jobColumns);
    await expectFourCards(main.locator(".apps article"), appColumns);
    await expect(main.locator("p#settings")).toBeVisible();
    await expect(main.locator("#prism3d")).toHaveCSS("border-top-style", beta ? "solid" : "dashed");
    await expect(main.locator("#prism3d #production .coming-soon")).toBeVisible();
    await expect(main.locator("#slice .screen, #model .screen")).toHaveCount(0);
    await expect(main.locator("#slice .coming-soon, #model .coming-soon")).toHaveCount(2);
    const markers = main.locator(".coming-soon");
    await expect(markers).toHaveCount(publishedGuides ? 5 : beta ? 4 : 10);
    for (const marker of await markers.all()) await expect(marker).toBeVisible();
    for (const colorScheme of ["light", "dark"] as const) {
      await page.emulateMedia({ colorScheme });
      await expect(page.locator("html")).toHaveAttribute("data-color-scheme", colorScheme);
      const images = main.getByRole("img");
      await expect(images).toHaveCount(3);
      for (const [index, screen] of ["printers", "detail", "spools"].entries()) {
        const image = images.nth(index);
        await image.scrollIntoViewIfNeeded();
        // Fractional aspect-ratio pixels can round at the clipped edge of a frame.
        await expect(image).toBeInViewport({ ratio: 0.99 });
        await expect(image).toHaveAccessibleName(/\S/);
        const asset = await image.evaluate(async (img: HTMLImageElement) => {
          await img.decode();
          return new URL(img.currentSrc).pathname.split("/").at(-1)?.split(".")[0];
        });
        expect(asset).toBe(`${screen}-${capture}-${colorScheme}`);
      }
      expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(width);
      await page.screenshot({ path: info.outputPath(`${colorScheme}.png`), fullPage: true });
    }
    await main.getByRole("link", { name: "Models and what has been tested" }).press("Enter");
    await expect(page).toHaveURL("/docs/printers/supported/");
    const connections = page.getByRole("table");
    await expect(connections.getByRole("link", { name: "Prusa Connect" })).toHaveAttribute(
      "href",
      "/docs/printers/connect/#use-prusa-connect",
    );
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(width);
  });
}

test("a Klipper model search leads to the Moonraker connection instructions", async ({ page }) => {
  await page.goto("/docs/search/?q=Sovol+SV08");
  await page.getByRole("main").locator('a[href^="/docs/printers/supported/"]').click();
  await page.getByRole("table").getByRole("link", { name: "Moonraker" }).click();
  await expect(page.locator("h3:target")).toHaveId("klipper-moonraker");
});

for (const width of [1440, 320]) {
  test(`at ${width}px searching for a library label leads to its preview and the spool's home`, async ({ page }) => {
    await page.setViewportSize({ width, height: 844 });
    await page.goto("/docs/search/?q=library+label");
    await page.getByRole("main").locator('a[href^="/docs/filament/labels/"]').press("Enter");
    const article = page.getByRole("article");
    const preview = article.getByRole("figure").getByRole("img");
    await expect(preview).toHaveAccessibleName(/\S/);
    await preview.evaluate((image: HTMLImageElement) => image.decode());
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(width);
    await article.locator('a[href="/docs/filament/places/#move-a-spool"]').press("Enter");
    await expect(article.locator("h2:target")).toHaveId("move-a-spool");
  });
}

test("the product calls to action lead to published docs and only offer installation from beta", async ({ page }) => {
  await page.goto("/");
  const main = page.getByRole("main");
  const install = main.getByRole("link", { name: "Open the install guide" });
  if (beta) {
    await install.press("Enter");
    await expect(page).toHaveURL("/docs/install/");
    await expect(page.locator("#home-assistant .coming-soon")).toBeVisible();
    await page.goBack();
  } else {
    await expect(install).toHaveCount(0);
    await expect(page.locator("#install .coming-soon")).toBeVisible();
  }
  await main.getByRole("link", { name: "Read the docs" }).press("Enter");
  await expect(page).toHaveURL("/docs/help/workshop/");
});

test("the narrowest desktop layout fits the header and follows an explicit theme override", async ({ page }) => {
  await page.setViewportSize({ width: 864, height: 900 });
  await page.emulateMedia({ colorScheme: "light" });
  await page.goto("/");
  const header = page.getByRole("banner");
  await header.getByRole("button", { name: "Dark" }).click();
  await expect(page.locator(".hero picture[data-scheme=dark] img")).toBeVisible();
  await expect(page.locator(".hero picture[data-scheme=light] img")).toBeHidden();
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(864);
  await expect(header).toHaveCSS("height", "69px");
});

for (const width of [1440, 390]) {
  test(`a locked-out Admin can find recovery and check the sign-in address in Docs at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 844 });
    await page.goto("/docs/help/workshop/");
    if (width === 390) await page.locator(".phone-sections > summary").click();
    const query = page.getByRole("searchbox");
    await query.fill("recover-admin");
    await query.press("Enter");
    const recovery = page.locator('.results a[href="/docs/help/regain-access/#when-no-admin-can-sign-in"]');
    await expect(recovery).toBeVisible();
    await recovery.click();
    await expect(page.locator("h2:target")).toHaveId("when-no-admin-can-sign-in");
    await expect(page.getByRole("article").locator("pre")).toBeVisible();
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(width);
    await page.getByRole("article").locator('a[href="/docs/help/https-address/"]').click();
    await expect(page).toHaveURL("/docs/help/https-address/");
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(width);
  });
}

test("the desktop header remembers overrides, follows System live and marks the current area", async ({ page }) => {
  await page.emulateMedia({ colorScheme: "dark" });
  await page.goto("/");
  const root = page.locator("html");
  const header = page.getByRole("banner");
  await page.setViewportSize({ width: 1060, height: 900 });
  await page.evaluate(() => document.fonts.ready);
  const system = header.getByRole("button", { name: "System" });
  expect(
    await system.evaluate((button) => {
      const label = document.createRange();
      label.selectNodeContents(button);
      return label.getClientRects().length;
    }),
  ).toBe(1);
  await expect(header.locator("[aria-current]")).toHaveAttribute("href", "/");
  await expect(header.getByRole("link", { name: "GitHub" })).toHaveAttribute(
    "href",
    "https://github.com/prism3d-app/prism3d",
  );
  await expect(header.getByRole("button", { name: "System" })).toHaveAttribute("aria-pressed", "true");
  await expect(root).toHaveAttribute("data-color-scheme", "dark");
  await header.getByRole("button", { name: "Light" }).click();
  await header.getByRole("link", { name: "Developers" }).click();
  await expect(header.locator("[aria-current]")).toHaveAttribute("href", "/developers/");
  await expect(root).toHaveAttribute("data-color-scheme", "light");
  await header.getByRole("button", { name: "System" }).click();
  await expect(root).toHaveAttribute("data-color-scheme", "dark");
  await page.emulateMedia({ colorScheme: "light" });
  await expect(root).toHaveAttribute("data-color-scheme", "light");
});

test("the phone menu contains focus, keeps theme changes open and restores focus after dismissal", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto("/docs/help/workshop/");
  const trigger = page.getByRole("button", { name: "Menu" });
  await trigger.press("Enter");
  const menu = page.getByRole("dialog");
  await expect(menu.getByRole("link", { name: "Product" })).toBeFocused();
  await expect(menu.locator("[aria-current]")).toHaveAttribute("href", "/docs/help/workshop/");
  await menu.getByRole("button", { name: "Dark" }).click();
  await expect(menu).toBeVisible();
  await expect(page.locator("html")).toHaveAttribute("data-color-scheme", "dark");
  await page.keyboard.press("Escape");
  await expect(trigger).toBeFocused();
  await trigger.click();
  await menu.getByRole("link", { name: "Developers" }).click();
  await expect(page).toHaveURL("/developers/");
  await expect(menu).toBeHidden();
});

for (const width of [1440, 390]) {
  test(`at ${width}px Docs groups toggle independently and open on the current page`, async ({ page }, info) => {
    await page.setViewportSize({ width, height: 844 });
    await page.goto("/docs/install/filament/");
    const menu = page.locator(".phone-sections > summary");
    if (width === 390) await menu.press("Enter");
    const nav = page.getByRole("navigation", { name: "Documentation" });
    const install = nav.locator('a[href="/docs/install/"]');
    const connect = nav.locator('a[href="/docs/printers/connect/"]');
    await expect(install).toHaveAttribute("aria-current", "page");
    await expect(install).toBeVisible();
    await expect(connect).toBeHidden();
    await page.screenshot({ path: info.outputPath("install-navigation.png") });

    const general = nav.getByText("General", { exact: true });
    await nav.getByText("Printers", { exact: true }).click();
    await expect(connect).toBeVisible();
    await expect(install).toBeVisible();
    await general.press("Space");
    await expect(install).toBeHidden();
    await expect(nav.getByRole("searchbox")).toBeVisible();
    await general.press("Enter");
    await expect(install).toBeVisible();
    await expect(install).toHaveAttribute("aria-current", "page");

    await connect.press("Enter");
    await expect(page).toHaveURL("/docs/printers/connect/");
    if (width === 390) await menu.press("Enter");
    await expect(connect).toHaveAttribute("aria-current", "page");
    await expect(connect).toBeVisible();
    await expect(install).toBeHidden();
  });

  test(`at ${width}px keyboard search opens the matching section without a remote service`, async ({
    page,
    baseURL,
  }) => {
    const origins = new Set<string>();
    page.on("request", (request) => origins.add(new URL(request.url()).origin));
    await page.setViewportSize({ width, height: 844 });
    await page.goto("/docs/help/workshop/");
    if (width === 390) {
      await expect(page.getByRole("searchbox")).toBeHidden();
      await page.locator(".phone-sections > summary").press("Enter");
    }
    await expect(page.getByRole("navigation", { name: "Documentation" })).toBeVisible();
    const query = page.getByRole("searchbox");
    await query.fill("offline");
    await query.press("Enter");
    await expect(query).toHaveValue("offline");
    const links = page.getByRole("main").getByRole("link");
    const match = links.and(page.locator('[href="/docs/printers/fleet/#check-an-offline-printer"]'));
    await expect(match).toBeVisible();
    await expect(match.locator("h2")).not.toBeEmpty();
    await expect(match.locator("small")).not.toBeEmpty();
    await match.press("Enter");
    await expect(page.locator("h2:target")).toHaveId("check-an-offline-printer");
    expect([...origins]).toEqual([baseURL]);
    expect(await page.evaluate(() => document.body.scrollWidth)).toBe(width);
  });
}

for (const width of [1440, 390]) {
  test(`at ${width}px Production search leads to the running print guide`, async ({ page }) => {
    await page.setViewportSize({ width, height: 844 });
    await page.goto("/docs/search/?q=production");
    await page.getByRole("main").locator('a[href^="/docs/production/availability/"]').click();
    const article = page.getByRole("article");
    await expect(article.getByRole("link")).toHaveAttribute("href", "/docs/printers/monitor/");
    await article.getByRole("link").click();
    await expect(page).toHaveURL("/docs/printers/monitor/");
    await expect(article.getByRole("figure")).toBeVisible();
  });
}

test("the printer reference leads to setup and a readable job card on a phone", async ({ page }) => {
  await page.setViewportSize({ width: 320, height: 740 });
  await page.goto("/docs/printers/supported/");
  const article = page.getByRole("article");
  await article.locator('a[href="/docs/printers/connect/"]').click();
  await article.locator('a[href="/docs/printers/monitor/"]').click();
  const card = article.getByRole("figure").getByRole("img");
  await expect(card).toHaveAccessibleName(/\S/);
  await card.evaluate((image: HTMLImageElement) => image.decode());
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(320);
});

test("a failed local index load can recover to no matches, then find developer pages", async ({ page }) => {
  await page.route("**/pagefind/pagefind.js", (route) => route.abort(), { times: 1 });
  await page.goto("/docs/search/?q=developers");
  await expect(page.getByRole("alert")).toBeVisible();
  const query = page.getByRole("searchbox");
  await query.fill("zxqbvqqx");
  await query.press("Enter");
  await expect(page.locator(".results > p")).toBeVisible();
  await expect(page.locator(".results a")).toHaveCount(0);
  await query.fill("developers");
  await query.press("Enter");
  await expect(page.locator('.results a[href="/developers/"]')).toBeVisible();
});

for (const width of [1440, 390]) {
  test(`Projects search at ${width}px leads from a revision map to a personal reference`, async ({ page }) => {
    await page.setViewportSize({ width, height: 844 });
    await page.goto("/docs/projects/find-project/");
    if (width === 390) await page.locator(".phone-sections > summary").press("Enter");
    const search = page.getByRole("searchbox");
    await search.fill("branched");
    await search.press("Enter");
    await page.locator('.results a[href="/docs/projects/revisions/#read-the-revision-map"]').click();
    await expect(page.locator("h2:target")).toHaveId("read-the-revision-map");
    const article = page.getByRole("article");
    const map = article.getByRole("figure").getByRole("img");
    await map.evaluate((image: HTMLImageElement) => image.decode());
    await expect(map).toBeInViewport({ ratio: 1 });
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(width);
    await article.locator('a[href="/docs/projects/my-designs/"]').click();
    await expect(page).toHaveURL("/docs/projects/my-designs/");
  });
}

for (const width of [1440, 390]) {
  test(`Install tabs at ${width}px open distinct pages and offer only published commands`, async ({ page }) => {
    await page.setViewportSize({ width, height: 844 });
    // Do not read or replace a developer's clipboard during the local rehearsal.
    await page.addInitScript(() => {
      let text = "";
      Object.defineProperty(navigator, "clipboard", {
        value: {
          async writeText(value: string) {
            text = value;
          },
          async readText() {
            return text;
          },
        },
      });
    });
    await page.goto("/docs/install/");
    const tabs = page.getByRole("navigation", { name: "Install product" });
    await expect(tabs.getByRole("link")).toHaveCount(4);
    for (const path of [
      "/docs/install/filament/",
      "/docs/install/printers/",
      "/docs/install/projects/",
      "/docs/install/",
    ]) {
      await tabs.locator(`a[href="${path}"]`).press("Enter");
      await expect(page).toHaveURL(path);
      await expect(tabs.locator("[aria-current]")).toHaveAttribute("href", path);
      const available = publishedGuides && ["/docs/install/filament/", "/docs/install/"].includes(path);
      await expect(page.locator("article a[href*='github.com']")).toHaveCount(0);
      await expect(page.locator("article pre")).toHaveCount(available ? 3 : 0);
      await expect(page.locator("#home-assistant .coming-soon")).toBeVisible();
      if (available) {
        for (const block of await page.locator("article figure").all()) {
          await block.getByRole("button", { name: "Copy" }).press("Enter");
          const text = await block.locator("code").textContent();
          await expect.poll(() => page.evaluate(() => navigator.clipboard.readText())).toBe(text);
        }
      }
      expect(await page.evaluate(() => document.body.scrollWidth)).toBe(width);
    }
  });
}

test("Install keeps narrow product labels intact and scrolls only the tab row", async ({ page }) => {
  await page.setViewportSize({ width: 320, height: 740 });
  await page.goto("/docs/install/");
  const tabs = page.getByRole("navigation", { name: "Install product" });
  await page.evaluate(() => document.fonts.ready);
  expect(await tabs.evaluate((row) => row.scrollWidth > row.clientWidth)).toBe(true);
  const projects = tabs.getByRole("link", { name: "Projects by Prism3D" });
  await projects.focus();
  await expect(projects).toBeInViewport({ ratio: 1 });
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(320);
});

for (const width of [1440, 390]) {
  test(`Library settings at ${width}px explain protected history and link to the revision map`, async ({ page }) => {
    await page.setViewportSize({ width, height: 844 });
    await page.goto("/docs/search/?q=retention");
    const main = page.getByRole("main");
    await main.locator('a[href="/docs/projects/project-configuration/#protected-history"]').press("Enter");
    await expect(page.locator("h2:target")).toHaveId("protected-history");
    await main.getByRole("article").locator('a[href="/docs/projects/revisions/#read-the-revision-map"]').click();
    await expect(page.locator("h2:target")).toHaveId("read-the-revision-map");
    expect(await page.evaluate(() => document.body.scrollWidth)).toBe(width);
  });

  test(`at ${width}px overlay settings search leads to the link recovery instructions`, async ({ page }) => {
    await page.setViewportSize({ width, height: 844 });
    await page.goto("/docs/search/?q=OBS");
    await page.getByRole("main").locator('a[href^="/docs/printers/streaming-overlays/"]').first().press("Enter");
    const article = page.getByRole("article");
    await article.locator('a[href="/docs/printers/overlay-browser-source/"]').press("Enter");
    await article.locator('a[href="/docs/printers/overlay-tokens/"]').press("Enter");
    await expect(page).toHaveURL("/docs/printers/overlay-tokens/");
    expect(await page.evaluate(() => document.body.scrollWidth)).toBe(width);
  });

  test(`Settings search at ${width}px reaches the network card and its sign-in guidance`, async ({ page }) => {
    await page.setViewportSize({ width, height: 844 });
    await page.goto("/docs/search/?q=proxies");
    const main = page.getByRole("main");
    await main.locator('a[href="/docs/settings/network/#trusted-proxies"]').press("Enter");
    await expect(page.locator("h2:target")).toHaveId("trusted-proxies");
    await main.getByRole("article").locator('a[href="/docs/settings/sign-in/"]').press("Enter");
    await expect(page).toHaveURL("/docs/settings/sign-in/");
    await main.getByRole("article").locator('a[href="/docs/settings/people/"]').press("Enter");
    await expect(page).toHaveURL("/docs/settings/people/");
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(width);
  });
}
