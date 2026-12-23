import { expect, test } from "bun:test";
import { fireEvent, within } from "@testing-library/dom";
import { fixture, history, historyReply, settle, status, tally } from "./fixture";

const BED = { name: "Bed history" };
const BED_CHART = { name: "Bed history chart" };

test("This print shows the bed's target, stats, and a table of samples", async () => {
  const view = fixture(
    (url) =>
      url.pathname === "/ingress/fixture/api/printers/1/history" &&
      url.searchParams.get("series") === "bed" &&
      url.searchParams.get("range") === "print"
        ? historyReply()
        : status(404),
    { ingressPath: "/ingress/fixture" },
  ).mount();
  const table = within(await view.screen.findByRole("table", BED));
  expect(view.panel.shadowRoot).toBeNull();
  expect(view.screen.getByRole("button", { name: "This print", pressed: true })).not.toBeNull();
  expect(view.screen.getAllByRole("listitem", { hidden: true }).map((entry) => entry.textContent)).toEqual([
    "Target",
    "Bed",
  ]);
  expect(view.screen.getAllByRole("term").map((term) => term.textContent)).toEqual(["Now", "Avg", "Min", "Max"]);
  expect(view.stats()).toEqual(["60°", "47°", "25°", "60°"]);
  expect(table.getAllByRole("columnheader").map((heading) => heading.textContent)).toEqual(["Time", "Bed", "Target"]);
  expect(table.getAllByRole("cell").map((cell) => cell.textContent)).toEqual([
    "25°",
    "60°",
    "45°",
    "60°",
    "59.6°",
    "60°",
    "60.1°",
    "60°",
  ]);
});

test("a gap breaks the line, shades the missing interval and is left out of the sample table", async () => {
  const base = history();
  const points = [
    ...base.points.slice(0, 2),
    { at: base.from + 150, value: null, target: null },
    ...base.points.slice(2),
  ];
  const view = fixture(() => historyReply({ points })).mount();
  const chart = await view.screen.findByRole("img", BED_CHART);
  expect(chart.getElementsByTagName("path")).toHaveLength(4); // Two readings and two targets.
  expect(within(chart).getByText("No readings").textContent).toBe("No readings");
  expect(within(view.screen.getByRole("table", BED)).getAllByRole("rowheader")).toHaveLength(4);
});

test("with no gaps there is no band", async () => {
  const view = fixture().mount();
  const chart = await view.screen.findByRole("img", BED_CHART);
  expect(within(chart).queryByText("No readings")).toBeNull();
});

test("a graph longer than a day labels its axis and samples by day", async () => {
  const from = new Date(2026, 11, 8, 10).getTime() / 1000;
  const to = new Date(2026, 11, 15, 10).getTime() / 1000;
  const at = new Date(2026, 11, 14, 9, 5).getTime() / 1000;
  const view = fixture(() => historyReply({ from, to, points: [{ at, value: 60, target: 60 }] })).mount();
  const chart = within(await view.screen.findByRole("img", BED_CHART));
  expect(chart.getByText("Tue").textContent).toBe("Tue");
  expect(chart.getByText("Fri").textContent).toBe("Fri");
  expect(within(view.screen.getByRole("table", BED)).getByRole("rowheader").textContent).toBe("Mon 09:05");
});

test("pointing at the chart shows the nearest reading and its target until the pointer leaves", async () => {
  const view = fixture().mount();
  const chart = await view.screen.findByRole("img", BED_CHART);
  fireEvent.pointerMove(chart, { clientX: 10_000 });
  expect((await view.screen.findByText("60.1° · target 60°")).textContent).toBe("60.1° · target 60°");
  fireEvent.pointerLeave(chart);
  await view.panel.updateComplete;
  expect(view.screen.queryByText("60.1° · target 60°")).toBeNull();
});

test("fan series use percent and have no target legend or column", async () => {
  const series = "fan:Part & auxiliary";
  const view = fixture((url) =>
    url.searchParams.get("series") === series
      ? historyReply({
          points: [
            { at: 1_700_000_000, value: 0, target: null },
            { at: 1_700_000_100, value: 80, target: null },
          ],
          stats: { now: 80, avg: 40, min: 0, max: 80 },
        })
      : status(404),
  ).mount({ series, unit: "%", name: "Part fan" });
  const table = within(await view.screen.findByRole("table", { name: "Part fan history" }));
  expect(table.getAllByRole("columnheader").map((header) => header.textContent)).toEqual(["Time", "Part fan"]);
  expect(view.screen.queryByRole("list", { hidden: true })).toBeNull();
  expect(view.stats()).toEqual(["80%", "40%", "0%", "80%"]);
});

test("each range shows its own readings and keeps focus on the selected control", async () => {
  const readings = new Map([
    ["print", 60],
    ["6h", 6],
    ["24h", 24],
    ["48h", 48],
    ["7d", 7],
  ]);
  const host = fixture((url) => {
    const reading = readings.get(url.searchParams.get("range") ?? "");
    return reading === undefined ? status(400) : historyReply({ stats: tally(reading) });
  });
  const view = host.mount();
  await view.waitForState("ready");
  expect(view.screen.getAllByRole("button").map((button) => button.textContent)).toEqual([
    "This print",
    "6 h",
    "24 h",
    "48 h",
    "7 d",
  ]);
  for (const [label, value] of [
    ["6 h", 6],
    ["24 h", 24],
    ["48 h", 48],
    ["7 d", 7],
    ["This print", 60],
  ] as const) {
    const button = view.screen.getByRole<HTMLButtonElement>("button", { name: label });
    button.focus();
    fireEvent.click(button);
    await view.panel.updateComplete;
    await view.waitForState("ready");
    expect(view.stats()[0]).toBe(`${value}°`);
    expect(view.screen.getByRole("button", { name: label, pressed: true })).toBe(button);
    expect(host.doc.activeElement).toBe(button);
  }
});

test("a late answer for the range left behind cannot replace the selected range's graph", async () => {
  const print = Promise.withResolvers<Response>();
  const started = Promise.withResolvers<RequestInit>();
  const view = fixture((url, init) => {
    if (url.searchParams.get("range") === "24h") return historyReply({ stats: tally(30) });
    started.resolve(init);
    return print.promise;
  }).mount();
  const pending = await started.promise;
  expect(view.state()).toBe("loading");
  fireEvent.click(view.screen.getByRole("button", { name: "24 h" }));
  await view.waitForState("ready");
  expect(view.stats()[0]).toBe("30°");
  expect(pending.signal?.aborted).toBe(true);
  print.resolve(historyReply());
  await settle();
  expect(view.stats()[0]).toBe("30°");
});

test("the last graph stays visible while a different range is loading", async () => {
  const day = Promise.withResolvers<Response>();
  const view = fixture((url) => (url.searchParams.get("range") === "24h" ? day.promise : historyReply())).mount();
  await view.waitForState("ready");
  fireEvent.click(view.screen.getByRole("button", { name: "24 h" }));
  await view.waitForState("retained");
  expect(view.stats()[0]).toBe("60°");
  expect(view.screen.queryByRole("alert")).toBeNull();
  day.resolve(historyReply({ stats: tally(30) }));
  await view.waitForState("ready");
  expect(view.stats()[0]).toBe("30°");
});

test("a failed range keeps the previous graph with a warning and recovers with a new sample", async () => {
  let dayAnswer = status(500);
  const host = fixture((url) => (url.searchParams.get("range") === "24h" ? dayAnswer : historyReply()));
  const view = host.mount();
  const bed = await view.screen.findByRole("table", BED);
  fireEvent.click(view.screen.getByRole("button", { name: "24 h" }));
  await view.screen.findByRole("alert");
  expect(view.state()).toBe("stale");
  expect(view.screen.getByRole("button", { name: "24 h", pressed: true })).not.toBeNull();
  expect(view.screen.getByRole("table", BED)).toBe(bed);
  expect(view.stats()[0]).toBe("60°");
  dayAnswer = historyReply({ stats: tally(30) });
  host.stream().notice(["1"]);
  await view.waitForState("ready");
  expect(view.stats()[0]).toBe("30°");
  expect(view.screen.queryByRole("alert")).toBeNull();
});

test.each(["printer-id", "series"])(
  "changing %s drops another graph even if the next read fails",
  async (attribute) => {
    const view = fixture((url) =>
      url.pathname === "/api/printers/1/history" && url.searchParams.get("series") === "bed"
        ? historyReply()
        : status(500),
    ).mount();
    await view.screen.findByRole("table", BED);
    view.panel.setAttribute(attribute, "another");
    await view.waitForState("failed");
    expect(view.screen.getByRole("alert")).not.toBeNull();
    expect(view.screen.queryByRole("table", BED)).toBeNull();
  },
);

test("without a current job, 24 h is chosen and This print is not offered", async () => {
  const view = fixture(() => historyReply({ job_started: null })).mount();
  await view.waitForState("ready");
  expect(view.screen.getByRole("button", { name: "24 h", pressed: true })).not.toBeNull();
  expect(view.screen.queryByRole("button", { name: "This print" })).toBeNull();
});

test("a later job offers This print without taking the graph off 24 h", async () => {
  let jobStart: number | null = null;
  const host = fixture((url) =>
    historyReply({ job_started: jobStart, stats: tally(url.searchParams.get("range") === "24h" ? 24 : 60) }),
  );
  const view = host.mount();
  await view.waitForState("ready");
  jobStart = 1_700_000_000;
  host.stream().notice(["1"]);
  await view.screen.findByRole("button", { name: "This print", pressed: false });
  expect(view.screen.getByRole("button", { name: "24 h", pressed: true })).not.toBeNull();
  expect(view.stats()[0]).toBe("24°");
});

test("if the focused This print range disappears, focus goes to 24 h", async () => {
  let jobStart: number | null = 1_700_000_000;
  const host = fixture(() => historyReply({ job_started: jobStart }));
  const view = host.mount();
  const print = await view.screen.findByRole<HTMLButtonElement>("button", { name: "This print" });
  print.focus();
  expect(host.doc.activeElement).toBe(print);
  jobStart = null;
  host.stream().notice(["1"]);
  const day = await view.screen.findByRole("button", { name: "24 h", pressed: true });
  expect(host.doc.activeElement).toBe(day);
});
