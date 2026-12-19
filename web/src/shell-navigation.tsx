import type { FocusEvent } from "react";
import { LIBRARY, WORKSPACE } from "./projects/paths";
import { useIconTooltip } from "./use-icon-tooltip";

const projects = [
  {
    label: "Library",
    href: LIBRARY,
    icon: "M2 6V4.5A1.5 1.5 0 0 1 3.5 3H8l2 2h6.5A1.5 1.5 0 0 1 18 6.5v8A1.5 1.5 0 0 1 16.5 16h-13A1.5 1.5 0 0 1 2 14.5V6ZM2 8h16",
  },
  { label: "Workspace", href: WORKSPACE, icon: "m2 6 8-4 8 4-8 4-8-4Zm0 4 8 4 8-4M2 14l8 4 8-4" },
  {
    label: "Settings",
    href: "/settings",
    icon: "m8 2-.5 2.2-1.2.7-2.2-.7-1.8 3.1L4 8.8v1.4l-1.7 1.5 1.8 3.1 2.2-.7 1.2.7L8 17h3.6l.5-2.2 1.2-.7 2.2.7 1.8-3.1-1.7-1.5V8.8l1.7-1.5-1.8-3.1-2.2.7-1.2-.7-.5-2.2H8Zm4.5 7.5a2.7 2.7 0 1 1-5.4 0 2.7 2.7 0 0 1 5.4 0Z",
  },
];

const workshop = [
  {
    label: "Printers",
    href: "/",
    icon: "M3.5 2.5h13v15h-13zM3.5 5.5h13M6 5.5v2l4 3 4-3v-2M6 15.5v-2h8v2H6Zm-2.5 0h13",
  },
  {
    label: "Filament",
    href: "/filament",
    icon: "M18 10a8 8 0 1 1-16 0 8 8 0 0 1 16 0Zm-5.5 0a2.5 2.5 0 1 1-5 0 2.5 2.5 0 0 1 5 0ZM10 4.5v3m0 5v3M4.5 10h3m5 0h3M10 18h8",
  },
  ...projects,
];

type Destination = (typeof workshop)[number];

type NavigationProps = {
  current: string;
  standaloneProjects: boolean;
  collapsed: boolean;
  onSelect: () => void;
};

export function WorkshopLinks({ current, standaloneProjects, collapsed, onSelect }: NavigationProps) {
  return (standaloneProjects ? projects : workshop).map((item) => (
    <SidebarLink key={item.href} item={item} active={item.label === current} collapsed={collapsed} onClick={onSelect} />
  ));
}

type LinkProps = { item: Destination; active: boolean; collapsed: boolean; onClick: () => void };

function SidebarLink({ item, active, collapsed, onClick }: LinkProps) {
  const tip = useIconTooltip(!collapsed);
  const tooltipEvents = collapsed
    ? {
        onPointerEnter: tip.beginHover,
        onPointerLeave: tip.endHover,
        onFocus: (event: FocusEvent<HTMLAnchorElement>) =>
          tip.setFocused(event.currentTarget.matches(":focus-visible")),
        onBlur: () => tip.setFocused(false),
        onPointerDown: tip.dismiss,
      }
    : undefined;
  return (
    <a
      href={item.href}
      aria-label={item.label}
      aria-current={active ? "page" : undefined}
      onClick={onClick}
      {...tooltipEvents}
    >
      <SidebarIcon path={item.icon} />
      <span className="sidebar-link-label">{item.label}</span>
      {tip.open && (
        <span className="sidebar-tooltip" role="tooltip">
          {item.label}
        </span>
      )}
    </a>
  );
}

export function SidebarToggle({ collapsed, onClick }: { collapsed: boolean; onClick: () => void }) {
  const label = collapsed ? "Expand sidebar" : "Collapse sidebar";
  return (
    <button className="sidebar-width-button" type="button" aria-label={label} title={label} onClick={onClick}>
      <SidebarIcon
        path={`M4 2.5h12A1.5 1.5 0 0 1 17.5 4v12a1.5 1.5 0 0 1-1.5 1.5H4A1.5 1.5 0 0 1 2.5 16V4A1.5 1.5 0 0 1 4 2.5ZM7.5 2.5v15 ${collapsed ? "m3.5-10 2.5 2.5-2.5 2.5" : "m5.5-10-2.5 2.5 2.5 2.5"}`}
      />
    </button>
  );
}

function SidebarIcon({ path }: { path: string }) {
  return (
    <svg viewBox="0 0 20 20" aria-hidden="true" focusable="false">
      <path d={path} />
    </svg>
  );
}
