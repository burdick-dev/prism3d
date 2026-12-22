import { useState } from "react";
import { Picker } from "../../picker";
import { Machine } from "../card/machine";
import type { PrinterModel } from "../data/printers";

/** The model, with each option's drawing. The chosen id is posted as `model`. */
export function ModelPicker({
  models,
  initial,
  defaultOpen = false,
}: {
  models: PrinterModel[];
  initial?: string | undefined;
  defaultOpen?: boolean;
}) {
  const [chosen, setChosen] = useState(initial ?? models[0]?.id ?? "");
  return (
    <Picker
      label="Model"
      name="model"
      value={chosen}
      onChange={setChosen}
      defaultOpen={defaultOpen}
      hint="Sets the drawing on the card. Toolheads and temperatures are read from the printer."
      items={models.map((model) => ({
        id: model.id,
        title: model.name,
        detail: model.description,
        art: <Machine drawing={model.drawing} size={40} />,
      }))}
    />
  );
}
