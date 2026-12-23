import { afterEach, expect, test } from "bun:test";
import { fireEvent, screen, waitFor, within } from "@testing-library/dom";
import { cleanupProjectsFixture } from "../../../screen/__tests__/fixture";
import { copyFeedback } from "../gallery";
import { first, libraryPath, mount, page, preview, searchPath, second, secondPreview, submit } from "./fixture";

afterEach(cleanupProjectsFixture);

test("only trusted previews and credential-free web listing links reach the gallery", async () => {
  const unsafe = { ...second, url: "https://@models.example/trap" };
  mount({
    [`POST ${searchPath}`]: page([
      unsafe,
      { ...second, url: "javascript:alert(1)" },
      {
        ...first,
        thumbnail_url: "https://imgs.search.brave.com.attacker.example/model.png",
        images: [preview, preview, "https://private.example/track.png"],
      },
    ]),
  });
  await submit("guide");
  const card = await screen.findByRole("article", { name: first.title });
  expect(screen.getAllByRole("article")).toEqual([card]);
  const thumb = within(card).getByAltText("");
  expect(thumb.getAttribute("src")).toBe(preview);
  expect(thumb.getAttribute("referrerpolicy")).toBe("no-referrer");
  const source = within(card).getByRole("link", { name: "Open on site" });
  expect(source.getAttribute("href")).toBe(first.url);
  expect(source.getAttribute("rel")).toBe("noopener noreferrer");
  fireEvent.error(thumb);
  await waitFor(() => expect(within(card).queryByAltText("")).toBeNull());
  expect(within(card).getByRole("button", { name: first.title })).toHaveProperty("disabled", false);
  expect(within(card).getByRole("link", { name: "Open on site" }).getAttribute("href")).toBe(first.url);
});

test("a replacement result can show a new preview in a card position that had a failed thumbnail", async () => {
  const view = mount({ [`POST ${searchPath}`]: page([{ ...first, thumbnail_url: preview }]) });
  await submit("guide");
  const card = within(await screen.findByRole("article", { name: first.title }));
  fireEvent.error(card.getByAltText(""));
  await view.tagged.updateComplete;
  expect(card.queryByAltText("")).toBeNull();
  view.route(`POST ${searchPath}`, page([{ ...first, thumbnail_url: secondPreview }]));
  await submit("replacement");
  const updated = within(await screen.findByRole("article", { name: first.title }));
  await waitFor(() => expect(updated.getByAltText("").getAttribute("src")).toBe(secondPreview));
});

test("model details skip broken previews, preserve the query, and return focus to the opener", async () => {
  const view = mount({
    [`POST ${searchPath}`]: page([
      { ...first, images: [preview, secondPreview], details: "<img src=https://private.example/track.png>" },
    ]),
  });
  await submit("guide");
  const trigger = await screen.findByRole("button", { name: first.title });
  trigger.focus();
  fireEvent.click(trigger);
  const dialog = within(await screen.findByRole("dialog", { name: "Model details" }));
  expect(document.activeElement).toBe(dialog.getByRole("heading", { name: "Model details" }));
  const firstImage = dialog.getByRole("img", { name: first.title });
  expect(firstImage.getAttribute("src")).toBe(preview);
  expect(dialog.getByRole("button", { name: "Previous" }).getAttribute("aria-disabled")).toBe("true");
  fireEvent.click(dialog.getByRole("button", { name: "Next" }));
  await waitFor(() => expect(dialog.getByRole("img", { name: first.title }).getAttribute("src")).toBe(secondPreview));
  expect(dialog.getByRole("button", { name: "Next" }).getAttribute("aria-disabled")).toBe("true");
  fireEvent.error(dialog.getByRole("img", { name: first.title }));
  await view.tagged.updateComplete;
  expect(dialog.getAllByRole("img")).toEqual([dialog.getByRole("img", { name: first.title })]);
  expect(dialog.getByRole("img", { name: first.title }).getAttribute("src")).toBe(preview);
  expect(dialog.queryByRole("button", { name: "Next" })).toBeNull();
  fireEvent.click(dialog.getByRole("button", { name: "Close" }));
  await view.tagged.updateComplete;
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(screen.getByRole<HTMLInputElement>("searchbox").value).toBe("guide");
  expect(document.activeElement).toBe(trigger);
});

test("without storage both import controls are absent, but the private draft link remains", async () => {
  mount({ [`GET ${libraryPath}`]: { body: { storage_configured: false, projects: [] } } });
  await submit("spool");
  const card = within(await screen.findByRole("article", { name: first.title }));
  expect(screen.queryByRole("link", { name: "Import 3MF" })).toBeNull();
  expect(card.queryByRole("button", { name: "Import this model" })).toBeNull();
  const link = card.getByRole("link", { name: "Save a link only" });
  expect(link.getAttribute("href")).toBe("/workspace?new=link");
});

test("configured storage offers manual 3MF import and an in-place listing action", async () => {
  mount();
  const link = await screen.findByRole("link", { name: "Import 3MF" });
  expect(link.getAttribute("href")).toBe("/library/import?source=listing");
  await submit("spool");
  const card = within(await screen.findByRole("article", { name: first.title }));
  expect(card.getByRole("button", { name: "Import this model" }).getAttribute("aria-haspopup")).toBe("dialog");
});

test("copy source link writes the exact listing and confirms the successful write", async () => {
  mount();
  await submit("spool");
  const card = within(await screen.findByRole("article", { name: first.title }));
  fireEvent.click(card.getByRole("button", { name: "Copy source link" }));
  const status = card.getByRole("status", { name: "Copy source link status" });
  await waitFor(() => expect(status.dataset["state"]).toBe("copied"));
  expect(await navigator.clipboard.readText()).toBe(first.url);
});

test("a refused clipboard write is reported as a failure", async () => {
  const feedback = await copyFeedback(() => Promise.reject(new Error("Write refused")));
  expect(feedback.state).toBe("copy_failed");
});
