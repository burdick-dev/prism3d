import { navigate } from "../data/location";
import { likeHref } from "../data/spool-details";
import { Menu } from "../menu";

/**
 * The spool page's More menu (Figma 300:2997): Add another like this, Edit purchase and Edit
 * filament, which a spool whose filament is to be chosen leaves out, and Link to the catalog for a
 * custom spool the catalog now has.
 */
export function MoreMenu({
  code,
  copyable = true,
  onEdit,
  onDetails,
  onLink,
}: {
  code: string;
  /** Add another like this, which a spool whose filament is to be chosen has nothing to copy for. */
  copyable?: boolean;
  onEdit: () => void;
  onDetails?: (() => void) | undefined;
  onLink?: (() => void) | undefined;
}) {
  const items = [
    ...(copyable ? [{ label: "Add another like this", action: () => navigate(likeHref(code)) }] : []),
    { label: "Edit purchase", action: onEdit },
    ...(onDetails ? [{ label: "Edit filament", action: onDetails }] : []),
    ...(onLink ? [{ label: "Link to the catalog", action: onLink }] : []),
  ];
  return <Menu trigger="More ▾" className="pill secondary" items={items} />;
}
