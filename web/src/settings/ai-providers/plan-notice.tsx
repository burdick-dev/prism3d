import { Button } from "../../ui";
import { SettingsDialog } from "../settings-dialog";
import { manageUsage } from "./api";

/** Shown once ChatGPT is first connected: whose usage Prism3D's requests count toward, and where to limit it. */
export function PlanNotice({ onDone }: { onDone: () => void }) {
  return (
    <SettingsDialog className="ai-notice" heading="You’re using your ChatGPT plan" busy={false} onCancel={onDone}>
      <p>
        Prism3D’s requests use your ChatGPT plan’s included usage. You can see and limit Prism3D’s share in ChatGPT’s
        settings.
      </p>
      <div className="actions">
        <a className="ai-link-button secondary" href={manageUsage} target="_blank" rel="noreferrer">
          Manage usage ↗
        </a>
        <Button type="button" onClick={onDone}>
          Got it
        </Button>
      </div>
    </SettingsDialog>
  );
}
