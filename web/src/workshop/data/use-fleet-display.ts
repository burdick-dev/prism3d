import { useEffect, useState } from "react";
import { type FleetLayout, useFleetPreference } from "./fleet-preference";

/** Presentational state belongs to the visit, not to an individual card or the saved default. */
export function useFleetDisplay() {
  const { data, isPending, isFetching, refetch } = useFleetPreference();
  const [temporary, setLayout] = useState<FleetLayout | null>(null);
  const [expanded, setExpanded] = useState<ReadonlySet<string>>(() => new Set());
  const layout = temporary ?? data ?? "cards";
  const ready = temporary !== null || (!isPending && !isFetching);

  useEffect(() => {
    function restore(event: PageTransitionEvent) {
      // Back/Forward may restore this React tree rather than creating a new one.
      if (!event.persisted) return;
      setLayout(null);
      setExpanded(new Set());
      void refetch();
    }

    window.addEventListener("pageshow", restore);
    return () => window.removeEventListener("pageshow", restore);
  }, [refetch]);

  function toggle(id: string) {
    setExpanded((current) => {
      const next = new Set(current);
      if (!next.delete(id)) next.add(id);
      return next;
    });
  }

  function detailsFor(id: string) {
    return layout === "compact" ? { expanded: expanded.has(id), onToggle: () => toggle(id) } : undefined;
  }

  return { layout, ready, setLayout, detailsFor };
}

export type FleetDisplay = ReturnType<typeof useFleetDisplay>;
