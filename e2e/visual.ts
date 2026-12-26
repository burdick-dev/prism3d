import { mkdir, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { type Locator, type Page, type TestInfo, test } from "@playwright/test";
import { required } from "./required";

interface Target {
  readonly locator: Locator;
  readonly sources: readonly string[];
}

export function fixedWorkshop() {
  test.beforeEach(async ({ page, baseURL }) => {
    await page.clock.setFixedTime(new Date("2026-01-02T15:00:00Z"));
    await page.route("**/*", (route) =>
      new URL(route.request().url()).origin === baseURL ? route.fallback() : route.abort(),
    );
  });
}

async function settle(page: Page) {
  await page.addStyleTag({
    content: "*, *::before, *::after { animation: none !important; transition: none !important; }",
  });
  await page.evaluate(async () => {
    const faces = await document.fonts.load('16px "Figtree Variable"');
    if (!faces.length) throw new Error("Missing bundled Figtree");
    await document.fonts.ready;
    // Font metrics can repack the card columns via ResizeObserver before the next paint.
    await new Promise<void>((done) => requestAnimationFrame(() => requestAnimationFrame(() => done())));
  });
}

async function measure(locator: Locator) {
  if ((await locator.count()) === 0) return null;
  return locator.evaluate((element) => {
    const style = getComputedStyle(element);
    const { x, y, width, height } = element.getBoundingClientRect();
    return {
      x: `${x}px`,
      y: `${y}px`,
      width: `${width}px`,
      height: `${height}px`,
      display: style.display,
      padding: style.padding,
      margin: style.margin,
      gap: style.gap,
      color: style.color,
      "background-color": style.backgroundColor,
      "border-color": style.borderColor,
      "border-style": style.borderStyle,
      "border-width": style.borderWidth,
      "border-radius": style.borderRadius,
      "box-shadow": style.boxShadow,
      opacity: style.opacity,
      "font-family": style.fontFamily,
      "font-size": style.fontSize,
      "font-weight": style.fontWeight,
      "letter-spacing": style.letterSpacing,
      "line-height": style.lineHeight,
    };
  });
}

/** The screen is a name from SCREENS in tools/e2e/visual.py, which looks for both files. */
export async function capture(page: Page, info: TestInfo, screen: string, targets: Readonly<Record<string, Target>>) {
  await settle(page);
  const record = Object.fromEntries(
    await Promise.all(
      Object.entries(targets).map(async ([id, { locator, sources }]) => {
        return [id, { sources, properties: await measure(locator) }] as const;
      }),
    ),
  );
  // Playwright empties its own output directory, so an app's captures are kept outside it.
  const folder = join(required(process.env["PRISM3D_VISUAL_CAPTURES"], "capture directory"), screen);
  await mkdir(folder, { recursive: true });
  const file = join(folder, info.project.name);
  await page.screenshot({ path: `${file}.png`, fullPage: true, animations: "disabled", caret: "hide" });
  await writeFile(`${file}.json`, JSON.stringify(record, null, 2));
}
