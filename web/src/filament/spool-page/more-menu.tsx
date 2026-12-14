import { navigate } from "../data/location";
import { likeHref } from "../data/spool-details";
import { Menu } from "../menu";

/**
<<<<<<< HEAD
 * The spool page's More menu (Figma 300:2997): Add another like this, Edit purchase and Edit filament, and
 * Link to the catalog for a custom spool the catalog now has. It closes on a choice, on Escape, or
 * on a click outside it.
=======
 * The spool page's More menu (Figma 300:2997): Add another like this, Edit and Edit details, and
 * Link to the catalog for a custom spool the catalog now has.
>>>>>>> origin/main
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
