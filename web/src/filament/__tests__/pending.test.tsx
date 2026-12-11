import { describe, expect, test } from "bun:test";
import { fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../__tests__/fake-api";
import { FilamentApp } from "../app";
import type { Spool } from "../data/spools";
import { DRYER, places } from "./place-fixtures";
import { spool12 } from "./spool-fixtures";

const PATH = "/api/filament/spools/12";

type Reply = { status?: number; body?: unknown };

/** A reply the test sends when it chooses, so a request stays on its way until then. */
function held() {
  let send: (reply: Reply) => void = () => undefined;
  const reply = new Promise<Reply>((resolve) => {
    send = resolve;
  });
  return { route: () => reply, send: (answer: Reply) => send(answer) };
}

const atHome: Spool = {
  ...spool12,
  place: { id: "a", name: "Shelf A", kind: "shelf", path: "Shelf A" },
  history: [
    ...spool12.history,
    { kind: "moved", detail: { from: "H2D Workshop", to: "Shelf A" }, at: "2026-12-11T10:00:00Z" },
  ],
};

async function openSpool(routes: Parameters<typeof fakeApi>[0]) {
  window.history.replaceState(null, "", "/filament/spools/12");
  fakeApi({ [`GET ${PATH}`]: { body: spool12 }, "GET /api/filament/places": { body: places }, ...routes });
  render(<FilamentApp />);
  await screen.findByRole("heading", { level: 1, name: "Aqua Blue" });
  return userEvent.setup();
}

const where = () => screen.getByRole("region", { name: "Where it is" });
const moveButtons = () => screen.getAllByRole("button", { name: "Move" });

describe("a change on its way", () => {
  test("Return holds both Move buttons until it lands", async () => {
    const back = held();
    const user = await openSpool({ [`POST ${PATH}/return`]: back.route });

    await user.click(within(where()).getByRole("button", { name: "Return to Shelf A" }));
    expect(moveButtons().map((button) => (button as HTMLButtonElement).disabled)).toEqual([true, true]);

    back.send({ body: atHome });
    expect(await within(where()).findByText("Shelf A")).toBeTruthy();
    expect(moveButtons().map((button) => (button as HTMLButtonElement).disabled)).toEqual([false, false]);
  });

  test("a failed Return says why, and a move that lands clears it", async () => {
    const refusal = "It has no storage place to go back to. Use Move.";
    const user = await openSpool({
      [`POST ${PATH}/return`]: { status: 409, body: { error: refusal } },
      [`PUT ${PATH}/place`]: { body: atHome },
    });

    await user.click(within(where()).getByRole("button", { name: "Return to Shelf A" }));
    expect((await within(where()).findByRole("alert")).textContent).toBe(refusal);
    await user.click(within(where()).getByRole("button", { name: "Move" }));
    const dialog = screen.getByRole("dialog", { name: "Move #12 Aqua Blue" });
    await user.click(await within(dialog).findByRole("radio", { name: /^Shelf A\s*1 of 12/ }));
    await user.click(within(dialog).getByRole("button", { name: "Move" }));

    expect(await within(where()).findByText("Shelf A")).toBeTruthy();
    expect(within(where()).queryByRole("alert")).toBeNull();
  });

  test("an answer that arrives after a later change does not replace it", async () => {
    const back = held();
    const weighed: Spool = {
      ...atHome,
      remaining_grams: 500,
      history: [...atHome.history, { kind: "weighed", detail: { from: 640, to: 500 }, at: "2026-12-11T11:00:00Z" }],
    };
    const user = await openSpool({ [`POST ${PATH}/return`]: back.route, [`POST ${PATH}/weight`]: { body: weighed } });

    await user.click(within(where()).getByRole("button", { name: "Return to Shelf A" }));
    await user.type(screen.getByLabelText("Or set what is left"), "500");
    await user.click(within(screen.getByRole("form", { name: "Update weight" })).getByRole("button", { name: "Save" }));
    expect(await screen.findByText("Weight 640 → 500 g")).toBeTruthy();

    back.send({ body: atHome });
    await screen.findByText("Shelf A", { selector: ".spool-where" });
    expect(screen.getByText("Weight 640 → 500 g")).toBeTruthy();
  });

  test("a move on its way keeps its dialog open: Cancel and Escape wait for it", async () => {
    const moving = held();
    const user = await openSpool({ [`PUT ${PATH}/place`]: moving.route });

    await user.click(within(where()).getByRole("button", { name: "Move" }));
    const dialog = screen.getByRole("dialog", { name: "Move #12 Aqua Blue" });
    await user.click(await within(dialog).findByRole("radio", { name: /Sunlu dryer/ }));
    await user.click(within(dialog).getByRole("button", { name: "Move" }));

    expect((within(dialog).getByRole("button", { name: "Cancel" }) as HTMLButtonElement).disabled).toBe(true);
    fireEvent(dialog, new Event("cancel", { cancelable: true }));
    expect(screen.getByRole("dialog", { name: "Move #12 Aqua Blue" })).toBeTruthy();

    moving.send({
      body: { ...spool12, place: { id: DRYER, name: "Sunlu dryer", kind: "dryer", path: "Sunlu dryer" } },
    });
    expect(await within(where()).findByText("Sunlu dryer")).toBeTruthy();
    expect(screen.queryByRole("dialog")).toBeNull();
  });
});

describe("a place saving", () => {
  test("keeps its dialog open until the save lands: Cancel and Escape wait for it", async () => {
    const saving = held();
    window.history.replaceState(null, "", "/filament/places");
    fakeApi({
      "GET /api/filament/places": { body: places },
      "GET /api/filament/reusable-spools": { body: { reusable_spools: [] } },
      "POST /api/filament/places": saving.route,
    });
    render(<FilamentApp />);
    await screen.findByRole("region", { name: "Shelf A" });
    const user = userEvent.setup();

    await user.click(screen.getByRole("button", { name: "Add a place" }));
    const dialog = screen.getByRole("dialog", { name: "Add a place" });
    await user.type(within(dialog).getByLabelText("Name"), "Shelf B");
    await user.click(within(dialog).getByRole("button", { name: "Add place" }));

    expect((within(dialog).getByRole("button", { name: "Cancel" }) as HTMLButtonElement).disabled).toBe(true);
    fireEvent(dialog, new Event("cancel", { cancelable: true }));
    expect(screen.getByRole("dialog", { name: "Add a place" })).toBeTruthy();

    saving.send({ status: 201, body: { id: "new" } });
    await screen.findByRole("region", { name: "Not placed" });
    expect(screen.queryByRole("dialog")).toBeNull();
  });
});
