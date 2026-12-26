import { expect } from "@playwright/test";
import { ownerRows, projects, storage } from "./owner-database";
import { test } from "./owner-session";
import { importClip } from "./projects-owner-files";

// No transition: this scenario needs durable approvals, not a second drive
// or a race against a scheduled worker.
test("Library approval survives a reload and withdrawal clears both owner records", async ({ page }) => {
  const admin = "/api/projects/storage/admin";
  const catalog = await page.request.get(admin);
  expect(catalog.status()).toBe(200);
  const { projects: defaults } = await catalog.json();
  const setup = await page.request.put(admin, {
    data: {
      action: "save_policy",
      id: null,
      revision: null,
      name: "Keep clamp here",
      initial_id: defaults.default_id,
      transition: null,
    },
  });
  expect(setup.status()).toBe(204);
  await importClip(page, "placement.3mf", "Clip to place");
  const project = new URL(page.url()).pathname.split("/").at(-1);
  const id = project?.replaceAll("-", "");
  const receipts = () =>
    ownerRows(
      projects,
      (uuid) => `select ${uuid("project_id")} as project, ${uuid("operation_id")} as operation from project_tier_moves`,
    );
  const assignments = () =>
    ownerRows(
      storage,
      (uuid) =>
        `select ${uuid("subject_id")} as project, ${uuid("revision")} as operation from storage_policy_assignments`,
    );
  const open = page.getByRole("button", { name: "Placement", exact: true });
  await open.click();
  await page.getByRole("button", { name: "Choose policy" }).click();
  await page.getByRole("button", { name: /Keep clamp here/ }).click();
  const card = page.locator("[data-placement]");
  await expect(card).toHaveAttribute("data-placement", "stay");
  const selection = expect.objectContaining({ project: id });
  expect(assignments()).not.toContainEqual(selection);
  expect(receipts()).not.toContainEqual(selection);
  await page.getByRole("button", { name: "Approve placement" }).click();
  await expect(card).toHaveAttribute("data-placement", "approved");
  await page.reload();
  await open.click();
  await expect(card).toHaveAttribute("data-placement", "approved");
  const status = await page.request.get(`/api/projects/library/${project}/placement`);
  expect(status.status()).toBe(200);
  const { assignment } = await status.json();
  const operation = assignment.operation.replaceAll("-", "");
  expect(assignments()).toContainEqual({ project: id, operation });
  expect(receipts()).toContainEqual({ project: id, operation });
  await page.getByRole("button", { name: "Withdraw approval" }).click();
  await page.getByRole("button", { name: "Confirm withdrawal" }).click();
  await expect(card).toHaveAttribute("data-placement", "none");
  expect(assignments()).not.toContainEqual(selection);
  expect(receipts()).not.toContainEqual(selection);
});
