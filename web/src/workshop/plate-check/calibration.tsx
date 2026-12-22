import { type ReactNode, useState } from "react";
import { Banner, Button, Field } from "../../ui";
import { initialArea, validArea } from "./area";
import { AutomaticCheck } from "./automatic";
import { type Area, type Calibration, maxReferences, type PlateAction } from "./data";
import { Corners, Photo } from "./photo";
import { References } from "./references";

type Props = { data: Calibration; action: PlateAction };

function calibrationPhoto(data: Calibration, { preview, busy, error }: PlateAction) {
  if (busy || error) return;
  if (preview) return { image: preview.image, alt: "New plate photo", hint: "" };
  const saved = data.references[0];
  if (saved)
    return { image: saved.image, alt: `Empty reference: ${saved.name}`, hint: `Saved reference: ${saved.name}. ` };
  return undefined;
}

function areaChanged(area: Area, saved: Area) {
  return area.some(([x, y], index) => x !== saved[index]?.[0] || y !== saved[index]?.[1]);
}

export function Calibrate({ data, action, children }: Props & { children: ReactNode }) {
  const savedArea = data.area ?? initialArea;
  const [area, setArea] = useState(savedArea);
  const valid = validArea(area);
  const { busy, preview, submit } = action;
  const photo = calibrationPhoto(data, action);

  function edit(next: Area) {
    if (action.saved) action.reset();
    setArea(next);
  }

  return (
    <>
      <section className="card plate-camera">
        <header>
          <h2>Detection area</h2>
          <Button variant="secondary" disabled={!photo} onClick={() => edit(initialArea)}>
            Reset corners
          </Button>
        </header>
        {photo ? (
          <Photo image={photo.image} alt={photo.alt} area={area}>
            <Corners area={area} change={edit} disabled={busy} />
          </Photo>
        ) : (
          <div className="plate-placeholder">{busy ? "Please wait…" : "Take a new photo to begin."}</div>
        )}
        <p className="hint">{photo?.hint}Drag each handle just inside the plate or use the arrow keys.</p>
        {!valid && <Banner>Keep the four corners spaced apart in a clockwise outline with no inward bends.</Banner>}
        <div className="plate-buttons">
          <Button disabled={!photo || !valid} onClick={() => submit({ action: "area", area })}>
            Save area
          </Button>
          <Button variant="secondary" disabled={busy} onClick={() => submit({ action: "preview" })}>
            Take new photo
          </Button>
        </div>
      </section>
      <div className="plate-side">
        <section className="card plate-add">
          <h2>Empty plate reference</h2>
          {data.references.length >= maxReferences ? (
            <p>Remove a reference before adding another.</p>
          ) : (
            <AddReference key={preview?.token} action={action} area={area} valid={valid} />
          )}
        </section>
        <References data={data} action={action} editing />
        <AutomaticCheck data={data} action={action} hasDraft={!!preview || areaChanged(area, savedArea)} />
        {children}
      </div>
    </>
  );
}

function AddReference({ action, area, valid }: { action: PlateAction; area: Area; valid: boolean }) {
  const [name, setName] = useState("");
  const [confirmed, setConfirmed] = useState(false);
  const { preview, busy } = action;
  const ready = preview && !busy;
  const trimmed = name.trim();

  return (
    <>
      <p>Use an empty, seated plate. Keep the camera fixed and check the lighting.</p>
      <Field
        label="Reference name"
        type="text"
        value={name}
        disabled={!ready}
        maxLength={40}
        onChange={(event) => setName(event.target.value)}
      />
      <label className="plate-checkbox">
        <input
          type="checkbox"
          disabled={!ready}
          checked={confirmed}
          onChange={(event) => setConfirmed(event.target.checked)}
        />
        I inspected the plate and it is empty.
      </label>
      <Button
        disabled={!ready || !confirmed || !trimmed || !valid}
        onClick={() => {
          if (preview) action.submit({ action: "add", token: preview.token, name: trimmed, confirmed: true, area });
        }}
      >
        Add empty reference
      </Button>
      <p className="hint">
        {preview ? "Add within five minutes." : "Take a new photo to add a reference."} Adding also saves the outlined
        area.
      </p>
    </>
  );
}
