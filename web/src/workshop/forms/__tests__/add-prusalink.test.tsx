import { expect, test } from "bun:test";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../../__tests__/fake-api";
import { nth } from "../../../__tests__/items";
import { coreOneModel, u1Model } from "../../__tests__/fixtures";
import type { PrusaPrinter } from "../../data/use-prusa-fleet";
import { AddPrusaLink } from "../add-prusalink";

const path = "/api/printers/prusa-connect/add-local";
const post = `POST ${path}`;
const target = { id: "snapshot", account_id: "account", revision: "revision" };
const printer: PrusaPrinter = {
  ...target,
  name: "Private printer",
  location: "Private room",
  connection: "Personal account",
  model: "COREONE",
  state: "IDLE",
  online: true,
  checked_at: "2026-11-25T18:00:00Z",
  camera: { id: "camera", shown: "Private feed", kind: "rtsp" },
};
const xl = { ...coreOneModel, name: "Prusa XL", id: "prusa-xl" };
const models = [u1Model, xl, coreOneModel];
const button = (name: string) => screen.getByRole("button", { name });
const input = (name: string) => screen.getByLabelText(name);
const consent = () => screen.getByRole("checkbox", { name: "Share this printer with the workshop" });
const connect = () => button("Connect and share");

function open(snapshot = printer) {
  const api = fakeApi();
  const user = userEvent.setup();
  const linked: string[] = [];
  const props = {
    printer: snapshot,
    models,
    onLinked: (id: string) => linked.push(id),
    onCancel: () => linked.push("cancelled"),
  };
  const view = render(<AddPrusaLink {...props} />);
  return { user, api, linked, ...view, props };
}

async function fill(user: ReturnType<typeof userEvent.setup>, name = " Workshop XL ") {
  const key = crypto.randomUUID();
  await user.type(input("Address"), "printer.local");
  await user.type(input("PrusaLink API key"), key);
  await user.type(input("Shared name"), name);
  return key;
}

test("only the Connect model prefills; review hides the API key and requires consent to share", async () => {
  const { api, user, linked } = open();
  const model = screen.getByRole("combobox", { name: "Model" });
  expect(model).toHaveProperty("value", coreOneModel.id);
  expect(screen.queryByRole("option", { name: u1Model.name })).toBeNull();
  expect(input("Shared name")).toHaveProperty("value", "");
  expect(input("Shared location (optional)")).toHaveProperty("value", "");
  expect(input("PrusaLink API key")).toHaveProperty("type", "password");
  const key = await fill(user);
  await user.selectOptions(model, xl.id);
  await user.type(input("Shared location (optional)"), " Lab ");
  const url = window.location.href;
  await user.click(button("Review sharing"));
  const review = screen.getByRole("dialog", { name: "Share with the workshop?" });
  // The payload proves what is sent, not whether the audience and private scope were disclosed first.
  expect(review.textContent).toMatch(/guests in open workshops/i);
  expect(review.textContent).toMatch(/Prusa Connect account.*Buddy3D.*private/);
  expect(review.textContent?.includes(key)).toBe(false);
  const preview = within(review);
  expect(preview.getAllByRole("term").map((term) => term.textContent)).toEqual(["Name", "Model", "Location"]);
  expect(preview.getAllByRole("definition").map((detail) => detail.textContent)).toEqual([
    "Workshop XL",
    xl.name,
    "Lab",
  ]);
  expect(screen.queryByLabelText("PrusaLink API key")).toBeNull();
  expect(consent()).toHaveProperty("checked", false);
  expect(connect()).toHaveProperty("disabled", true);
  await user.click(connect());
  expect(api.sent("POST", path)).toEqual([]);
  await user.click(consent());
  expect(consent()).toHaveProperty("checked", true);
  expect(connect()).toHaveProperty("disabled", false);
  expect(api.sent("POST", path)).toEqual([]);

  api.route(post, { status: 201, body: { id: "local" } });
  await user.click(connect());
  await waitFor(() => expect(linked).toEqual(["local"]));
  const request = nth(api.sent("POST", path), 0);
  expect(request.query).toBe("");
  expect(request.headers.get("Content-Type")).toBe("application/json");
  if (!request.body || typeof request.body !== "object" || !("token" in request.body))
    throw new Error("The local connection request must send an API key");
  const { token, ...body } = request.body;
  expect(token === key).toBe(true);
  expect(body).toEqual({
    ...target,
    address: "printer.local",
    model: xl.id,
    name: "Workshop XL",
    location: "Lab",
    share_with_workshop: true,
  });
  expect(window.location.href).toBe(url);
});

test("an unknown model needs an explicit choice, even if the private name matches a catalog entry", async () => {
  const { api, user, linked } = open({ ...printer, model: null, name: xl.name });
  const model = screen.getByRole("combobox", { name: "Model" });
  expect(model).toHaveProperty("value", "");
  await fill(user);
  await user.click(button("Review sharing"));
  expect(screen.queryByRole("checkbox")).toBeNull();
  await user.selectOptions(model, xl.id);
  await user.click(button("Review sharing"));
  await user.click(consent());
  await user.click(button("Back"));
  expect(input("Shared name")).toHaveProperty("value", "Workshop XL");
  expect(input("PrusaLink API key")).toHaveProperty("value", "");
  expect(screen.getByRole("combobox")).toHaveProperty("value", xl.id);
  await user.type(input("PrusaLink API key"), crypto.randomUUID());
  await user.click(button("Review sharing"));
  expect(consent()).toHaveProperty("checked", false);
  await user.click(button("Cancel"));
  expect(linked).toEqual(["cancelled"]);
  expect(api.sent("POST", path)).toHaveLength(0);
});

test("no catalog means no draft; changing the snapshot resets a pending confirmation", async () => {
  const { props, user, rerender } = open();
  rerender(<AddPrusaLink {...props} models={null} />);
  expect(screen.getByRole("status").getAttribute("data-state")).toBe("loading");
  rerender(<AddPrusaLink {...props} models={[u1Model]} />);
  expect(screen.getByRole("alert").getAttribute("data-error")).toBe("models_unavailable");
  expect(screen.queryByLabelText("PrusaLink API key")).toBeNull();
  rerender(<AddPrusaLink {...props} />);
  await fill(user);
  await user.click(button("Review sharing"));
  await user.click(consent());
  rerender(<AddPrusaLink {...props} printer={{ ...printer, revision: "new" }} />);
  expect(screen.queryByRole("checkbox")).toBeNull();
  expect(input("Shared name")).toHaveProperty("value", "");
  expect(input("PrusaLink API key")).toHaveProperty("value", "");
});

test("an existing local printer is returned after the check; blank location sends null", async () => {
  const { api, user, linked } = open();
  const pending = Promise.withResolvers<{ body: { id: string } }>();
  api.route(post, () => pending.promise);
  await fill(user);
  await user.click(button("Review sharing"));
  await user.click(consent());
  await user.click(connect());
  expect(button("Connecting…")).toHaveProperty("disabled", true);
  expect(button("Back")).toHaveProperty("disabled", true);
  expect(button("Cancel")).toHaveProperty("disabled", true);
  const { location } = nth(api.sent("POST", path), 0).body as Record<string, unknown>;
  expect(location).toBeNull();
  pending.resolve({ body: { id: "existing" } });
  await waitFor(() => expect(linked).toEqual(["existing"]));
});

test("a late success for another binding cannot close the current dialog", async () => {
  const { api, user, linked, props, rerender } = open();
  const pending = Promise.withResolvers<{ body: { id: string } }>();
  api.route(post, () => pending.promise);
  await fill(user);
  await user.click(button("Review sharing"));
  await user.click(consent());
  await user.click(connect());
  expect(button("Connecting…")).toBeTruthy();
  rerender(<AddPrusaLink {...props} printer={{ ...printer, id: "another" }} />);
  await act(async () => pending.resolve({ body: { id: "previous" } }));
  expect(linked).toEqual([]);
  expect(screen.getByRole("dialog", { name: "Add PrusaLink" })).toBeTruthy();
  await user.click(button("Cancel"));
  expect(linked).toEqual(["cancelled"]);
});

test.each([
  [409, "prusa_cloud_identity_missing", "prusa_cloud_identity_missing"],
  [409, "prusa_local_identity_missing", "prusa_local_identity_missing"],
  [409, "prusa_identity_mismatch", "prusa_identity_mismatch"],
  [409, "prusalink_address_in_use", "prusalink_address_in_use"],
  [409, "prusalink_ambiguous", "prusalink_ambiguous"],
  [409, "no code", "prusa_changed"],
  [502, "prusalink_auth", "prusalink_auth"],
  [502, "prusalink_unavailable", "prusalink_unreachable"],
  [401, "no code", "signed_out"],
  [403, "no code", "admin_required"],
  [422, "no code", "invalid"],
  [500, "no code", "failed"],
] as const)(
  "a refusal (%i, %s) names its guidance, never shows the server's detail and never links the printer",
  async (status, code, shown) => {
    const { api, user, linked } = open();
    api.route(post, { status, body: { code: code === "no code" ? undefined : code, error: "untrusted detail" } });
    await fill(user);
    await user.click(button("Review sharing"));
    await user.click(consent());
    await user.click(connect());
    const alert = await screen.findByRole("alert");
    expect(alert.getAttribute("data-error")).toBe(shown);
    expect(alert.textContent).not.toContain("untrusted detail"); // allow-text-assert: proves the server's untrusted detail is absent
    expect(linked).toEqual([]);
    expect(connect()).toHaveProperty("disabled", true);
    await user.click(button("Back"));
    expect(screen.queryByRole("alert")).toBeNull();
  },
);

test("lost and malformed replies never signal success; a new confirmation can recover", async () => {
  const { api, user, linked } = open();
  await fill(user, "   ");
  await user.click(button("Review sharing"));
  expect(screen.queryByRole("checkbox")).toBeNull();
  await user.type(input("Shared name"), "Core");
  await user.click(button("Review sharing"));
  api.route(post, () => {
    throw new Error("offline");
  });
  const saved = { body: { id: "local" } };
  for (const reply of [{ status: 204 }, { body: { id: " " } }, { ...saved, status: 202 }, saved]) {
    await user.click(consent());
    await user.click(connect());
    expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("lost");
    expect(linked).toEqual([]);
    api.route(post, reply);
  }
  await user.click(consent());
  await user.click(connect());
  await waitFor(() => expect(linked).toEqual(["local"]));
});
