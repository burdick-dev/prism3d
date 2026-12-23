import { type ReactNode, useId, useState } from "react";
import { readReleaseManifest, releaseNavigation } from "../../host/web/src/release-manifest";
import { useAccess } from "./access";
import { Mark } from "./brand/mark";
import { useNarrowMenu } from "./shell-menu";
import {
  type Product,
  products,
  SidebarHelp,
  SidebarSettingsLink,
  SidebarToggle,
  WorkshopLinks,
} from "./shell-navigation";
import "./shell.css";

/** A null destination keeps the brand and help, without offering navigation before access is verified. */
type Props = { current: string | null; children: ReactNode; product?: Product };

const sidebarKey = "prism3d.sidebar";

function readCollapsed() {
  try {
    return window.localStorage.getItem(sidebarKey) === "collapsed";
  } catch {
    return false;
  }
}

function saveCollapsed(collapsed: boolean) {
  try {
    window.localStorage.setItem(sidebarKey, collapsed ? "collapsed" : "expanded");
  } catch {
    // The sidebar still works for the current page when the browser blocks storage.
  }
}

export function Shell({ current, children, product = "prism3d" }: Props) {
  const [collapsed, setCollapsed] = useState(readCollapsed);
  const menu = useNarrowMenu();
  const navId = useId();

  function toggleSidebar() {
    setCollapsed(!collapsed);
    saveCollapsed(!collapsed);
  }

  return (
    <div className="shell" data-sidebar-collapsed={collapsed || undefined}>
      <aside ref={menu.sidebar} className="sidebar" data-menu-open={menu.open || undefined} onBlur={menu.leave}>
        <SidebarHeader menu={current === null ? null : menu} navId={navId} product={product} />
        <SidebarNavigation current={current} product={product} menu={menu} navId={navId} collapsed={collapsed} />
        <SidebarToggle ref={menu.widthButton} collapsed={collapsed} onClick={toggleSidebar} />
      </aside>
      <main>{children}</main>
    </div>
  );
}

function SidebarNavigation({
  current,
  product,
  menu,
  navId,
  collapsed,
}: {
  current: string | null;
  product: Product;
  menu: ReturnType<typeof useNarrowMenu>;
  navId: string;
  collapsed: boolean;
}) {
  const guest = useAccess().role === "guest" && product !== "projects";
  const [manifest] = useState(() => readReleaseManifest(document));
  const destinations = releaseNavigation(manifest, guest);
  const settings = current !== null && destinations.settings;
  return (
    <div
      className="sidebar-middle"
      onScroll={({ currentTarget }) => {
        currentTarget.style.setProperty("--sidebar-scroll-offset", `${currentTarget.scrollTop}px`);
      }}
    >
      {current !== null && (
        <nav id={navId} aria-label="Main" className="sidebar-links">
          <WorkshopLinks
            current={current}
            guest={guest}
            destinations={destinations.primary}
            collapsed={collapsed}
            onSelect={menu.select}
          />
          {menu.open && settings && (
            <SidebarSettingsLink
              ref={menu.settingsLink}
              item={settings}
              active={current === settings.label}
              onClick={menu.select}
            />
          )}
        </nav>
      )}
      {!collapsed && (
        <div className="sidebar-footer">
          <SidebarHelp product={product} />
          {settings && <SidebarSettingsLink item={settings} active={current === settings.label} />}
        </div>
      )}
    </div>
  );
}

function SidebarHeader({
  menu,
  navId,
  product,
}: {
  menu: Pick<ReturnType<typeof useNarrowMenu>, "button" | "open" | "toggle"> | null;
  navId: string;
  product: Product;
}) {
  return (
    <div className="sidebar-top">
      <div className="sidebar-brand" data-product={product}>
        <Mark className="sidebar-mark" />
        <span>{products[product].brand}</span>
      </div>
      {menu?.open && <span className="sidebar-menu-title">{products[product].menu}</span>}
      {menu && (
        <button
          ref={menu.button}
          type="button"
          className="sidebar-menu-button"
          aria-label={menu.open ? undefined : "Menu"}
          aria-expanded={menu.open}
          aria-controls={navId}
          onClick={menu.toggle}
        >
          {menu.open ? (
            "Close"
          ) : (
            <svg viewBox="0 0 20 20" aria-hidden="true">
              <path d="M2 4h16M2 10h16M2 16h16" />
            </svg>
          )}
        </button>
      )}
    </div>
  );
}
