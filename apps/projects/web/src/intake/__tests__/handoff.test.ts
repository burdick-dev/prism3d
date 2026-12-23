import { afterEach, expect, spyOn, test } from "bun:test";
import { type BrowserRuntime, ResourceController } from "@prism3d/shared/runtime";
import { fireEvent, screen, waitFor, within } from "@testing-library/dom";
import { html, LitElement } from "lit";
import { cleanupProjectsFixture } from "../../screen/__tests__/fixture";
import { type Library, libraryResource } from "../../screen/library";
import { DiscoverHandoff } from "../discover-handoff";
import { choose, file, fixture, grouped, library, listing, plan, receiptEntry } from "./fixtures";

afterEach(cleanupProjectsFixture);
const other = { ...listing, url: "https://makerworld.com/models/23#profileId-221", listing_profile_id: "221" };

class DiscoverControls extends LitElement {
  readonly opened: string[] = [];
  private readonly library = new ResourceController<Library>(this);
  private readonly handoff = new DiscoverHandoff(this, (_window, url) => this.opened.push(url));
  runtime?: BrowserRuntime;

  protected override createRenderRoot() {
    return this;
  }
  protected override firstUpdated() {
    this.library.use(this.runtime, libraryResource());
  }
  protected override willUpdate() {
    const ready = this.library.value;
    this.handoff.use(this.runtime, ready?.status === "ready" ? ready.data : undefined);
  }
  protected override render() {
    return html`<article aria-label="Profile 220">${this.handoff.action(listing)}</article>
      <article aria-label="Profile 221">${this.handoff.action(other)}</article>${this.handoff.render()}`;
  }
}

class ExternalListing extends LitElement {
  private readonly handoff = new DiscoverHandoff(this);
  runtime?: BrowserRuntime;

  protected override createRenderRoot() {
    return this;
  }
  protected override willUpdate() {
    this.handoff.use(this.runtime, { projects: [], storage_configured: true });
  }
  protected override render() {
    const printables = {
      title: "Clip",
      url: "https://www.printables.com/model/clip",
      domain: "printables.com",
      snippet: "",
    };
    return html`${this.handoff.action(printables)}${this.handoff.render()}`;
  }
}

test("a browser opens the original site in the click gesture, without beginning a transfer or trapping drops after Escape", async () => {
  const tab = spyOn(window, "open").mockReturnValue(null);
  try {
    const api = fixture();
    api.mount("test-project-external-listing", ExternalListing);
    const button = await screen.findByRole("button", { name: "Import this model" });
    fireEvent.click(button);
    const dialog = await screen.findByRole("dialog", { name: "Import from Printables" });
    const view = within(dialog);
    const url = "https://www.printables.com/model/clip";
    expect(tab).toHaveBeenCalledWith(url, "_blank", expect.stringContaining("noopener,noreferrer"));
    expect(view.getByRole("link", { name: "Open Printables" }).getAttribute("href")).toBe(url);
    expect(view.getByRole("alert").getAttribute("data-error")).toBe("no_scope");
    expect(document.dispatchEvent(new Event("drop", { cancelable: true }))).toBe(false);
    expect(fireEvent(dialog, new Event("cancel", { cancelable: true }))).toBe(false);
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(document.activeElement).toBe(button);
    expect(document.dispatchEvent(new Event("drop", { cancelable: true }))).toBe(true);
    expect(api.sent("POST", grouped)).toEqual([]);
  } finally {
    tab.mockRestore();
  }
});

async function discover() {
  const api = fixture({}, "/library/discover");
  const host = api.mount("test-project-discover-controls", DiscoverControls);
  await screen.findAllByRole("button", { name: "Import this model" });
  const result = within(screen.getByRole("article", { name: "Profile 220" }));
  const trigger = result.getByRole("button", { name: "Import this model" });
  trigger.focus();
  fireEvent.click(trigger);
  return { api, host, trigger, dialog: within(await screen.findByRole("dialog", { name: "Import from MakerWorld" })) };
}

test("the in-place handoff keeps the chosen profile link without uploading; cancel restores its invoking result", async () => {
  const { api, host, trigger, dialog } = await discover();
  expect(dialog.getByRole("link", { name: "Open MakerWorld" }).getAttribute("href")).toBe(listing.url);
  expect(host.opened).toEqual([listing.url]);
  expect(window.location.pathname).toBe("/library/discover");
  fireEvent.click(dialog.getByRole("button", { name: "Cancel" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(document.activeElement).toBe(trigger);
  expect(api.sent("POST", grouped)).toEqual([]);
});

test("a corrected listing keeps provenance on the file but does not leak discovery fallback", async () => {
  const { api, dialog } = await discover();
  choose("Choose files", file("clip.3mf"));
  const review = await dialog.findByRole("form", { name: "Review import" });
  const row = within(within(review).getByRole("group", { name: "clip.3mf" }));
  expect(row.getByLabelText<HTMLInputElement>("Original listing URL").value).toBe(listing.url);
  fireEvent.input(row.getByLabelText("Original listing URL"), { target: { value: other.url } });
  api.route(`POST ${grouped}`, { status: 422 });
  const confirm = await dialog.findByRole<HTMLButtonElement>("button", { name: "Save to Library" });
  await waitFor(() => expect(confirm.disabled).toBe(false));
  fireEvent.click(confirm);
  await dialog.findByRole("alert");
  const attempt = plan(api.sent("POST", grouped)[0]);
  expect(attempt.entries[0]?.attribution).toEqual({ source_url: other.url });
  expect(attempt.discovery).toBeUndefined();
});

test("only the result with the interrupted transfer can resume it and recover a receipt without sending again", async () => {
  const { api, dialog } = await discover();
  choose("Choose files", file("clip.3mf"));
  api.route(`POST ${grouped}`, { status: 503 });
  const confirm = await dialog.findByRole<HTMLButtonElement>("button", { name: "Save to Library" });
  await waitFor(() => expect(confirm.disabled).toBe(false));
  fireEvent.click(confirm);
  await dialog.findByRole("button", { name: "Check receipt" });
  const { import_id, entries } = plan(api.sent("POST", grouped)[0]);
  fireEvent.click(dialog.getByRole("button", { name: "Cancel" }));
  const result = within(screen.getByRole("article", { name: "Profile 220" }));
  expect(
    within(screen.getByRole("article", { name: "Profile 221" })).queryByRole("button", { name: "Resume import" }),
  ).toBeNull();
  fireEvent.click(await result.findByRole("button", { name: "Resume import" }));
  api.route(`GET ${library}/receipts/${import_id}`, {
    body: { project_id: "recovered", entries: entries.map(({ id }) => receiptEntry(id)) },
  });
  fireEvent.click(await screen.findByRole("button", { name: "Check receipt" }));
  await waitFor(() => expect(window.location.pathname).toBe("/library/recovered"));
  expect(api.sent("POST", grouped)).toHaveLength(1);
});
