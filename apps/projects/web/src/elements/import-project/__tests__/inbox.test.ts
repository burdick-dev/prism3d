import { afterEach, expect, test } from "bun:test";
import { fireEvent, screen, waitFor } from "@testing-library/dom";
import {
  choose,
  file,
  grouped,
  inbox,
  inboxReply,
  library,
  listing,
  multipart,
  plan,
  value,
} from "../../../intake/__tests__/fixtures";
import { cleanupProjectsFixture } from "../../../screen/__tests__/fixture";
import { open } from "./fixture";

afterEach(cleanupProjectsFixture);

test("the grouped Inbox file is read only on request and keeps its exact version without transferring local bytes", async () => {
  const api = open({ [`POST ${grouped}`]: { status: 422 } });
  const trigger = await screen.findByRole("button", { name: "Choose from Inbox" });
  expect(api.sent("GET", inbox)).toEqual([]);
  fireEvent.click(trigger);
  fireEvent.click(await screen.findByRole("button", { name: "Select inbox.3mf" }));
  await screen.findByRole("combobox", { name: "Save to" });
  expect(api.sent("POST", grouped)).toEqual([]);
  fireEvent.click(screen.getByRole("button", { name: "Save to Library" }));
  await screen.findByRole("alert");
  const [request] = api.sent("POST", grouped);
  expect(plan(request).entries[0]?.inbox).toEqual({ name: "Incoming", file_name: "inbox.3mf", version: "version-1" });
  expect([...multipart(request).keys()]).toEqual(["plan"]);
});

test("refreshing an inaccessible Inbox withdraws stale options and can recover without saving", async () => {
  const api = open();
  fireEvent.click(await screen.findByRole("button", { name: "Choose from Inbox" }));
  await screen.findByRole("button", { name: "Select inbox.3mf" });
  api.route(`GET ${inbox}`, { status: 403 });
  fireEvent.click(screen.getByRole("button", { name: "Refresh Inbox" }));
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("inbox_unavailable");
  expect(screen.queryByRole("button", { name: "Select inbox.3mf" })).toBeNull();
  api.route(`GET ${inbox}`, inboxReply);
  fireEvent.click(screen.getByRole("button", { name: "Refresh Inbox" }));
  expect((await screen.findByRole<HTMLButtonElement>("button", { name: "Select inbox.3mf" })).disabled).toBe(false);
  expect(api.sent("POST", grouped)).toEqual([]);
});

test("a rejected manual Inbox version needs another selection and preserves entered attribution", async () => {
  const api = open(
    { [`POST ${library}`]: { status: 422, body: { code: "invalid_file" } } },
    "/library/import?source=listing",
  );
  await screen.findByLabelText("3MF file");
  choose("3MF file", file("local.3mf"));
  fireEvent.click(screen.getByRole("button", { name: "Choose from Inbox" }));
  fireEvent.click(await screen.findByRole("button", { name: "Select inbox.3mf" }));
  value("Original listing URL", listing.url);
  value("Creator (optional)", "Ada");
  const save = screen.getByRole<HTMLButtonElement>("button", { name: "Save project" });
  await waitFor(() => expect(save.disabled).toBe(false));
  fireEvent.submit(screen.getByRole("form", { name: "Import 3MF" }));
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("invalid_file");
  expect(save.disabled).toBe(true);
  expect(screen.getByLabelText<HTMLInputElement>("Original listing URL").value).toBe(listing.url);
  const body = multipart(api.sent("POST", library)[0]);
  expect(body.get("creator")).toBe("Ada");
  expect(body.get("inbox_version")).toBe("version-1");
  expect(body.has("file")).toBe(false);
});

test("the selected Inbox stays explicit when separate folders have an empty or partial listing", async () => {
  const api = open({
    [`GET ${library}`]: {
      body: { storage_configured: true, projects: [], inboxes: ["Desk", "Others"] },
      headers: { "X-Prism3D-Import-Scope": "scope-1" },
    },
    [`GET ${inbox}`]: ({ query }) =>
      new URLSearchParams(query).get("name") === "Desk"
        ? { body: { files: [], truncated: false } }
        : { body: { ...inboxReply.body, truncated: true } },
  });
  fireEvent.click(await screen.findByRole("button", { name: "Choose from Inbox" }));
  await screen.findByText("No 3MF files in this Inbox.");
  const folder = screen.getByRole<HTMLSelectElement>("combobox", { name: "Inbox folder" });
  expect(folder.value).toBe("Desk");
  fireEvent.change(folder, { target: { value: "Others" } });
  const select = await screen.findByRole("button", { name: "Select inbox.3mf" });
  expect(folder.value).toBe("Others");
  fireEvent.click(select);
  await screen.findByRole("form", { name: "Review import" });
  expect(api.sent("POST", grouped)).toEqual([]);
});
