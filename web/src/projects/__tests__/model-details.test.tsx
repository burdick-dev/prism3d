import { expect, test } from "bun:test";
import { fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../__tests__/fake-api";
import { ProjectsApp } from "../app";
import {
  configuredEngines,
  emptyPage,
  oneLocation,
  searchPath,
  settingsPath,
  storagePath,
  withMakerWorld,
} from "./fixtures";
import { chooseProvider, providerPicker } from "./provider-picker";

const first = "https://imgs.search.brave.com/front";
const second = "https://imgs.search.brave.com/back";
const rejected = "https://imgs.search.brave.com.example/untrusted";
const listing = {
  title: "Spool holder",
  url: "https://makerworld.com/en/models/42#profileId-45",
  domain: "makerworld.com",
  listing_profile_id: "45",
  snippet: "A removable axle.",
};
const title = "Spool holder · Profile 45";

async function open(images: string[], details?: string) {
  const api = fakeApi({
    ...configuredEngines,
    ...oneLocation,
    "GET /api/projects/library": { body: { storage_configured: true, projects: [] } },
    [`GET ${settingsPath}`]: { body: withMakerWorld },
    [`POST ${searchPath}`]: {
      body: { ...emptyPage, results: [{ ...listing, thumbnail_url: images[0], images, details }] },
    },
  });
  window.history.replaceState(null, "", "/projects/");
  const user = userEvent.setup();
  render(<ProjectsApp />);
  const input = await screen.findByRole<HTMLInputElement>("searchbox");
  await user.click(screen.getByRole("button", { name: "Printables" }));
  await user.type(input, "spool{Enter}");
  const trigger = await screen.findByRole("button", { name: title });
  await chooseProvider(user, "Brave Search");
  await user.click(trigger);
  const dialog = within(screen.getByRole("dialog", { name: "Model details" }));
  return { api, user, dialog, trigger, input };
}

test("details browse only distinct trusted pictures and keep the original provider and listing", async () => {
  const excerpt = "A removable axle. Fits spools with a 52 mm center hole.";
  const { api, user, dialog, trigger, input } = await open([first, first, rejected, second], excerpt);
  expect(dialog.getByRole("heading", { name: title })).toBeTruthy();
  expect(dialog.getByText(excerpt)).toBeTruthy();
  expect(dialog.getByText("Preview from SearXNG · Open on MakerWorld for the full listing")).toBeTruthy();
  expect(dialog.getByRole("img").getAttribute("src")).toBe(first);
  expect(dialog.getByRole("img").getAttribute("referrerpolicy")).toBe("no-referrer");
  expect(dialog.getByText("1 of 2")).toBeTruthy();
  const previous = dialog.getByRole<HTMLButtonElement>("button", { name: "Previous" });
  const next = dialog.getByRole<HTMLButtonElement>("button", { name: "Next" });
  expect(previous.disabled).toBe(true);
  await user.click(next);
  expect(dialog.getByText("2 of 2")).toBeTruthy();
  expect(dialog.getByRole("img").getAttribute("src")).toBe(second);
  expect(next.disabled).toBe(true);
  await user.click(previous);
  expect(dialog.getByRole("img").getAttribute("src")).toBe(first);
  expect(dialog.getByRole("link", { name: "Open on site" }).getAttribute("href")).toBe(listing.url);
  await user.click(dialog.getByRole("button", { name: "Copy source link" }));
  expect(await navigator.clipboard.readText()).toBe(listing.url);
  expect(api.sent("POST", searchPath)).toHaveLength(1);
  expect(api.sent("GET", "/en/models/42")).toHaveLength(0);
  expect(api.sent("GET", storagePath)).toHaveLength(0);
  await user.click(dialog.getByRole("button", { name: "Close" }));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(document.activeElement === trigger).toBe(true);
  expect(providerPicker().textContent).toContain("Brave Search");
  expect(input.value).toBe("spool");
  expect(screen.getByRole("button", { name: "Printables", pressed: false })).toBeTruthy();
});

test("one usable picture has no counter or controls, and a broken picture leaves the excerpt", async () => {
  const { dialog } = await open([first, rejected]);
  expect(dialog.queryByRole("button", { name: "Next" })).toBeNull();
  expect(dialog.queryByText(/1 of/)).toBeNull();
  fireEvent.error(dialog.getByRole("img"));
  expect(dialog.queryByRole("img")).toBeNull();
  expect(dialog.getByText(listing.snippet)).toBeTruthy();
  expect(dialog.queryByRole("alert")).toBeNull();
});

test("a failed carousel picture leaves the remaining preview without navigation", async () => {
  const { dialog } = await open([first, second]);
  fireEvent.error(dialog.getByRole("img"));
  expect(dialog.getByRole("img").getAttribute("src")).toBe(second);
  expect(dialog.queryByRole("button", { name: "Previous" })).toBeNull();
  expect(dialog.queryByText(/1 of/)).toBeNull();
});

test("text-only results can hand off the exact listing to import and cancel without uploading", async () => {
  const { user, api, dialog } = await open([]);
  expect(dialog.queryByRole("img")).toBeNull();
  expect(dialog.queryByRole("button", { name: "Previous" })).toBeNull();
  expect(dialog.getByText(listing.snippet)).toBeTruthy();
  await user.click(dialog.getByRole("button", { name: "Import this model" }));
  const handoff = within(await screen.findByRole("dialog", { name: "Import from MakerWorld" }));
  expect(handoff.getByRole("link", { name: "Open MakerWorld" }).getAttribute("href")).toBe(listing.url);
  await user.click(handoff.getByRole("button", { name: "Cancel" }));
  expect(screen.getByRole("article", { name: title })).toBeTruthy();
  expect(api.sent("POST", "/api/projects/library")).toHaveLength(0);
});
