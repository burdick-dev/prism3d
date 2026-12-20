import { useEffect, useRef } from "react";
import { Button } from "../ui";
import type { SearchProviderInfo } from "./data/api";
import { searchSettings } from "./provider-search-status";

type PickerProps = {
  choices: SearchProviderInfo[];
  available: ReadonlySet<string>;
  loadingEngines: boolean;
  selected: string;
  saved?: string | null;
  onSelect: (id: string) => void;
  close: () => void;
};

export function SearchProviderPicker({
  choices,
  available,
  loadingEngines,
  selected,
  saved,
  onSelect,
  close,
}: PickerProps) {
  const list = useRef<HTMLFieldSetElement>(null);
  useEffect(() => {
    const target =
      list.current?.querySelector<HTMLInputElement>("input:checked") ??
      list.current?.querySelector<HTMLInputElement>("input");
    target?.focus();
  }, []);
  return (
    <fieldset
      ref={list}
      id="discover-provider-picker"
      className="card project-panel project-provider-picker"
      onKeyDown={(event) => {
        if (event.key === "Escape") close();
      }}
    >
      <legend>Search with one provider at a time</legend>
      {choices.map((choice) => (
        <ProviderChoice
          key={choice.id}
          choice={choice}
          available={available.has(choice.id)}
          loading={choice.id === "searxng" && loadingEngines}
          checked={choice.id === selected}
          isDefault={choice.id === saved}
          onSelect={onSelect}
        />
      ))}
      <p>
        Switching here lasts for this visit and searches nothing until you press Search.{" "}
        <a href={searchSettings}>Change your default in Settings</a>.
      </p>
      <Button type="button" className="project-chip" onClick={close}>
        Done
      </Button>
    </fieldset>
  );
}

function ProviderChoice({
  choice,
  available,
  loading,
  checked,
  isDefault,
  onSelect,
}: {
  choice: SearchProviderInfo;
  available: boolean;
  loading: boolean;
  checked: boolean;
  isDefault: boolean;
  onSelect: PickerProps["onSelect"];
}) {
  if (loading) return <p>{choice.name} · Checking engines…</p>;
  const status = choice.id === "searxng" ? "Built in · No key" : "Connected";
  if (!available) {
    return (
      <p>
        {choice.name} · {choice.has_api_key || isDefault ? "Setup needed" : "Not configured"} ·{" "}
        <a href={searchSettings}>Open Settings</a>
      </p>
    );
  }
  return (
    <label>
      <input type="radio" name="discover-provider" checked={checked} onChange={() => onSelect(choice.id)} />
      {choice.name} · {status}
      {isDefault ? " · Your default" : ""}
    </label>
  );
}
