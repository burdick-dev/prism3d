import type { BrowserRuntime, Resource } from "@prism3d/shared/runtime";
import { readOnce } from "../data/query";
import { providers } from "../settings/invoice";

/** Use a fresh lookup when the reader says its model was removed, never an older roster. */
export async function noProviders(runtime: BrowserRuntime, signal: AbortSignal, visit: string): Promise<boolean> {
  if (signal.aborted) return false;
  const probe: Resource<boolean> = {
    owner: providers.owner,
    key: [...providers.key, "invoice-recovery", visit],
    staleTime: 0,
    read: async (context) => (await providers.read(context)).providers.length === 0,
  };
  try {
    return await readOnce(probe, signal, runtime);
  } catch {
    return false;
  }
}
