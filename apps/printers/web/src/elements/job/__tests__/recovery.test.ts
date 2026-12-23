import { afterEach, describe, expect, test } from "bun:test";
import { fireEvent, waitFor, within } from "@testing-library/dom";
import type { PrinterError } from "../../../fleet-data/errors";
import type { RecoveryAction } from "../recovery-data";
import { cleanup, deferred, mount, printer, x1c } from "./fixture";

afterEach(cleanup);

const path = "/api/printers/recovery-test/recovery";
const get = `GET ${path}`;
const check = `GET ${path}?refresh=true`;
const post = `POST ${path}`;
const offer = "11111111-1111-4111-8111-111111111111";
const next = "22222222-2222-4222-8222-222222222222";
const fault = {
  message: "extrusion.clogged",
  category: "extrusion",
  level: "act",
  place: "job",
  title: "Check filament extrusion",
  detail: "Check the filament path.",
  code: "07FF-8007",
  link: "https://wiki.bambulab.com/en/hms/error-code",
  link_label: "Bambu error-code reference",
} satisfies PrinterError;
const machine = printer({
  id: "recovery-test",
  model: x1c,
  job_state: "paused",
  job_name: "Bracket.3mf",
  job_started_at: 1680000000,
  bambu_controls: "verified",
  errors: [fault],
});
const retry = "Retry feeding";
const readNow = "Check printer now";
const choices = (actions: RecoveryAction[] = ["retry_feeding"], token = offer, code = fault.code) => ({
  state: "offered",
  code,
  offer: token,
  actions,
});
const receipt = (state: string, action: RecoveryAction = "retry_feeding", code = fault.code) => ({
  state,
  code,
  offer,
  action,
});
const status = (code: number) => new Response(null, { status: code });
type View = Awaited<ReturnType<typeof mount>>;

async function confirm(view: View, name = retry) {
  await view.click(name);
  const confirmation = view.screen.getByRole("group", { name: `Confirm: ${name}?` });
  await view.click(name, within(confirmation));
}

function sent(view: View) {
  return view.requests.filter(({ target }) => target === post).map(({ body }) => body);
}

function announced(view: View, state: string) {
  return waitFor(() => expect(view.summary.getByRole("status").getAttribute("data-state")).toBe(state));
}

describe("fault recovery choices", () => {
  test("paired extrusion choices share their fault, and Cancel and Escape return focus without sending", async () => {
    const view = await mount(machine, {
      routes: { [get]: () => Response.json(choices(["retry_feeding", "extruded_continue"])) },
    });
    const panel = within(view.summary.getByRole("region", { name: fault.title }));
    const retryButton = await panel.findByRole("button", { name: retry });
    const nextButton = panel.getByRole("button", { name: "Filament extruded — continue" });
    expect(
      panel.getByRole("link", { name: "Bambu error-code reference (opens the maker's page)" }).getAttribute("href"),
    ).toBe(fault.link);
    expect(panel.getByText("Did filament come out of the nozzle?").tagName).toBe("STRONG");
    await view.click(retry, panel);
    const confirmation = panel.getByRole("group", { name: "Confirm: Retry feeding?" });
    const focused = panel.getByText("Confirm: Retry feeding?");
    expect(view.doc.activeElement).toBe(focused);
    expect(within(confirmation).getByRole("button", { name: retry }).getAttribute("aria-describedby")).toBe(
      confirmation.getAttribute("aria-describedby"),
    );
    fireEvent.keyDown(focused, { key: "Escape" });
    await view.job.updateComplete;
    expect(view.doc.activeElement).toBe(retryButton);
    await view.click("Filament extruded — continue", panel);
    await view.click("Cancel", panel);
    expect(view.doc.activeElement).toBe(nextButton);
    expect(sent(view)).toEqual([]);
    expect(view.summary.queryByRole("button", { name: "Resume" })).toBeNull();
  });

  test("refill sends its exact action and only the read-only status check confirms resumption", async () => {
    const runout = { ...fault, code: "0700-8011", title: "Filament ran out", message: "filament.ran_out" };
    const answer = deferred<Response>();
    const view = await mount(
      { ...machine, errors: [runout] },
      {
        routes: {
          [get]: () => Response.json(choices(["refill_resume"], offer, runout.code)),
          [post]: () => answer.promise,
          [check]: () => Response.json(receipt("resumed", "refill_resume", runout.code)),
        },
      },
    );
    const live = view.summary.getByRole("status");
    await confirm(view, "Filament replaced — resume");
    await announced(view, "sending");
    expect(view.summary.queryByRole("button", { name: "Filament replaced — resume" })).toBeNull();
    expect(sent(view)).toEqual([{ offer, action: "refill_resume" }]);
    answer.resolve(Response.json(receipt("pending", "refill_resume", runout.code)));
    await announced(view, "pending");
    expect(view.summary.getByText("Paused").getAttribute("data-state")).toBe("paused");
    await view.click(readNow);
    await view.update({ ...machine, job_state: "printing", errors: [] });
    await announced(view, "resumed");
    expect(view.summary.getByRole("status")).toBe(live);
    expect(view.summary.getByText("Printing").getAttribute("data-state")).toBe("printing");
    expect(view.requests.some(({ target }) => target === check)).toBe(true);
    expect(sent(view)).toEqual([{ offer, action: "refill_resume" }]);
  });

  test("the H3C unload fault offers only its server-supplied Retry after fixing", async () => {
    const unload = {
      ...fault,
      code: "0700-801D",
      title: "Filament couldn't unload",
      detail: "Check for broken or stuck filament in the print tool, or a stuck spool. Fix it before retrying.",
    };
    const view = await mount(
      { ...machine, model: { ...x1c, id: "bambu-h3c", name: "Bambu Lab H3C" }, errors: [unload] },
      { routes: { [get]: () => Response.json(choices(["retry_fixed"], offer, unload.code)) } },
    );
    const panel = within(view.summary.getByRole("region", { name: unload.title }));
    await view.click("Retry after fixing", panel);
    expect(panel.getByText(unload.detail).tagName).toBe("P");
    expect(panel.getByRole("group", { name: "Confirm: Retry after fixing?" }).hasAttribute("aria-describedby")).toBe(
      true,
    );
    expect(panel.queryByText("Did filament come out of the nozzle?")).toBeNull();
  });
});

describe("ineligible or uncertain recovery", () => {
  test.each([503, "lost"] as const)(
    "an uncertain POST (%s) only allows status checks, even after reload",
    async (failure) => {
      let read = choices();
      const routes = {
        [get]: () => Response.json(read),
        [check]: () => Response.json(read),
        [post]: () => {
          if (failure === "lost") throw new TypeError("network connection lost");
          return status(failure);
        },
      };
      const first = await mount(machine, { routes });
      await confirm(first);
      await announced(first, "not_confirmed");
      await first.click(readNow);
      expect(first.summary.queryByRole("button", { name: retry })).toBeNull();
      first.job.remove();
      first.runtime.setSession(null);

      const reloaded = await mount(machine, { routes });
      await announced(reloaded, "not_confirmed");
      await reloaded.click(readNow);
      expect(reloaded.requests.some(({ target }) => target === check)).toBe(true);
      expect(reloaded.summary.queryByRole("button", { name: retry })).toBeNull();
      expect(sent(first)).toEqual([{ offer, action: "retry_feeding" }]);
      expect(sent(reloaded)).toEqual([]);

      read = choices(["retry_feeding"], next);
      await reloaded.click(readNow);
      expect((await reloaded.summary.findByRole("button", { name: retry })).hasAttribute("disabled")).toBe(false);
      expect(reloaded.summary.queryByRole("button", { name: readNow })).toBeNull();
    },
  );

  test("a stale POST cannot revive the same offer even on an explicit status check", async () => {
    const checked = deferred<Response>();
    const routes = {
      [get]: () => Response.json(choices()),
      [check]: () => checked.promise,
      [post]: () => status(409),
    };
    const view = await mount(machine, { routes });
    await confirm(view);
    await announced(view, "stale");
    await view.click(readNow);
    expect(view.summary.getByRole("button", { name: "Checking printer…" }).getAttribute("aria-disabled")).toBe("true");
    checked.resolve(Response.json(choices()));
    expect((await view.summary.findByRole("button", { name: readNow })).hasAttribute("aria-disabled")).toBe(false);
    expect(view.summary.queryByRole("button", { name: retry })).toBeNull();
    expect(sent(view)).toEqual([{ offer, action: "retry_feeding" }]);
  });

  test.each([401, 403])("a GET %s leaves the original guidance without recovery controls", async (code) => {
    const view = await mount(machine, { routes: { [get]: () => status(code) } });
    await waitFor(() => expect(view.requests.some(({ target }) => target === get)).toBe(true));
    const panel = within(view.summary.getByRole("region", { name: fault.title }));
    expect(panel.getByText(fault.detail).tagName).toBe("P");
    expect(panel.getByRole("link").getAttribute("href")).toBe(fault.link);
    expect(panel.queryByRole("button")).toBeNull();
    expect(view.summary.getByRole("status").hasAttribute("data-state")).toBe(false);
  });
});

describe("recovery eligibility", () => {
  test("an offer for a different fault does not attach to the primary job error", async () => {
    const slotFault = { ...fault, place: "slot", title: "Filament ran out", code: "HMS 0700-2100-0002-0007" } as const;
    const view = await mount(
      { ...machine, errors: [slotFault, fault] },
      {
        routes: { [get]: () => Response.json(choices(["refill_resume"], offer, "0700-8011")) },
      },
    );
    await waitFor(() => expect(view.requests.some(({ target }) => target === get)).toBe(true));
    expect(view.summary.getAllByRole("region", { name: fault.title })).toHaveLength(1);
    expect(view.summary.queryByRole("button", { name: "Filament replaced — resume" })).toBeNull();
  });

  test("running jobs, HMS-only faults, and unrelated models never read recovery", async () => {
    const view = await mount({ ...machine, job_state: "printing" });
    await view.update({ ...machine, errors: [{ ...fault, code: "HMS 0700-2100-0002-0007" }] });
    await view.update({ ...machine, model: printer().model });
    expect(view.requests).toEqual([]);
  });

  test("losing the session removes a visible recovery offer and never sends it", async () => {
    const view = await mount(machine, { routes: { [get]: () => Response.json(choices()) } });
    const button = await view.summary.findByRole("button", { name: retry });
    view.runtime.setSession(null);
    await view.job.updateComplete;
    expect(view.summary.queryByRole("button", { name: retry })).toBeNull();
    fireEvent.click(button);
    expect(sent(view)).toEqual([]);
  });
});

describe("recovery telemetry", () => {
  test("an unread explicit check preserves uncertainty, and a later check can report a changed job", async () => {
    let failed = true;
    const view = await mount(machine, {
      routes: {
        [get]: () => Response.json(choices()),
        [check]: () => (failed ? status(503) : Response.json(receipt("changed"))),
        [post]: () => Response.json(receipt("not_confirmed")),
      },
    });
    await confirm(view);
    await view.click(readNow);
    const live = view.summary.getByRole("status");
    await waitFor(() => expect(live.getAttribute("data-unread")).toBe("true"));
    expect(live.getAttribute("data-state")).toBe("not_confirmed");
    failed = false;
    await view.click(readNow);
    await announced(view, "changed");
    expect(view.summary.queryByRole("button", { name: retry })).toBeNull();
    expect(sent(view)).toEqual([{ offer, action: "retry_feeding" }]);
  });

  test("a rejection does not restore its action unless the server offers a new confirmation", async () => {
    let read = choices();
    const view = await mount(machine, {
      routes: {
        [get]: () => Response.json(read),
        [post]: () => Response.json(receipt("rejected")),
      },
    });
    await confirm(view);
    await announced(view, "rejected");
    expect(view.summary.queryByRole("button", { name: retry })).toBeNull();
    read = choices(["retry_feeding"], next);
    expect(
      (await view.summary.findByRole("button", { name: retry }, { timeout: 7_000 })).hasAttribute("disabled"),
    ).toBe(false);
  }, 8_000);

  test("a POST permission refusal removes recovery controls while retaining the original fault", async () => {
    const view = await mount(machine, { routes: { [get]: () => Response.json(choices()), [post]: () => status(403) } });
    await confirm(view);
    const panel = within(view.summary.getByRole("region", { name: fault.title }));
    await waitFor(() => expect(view.summary.getByRole("status").hasAttribute("data-state")).toBe(false));
    expect(panel.queryByRole("button")).toBeNull();
    expect(panel.getByRole("link").getAttribute("href")).toBe(fault.link);
  });

  test("a receipt bound to a different action cannot confirm a send", async () => {
    const view = await mount(machine, {
      routes: {
        [get]: () => Response.json(choices()),
        [post]: () => Response.json(receipt("resumed", "extruded_continue")),
      },
    });
    await confirm(view);
    await announced(view, "not_confirmed");
    expect(view.summary.queryByRole("button", { name: retry })).toBeNull();
  });

  test("a late receipt cannot replace a different displayed job", async () => {
    const answer = deferred<Response>();
    const sentToApi = deferred<void>();
    const view = await mount(machine, {
      routes: {
        [get]: () => Response.json(choices()),
        [post]: () => {
          sentToApi.resolve();
          return answer.promise;
        },
      },
    });
    await confirm(view);
    await sentToApi.promise;
    await view.update({ ...machine, job_state: "printing", errors: [], job_started_at: 1_690_000_000 });
    answer.resolve(Response.json(receipt("resumed")));
    await new Promise<void>((resolve) => setImmediate(resolve));
    await view.job.updateComplete;
    expect(view.summary.getByText("Printing").getAttribute("data-state")).toBe("printing");
    expect(view.summary.getByRole("status").hasAttribute("data-state")).toBe(false);
  });

  test("disconnect releases an in-flight recovery status read", async () => {
    const started = deferred<AbortSignal | null | undefined>();
    const answer = deferred<Response>();
    const view = await mount(machine, {
      routes: {
        [get]: (init) => {
          started.resolve(init.signal);
          return answer.promise;
        },
      },
    });
    const signal = await started.promise;
    view.job.remove();
    expect(signal?.aborted).toBe(true);
    answer.resolve(Response.json(choices()));
  });
});
