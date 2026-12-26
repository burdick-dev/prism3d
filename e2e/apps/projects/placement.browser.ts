import { expect } from "@playwright/test";
import type { Assessment, Policy, Status } from "../../../apps/projects/web/src/elements/project-detail/placement/api";
import type { Project } from "../../../apps/projects/web/src/screen/library";
import { answerRead, libraryApi, test } from "./fixtures";

const detail = `${libraryApi}/clamp`;
const path = `${detail}/placement`;
const record: Project = {
  id: "clamp",
  title: "Bench clamp",
  source_url: null,
  creator: null,
  license: null,
  file_name: "clamp.step",
  original: { file_name: "clamp.step", size: 64, sha256: "a".repeat(64) },
  revision_id: "initial",
  location_id: "workshop",
  location_name: "Workshop Library",
  location_revision: "one",
  can_move: true,
};
const current = { id: "workshop", name: "Workshop Library", revision: "one", available: true };
const destination = { ...current, id: "archive", name: "Workshop archive" };
const rule: Policy = {
  id: "first",
  name: "Local first",
  revision: "00000000-0000-4000-8000-000000000003",
  transition: { destination, trigger: "age_ns", value: "2592000000000000" },
};
const offline: Policy = {
  ...rule,
  id: "cold",
  name: "Cold tier",
  transition: { destination: { ...destination, available: false }, trigger: "age_ns", value: "1" },
};
const initial: Status = {
  current,
  location_revision: "one",
  policies: [offline, rule],
  assignment: null,
  receipt: null,
};
const estimate: Assessment = {
  current,
  rule,
  latest_save: "2026-04-03T13:12:11Z",
  review: "approval-for-all-inputs",
  impact: { kind: "would_move", versions: 12, charge_bytes: "3435973837" },
};

for (const width of [1280, 390]) {
  test(`a Member can review by keyboard and Escape returns to Placement without approval at ${width}px`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 844 });
    await answerRead(page, detail, record);
    await page.route(`**${detail}/working-directory`, (route) => route.fulfill({ status: 404 }));
    const decisions: unknown[] = [];
    await page.route(`**${path}`, (route) => {
      if (route.request().method() === "GET") return route.fulfill({ json: initial });
      decisions.push(route.request().postDataJSON());
      return route.fulfill({ json: estimate });
    });
    await page.goto("/library/clamp");
    const open = page.getByRole("button", { name: "Placement" });
    await open.press("Enter");
    const card = page.getByRole("region");
    await expect(card).toHaveAttribute("data-placement", "none");
    await expect(card.getByRole("heading")).toBeFocused();
    await page.keyboard.press("Tab");
    await expect(page.getByRole("button", { name: "Choose policy" })).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(page.getByRole("button", { name: /Cold tier/ })).toBeDisabled();
    await page.keyboard.press("Tab");
    await expect(page.getByRole("button", { name: /Local first/ })).toBeFocused();
    expect(decisions).toEqual([]);
    await page.keyboard.press("Enter");
    await expect(card).toHaveAttribute("data-placement", "would_move");
    await expect(card.getByRole("heading")).toBeFocused();
    await expect(card.getByRole("status")).toHaveAttribute("data-versions", "12");
    await expect(card.getByRole("status")).toHaveAttribute("data-bytes", "3435973837");
    expect(await card.evaluate((node) => node.scrollWidth - node.clientWidth)).toBeLessThanOrEqual(0);
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(width);
    await page.keyboard.press("Tab");
    await expect(page.getByRole("button", { name: "Approve placement" })).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(open).toBeFocused();
    await expect(page.getByRole("button", { name: "Move project" })).toBeEnabled();
    expect(decisions).toEqual([
      {
        action: "preview",
        choice: { location_revision: "one", previous: null, policy_id: "first", policy_revision: rule.revision },
      },
    ]);
  });
}
