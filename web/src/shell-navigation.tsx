import type { FocusEvent, Ref } from "react";
import { signInHere } from "./access";
import { appHref, isIngress } from "./app-path";
import { LIBRARY, WORKSPACE } from "./projects/paths";
import { filamentBrand, prism3dRepository, SidebarAbout } from "./sidebar-about";
import { useIconTooltip } from "./use-icon-tooltip";
import "./sidebar-help.css";

const projects = [
  {
    label: "Library",
    href: LIBRARY,
    icon: "M2 6V4.5A1.5 1.5 0 0 1 3.5 3H8l2 2h6.5A1.5 1.5 0 0 1 18 6.5v8A1.5 1.5 0 0 1 16.5 16h-13A1.5 1.5 0 0 1 2 14.5V6ZM2 8h16",
  },
  { label: "Workspace", href: WORKSPACE, icon: "m2 6 8-4 8 4-8 4-8-4Zm0 4 8 4 8-4M2 14l8 4 8-4" },
];

const settings = {
  label: "Settings",
  href: "/settings",
  icon: "m8 2-.5 2.2-1.2.7-2.2-.7-1.8 3.1L4 8.8v1.4l-1.7 1.5 1.8 3.1 2.2-.7 1.2.7L8 17h3.6l.5-2.2 1.2-.7 2.2.7 1.8-3.1-1.7-1.5V8.8l1.7-1.5-1.8-3.1-2.2.7-1.2-.7-.5-2.2H8Zm4.5 7.5a2.7 2.7 0 1 1-5.4 0 2.7 2.7 0 0 1 5.4 0Z",
};

const filament = {
  label: "Filament",
  href: "/filament",
  icon: "M18 10a8 8 0 1 1-16 0 8 8 0 0 1 16 0Zm-5.5 0a2.5 2.5 0 1 1-5 0 2.5 2.5 0 0 1 5 0ZM10 4.5v3m0 5v3M4.5 10h3m5 0h3M10 18h8",
};

const monitoring = [
  {
    label: "Printers",
    href: "/",
    icon: "M3.5 2.5h13v15h-13zM3.5 5.5h13M6 5.5v2l4 3 4-3v-2M6 15.5v-2h8v2H6Zm-2.5 0h13",
  },
  filament,
];

export const products = {
  prism3d: { brand: "Prism3D", menu: "Workshop", destinations: [...monitoring, ...projects] },
  filament: { brand: filamentBrand, menu: filamentBrand, destinations: [filament] },
  projects: { brand: "Projects", menu: "Projects", destinations: projects },
};

export type Product = keyof typeof products;
type Destination = (typeof monitoring)[number];

type NavigationProps = {
  current: string;
  guest: boolean;
  product: Product;
  collapsed: boolean;
  onSelect: () => void;
};

export function WorkshopLinks({ current, guest, product, collapsed, onSelect }: NavigationProps) {
  const links = guest && product === "prism3d" ? monitoring : products[product].destinations;
  const destinations =
    guest && !isIngress()
      ? [...links, { label: "Sign in", href: signInHere(), icon: "M10 3h7v14h-7M3 10h10m-4-4 4 4-4 4" }]
      : links;
  return destinations.map((item) => (
    <SidebarLink key={item.href} item={item} active={item.label === current} collapsed={collapsed} onClick={onSelect} />
  ));
}

export function SidebarSettingsLink({
  current,
  onClick,
  ref,
}: {
  current: string;
  onClick?: () => void;
  ref?: Ref<HTMLAnchorElement>;
}) {
  return (
    <SidebarLink ref={ref} item={settings} active={current === settings.label} collapsed={false} onClick={onClick} />
  );
}

type LinkProps = {
  item: Destination;
  active: boolean;
  collapsed: boolean;
  onClick?: (() => void) | undefined;
  ref?: Ref<HTMLAnchorElement> | undefined;
};

function useSidebarTooltip(enabled = true) {
  const tip = useIconTooltip(!enabled);
  const events = enabled
    ? {
        onPointerEnter: tip.beginHover,
        onPointerLeave: tip.endHover,
        onFocus: (event: FocusEvent<HTMLElement>) => tip.setFocused(event.currentTarget.matches(":focus-visible")),
        onBlur: () => tip.setFocused(false),
        onPointerDown: tip.dismiss,
      }
    : undefined;
  return { open: tip.open, events };
}

function SidebarTooltip({ label }: { label: string }) {
  return (
    <span className="sidebar-tooltip" role="tooltip">
      {label}
    </span>
  );
}

function SidebarLink({ item, active, collapsed, onClick, ref }: LinkProps) {
  const tip = useSidebarTooltip(collapsed);
  return (
    <a
      ref={ref}
      className="sidebar-link"
      href={appHref(item.href)}
      aria-label={item.label}
      aria-current={active ? "page" : undefined}
      onClick={onClick}
      {...tip.events}
    >
      <SidebarIcon path={item.icon} />
      <span className="sidebar-link-label">{item.label}</span>
      {tip.open && <SidebarTooltip label={item.label} />}
    </a>
  );
}

export function SidebarToggle({
  collapsed,
  onClick,
  ref,
}: {
  collapsed: boolean;
  onClick: () => void;
  ref: Ref<HTMLButtonElement>;
}) {
  const tip = useSidebarTooltip();
  const [label, chevron] = collapsed
    ? ["Expand sidebar", "m3.5-10 2.5 2.5-2.5 2.5"]
    : ["Collapse sidebar", "m5.5-10-2.5 2.5 2.5 2.5"];
  return (
    <button
      ref={ref}
      className="sidebar-width-button"
      type="button"
      aria-label={label}
      onClick={onClick}
      {...tip.events}
    >
      <SidebarIcon
        path={`M4 2.5h12A1.5 1.5 0 0 1 17.5 4v12a1.5 1.5 0 0 1-1.5 1.5H4A1.5 1.5 0 0 1 2.5 16V4A1.5 1.5 0 0 1 4 2.5ZM7.5 2.5v15 ${chevron}`}
      />
      <span className="sidebar-link-label">{label}</span>
      {collapsed && tip.open && <SidebarTooltip label={label} />}
    </button>
  );
}

export function SidebarHelp({ product }: { product: Product }) {
  const tip = useSidebarTooltip();
  const label = "Prism3D on GitHub";
  return (
    <div className="sidebar-help">
      <div className="sidebar-documentation">
        <SidebarIcon path="M10 5C7 3 4 3 2 4v12c2-1 5-1 8 1 3-2 6-2 8-1V4c-2-1-5-1-8 1Zm0 0v12" />
        <span>Documentation</span> <small>Soon</small>
      </div>
      <SidebarAbout filament={product === "filament"} />
      <a
        className="sidebar-github"
        href={prism3dRepository}
        target="_blank"
        rel="noreferrer"
        aria-label={label}
        {...tip.events}
      >
        <svg viewBox="0 0 16 16" aria-hidden="true" focusable="false">
          <path d="M8 0a8 8 0 0 0-2.53 15.59c.4.07.55-.17.55-.38v-1.49c-2.23.48-2.7-.95-2.7-.95-.36-.92-.89-1.17-.89-1.17-.73-.5.05-.49.05-.49.8.06 1.23.83 1.23.83.72 1.23 1.88.87 2.34.66.07-.52.28-.87.51-1.07-1.78-.2-3.65-.89-3.65-3.96 0-.88.31-1.59.82-2.15-.08-.2-.36-1.02.08-2.12 0 0 .67-.21 2.2.82a7.6 7.6 0 0 1 4 0c1.53-1.04 2.2-.82 2.2-.82.44 1.1.16 1.92.08 2.12.51.56.82 1.27.82 2.15 0 3.08-1.87 3.75-3.65 3.95.29.25.54.73.54 1.48v2.21c0 .21.14.46.55.38A8 8 0 0 0 8 0Z" />
        </svg>
        {tip.open && <SidebarTooltip label={label} />}
      </a>
    </div>
  );
}

function SidebarIcon({ path }: { path: string }) {
  return (
    <svg viewBox="0 0 20 20" aria-hidden="true" focusable="false">
      <path d={path} />
    </svg>
  );
}
