import { missingEngines } from "../../settings/projects/legacy/providers";
import type { SearxngEngines, SearxngSearchIssue } from "./api";

export type SearxngSetupIssue = Exclude<SearxngSearchIssue, "searxng_engines_changed">;

export function engineSetupIssue(catalog: SearxngEngines | null | undefined): SearxngSetupIssue | undefined {
  if (!catalog) return;
  if (!catalog.selected.length) return "searxng_engines_required";
  if (missingEngines(catalog).length) return "searxng_engines_missing";
  return undefined;
}
