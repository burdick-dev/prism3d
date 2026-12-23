import type { BrowserRuntime } from "@prism3d/shared/runtime";
import type { BambuControls, DeveloperMode, Printer } from "../../fleet-data/printers";
import { noticeName, notices, savedOutcome } from "../../fleet-data/requests";
import { printersOwner, printersResource } from "../../fleet-data/resources";
import { post, printerRecord, probe, responseBody, write } from "./requests";
import type { Problem } from "./view";

export { locationMaxLength, notices } from "../../fleet-data/requests";

export function problem(code: "checkUnusable" | "checkLost" | "lost" | "signedOut"): Problem {
  return { code, message: notices[code] };
}

type Outcome = { ok: true } | { ok: false; problem: Problem };

async function outcome(response: Response): Promise<Outcome> {
  if (response.ok) return { ok: true };
  const { error } = await responseBody(response);
  const result = savedOutcome(response.status, typeof error === "string" ? error : undefined);
  if (result.ok) return result;
  return { ok: false, problem: { code: noticeName(result.notice) ?? "cameraRotation", message: result.notice } };
}

export type PrinterDraft = Record<string, string | boolean | number | null> & {
  bambu_controls?: BambuControls;
  connection_revision?: NonNullable<Printer["connection_revision"]>;
};

function cameraSelection(draft: PrinterDraft) {
  const source = draft["camera_source"];
  const initial = draft["initial_camera_source"];
  if (source === "specific") draft["camera_source"] = `uid:${draft["camera_uid"]}`;
  if (source === "usb") {
    if (draft["usb_id"]) draft["camera_source"] = `usb:${draft["usb_id"]}`;
    else delete draft["camera_source"];
  }
  if (source === "local") {
    if (String(initial).startsWith("usb:") && !String(draft["camera"] ?? "").trim()) draft["forget_camera"] = true;
    delete draft["camera_source"];
  }
  // An unrelated edit from a stale tab must not change a saved source or rotation.
  if (draft["camera_source"] === initial) delete draft["camera_source"];
  delete draft["initial_camera_source"];
  delete draft["camera_uid"];
  delete draft["usb_id"];
}

export function printerDraft(form: HTMLFormElement): PrinterDraft {
  const draft: PrinterDraft = {};
  for (const [key, raw] of new FormData(form)) {
    const value = String(raw);
    draft[key] = ["forget_token", "forget_camera", "forget_snapshot_url"].includes(key) ? value === "1" : value;
  }
  if (!draft["camera"] && !draft["forget_camera"]) delete draft["camera"];
  if (!draft["snapshot_url"]) delete draft["snapshot_url"];
  cameraSelection(draft);
  if (draft["camera_rotation"] !== undefined)
    draft["camera_rotation"] = draft["camera_rotation"] === "" ? null : Number(draft["camera_rotation"]);
  return draft;
}

export async function savePrinter(
  runtime: BrowserRuntime,
  signal: AbortSignal,
  draft: PrinterDraft,
  id?: Printer["id"],
) {
  try {
    return await write(
      runtime,
      printersOwner,
      printerRecord(id),
      signal,
      async (context) => outcome(await post(context, id ? encodeURIComponent(id) : "", draft)),
      (result, _, cache) => {
        if (result.ok || result.problem.code === "gone") cache.invalidate(printersResource.key);
      },
    );
  } catch {
    return { ok: false, problem: problem("lost") } as const;
  }
}

type BambuCheck = { mode: DeveloperMode } | { problem: Problem };

/** Read status only; camera addresses and consent never belong in this request. */
export async function checkBambu(
  runtime: BrowserRuntime,
  signal: AbortSignal,
  draft: PrinterDraft,
  id?: Printer["id"],
): Promise<BambuCheck> {
  const path = id ? `${encodeURIComponent(id)}/bambu-check` : "bambu-check";
  const names = ["model", "name", "location", "address", "serial", "token", "connection_revision"];
  const body = Object.fromEntries(Object.entries(draft).filter(([key]) => names.includes(key)));
  try {
    return await probe(runtime, printersOwner, signal, async (context) => {
      const response = await post(context, path, body);
      const result = await outcome(response);
      if (!result.ok) return { problem: result.problem };
      const { developer_mode: mode } = await responseBody(response);
      if (mode === "on" || mode === "off" || mode === "unverified") return { mode };
      return { problem: problem("checkUnusable") };
    });
  } catch {
    return { problem: problem("checkLost") };
  }
}
