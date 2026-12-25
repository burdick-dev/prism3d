import { afterEach, expect, jest, spyOn, test } from "bun:test";
import { fireEvent, waitFor, within } from "@testing-library/dom";
import { cleanupProjectsFixture, member } from "../../../screen/__tests__/fixture";
import { detail, fixture, project } from "./fixture";

afterEach(cleanupProjectsFixture);

test("a legacy project's ingress links keep the original, rebuild, and private design handoff distinct", async () => {
  const { file_count: _, ...legacy } = project;
  const { ui, sent } = fixture({
    record: legacy,
    ingressPath: "/prefix",
    routes: {
      [`GET /prefix${detail}/cover`]: { status: 404 },
    },
  });
  const original = await ui.findByRole("link", { name: "Download original" });
  expect(original.getAttribute("href")).toBe(`/prefix${detail}/revisions/import/original`);
  expect(ui.getByRole("link", { name: "Download 3MF" }).getAttribute("href")).toBe(
    `/prefix${detail}/revisions/import/download`,
  );
  expect(ui.getByRole("link", { name: "Add to My Designs" }).getAttribute("href")).toBe(
    "/prefix/workspace?add=bracket",
  );
  expect(sent("GET", `/prefix${detail}/files`)).toHaveLength(0);
});

test("a broken embedded image falls back only to the saved discovery preview", async () => {
  const { ui } = fixture({
    record: {
      ...project,
      details: { has_cover: true },
      discovery: { thumbnail_url: "https://imgs.search.brave.com/review.png" },
    },
  });
  const cover = await ui.findByRole("img", { name: "Cover for Desk bracket" });
  expect(cover.getAttribute("src")).toBe(`${detail}/cover`);
  fireEvent.error(cover);
  await waitFor(() =>
    expect(ui.getByRole("img", { name: "Cover for Desk bracket" }).getAttribute("src")).toBe(
      "https://imgs.search.brave.com/review.png",
    ),
  );
  fireEvent.error(ui.getByRole("img", { name: "Cover for Desk bracket" }));
  await waitFor(() => expect(ui.queryByRole("img", { name: "Cover for Desk bracket" }) === null).toBe(true));
});

test("the exact requested route remains in the signed-out return link", async () => {
  const { ui, runtime } = fixture({ path: "/library/bracket#revision-wide" });
  runtime.setSession(null);
  const signIn = await ui.findByRole("link", { name: "Sign in" });
  const href = new URL(signIn.getAttribute("href") ?? "", document.location.origin);
  expect(href.searchParams.get("next")).toBe("/library/bracket#revision-wide");
  expect(ui.queryByRole("link", { name: "Download original" })).toBeNull();
});

test("a refused refresh withdraws the saved project's details for the new profile", async () => {
  const { route, runtime, ui } = fixture();
  await ui.findByRole("heading", { name: project.title });
  route(`GET ${detail}`, { status: 404 });
  runtime.setSession({
    ...member,
    access: { role: "member", profile: "different-person", version: 1, printer_ids: null },
  });
  expect((await ui.findByRole("alert")).getAttribute("data-error")).toBe("project_not_found");
  expect(ui.queryByRole("heading", { name: project.title })).toBeNull();
  expect(ui.queryByRole("link", { name: "Download original" })).toBeNull();
});

test("a late read for the former project cannot replace the current record", async () => {
  const held = Promise.withResolvers<{ body: typeof project }>();
  let started = false;
  const secondId = "other";
  const next = { ...project, id: secondId, title: "Cable guide" };
  const { root, ui } = fixture({
    routes: {
      [`GET ${detail}`]: () => {
        started = true;
        return held.promise;
      },
      [`GET /api/projects/library/${secondId}`]: { body: next },
    },
  });
  await waitFor(() => expect(started).toBe(true));
  root.setAttribute("project-id", secondId);
  await ui.findByRole("heading", { name: next.title });
  held.resolve({ body: project });
  await root.updateComplete;
  expect(ui.queryByRole("heading", { name: project.title })).toBeNull();
});

test("a temporary detail error offers a retry in place", async () => {
  const { ui, route } = fixture({ routes: { [`GET ${detail}`]: { status: 503 } } });
  expect((await ui.findByRole("alert")).getAttribute("data-error")).toBe("load_failed");
  route(`GET ${detail}`, { body: project });
  fireEvent.click(ui.getByRole("button", { name: "Try again" }));
  await ui.findByRole("heading", { name: project.title });
  expect(ui.queryByRole("alert")).toBeNull();
});

test("the original digest can be copied before the delayed cover metadata is available", async () => {
  const { ui } = fixture({ record: { ...project, details_pending: true } });
  const initial = within(await ui.findByRole("region", { name: "Files" }));
  fireEvent.click(initial.getByText("SHA-256"));
  fireEvent.click(initial.getByRole("button", { name: "Copy SHA-256" }));
  await waitFor(() => expect(initial.getByRole("status").getAttribute("data-state")).toBe("copied"));
  expect(await navigator.clipboard.readText()).toBe("a".repeat(64));
});

test("when clipboard access is denied the original digest remains available to select manually", async () => {
  const clipboard = spyOn(navigator.clipboard, "writeText").mockRejectedValueOnce(
    new DOMException("Denied", "NotAllowedError"),
  );
  try {
    const { ui } = fixture();
    const initial = within(await ui.findByRole("region", { name: "Files" }));
    fireEvent.click(initial.getByText("SHA-256"));
    fireEvent.click(initial.getByRole("button", { name: "Copy SHA-256" }));
    await waitFor(() => expect(initial.getByRole("status").getAttribute("data-state")).toBe("failed"));
    expect(initial.getByText("a".repeat(64)).textContent).toBe("a".repeat(64));
  } finally {
    clipboard.mockRestore();
  }
});

test("a pending project cover appears on the next verified read and stops polling once ready", async () => {
  const first = Promise.withResolvers<{ body: unknown }>();
  const { ui, root, route, sent } = fixture({ routes: { [`GET ${detail}`]: () => first.promise } });
  jest.useFakeTimers();
  try {
    first.resolve({ body: { ...project, details_pending: true } });
    await ui.findByRole("heading", { name: project.title });
    expect(ui.queryByRole("img", { name: "Cover for Desk bracket" })).toBeNull();
    route(`GET ${detail}`, { body: { ...project, details_pending: false, details: { has_cover: true } } });
    jest.advanceTimersByTime(1500);
    const image = await ui.findByRole("img", { name: "Cover for Desk bracket" });
    expect(image.getAttribute("src")).toBe(`${detail}/cover`);
    await root.updateComplete;
    jest.advanceTimersByTime(6000);
    expect(sent("GET", detail)).toHaveLength(2);
  } finally {
    jest.useRealTimers();
  }
});
