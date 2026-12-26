import { afterEach, expect, test } from "bun:test";
import { screen, within } from "@testing-library/dom";
import type { Build } from "../frame/sidebar-about";
import "../frame/frame";

let frame: HTMLElement | undefined;

afterEach(() => frame?.remove());

async function openAbout(build: Build) {
  const mounted = document.createElement("prism3d-frame");
  mounted.build = build;
  frame = mounted;
  document.body.append(mounted);
  await mounted.updateComplete;
  screen.getByRole("button", { name: "About Prism3D" }).click();
  await mounted.updateComplete;
  const panel = screen.getByRole("region", { name: "About Prism3D" });
  const about = within(panel);
  return { mounted, about, links: about.getAllByRole("link") };
}

test("Escape on a GitHub link closes About without leaving the workshop", async () => {
  const { mounted, about } = await openAbout({ published: true });
  const notes = about.getByRole("link", { name: /Release notes/ });
  notes.focus();
  notes.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
  await mounted.updateComplete;
  expect(screen.queryByRole("region", { name: "About Prism3D" })).toBeNull();
  expect(screen.getByRole("button", { name: "About Prism3D" }).getAttribute("aria-expanded")).toBe("false");
});

test("a build without metadata shows only the issue chooser and license", async () => {
  const { about, links } = await openAbout({});
  expect(links.map((link) => link.getAttribute("href"))).toEqual([
    "https://github.com/prism3d-app/prism3d/issues/new/choose",
    "https://github.com/prism3d-app/prism3d/blob/main/LICENSE",
  ]);
  expect(links.map((link) => [link.getAttribute("target"), link.getAttribute("rel")])).toEqual([
    ["_blank", "noreferrer"],
    ["_blank", "noreferrer"],
  ]);
  expect(links[1]?.getAttribute("aria-label")).toBe("License, AGPL-3.0-or-later, opens GitHub in a new tab");
  expect(about.queryByText(/Version|Build/)).toBeNull();
});

test("an unpublished build may report its identifier without promising release notes", async () => {
  const { about, links } = await openAbout({ revision: "4f2a9c1" });
  expect(about.getByText("Build 4f2a9c1")).toBeTruthy();
  expect(links.map((link) => link.getAttribute("aria-label"))).not.toContain(
    "Release notes, opens GitHub in a new tab",
  );
});

test("a tagged published build directs release notes to its installed release", async () => {
  const { about, links } = await openAbout({
    version: "1.0.0",
    revision: "4f2a9c1",
    published: true,
    releaseTag: "stable/v1.0.0",
  });
  expect(about.getByText("Version 1.0.0 · Build 4f2a9c1")).toBeTruthy();
  const notes = links[0];
  expect(notes?.getAttribute("aria-label")).toBe("Release notes, opens GitHub in a new tab");
  expect(notes?.getAttribute("href")).toBe("https://github.com/prism3d-app/prism3d/releases/tag/stable%2Fv1.0.0");
});

test("a published build without a tag links to the list of releases", async () => {
  const { about, links } = await openAbout({ version: "1.0.0", published: true });
  expect(about.getByText("Version 1.0.0")).toBeTruthy();
  expect(links.find((link) => link.getAttribute("aria-label")?.startsWith("Release notes"))?.getAttribute("href")).toBe(
    "https://github.com/prism3d-app/prism3d/releases",
  );
});
