import { addSpools } from "../data/add-spools";
import { FROM_PRINTERS, navigate } from "../data/location";
import { stalePlacement } from "../data/placement-review";
import { forgetSpoolSearch } from "../data/remembered-search";
import { customRequest } from "./custom-form";
import { type Draft, refused } from "./editor";
import { request } from "./form";
import { labelTab, showLabel } from "./label";
import type { FormScreen } from "./screens";

type Save = {
  screen: FormScreen;
  draft: Draft;
  print: boolean;
  current: () => boolean;
  setDraft: (draft: Draft) => void;
};

export async function saveSpool({ screen, draft, print, current, setDraft }: Save) {
  if (draft.save.kind === "sending" || (draft.save.kind === "refused" && draft.save.code === stalePlacement)) return;
  const checked =
    screen.kind === "catalog"
      ? request(draft.form, screen.color)
      : customRequest(draft.form, screen.values, draft.typed, screen.start);
  if (!checked.ok) return setDraft(refused(draft, checked));
  const tab = labelTab(print);
  setDraft({ ...draft, save: { kind: "sending" } });
  try {
    const added = await addSpools(checked.body, draft.form.placementReview);
    if (!current()) return showLabel(tab);
    showLabel(tab, added.ok ? added.codes[0] : undefined);
    if (!added.ok) return setDraft(refused(draft, added));
    forgetSpoolSearch();
    navigate(addedAddress(added.codes, screen.kind === "catalog" && Boolean(screen.slot)));
  } catch {
    showLabel(tab);
    if (current()) setDraft(refused(draft, { ok: false, error: "The spool could not be saved. Try again." }));
  }
}

function addedAddress(codes: readonly string[], printer: boolean) {
  const [code] = codes;
  return codes.length === 1 && code
    ? `/filament/spools/${code}${printer ? `?${FROM_PRINTERS}` : ""}`
    : "/filament/spools";
}
