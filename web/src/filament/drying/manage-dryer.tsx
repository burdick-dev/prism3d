import { useState } from "react";
import { Banner } from "../../ui";
import { useDryer } from "../data/automatic-drying";
import { usePlaces } from "../data/use-places";
import { Picker } from "../places/assign-spool";
import { SpoolDialog } from "../spool-page/dialog";
import { DetectionDialog } from "./detection-dialog";
import "./automatic.css";

type Props = { code: string; name: string; onDry: () => void };

/** Admin's dryer menu. A move, a manual record and detection are independent operations. */
export function ManageDryer(props: Props) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <button type="button" className="pill secondary" onClick={() => setOpen(true)}>
        Manage
      </button>
      {open && <Manage {...props} close={() => setOpen(false)} />}
    </>
  );
}

function Manage({ code, name, onDry, close }: Props & { close: () => void }) {
  const { value, failed } = useDryer(code);
  const { value: places, error } = usePlaces();
  const place = places?.places.find((item) => item.code === code);
  const [step, setStep] = useState<"menu" | "move" | "detect">("menu");
  if (step === "move" && place && places) {
    return <Picker target={{ place, position: null }} places={places} close={close} />;
  }
  if (step === "detect" && value) {
    return <DetectionDialog {...{ code, name, close, failed }} dryer={value} />;
  }
  return (
    <SpoolDialog title={`Manage ${name}`} detail="Dryer" className="automatic" onClose={close}>
      <p>Moving a spool and recording a past run are separate actions.</p>
      {error ? <Banner>Spools could not be read. Reopen to try again.</Banner> : null}
      <button type="button" className="pill secondary" disabled={!place || !!error} onClick={() => setStep("move")}>
        Move a spool here
      </button>
      <button
        type="button"
        className="pill secondary"
        onClick={() => {
          close();
          onDry();
        }}
      >
        Record drying
      </button>
      {failed && <Banner>Detection settings could not be read. Reopen to try again.</Banner>}
      {value && (
        <button type="button" className="pill secondary" disabled={failed} onClick={() => setStep("detect")}>
          Automatic detection · {value.config ? "On" : "Off"}
        </button>
      )}
      <button type="button" className="text-link" onClick={close}>
        Close
      </button>
    </SpoolDialog>
  );
}
