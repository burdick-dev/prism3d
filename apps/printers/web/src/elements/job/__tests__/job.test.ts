import { afterEach, describe, expect, test } from "bun:test";
import { fireEvent, within } from "@testing-library/dom";
import { noDetails } from "../../../fleet-data/details";
import { personalPrinter } from "../../../fleet-data/fleet-printer";
import type { Printer } from "../../../fleet-data/printers";
import type { PrusaLink } from "../../../fleet-data/prusa-links";
import { cleanup, deferred, mount, printer } from "./fixture";

afterEach(cleanup);

const ended = 1_765_300_320;
const clock = (at: number) =>
  new Intl.DateTimeFormat(undefined, { hour: "numeric", minute: "2-digit" }).format(at * 1000);
const preparing = { ...noDetails, layer: 0, total_layers: 268, preparing: "Auto bed levelling" };
const paused = ended - 600;
const held = { label: "Left", temperature: 219.6, target: 220, active: true };

describe("job progress and preparation", () => {
  test("a running job reports a determinate percentage, including its accessible range", async () => {
    const { summary } = await mount(printer({ job_state: "printing", job_progress: 0.42 }));
    const progress = summary.getByRole("progressbar", { name: "Job progress" });
    expect(progress.getAttribute("aria-valuenow")).toBe("42");
    expect(progress.getAttribute("aria-valuemin")).toBe("0");
    expect(progress.getAttribute("aria-valuemax")).toBe("100");
    expect(summary.getByText("Printing").getAttribute("data-state")).toBe("printing");
    expect(summary.getByText("42%").textContent).toBe("42%");
  });

  test("preparation shows its reported step and start, not a percent or layer", async () => {
    const { summary } = await mount(
      printer({
        job_state: "printing",
        job_progress: 0.3,
        job_started_at: ended,
        details: { ...preparing, preparing_step: [2, 4] },
      }),
    );
    expect(summary.getByRole("progressbar", { name: "Preparing" }).getAttribute("aria-valuenow")).toBeNull();
    expect(summary.getByText("Auto bed levelling").tagName).toBe("STRONG");
    expect(summary.getByText("Step 2 of 4").tagName).toBe("STRONG");
    expect(summary.getByText(`Started ${clock(ended)}`).tagName).toBe("P");
    expect(summary.queryByText("Layer 0 of 268")).toBeNull();
    expect(summary.queryByText("30%")).toBeNull();
  });

  test("preparation without a reported start or planned steps does not make either up", async () => {
    const { summary } = await mount(printer({ job_state: "printing", details: preparing }));
    const state = summary.getByText("Preparing");
    expect(state.parentElement?.textContent?.trim()).toBe("Preparing");
    expect(
      summary
        .getAllByRole("paragraph")
        .filter((line) => line.textContent?.trim())
        .map((line) => line.textContent?.trim()),
    ).toEqual(["Preparing", "Auto bed levelling", "Bracket"]);
  });

  test("idle, offline and printing without progress have no determinate bar", async () => {
    const { summary, update } = await mount(printer());
    expect(summary.getByText("Idle").getAttribute("data-state")).toBe("idle");
    expect(summary.queryByRole("progressbar")).toBeNull();
    await update(
      printer({
        status: "unavailable",
        job_state: "printing",
        job_progress: 0.42,
        offline_since: ended,
      }),
    );
    expect(summary.getByText(`since ${clock(ended)}`).tagName).toBe("SPAN");
    expect(summary.getByText("Was printing · 42%").tagName).toBe("STRONG");
    expect(summary.queryByRole("progressbar")).toBeNull();
    await update(printer({ job_state: "printing", job_progress: null }));
    expect(summary.queryByRole("progressbar")).toBeNull();
  });
});

describe("a paused job", () => {
  test("shows which layer and when it paused, and whether the nozzle is held hot", async () => {
    const { summary } = await mount(
      printer({
        job_state: "paused",
        job_progress: 0.42,
        paused_at: paused,
        toolheads: [held],
        details: { ...noDetails, layer: 112, total_layers: 268 },
      }),
    );
    expect(summary.getByText("Paused at layer 112").tagName).toBe("STRONG");
    expect(summary.getByText(clock(paused)).tagName).toBe("SPAN");
    expect(summary.getByText("Nozzle held at 220°").tagName).toBe("P");
  });

  test("shows the pause time without a layer and the plate number instead of a cold nozzle target", async () => {
    const { summary } = await mount(
      printer({
        job_state: "paused",
        paused_at: paused,
        toolheads: [{ ...held, target: 0 }],
        details: { ...noDetails, plate: 2 },
      }),
    );
    expect(summary.getByText(`Paused at ${clock(paused)}`).tagName).toBe("STRONG");
    expect(summary.getByText("Plate 2").tagName).toBe("P");
  });

  test("a pause Prism3D did not see keeps the time left instead of inventing a time or layer", async () => {
    const { summary } = await mount(printer({ job_state: "paused", job_progress: 0.42, remaining_seconds: 5400 }));
    expect(summary.getByText("1 h 30 m left").tagName).toBe("STRONG");
  });
});

describe("a job that ended", () => {
  test("a finished job with an observed end shows time, duration, and the separate plate prompt", async () => {
    const { summary } = await mount(
      printer({
        job_state: "complete",
        job_progress: 1,
        job_ended_at: ended,
        print_duration: 4620,
      }),
    );
    expect(summary.getByText("Finished").getAttribute("data-state")).toBe("finished");
    expect(summary.getByRole("progressbar").getAttribute("aria-valuenow")).toBe("100");
    expect(summary.getByText(`Done at ${clock(ended)}`).tagName).toBe("STRONG");
    expect(summary.getByText("took 1 h 17 m").tagName).toBe("SPAN");
    expect(summary.getByRole("button", { name: "Plate cleared" }).hasAttribute("disabled")).toBe(false);
  });

  test("an unobserved finish shows only how long it took, without a made-up time", async () => {
    const { summary } = await mount(printer({ job_state: "complete", job_progress: 1, print_duration: 4620 }));
    expect(summary.getByText("Took 1 h 17 m").tagName).toBe("P");
    expect(summary.getAllByRole("strong").map((each) => each.textContent?.trim())).toEqual(["100%"]);
  });

  test("a stopped job reports which layer it stopped at and how long it ran", async () => {
    const { summary } = await mount(
      printer({
        job_state: "cancelled",
        job_progress: 0.42,
        job_ended_at: ended,
        print_duration: 2700,
        details: { ...noDetails, layer: 112 },
      }),
    );
    expect(summary.getByText("Stopped").getAttribute("data-state")).toBe("stopped");
    expect(summary.getByText("Stopped at layer 112").tagName).toBe("STRONG");
    expect(summary.getByText(clock(ended)).tagName).toBe("SPAN");
    expect(summary.getByText("Ran 45 m").tagName).toBe("P");
    expect(summary.getByRole("progressbar").getAttribute("aria-valuenow")).toBe("42");
  });

  test("a failed job shows its layer and can have its plate cleared", async () => {
    const { summary } = await mount(printer({ job_state: "error", details: { ...noDetails, layer: 112 } }));
    expect(summary.getByText("Failed at layer 112").tagName).toBe("STRONG");
    expect(summary.getByRole("button", { name: "Plate cleared" }).hasAttribute("disabled")).toBe(false);
  });

  test("without a layer, a stopped job still shows when it stopped", async () => {
    const { summary } = await mount(printer({ job_state: "cancelled", job_ended_at: ended }));
    expect(summary.getByText(`Stopped at ${clock(ended)}`).tagName).toBe("STRONG");
  });

  test("Plate cleared sends the displayed job end through the runtime and a refusal stays under the prompt", async () => {
    const reply = deferred<Response>();
    const { click, requests, summary } = await mount(printer({ job_state: "complete", job_ended_at: ended }), {
      routes: { "POST /api/printers/7/plate-cleared": () => reply.promise },
    });
    await click("Plate cleared");
    expect(summary.getByRole("button", { name: "Plate cleared" }).hasAttribute("disabled")).toBe(true);
    reply.resolve(Response.json({ error: "printing" }, { status: 409 }));
    const notice = await summary.findByRole("alert");
    if (!notice.parentElement) throw new Error("The notice must appear under the plate prompt");
    expect(within(notice.parentElement).getByRole("button", { name: "Plate cleared" })).toBe(
      summary.getByRole("button", { name: "Plate cleared" }),
    );
    expect(requests.find(({ target }) => target === "POST /api/printers/7/plate-cleared")?.body).toEqual({
      ended_at: ended,
    });
    expect(summary.getByRole("button", { name: "Plate cleared" }).hasAttribute("disabled")).toBe(false);
  });

  test("a card without controls shows its ended job without offering Plate cleared", async () => {
    const { summary } = await mount(printer({ job_state: "complete" }), { canOperate: false });
    expect(summary.getByText("Finished").getAttribute("data-state")).toBe("finished");
    expect(summary.queryByRole("button", { name: "Plate cleared" })).toBeNull();
  });
});

describe("the plate image", () => {
  test("the keyed thumbnail and larger image stay under the installed API, and Close returns focus", async () => {
    const { doc, screen, summary, click } = await mount(
      printer({ job_state: "printing", job_progress: 0.4, plate_image: "foo&bar" }),
      { ingressPath: "/local/ingress" },
    );
    const open = "Plate image for Bracket, larger";
    const thumb = summary.getByRole("button", { name: open });
    expect(thumb.querySelector("img")?.getAttribute("src")).toBe(
      "/local/ingress/api/printers/7/plate-image?image=foo%26bar",
    );
    await click(open);
    const dialog = screen.getByRole("dialog", { name: "Plate image for Bracket" });
    const picture = within(dialog).getByRole("img", { name: "Bracket on the plate, as the slicer drew it" });
    expect(picture.getAttribute("src")).toBe("/local/ingress/api/printers/7/plate-image?image=foo%26bar");
    fireEvent.click(within(dialog).getByRole("button", { name: "Close" }));
    expect(dialog.hasAttribute("open")).toBe(false);
    expect(doc.activeElement).toBe(thumb);
  });

  test("cancel from the browser closes the plate view and restores the thumbnail focus", async () => {
    const { doc, screen, click } = await mount(printer({ job_state: "printing", plate_image: "fixture" }));
    const opener = screen.getByRole("button", { name: "Plate image for Bracket, larger" });
    await click("Plate image for Bracket, larger");
    const dialog = screen.getByRole("dialog", { name: "Plate image for Bracket" });
    const cancel = new Event("cancel", { cancelable: true });
    dialog.dispatchEvent(cancel);
    expect(cancel.defaultPrevented).toBe(true);
    expect(dialog.hasAttribute("open")).toBe(false);
    expect(doc.activeElement).toBe(opener);
  });

  test.each<Partial<Printer>>([
    { job_state: "printing", plate_image: null },
    { job_state: "complete", plate_cleared: true, plate_image: "f00d" },
  ])("omits the thumbnail when there is no displayed job image: %j", async (job) => {
    const { summary } = await mount(printer(job));
    expect(summary.queryByRole("button", { name: "Plate image for Bracket, larger" })).toBeNull();
  });
});

test("equivalent job values skip the Lit render when unrelated telemetry changes", async () => {
  const shown = printer({
    job_state: "printing",
    job_progress: 0.42,
    details: { ...noDetails, layer: 42, total_layers: 100 },
  });
  const { job, summary, update } = await mount(shown);
  let updates = 0;
  job.addController({
    hostUpdated: () => {
      updates++;
    },
  });
  await update({
    ...shown,
    job_progress: 0.421,
    bed_temp: 180,
    details: { ...noDetails, layer: 42, total_layers: 100, wifi_dbm: -45, fans: [{ label: "Part", percent: 80 }] },
    toolheads: [{ label: "Left", temperature: 210, target: 220, active: true }],
  });
  expect(updates).toBe(0);
  await update({ ...shown, job_progress: 0.55 });
  expect(summary.getByRole("progressbar").getAttribute("aria-valuenow")).toBe("55");
  expect(updates).toBe(1);
});

test("a linked Prusa estimate supplements the local job and keeps its saved finish time", async () => {
  const local = printer({ job_state: "printing", job_progress: null, job_name: "Local bracket" });
  const end = "2026-01-01T12:00:00Z";
  const cloud = personalPrinter(
    {
      id: "one",
      account_id: "demo",
      revision: "one",
      location: null,
      name: "Cloud printer",
      model: "CORE One",
      connection: "Personal account",
      online: true,
      checked_at: end,
      state: "PRINTING",
    },
    null,
  );
  const link: PrusaLink = {
    local,
    cloud,
    fresh: true,
    extra: {
      fields: ["Progress", "Time left", "Est. finish"],
      hardware: [],
      targets: new Map(),
      missing: [],
      remaining: 20,
      progress: 76.5,
      estimatedEnd: end,
    },
  };
  const { job, summary } = await mount(local);
  job.link = link;
  job.printTotal = "Estimated total 1 h";
  await job.updateComplete;
  expect(summary.getByText("Local bracket").getAttribute("title")).toBe("Local bracket");
  expect(summary.getByRole("progressbar", { name: "Job progress" }).getAttribute("aria-valuenow")).toBe("76.5");
  expect(summary.getByText("<1 m left").tagName).toBe("STRONG");
  expect(summary.getByRole("time").getAttribute("datetime")).toBe(end);
  expect(summary.getByText("Estimated total 1 h").tagName).toBe("P");
  job.link = {
    ...link,
    extra: { fields: ["Time left"], hardware: [], targets: new Map(), missing: [], remaining: 20 },
  };
  await job.updateComplete;
  expect(summary.queryByRole("time")).toBeNull();
  expect(summary.getByText("<1 m left").tagName).toBe("STRONG");
  job.link = { ...link, extra: undefined };
  await job.updateComplete;
  expect(summary.queryByRole("time")).toBeNull();
  expect(summary.getByText("finish time not reported").getAttribute("data-estimate")).toBe("not-reported");
});
