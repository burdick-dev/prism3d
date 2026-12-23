import { expect, test } from "bun:test";
import { render, screen } from "../../__tests__/as-admin";
import { fakeApi } from "../../__tests__/fake-api";
import { ProjectsApp } from "../app";
import { openProject, project, ready, scan } from "./directory-fixtures";

const button = { name: "Revision policies" };

test("a writer still reviews changes in Files without a policy editor", async () => {
  const { api } = openProject({ body: ready });
  const binding = { generation: 5, location_revision: "1" };
  api.route(`POST ${scan}`, { body: { ...binding, changes: [] } });
  await screen.findByText("No external changes.");
  expect(screen.getByRole("button", { name: "Scan again" })).toBeTruthy();
  expect(screen.queryByRole("button", button)).toBeNull();
});

test("the Library list does not offer a policy editor", async () => {
  window.history.replaceState(null, "", "/projects/library");
  fakeApi({ "GET /api/projects/library": { body: { storage_configured: true, projects: [project] } } });
  render(<ProjectsApp />);
  expect(await screen.findByRole("link", { name: "Desk bracket" })).toBeTruthy();
  expect(screen.queryByRole("button", button)).toBeNull();
});
