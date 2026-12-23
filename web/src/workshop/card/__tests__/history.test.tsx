import { describe, expect, test } from "bun:test";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../../__tests__/fake-api";
import { nth } from "../../../__tests__/items";
import { history, printer } from "../../__tests__/fixtures";
import { noDetails } from "../../data/details";
import type { History } from "../../data/history";
import type { Printer } from "../../data/printers";
import { PanelHistory } from "../history";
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
    const sent = nth(api.sent("GET", "/api/printers/1/history"), 0);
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
    expect(panel.getByText("No readings")).toBeTruthy();
  });

  test("with no gap there is no band", async () => {
    card();
    const panel = await open(/^Bed/, "Bed");
    expect(panel.queryByText("No readings")).toBeNull();
  });

  test("a graph longer than a day labels its axis and samples by day", async () => {
    const from = new Date(2026, 11, 8, 10).getTime() / 1000;
    const to = new Date(2026, 11, 15, 10).getTime() / 1000;
    const at = new Date(2026, 11, 14, 9, 5).getTime() / 1000;
    card(() => history({ from, to, job_started: null, points: [{ at, value: 60, target: 60 }] }), {
      job_state: "standby",
    });
    const panel = await open(/^Bed/, "Bed");
    expect(panel.getByText("Tue", { exact: true })).toBeTruthy();
    expect(panel.getByText("Fri", { exact: true })).toBeTruthy();
    const samples = within(panel.getByRole("table"));
    expect(samples.getAllByRole("rowheader").map((sample) => sample.textContent)).toEqual(["Mon 09:05"]);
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
    expect(new URLSearchParams(nth(api.sent("GET", "/api/printers/1/history"), 0).query).get("series")).toBe(
      "fan:Part",
    );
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
  test("This print comes first while a job is current, and each range asks for its own stretch", async () => {
    const api = card();
    const panel = await open(/^Bed/, "Bed");
    const names = panel.getAllByRole("button", { pressed: false }).map((button) => button.textContent);
    expect(panel.getByRole("button", { name: "This print" }).getAttribute("aria-pressed")).toBe("true");
    expect(names.filter((name) => / [hd]$/.test(name ?? ""))).toEqual(["6 h", "24 h", "48 h", "7 d"]);
    for (const [label, range] of [
      ["6 h", "6h"],
      ["24 h", "24h"],
      ["48 h", "48h"],
      ["7 d", "7d"],
    ] as const) {
      await userEvent.setup().click(panel.getByRole("button", { name: label }));
      await waitFor(() =>
        expect(
          api.sent("GET", "/api/printers/1/history").map((sent) => new URLSearchParams(sent.query).get("range")),
        ).toContain(range),
      );
      expect(panel.getByRole("button", { name: label }).getAttribute("aria-pressed")).toBe("true");
    }
  });

  test("a late answer for the range left behind does not replace the one chosen since", async () => {
    let answerPrint: (body: History) => void = () => {};
    const day = history({ stats: { now: 30, avg: 30, min: 30, max: 30 } });
    fakeApi({
      "GET /api/printers/1/history": (sent) =>
        new URLSearchParams(sent.query).get("range") === "24h"
          ? { body: day }
          : new Promise((resolve) => {
              answerPrint = (body) => resolve({ body });
            }),
    });
    render(<PrinterCard printer={printer({ job_state: "printing", bed_temp: 60 })} />);
    await userEvent.setup().click(screen.getByRole("button", { name: /^Bed/ }));
    const panel = within(screen.getByRole("dialog", { name: "Bed" }));
    await userEvent.setup().click(panel.getByRole("button", { name: "24 h" }));
    await waitFor(() => expect(nth(panel.getAllByRole("definition"), 0).textContent).toBe("30°"));
    await act(async () => answerPrint(history()));
    expect(nth(panel.getAllByRole("definition"), 0).textContent).toBe("30°");
  });

  test("a range that cannot be read keeps the graph that was shown", async () => {
    fakeApi({
      "GET /api/printers/1/history": (sent) =>
        new URLSearchParams(sent.query).get("range") === "24h" ? { status: 500 } : { body: history() },
    });
    render(<PrinterCard printer={printer({ job_state: "printing", bed_temp: 60 })} />);
    await userEvent.setup().click(screen.getByRole("button", { name: /^Bed/ }));
    const panel = within(screen.getByRole("dialog", { name: "Bed" }));
    await panel.findByRole("table", { name: "Bed history" });

    await userEvent.setup().click(panel.getByRole("button", { name: "24 h" }));
    await waitFor(() => expect(panel.getByRole("button", { name: "24 h" }).getAttribute("aria-pressed")).toBe("true"));
    await act(async () => {});

    expect(panel.getByRole("table", { name: "Bed history" })).toBeTruthy();
  });

  test("another printer's graph that cannot be read shows no graph, not the last printer's", async () => {
    fakeApi({
      "GET /api/printers/1/history": { body: history() },
      "GET /api/printers/2/history": { status: 500 },
    });
    const shown = render(<PanelHistory printerId="1" series="bed" name="Bed" unit="°" />);
    await screen.findByRole("table", { name: "Bed history" });

    shown.rerender(<PanelHistory printerId="2" series="bed" name="Bed" unit="°" />);
    await act(async () => {});

    await waitFor(() => expect(screen.queryByRole("table", { name: "Bed history" })).toBeNull());
  });

  test("with no current job, This print isn't offered and 24 h is chosen", async () => {
    card(() => history({ job_started: null }), { job_state: "standby" });
    const panel = await open(/^Bed/, "Bed");
    expect(panel.queryByRole("button", { name: "This print" })).toBeNull();
    expect(panel.getByRole("button", { name: "24 h" }).getAttribute("aria-pressed")).toBe("true");
    expect(panel.getByRole("button", { name: "6 h" })).toBeTruthy();
  });

  test("a job that starts once the panel is open is offered, but the graph stays on 24 h", async () => {
    let answers = 0;
    const api = card(() => history({ job_started: answers++ === 0 ? null : 1_700_000_000 }), { job_state: "standby" });
    const panel = await open(/^Bed/, "Bed");
    await panel.findByRole("button", { name: "This print" });
    expect(panel.getByRole("button", { name: "24 h" }).getAttribute("aria-pressed")).toBe("true");
    const ranges = api
      .sent("GET", "/api/printers/1/history")
      .map((sent) => new URLSearchParams(sent.query).get("range"));
    expect(ranges.at(-1)).toBe("24h");
  });
});
