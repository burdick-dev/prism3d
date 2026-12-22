import { expect, test } from "bun:test";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { SidebarAbout } from "../sidebar-about";
import { nth } from "./items";

async function openAbout() {
  await userEvent.setup().click(screen.getByRole("button", { name: "About Prism3D" }));
  return within(screen.getByRole("region", { name: "About Prism3D" }));
}

test("a build without metadata shows only the issue chooser and license", async () => {
  render(<SidebarAbout build={{}} />);
  const about = await openAbout();
  const links = about.getAllByRole("link");
  expect(links.map((link) => link.getAttribute("href"))).toEqual([
    "https://github.com/burdick-dev/prism3d/issues/new/choose",
    "https://github.com/burdick-dev/prism3d/blob/main/LICENSE",
  ]);
  expect(links.map((link) => [link.getAttribute("target"), link.getAttribute("rel")])).toEqual([
    ["_blank", "noreferrer"],
    ["_blank", "noreferrer"],
  ]);
  expect(about.getByRole("link", { name: "License, AGPL-3.0-or-later, opens GitHub in a new tab" })).toBe(
    nth(links, 1),
  );
  expect(about.queryByText(/Version|Build/)).toBeNull();
});

test("an unpublished build may report its identifier without promising release notes", async () => {
  render(<SidebarAbout build={{ revision: "4f2a9c1" }} />);
  const about = await openAbout();
  expect(about.getByText("Build 4f2a9c1")).toBeTruthy();
  expect(about.queryByRole("link", { name: /^Release notes/ })).toBeNull();
});

test("a tagged published build directs release notes to its installed release", async () => {
  render(
    <SidebarAbout build={{ version: "1.0.0", revision: "4f2a9c1", published: true, releaseTag: "stable/v1.0.0" }} />,
  );
  const about = await openAbout();
  expect(about.getByText("Version 1.0.0 · Build 4f2a9c1")).toBeTruthy();
  const notes = about.getByRole("link", { name: "Release notes, opens GitHub in a new tab" });
  expect(notes.getAttribute("href")).toBe("https://github.com/burdick-dev/prism3d/releases/tag/stable%2Fv1.0.0");
  expect(about.getAllByRole("link")[0]).toBe(notes);
});

test("a published build without a tag links to the list of releases", async () => {
  render(<SidebarAbout build={{ version: "1.0.0", published: true }} />);
  const about = await openAbout();
  expect(about.getByText("Version 1.0.0")).toBeTruthy();
  expect(about.getByRole("link", { name: /^Release notes/ }).getAttribute("href")).toBe(
    "https://github.com/burdick-dev/prism3d/releases",
  );
});
