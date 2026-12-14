import { navigate } from "../data/location";
import { likeHref } from "../data/spool-details";
import { Menu } from "../menu";

/**
 * The spool page's More menu (Figma 300:2997): Add another like this, Edit purchase and Edit
 * filament, and Link to the catalog for a custom spool the catalog now has.
 */
export function MoreMenu({
  number,
  onEdit,
  onDetails,
  onLink,
}: {
  number: number;
  onEdit: () => void;
  onDetails: () => void;
  onLink?: () => void;
}) {
  const items = [
    { label: "Add another like this", action: () => navigate(likeHref(number)) },
    { label: "Edit purchase", action: onEdit },
    { label: "Edit filament", action: onDetails },
    ...(onLink ? [{ label: "Link to the catalog", action: onLink }] : []),
  ];
  return <Menu trigger="More ▾" className="pill secondary" items={items} />;
}
