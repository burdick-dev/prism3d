import { describe, expect, test } from "bun:test";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../../__tests__/fake-api";
import { history, printer } from "../../__tests__/fixtures";
import { noDetails } from "../../data/details";
import type { History } from "../../data/history";
import type { Printer } from "../../data/printers";
import { PrinterCard } from "../printer-card";

/** A printer with a bed Prism3D can set and a part fan, whose history answers with `answer`. */
function card(answer: (query: URLSearchParams) => History = () => history(), overrides: Partial<Printer> = {}) {
  const api = fakeApi({
    "GET /api/printers/1/history": (sent) => ({ body: answer(new URLSearchParams(sent.query)) }),
  });
  const shown = printer({
    job_state: "printing",
    bed_temp: 60.1,
    settable: ["bed"],
    details: { ...noDetails, fans: [{ label: "Part", percent: 80, id: "1" }] },
    ...overrides,
  });
  const actions = {
    busy: false,
    onEdit() {},
    onRemove() {},
    onControl() {},
    onStop() {},
    async onSetTemperature() {
      return { ok: true } as const;
    },
  };
  render(<PrinterCard printer={shown} actions={actions} />);
  return api;
}

async function open(name: RegExp, title: string) {
  await userEvent.setup().click(screen.getByRole("button", { name }));
  const panel = within(screen.getByRole("dialog", { name: title }));
  await panel.findByRole("table");
  return panel;
}

describe("a panel's history", () => {
  test("shows this print's readings: the legend, the stats, and a table of the samples", async () => {
    const api = card();
    const panel = await open(/^Bed/, "Bed");
    const sent = api.sent("GET", "/api/printers/1/history")[0];
    expect(new URLSearchParams(sent.query).get("series")).toBe("bed");
    expect(new URLSearchParams(sent.query).get("range")).toBe("print");
    expect(panel.getByRole("button", { name: "This print" }).getAttribute("aria-pressed")).toBe("true");
    expect(panel.getByText("Target", { selector: "li" })).toBeTruthy();
    const stats = panel.getAllByRole("term").map((term) => `${term.textContent} ${term.nextSibling?.textContent}`);
    expect(stats).toEqual(["Now 60°", "Avg 47°", "Min 25°", "Max 60°"]);
    const table = panel.getByRole("table", { name: "Bed history" });
    const rows = within(table).getAllByRole("row").slice(1);
    expect(rows.map((row) => row.textContent?.slice(5))).toEqual(["25°60°", "45°60°", "59.6°60°", "60.1°60°"]);
  });

  test("marks where Prism3D restarted, and only when that is inside the range", async () => {
    const restarted = history();
    card(() => ({ ...restarted, started: restarted.from + 150 }));
    const panel = await open(/^Bed/, "Bed");
    expect(await panel.findByText("Prism3D restarted")).toBeTruthy();
  });

  test("a range from before the restart has no mark, as nothing before it is known", async () => {
    card();
    const panel = await open(/^Bed/, "Bed");
    expect(panel.queryByText("Prism3D restarted")).toBeNull();
  });

  test("a gap in the readings breaks the line, and the table leaves it out", async () => {
    const base = history();
    const points = [
      ...base.points.slice(0, 2),
      { at: base.from + 150, value: null, target: null },
      ...base.points.slice(2),
    ];
    card(() => ({ ...base, points }));
    const panel = await open(/^Bed/, "Bed");
    const dialog = screen.getByRole("dialog", { name: "Bed" });
    expect(dialog.querySelectorAll("path.reading").length).toBe(2);
    expect(within(panel.getByRole("table")).getAllByRole("row").length).toBe(5);
  });

  test("pointing at the graph shows the reading and target at that time", async () => {
    card();
    await open(/^Bed/, "Bed");
    const dialog = screen.getByRole("dialog", { name: "Bed" });
    fireEvent.pointerMove(dialog.querySelector("rect.hit") as Element, { clientX: 10_000 });
    expect(await within(dialog).findByText("60.1° · target 60°")).toBeTruthy();
    fireEvent.pointerLeave(dialog.querySelector("rect.hit") as Element);
    expect(within(dialog).queryByText("60.1° · target 60°")).toBeNull();
  });

  test("a fan's graph is in percent, with no legend since it has no target", async () => {
    const fan = history({
      points: [
        { at: 1_700_000_000, value: 0, target: null },
        { at: 1_700_000_100, value: 80, target: null },
      ],
      stats: { now: 80, avg: 40, min: 0, max: 80 },
    });
    const api = card(() => fan);
    const panel = await open(/^Part/, "Part fan");
    expect(new URLSearchParams(api.sent("GET", "/api/printers/1/history")[0].query).get("series")).toBe("fan:Part");
    expect(panel.queryByText("Target", { selector: "li" })).toBeNull();
    expect(panel.getByRole("table", { name: "Part fan history" })).toBeTruthy();
    expect(panel.getAllByRole("definition").map((value) => value.textContent)).toEqual(["80%", "40%", "0%", "80%"]);
  });

  test("details and Set temperature are folded under the graph", async () => {
    card(undefined, { job_state: "standby" });
    const panel = await open(/^Bed/, "Bed");
    const more = panel.getByText("Details and Set temperature").closest("details") as HTMLDetailsElement;
    expect(more.open).toBe(false);
    await userEvent.setup().click(panel.getByText("Details and Set temperature"));
    expect(more.open).toBe(true);
    expect(within(more).getByRole("form", { name: "Set temperature" })).toBeTruthy();
    expect(within(more).queryByRole("button", { name: "Set temperature" })).toBeNull();
  });
});

describe("the range switch", () => {
  test("24 h asks for the last day", async () => {
    const api = card();
    const panel = await open(/^Bed/, "Bed");
    await userEvent.setup().click(panel.getByRole("button", { name: "24 h" }));
    await waitFor(() =>
      expect(
        api.sent("GET", "/api/printers/1/history").map((sent) => new URLSearchParams(sent.query).get("range")),
      ).toContain("day"),
    );
    expect(panel.getByRole("button", { name: "24 h" }).getAttribute("aria-pressed")).toBe("true");
  });

  test("a late answer for the range left behind does not replace the one chosen since", async () => {
    let answerPrint: (body: History) => void = () => {};
    const day = history({ stats: { now: 30, avg: 30, min: 30, max: 30 } });
    fakeApi({
      "GET /api/printers/1/history": (sent) =>
        new URLSearchParams(sent.query).get("range") === "day"
          ? { body: day }
          : new Promise((resolve) => {
              answerPrint = (body) => resolve({ body });
            }),
    });
    render(<PrinterCard printer={printer({ job_state: "printing", bed_temp: 60 })} />);
    await userEvent.setup().click(screen.getByRole("button", { name: /^Bed/ }));
    const panel = within(screen.getByRole("dialog", { name: "Bed" }));
    await userEvent.setup().click(panel.getByRole("button", { name: "24 h" }));
    await waitFor(() => expect(panel.getAllByRole("definition")[0].textContent).toBe("30°"));
    await act(async () => answerPrint(history()));
    expect(panel.getAllByRole("definition")[0].textContent).toBe("30°");
  });

  test("with no current job, only 24 h is offered", async () => {
    card(() => history({ job_started: null }), { job_state: "standby" });
    const panel = await open(/^Bed/, "Bed");
    expect(panel.queryByRole("button", { name: "This print" })).toBeNull();
    expect(panel.getByRole("button", { name: "24 h" }).getAttribute("aria-pressed")).toBe("true");
  });
});
