import { describe, expect, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { fireEvent, render, screen, waitFor, within } from "../../__tests__/as-member";
import { fakeApi } from "../../__tests__/fake-api";
import { FilamentApp } from "../app";
import type { Spool } from "../data/spools";
import { dryingCard, openSpool as openDrying } from "./drying-fixtures";
import { DRYER, places } from "./place-fixtures";
import { spool12 } from "./spool-fixtures";

const PATH = "/api/filament/spools/K7Q2M";

type Reply = { status?: number; body?: unknown };

/** Escape on a dialog, which the browser sends it as a cancel. */
const pressEscape = (dialog: HTMLElement) => fireEvent(dialog, new Event("cancel", { cancelable: true }));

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
  place: { code: "a", name: "Shelf A", kind: "shelf", path: "Shelf A", column: null, row: null, position: null },
  history: [
    ...spool12.history,
    { kind: "moved", detail: { from: "H2D Workshop", to: "Shelf A" }, at: "2026-12-11T10:00:00Z" },
  ],
};

async function openSpool(routes: Parameters<typeof fakeApi>[0]) {
  window.history.replaceState(null, "", "/filament/spools/K7Q2M");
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

    await user.click(within(where()).getByRole("button", { name: "Return to its home" }));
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

    await user.click(within(where()).getByRole("button", { name: "Return to its home" }));
    expect((await within(where()).findByRole("alert")).textContent).toBe(refusal);
    await user.click(within(where()).getByRole("button", { name: "Move" }));
    const dialog = screen.getByRole("dialog", { name: "Move spool K7Q2M (Polymaker PolyTerra PLA Aqua Blue)" });
    await user.click(await within(dialog).findByRole("radio", { name: /^Shelf A\s*Shelf · 3 columns × 2 rows/ }));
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

    await user.click(within(where()).getByRole("button", { name: "Return to its home" }));
    await user.type(screen.getByLabelText("Or set what is left"), "500");
    await user.click(within(screen.getByRole("form", { name: "Update weight" })).getByRole("button", { name: "Save" }));
    await waitFor(() => expect(screen.getByLabelText("Remaining weight").getAttribute("value")).toBe("500"));

    back.send({ body: atHome });
    await screen.findByText("Shelf A", { selector: ".spool-where" });
    expect(screen.getByLabelText("Remaining weight").getAttribute("value")).toBe("500");
  });

  test("a move on its way keeps Cancel and Escape until it lands", async () => {
    const moving = held();
    const user = await openSpool({ [`PUT ${PATH}/place`]: moving.route });

    await user.click(within(where()).getByRole("button", { name: "Move" }));
    const dialog = screen.getByRole("dialog", { name: "Move spool K7Q2M (Polymaker PolyTerra PLA Aqua Blue)" });
    await user.click(await within(dialog).findByRole("radio", { name: /Sunlu dryer/ }));
    await user.click(within(dialog).getByRole("button", { name: "Move" }));

    expect((within(dialog).getByRole("button", { name: "Cancel" }) as HTMLButtonElement).disabled).toBe(true);
    pressEscape(dialog);
    expect(screen.getByRole("dialog")).toBe(dialog);

    moving.send({
      body: {
        ...spool12,
        place: {
          code: DRYER,
          name: "Sunlu dryer",
          kind: "dryer",
          path: "Sunlu dryer",
          column: null,
          row: null,
          position: null,
        },
      },
    });
    expect(await within(where()).findByText("Sunlu dryer")).toBeTruthy();
    expect(screen.queryByRole("dialog")).toBeNull();
  });
});

describe("a place saving", () => {
  test("keeps Cancel and Escape until the save lands", async () => {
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
    pressEscape(dialog);
    expect(screen.getByRole("dialog")).toBe(dialog);

    saving.send({ status: 201, body: { code: "NW2" } });
    await screen.findByRole("region", { name: "Holding" });
    expect(screen.queryByRole("dialog")).toBeNull();
  });
});

describe("a drying run saving", () => {
  test("keeps Escape until the save lands", async () => {
    const saving = held();
    const { api, user } = await openDrying(spool12, { "POST /api/filament/drying": saving.route });

    await user.click(within(dryingCard()).getByRole("button", { name: "Record drying" }));
    const dialog = await screen.findByRole("dialog", { name: "Record drying" });
    fireEvent.change(within(dialog).getByLabelText("Started"), { target: { value: "2026-12-08T14:00" } });
    await user.click(within(dialog).getByRole("button", { name: "Save drying" }));
    expect(api.sent("POST", "/api/filament/drying")).toHaveLength(1);
    pressEscape(dialog);
    expect(screen.getByRole("dialog")).toBe(dialog);

    saving.send({ status: 201, body: { id: "new" } });
    await waitFor(() => expect(dialog.isConnected).toBe(false));
  });
});
