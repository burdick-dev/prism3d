import { afterEach, expect, test } from "bun:test";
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
  const button = [...mounted.querySelectorAll("button")].find((node) => node.textContent?.trim() === "About Prism3D");
  if (!button) throw new Error("Missing About Prism3D button");
  button.click();
  await mounted.updateComplete;
  const panel = mounted.querySelector("section[aria-label='About Prism3D']:not([hidden])");
  if (!panel) throw new Error("Missing open About Prism3D panel");
  return { text: panel.textContent, links: [...panel.querySelectorAll("a")] };
}

test("a build without metadata shows only the issue chooser and license", async () => {
  const { links, text } = await openAbout({});
  expect(links.map((link) => link.getAttribute("href"))).toEqual([
    "https://github.com/burdick-dev/prism3d/issues/new/choose",
    "https://github.com/burdick-dev/prism3d/blob/main/LICENSE",
  ]);
  expect(links.map((link) => [link.getAttribute("target"), link.getAttribute("rel")])).toEqual([
    ["_blank", "noreferrer"],
    ["_blank", "noreferrer"],
  ]);
  expect(links[1]?.getAttribute("aria-label")).toBe("License, AGPL-3.0-or-later, opens GitHub in a new tab");
  expect(text).not.toMatch(/Version|Build/);
});

test("an unpublished build may report its identifier without promising release notes", async () => {
  const { links, text } = await openAbout({ revision: "4f2a9c1" });
  expect(text).toContain("Build 4f2a9c1");
  expect(links.map((link) => link.getAttribute("aria-label"))).not.toContain(
    "Release notes, opens GitHub in a new tab",
  );
});

test("a tagged published build directs release notes to its installed release", async () => {
  const { links, text } = await openAbout({
    version: "1.0.0",
    revision: "4f2a9c1",
    published: true,
    releaseTag: "stable/v1.0.0",
  });
  expect(text).toContain("Version 1.0.0 · Build 4f2a9c1");
  const notes = links[0];
  expect(notes?.getAttribute("aria-label")).toBe("Release notes, opens GitHub in a new tab");
  expect(notes?.getAttribute("href")).toBe("https://github.com/burdick-dev/prism3d/releases/tag/stable%2Fv1.0.0");
});

test("a published build without a tag links to the list of releases", async () => {
  const { links, text } = await openAbout({ version: "1.0.0", published: true });
  expect(text).toContain("Version 1.0.0");
  expect(links.find((link) => link.getAttribute("aria-label")?.startsWith("Release notes"))?.getAttribute("href")).toBe(
    "https://github.com/burdick-dev/prism3d/releases",
  );
});
