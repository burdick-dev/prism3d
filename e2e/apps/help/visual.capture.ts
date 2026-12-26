import { expect, type Page, test } from "@playwright/test";
import type { HelpIndexEntry } from "../../../shared/web/src/help/publication";
import { capture, fixedWorkshop } from "../../visual";

fixedWorkshop();

const root = "apps/help/web/src/elements/page";
const navigation = [
  `${root}/library.ts`,
  `${root}/catalog.ts`,
  `${root}/navigation.css`,
  "shared/web/document.css",
  "shared/web/field.css",
];
const content = [`${root}/library.ts`, `${root}/catalog.ts`, `${root}/page.css`, "shared/web/document.css"];

// Help text is edited more often than its styles, so only the published page IDs come from the tree.
const article = `<p>Find <strong>printers</strong>, filament and <a href="https://example.test" data-external>projects</a>.</p>
<h2 id="open">Open an app</h2>
<p>Check <a data-help="help.workshop" data-section="apps">installed apps</a> or
<a data-help="help.troubleshooting">troubleshoot a missing destination</a>.</p>
<ul><li>Use the sidebar.</li><li>Run <code>prism3d</code> first.</li></ul>
<aside data-callout="note"><p data-callout-label>Note</p><p>A phone has a menu instead.</p></aside>
<pre><code>docker compose up</code></pre>
<h3 id="apps">Installed apps</h3>
<table><thead><tr><th>App</th><th>Keeps</th></tr></thead><tbody><tr><td>Filament</td><td>Spools</td></tr></tbody></table>`;

async function publish(page: Page) {
  await page.route("**/api/session/permissions", (route) => route.fulfill({ json: { role: "guest" } }));
  await page.route("**/help/index.json", async (route) => {
    const response = await route.fetch();
    const entries: HelpIndexEntry[] = await response.json();
    await route.fulfill({ json: entries.map(({ id }, i) => ({ id, title: `Help page ${i + 1}`, text: "" })) });
  });
  await page.route("**/help/help.workshop/index.html", (route) =>
    route.fulfill({ contentType: "text/html", body: article }),
  );
}

test("capture the Help contents", async ({ page }, info) => {
  await publish(page);
  await page.goto("/help");
  const group = page.getByRole("region", { name: "General" });
  await expect(group.getByRole("link", { name: "Help page 1", exact: true })).toBeVisible();
  const contents = page.getByRole("navigation", { name: "Help contents" });
  await capture(page, info, "help", {
    search: { locator: page.getByRole("searchbox", { name: "Search help" }), sources: navigation },
    contents: { locator: contents, sources: navigation },
    "contents-group": { locator: contents.getByText("General", { exact: true }), sources: navigation },
    group: { locator: group, sources: content },
    "group-title": { locator: group.getByRole("heading"), sources: content },
    "group-link": { locator: group.getByRole("link", { name: "Help page 1", exact: true }), sources: content },
  });
});

test("capture an article with each kind of block", async ({ page }, info) => {
  await publish(page);
  await page.goto("/help/help/workshop");
  const reader = page.getByRole("article");
  await expect(reader.getByRole("heading", { name: "Installed apps" })).toBeVisible();
  const sources = ["apps/help/web/src/reader/article.ts", "shared/web/help-article.css", "shared/web/document.css"];
  const links = [...sources, "apps/help/web/src/reader/links.ts", "shared/web/links.css", "shared/web/chip.css"];
  await capture(page, info, "help-article", {
    "current-topic": {
      locator: page.getByRole("navigation", { name: "Help contents" }).locator("[aria-current=page]"),
      sources: navigation,
    },
    "back-link": { locator: page.getByRole("link", { name: "‹ General" }), sources: navigation },
    "section-jump": { locator: reader.getByRole("link", { name: "installed apps" }), sources: links },
    "external-link": { locator: reader.getByRole("link", { name: "projects" }), sources: links },
    article: { locator: reader, sources },
    "article-title": { locator: reader.getByRole("heading", { level: 1 }), sources },
    "section-title": { locator: reader.getByRole("heading", { level: 2 }), sources },
    callout: { locator: reader.getByRole("note"), sources },
    "code-block": { locator: reader.locator("pre"), sources },
    table: { locator: reader.getByRole("table"), sources },
  });
});
