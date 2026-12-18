import { useMemo, useState } from "react";
import { Field } from "../../ui";
import { revisionChoices } from "../data/file-api";
import type { Project } from "../data/library-api";
import { useProjectFiles } from "../data/use-library";

const maxInputs = 32;

function inputProblem(tool: string, settings: string) {
  if ([...tool].length > 120) return "Use up to 120 characters for the tool.";
  if ([...settings].length > 1024) return "Use up to 1024 characters for settings.";
}

export function useInputPicker(project: Project, target?: string) {
  const { data } = useProjectFiles(project, { refetchOnMount: false });
  const [ids, setIds] = useState<string[]>([]);
  const [tool, setTool] = useState("");
  const [settings, setSettings] = useState("");
  const { choices, current } = useMemo(() => {
    if (!data?.models) return { choices: [] };
    const revisions = revisionChoices(data);
    const current = revisions.find(({ id }) => id === target);
    return { choices: revisions.filter(({ fileId }) => fileId !== current?.fileId), current };
  }, [data, target]);
  const derivation = ids.length ? { revision_ids: ids, tool: tool || null, settings: settings || null } : undefined;

  function toggle(id: string) {
    setIds((selected) => {
      if (selected.includes(id)) return selected.filter((value) => value !== id);
      return selected.length < maxInputs ? [...selected, id] : selected;
    });
  }

  return {
    models: data?.models,
    current,
    choices,
    ids,
    toggle,
    tool,
    setTool,
    settings,
    setSettings,
    derivation,
    problem: derivation && inputProblem(tool, settings),
  };
}

type PickerProps = {
  picker: ReturnType<typeof useInputPicker>;
  disabled: boolean;
  required?: boolean;
};

export function InputPicker({ picker, disabled, required }: PickerProps) {
  const { choices, ids, toggle } = picker;
  if (!choices.length) return required ? <p>No other files are available as inputs.</p> : null;
  return (
    <>
      <fieldset>
        <legend>Input revisions{required ? "" : " (optional)"}</legend>
        <span className="hint">Choose up to {maxInputs} revisions used to make this file.</span>
        <div className="input-revisions">
          {choices.map(({ id, label }) => {
            const checked = ids.includes(id);
            return (
              <label key={id}>
                <input
                  type="checkbox"
                  checked={checked}
                  disabled={disabled || (!checked && ids.length >= maxInputs)}
                  onChange={() => toggle(id)}
                />
                {label}
              </label>
            );
          })}
        </div>
      </fieldset>
      {ids.length > 0 && (
        <>
          <Field
            label="Tool"
            hint="Optional. Up to 120 characters."
            value={picker.tool}
            disabled={disabled}
            onChange={(event) => picker.setTool(event.currentTarget.value)}
          />
          <label>
            Settings
            <textarea
              rows={3}
              value={picker.settings}
              disabled={disabled}
              onChange={(event) => picker.setSettings(event.currentTarget.value)}
            />
          </label>
          <span className="hint">Optional. Up to 1024 characters of plain text.</span>
        </>
      )}
    </>
  );
}
