import { useEffect, useState } from "react";
import { type FleetLayout, useFleetPreference } from "./fleet-preference";

/** Presentational state belongs to the visit, not to an individual card or the saved default. */
export function useFleetDisplay() {
  const { data, isFetching, refetch } = useFleetPreference();
  const [temporary, setLayout] = useState<FleetLayout | null>(null);
  const [expanded, setExpanded] = useState<ReadonlySet<string>>(() => new Set());
  const layout = temporary ?? data?.layout ?? "cards";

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

  function keepLayoutForInteraction() {
    // A late read must not close a panel the operator has already started using.
    if (isFetching) setLayout((selected) => selected ?? layout);
  }

  return { layout, setLayout, detailsFor, keepLayoutForInteraction };
}

export type FleetDisplay = ReturnType<typeof useFleetDisplay>;
