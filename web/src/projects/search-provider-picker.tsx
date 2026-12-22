import type { Ref } from "react";
import type { SearchProviderInfo } from "./data/api";
import { providerName } from "./data/provider";

type PickerProps = {
  choices: SearchProviderInfo[];
  available: ReadonlySet<string>;
  loadingEngines: boolean;
  selected: string;
  saved?: string | null | undefined;
  onSelect: (id: string) => void;
  ref: Ref<HTMLSelectElement>;
};

function optionLabel(choice: SearchProviderInfo, loading: boolean, available: boolean, isDefault: boolean) {
  if (loading) return `${choice.name} · Checking engines…`;
  if (!available) return `${choice.name} · ${choice.has_api_key || isDefault ? "Setup needed" : "Not configured"}`;
  return isDefault ? `${choice.name} · Your default` : choice.name;
}

export function SearchProviderPicker({
  choices,
  available,
  loadingEngines,
  selected,
  saved,
  onSelect,
  ref,
}: PickerProps) {
  return (
    <div className="project-search-provider">
      <select
        ref={ref}
        aria-label="Search with"
        value={selected}
        onChange={(event) => onSelect(event.currentTarget.value)}
      >
        {/* A removed default must not make the browser display the first usable provider instead. */}
        {!choices.some(({ id }) => id === selected) && (
          <option value={selected} disabled>
            {providerName(selected)} · Setup needed
          </option>
        )}
        {choices.map((choice) => {
          const { id } = choice;
          const loading = id === "searxng" && loadingEngines;
          const usable = available.has(id);
          return (
            <option key={id} value={id} disabled={loading || !usable}>
              {optionLabel(choice, loading, usable, id === saved)}
            </option>
          );
        })}
      </select>
    </div>
  );
}
