import { type ReactNode, useId, useState } from "react";
import { Mark } from "./brand/mark";
import { useNarrowMenu } from "./shell-menu";
import { SidebarToggle, WorkshopLinks } from "./shell-navigation";
import "./shell.css";

type Props = { current: string; children: ReactNode; standaloneProjects?: boolean };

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

export function Shell({ current, children, standaloneProjects = false }: Props) {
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
        <div className="sidebar-top">
          <div className="sidebar-brand">
            <Mark className="sidebar-mark" />
            <span>{standaloneProjects ? "Projects" : "Prism3D"}</span>
          </div>
          <span className="sidebar-menu-title">{standaloneProjects ? "Projects" : "Workshop"}</span>
          <SidebarToggle collapsed={collapsed} onClick={toggleSidebar} />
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
        </div>
        <nav id={navId} aria-label="Main" className="sidebar-links">
          <WorkshopLinks
            current={current}
            standaloneProjects={standaloneProjects}
            collapsed={collapsed}
            onSelect={menu.select}
          />
        </nav>
        <Mark className="sidebar-rail-mark" />
      </aside>
      <main>{children}</main>
    </div>
  );
}
