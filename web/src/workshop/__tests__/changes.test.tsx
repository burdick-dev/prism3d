import { describe, expect, jest, test } from "bun:test";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../__tests__/fake-api";
import { readCurrent, STREAM, startChanges } from "../data/changes";
import { noDetails } from "../data/details";
import type { Printer } from "../data/printers";
import { keys, workshopClient } from "../data/query";
import { notices } from "../data/requests";
import { WorkshopScreen } from "../screen";
import { history, printer, u1Model } from "./fixtures";

const LIST = "/api/printers";
const u1 = printer({ id: "1", name: "U1" });

/** The workshop open, with its change stream given to it but not open yet. */
async function open(printers = [u1]) {
  const api = fakeApi({
    [`GET ${LIST}`]: { body: printers },
    "GET /api/printer-models": { body: [u1Model] },
    "GET /api/printers/1/history": { body: history() },
    "GET /api/printers/2/history": { body: history() },
  });
  const stream = api.stream(STREAM);
  render(<WorkshopScreen />);
  await screen.findByRole("heading", { name: printers[0]?.name ?? "" });
  expect(stream.opened()).toBe(1);
  const reads = () => api.sent("GET", LIST).length;
  return { api, stream, reads };
}

/** Opens the stream, and waits for the list it reads again as it opens. */
async function opened(stream: { open: () => void }, reads: () => number) {
  const before = reads();
  await act(async () => stream.open());
  await waitFor(() => expect(reads()).toBeGreaterThan(before));
}

describe("the workshop's change stream", () => {
  test("a printer changed elsewhere shows at once, without reading the list again", async () => {
    const { stream, reads } = await open();
    await opened(stream, reads);
    const before = reads();

    await act(async () => stream.send("printer", { ...u1, name: "U1 by the window" }));

    expect(await screen.findByRole("heading", { name: "U1 by the window" })).toBeTruthy();
    expect(reads()).toBe(before);
  });

  test("a printer added elsewhere joins the list, and one removed leaves it", async () => {
    const { stream, reads } = await open();
    await opened(stream, reads);

    await act(async () => stream.send("printer", printer({ id: "2", name: "Bench" })));
    expect(await screen.findByRole("heading", { name: "Bench" })).toBeTruthy();
    await act(async () => stream.send("removed", { id: "1" }));

    await waitFor(() => expect(screen.queryByRole("heading", { name: "U1" })).toBeNull());
    expect(screen.getByRole("heading", { name: "Bench" })).toBeTruthy();
  });

  test("a reset reads the list again: the service may have missed a change", async () => {
    const { api, stream, reads } = await open();
    await opened(stream, reads);

    api.route(`GET ${LIST}`, { body: [{ ...u1, name: "U1 renamed" }] });
    await act(async () => stream.send("reset", {}));

    expect(await screen.findByRole("heading", { name: "U1 renamed" })).toBeTruthy();
  });

  test("while it is open the list is not read on a timer; once it drops, it is again", async () => {
    // The list is read again every two seconds while the stream is down, so the clock is the test's.
    jest.useFakeTimers();
    try {
      const { stream, reads } = await open();
      await act(async () => stream.open());
      await act(async () => {});
      const quiet = reads();
      await act(async () => jest.advanceTimersByTime(10_000));
      expect(reads()).toBe(quiet);

      await act(async () => stream.drop());
      await act(async () => {});
      const dropped = reads();
      expect(dropped).toBeGreaterThan(quiet);
      await act(async () => jest.advanceTimersByTime(2_000));
      expect(reads()).toBeGreaterThan(dropped);
    } finally {
      jest.useRealTimers();
    }
  });

  test("a new sample reads again only the open graphs of the printer it names", async () => {
    const shown = printer({
      id: "1",
      name: "U1",
      job_state: "printing",
      bed_temp: 60.1,
      settable: ["bed"],
      details: noDetails,
    });
    const { api, stream, reads } = await open([shown]);
    await opened(stream, reads);
    await userEvent.setup().click(screen.getByRole("button", { name: /^Bed/ }));
    await within(screen.getByRole("dialog", { name: "Bed" })).findByRole("table");
    const graph = () => api.sent("GET", "/api/printers/1/history").length;
    const before = graph();

    await act(async () => stream.send("sampled", { ids: ["2"] }));
    await act(async () => {});
    expect(graph()).toBe(before);
    await act(async () => stream.send("sampled", { ids: ["1"] }));

    await waitFor(() => expect(graph()).toBe(before + 1));
  });
});

describe("a list read on its way while the stream is open", () => {
  test("a printer removed while the list is on its way stays removed when the older list comes", async () => {
    const { api, stream, reads } = await open();
    await opened(stream, reads);
    let answer: (reply: { body: unknown }) => void = () => undefined;
    api.route(`GET ${LIST}`, () => new Promise((resolve) => (answer = resolve)));
    const before = reads();
    await act(async () => stream.send("reset", {}));
    await waitFor(() => expect(reads()).toBeGreaterThan(before));
    // The read that reset started took the list before the printer was removed.
    api.route(`GET ${LIST}`, { body: [] });

    await act(async () => stream.send("removed", { id: "1" }));
    await act(async () => answer({ body: [u1] }));

    await waitFor(() => expect(workshopClient.isFetching({ queryKey: keys.printers })).toBe(0));
    expect(screen.queryByRole("heading", { name: "U1" })).toBeNull();
  });

  test("a list read still lands while printer events keep coming", async () => {
    const { api, stream, reads } = await open();
    await opened(stream, reads);
    const answers: ((reply: { body: unknown }) => void)[] = [];
    api.route(`GET ${LIST}`, () => new Promise((resolve) => answers.push(resolve)));
    await act(async () => stream.send("reset", {}));
    await waitFor(() => expect(answers.length).toBe(1));

    for (let poll = 0; poll < 3; poll++) await act(async () => stream.send("printer", u1));
    await act(async () => answers[0]?.({ body: [printer({ id: "2", name: "Bench" }), u1] }));

    expect(await screen.findByRole("heading", { name: "Bench" })).toBeTruthy();
  });

  test("a printer removed while the list is on its way stays removed when that read fails", async () => {
    const { api, stream, reads } = await open();
    await opened(stream, reads);
    let answer: (reply: { status: number }) => void = () => undefined;
    api.route(`GET ${LIST}`, () => new Promise((resolve) => (answer = resolve)));
    const before = reads();
    await act(async () => stream.send("reset", {}));
    await waitFor(() => expect(reads()).toBeGreaterThan(before));
    api.route(`GET ${LIST}`, { status: 500 });

    await act(async () => stream.send("removed", { id: "1" }));
    await act(async () => answer({ status: 500 }));

    await waitFor(() => expect(workshopClient.isFetching({ queryKey: keys.printers })).toBe(0));
    expect(screen.queryByRole("heading", { name: "U1" })).toBeNull();
  });
});

describe("a list that could not be read while the stream is open", () => {
  test("a list whose first read failed is read when an event comes", async () => {
    const api = fakeApi({
      [`GET ${LIST}`]: { status: 500 },
      "GET /api/printer-models": { body: [u1Model] },
    });
    const stream = api.stream(STREAM);
    render(<WorkshopScreen />);
    await act(async () => stream.open());
    await screen.findByText(notices.unread);

    api.route(`GET ${LIST}`, { body: [u1] });
    await act(async () => stream.send("printer", u1));

    expect(await screen.findByRole("heading", { name: "U1" })).toBeTruthy();
  });

  test("a list read stopped as the stream opens does not keep an event from reading the list", async () => {
    let calls = 0;
    const api = fakeApi({
      [`GET ${LIST}`]: () => (calls++ === 0 ? new Promise(() => undefined) : { status: 500 }),
      "GET /api/printer-models": { body: [u1Model] },
    });
    const stream = api.stream(STREAM);
    render(<WorkshopScreen />);
    await waitFor(() => expect(calls).toBe(1));
    await act(async () => stream.open());
    await screen.findByText(notices.unread);

    api.route(`GET ${LIST}`, { body: [u1] });
    await act(async () => stream.send("printer", u1));

    expect(await screen.findByRole("heading", { name: "U1" })).toBeTruthy();
  });

  test("an event does not hide that the list could not be read", async () => {
    const { api, stream, reads } = await open();
    await opened(stream, reads);
    api.route(`GET ${LIST}`, { status: 500 });
    await act(async () => stream.send("reset", {}));
    await screen.findByText(notices.unread);

    await act(async () => stream.send("printer", { ...u1, name: "U1 by the window" }));
    await waitFor(() => expect(workshopClient.isFetching({ queryKey: keys.printers })).toBe(0));

    expect(screen.getByText(notices.unread)).toBeTruthy();
  });

  test("a read that started before another keeps the changes it missed when the other ends first", async () => {
    const api = fakeApi({});
    const stream = api.stream(STREAM);
    const stop = startChanges();
    try {
      let answerOlder: (list: Printer[]) => void = () => undefined;
      let answerNewer: (list: Printer[]) => void = () => undefined;
      const older = readCurrent(() => new Promise((resolve) => (answerOlder = resolve)));
      stream.send("removed", { id: "1" });
      const newer = readCurrent(() => new Promise((resolve) => (answerNewer = resolve)));

      answerNewer([]);
      await newer;
      answerOlder([u1]);

      expect(await older).toEqual([]);
    } finally {
      stop();
    }
  });
});
