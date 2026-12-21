import { describe, expect, mock, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { render, screen, within } from "../../__tests__/as-member";
import { fakeApi } from "../../__tests__/fake-api";
import { DeleteSpool } from "../spool-page/delete-spool";
import { shelf, spool12 } from "./spool-fixtures";

const PATH = "/api/filament/spools/K7Q2M";
const moving = { prints: 2, grams: 140, drying_runs: 1, tags: 1 };

function open(routes: Parameters<typeof fakeApi>[0]) {
  const api = fakeApi({
    "GET /api/filament/spools": { body: shelf },
    "GET /api/filament/spools/used-up": { body: { spools: [] } },
    ...routes,
  });
  const onDeleted = mock(() => {});
  render(<DeleteSpool spool={spool12} onDeleted={onDeleted} onCancel={() => {}} />);
  return { api, onDeleted, user: userEvent.setup() };
}

describe("deleting a spool with prints recorded", () => {
  test("its prints move to the spool chosen, with or without their grams", async () => {
    const { api, onDeleted, user } = open({
      [`GET ${PATH}/deleting`]: { body: moving },
      [`DELETE ${PATH}`]: { status: 204 },
    });
    const dialog = await screen.findByRole("dialog", {
      name: "Delete spool K7Q2M (Polymaker PolyTerra PLA Aqua Blue)",
    });
    expect(within(dialog).getByText("2 prints, 140 g")).toBeTruthy();
    expect(within(dialog).getByText("1 tag")).toBeTruthy();

    await user.click(within(dialog).getByRole("button", { name: "Delete and move" }));
    expect(within(dialog).getByText("Choose the spool its prints and drying runs move to.")).toBeTruthy();
    expect(api.sent("DELETE", PATH)).toEqual([]);

    await user.selectOptions(await within(dialog).findByLabelText("Move them to"), "B3XR9");
    expect(within(dialog).getByText(/^B3XR9 would have 70 g left\./)).toBeTruthy();
    await user.click(within(dialog).getByLabelText("Take the 140 g off B3XR9 too"));
    expect(within(dialog).getByText(/^B3XR9 keeps 210 g\./)).toBeTruthy();
    await user.click(within(dialog).getByRole("button", { name: "Delete and move" }));

    expect(api.sent("DELETE", PATH)[0]?.query).toBe("?replacement=B3XR9&take_usage=false");
    expect(onDeleted).toHaveBeenCalledTimes(1);
  });

  test("a refused delete says why and stays open", async () => {
    const { onDeleted, user } = open({
      [`GET ${PATH}/deleting`]: { body: moving },
      [`DELETE ${PATH}`]: { status: 422, body: { error: "The replacement is removed. Choose a spool that is not." } },
    });
    const picker = await screen.findByLabelText("Move them to");
    await user.selectOptions(picker, "M2FZC");
    await user.click(screen.getByRole("button", { name: "Delete and move" }));

    expect(await screen.findByText("The replacement is removed. Choose a spool that is not.")).toBeTruthy();
    expect(onDeleted).not.toHaveBeenCalled();
  });

  test("when what it has recorded cannot be read, it asks plainly", async () => {
    open({ [`GET ${PATH}/deleting`]: { status: 500 } });

    expect(
      await screen.findByRole("alertdialog", { name: "Delete spool K7Q2M (Polymaker PolyTerra PLA Aqua Blue)?" }),
    ).toBeTruthy();
  });
});
