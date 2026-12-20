import { skipToken, useQuery } from "@tanstack/react-query";
import { useId } from "react";
import { navigateProjects, projectAddress } from "../location";
import { getProjectFiles } from "./file-api";
import { useGroupImport } from "./group-import";
import { type Entry, member, type Review, reviewPlan } from "./import-review";
import { getProject, type Library } from "./library-api";
import { useDestination } from "./use-destination";

export type ReviewProps = {
  library: Library;
  scope?: string;
  review: Review;
  update: (next?: Review) => void;
  reading: boolean;
};

async function snapshot(id: string, signal: AbortSignal) {
  const [project, history] = await Promise.all([getProject(id, signal), getProjectFiles(id, signal)]);
  if (project.id !== id || !project.can_move || history.generation === undefined) {
    throw new Error("This project is no longer available for import.");
  }
  return { project, history };
}

// A focus event must not silently rebase chosen revisions onto a newer generation.
function useHistory(id?: string) {
  const visit = useId();
  const query = useQuery({
    queryKey: ["intake-history", visit, id],
    queryFn: id ? ({ signal }) => snapshot(id, signal) : skipToken,
    staleTime: Infinity,
    gcTime: 0,
    networkMode: "always",
  });
  const current = query.isSuccess && !query.isFetching ? query.data : undefined;
  return { query, current };
}

function without(review: Review, removed: Entry) {
  // ZIP members can only be removed as a unit: the original travels intact.
  const entries = member(removed)
    ? review.entries.filter((item) => !member(item))
    : review.entries.filter((item) => item !== removed);
  if (!entries.length) return undefined;
  const initial = entries.some((item) => item.id === review.initial) ? review.initial : entries[0].id;
  return { ...review, entries, initial };
}

function usePlan({ review, reading, scope, library }: ReviewProps, locked: boolean) {
  const choice = useDestination({ locked: locked || !!review.project });
  const { query, current } = useHistory(review.project?.id);
  const history = current?.history;
  const project = current?.project ?? review.project;
  const result = reviewPlan({ ...review, project }, choice.destination?.id, history);
  const changed = !scope || scope !== library.importScope;
  const disabled = reading || locked;
  return { review, choice, changed, disabled, result, query, history, project };
}

export function useReview(props: ReviewProps) {
  const { review, update, scope } = props;
  const save = useGroupImport((id) => navigateProjects(projectAddress(id), true));
  const state = usePlan(props, save.locked);
  const { plan, files } = state.result;
  const ready = !!plan && !state.changed && !state.disabled;
  function submit() {
    if (ready && plan && scope) save.submit(plan, files, scope);
  }
  function change(item: Entry) {
    update({ ...review, entries: review.entries.map((row) => (row.id === item.id ? item : row)) });
  }
  return { ...state, save, ready, submit, change, remove: (item: Entry) => update(without(review, item)) };
}
