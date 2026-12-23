import type { BrowserRuntime, RequestContext } from "@prism3d/shared/runtime";
import { hostOwner, probe, write } from "../requests";
import {
  accountRecord,
  type Checks,
  type Connection,
  checkPrinters,
  connect,
  discovery,
  type Enrollment,
  enroll,
  type Printer,
  readAccounts,
  status,
} from "./api";

export type Task =
  | { action: "connect"; name: string; account?: Connection | undefined }
  | { action: "printers"; account: Connection }
  | { action: "test-printers"; account: Connection; printers: Printer[]; prior?: Checks | undefined }
  | { action: "enroll"; account: Connection; printers: Enrollment[] };

export async function runPrusa(runtime: BrowserRuntime, signal: AbortSignal, task: Task) {
  const { action, account } = task;
  switch (action) {
    case "connect": {
      let url: string | undefined;
      // Keep provider URLs out of the mutation cache.
      await write(runtime, hostOwner, accountRecord(account), signal, async (context) => {
        url = await connect(context, task.name, account);
      });
      return { action, url };
    }
    case "enroll":
      await write(runtime, hostOwner, accountRecord(account), signal, (context) =>
        enroll(context, account, task.printers),
      );
      return { action };
    case "printers":
      return probe(runtime, hostOwner, signal, async (context) => {
        const found = await discovery(context, account);
        return { action, found, accounts: await readback(context) };
      });
    case "test-printers":
      return probe(runtime, hostOwner, signal, async (context) => {
        const checks = await checkPrinters(context, account, task.printers);
        return { action, checks: new Map([...(task.prior ?? []), ...checks]), accounts: await readback(context) };
      });
    default: {
      const exhaustive: never = action;
      return exhaustive;
    }
  }
}

export class ReadbackError extends Error {}

async function readback(context: RequestContext) {
  try {
    return await readAccounts(context);
  } catch (error) {
    if (status(error, 401)) throw error;
    throw new ReadbackError("Could not verify the Prusa connections", { cause: error });
  }
}
