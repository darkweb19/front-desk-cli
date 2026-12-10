import type { ReactNode } from "react";
import {
  BookOpen,
  ClipboardList,
  FileStack,
  History,
  LayoutTemplate,
  Moon,
  Sun,
  type LucideIcon,
} from "lucide-react";

export type Page =
  | "activity"
  | "handover"
  | "templates"
  | "reports"
  | "history";
export const workspaceItems: { id: Page; label: string; icon: LucideIcon }[] = [
  { id: "activity", label: "Activity log", icon: ClipboardList },
  { id: "handover", label: "Handover", icon: BookOpen },
  { id: "templates", label: "Templates", icon: LayoutTemplate },
  { id: "reports", label: "Reports", icon: FileStack },
  { id: "history", label: "History", icon: History },
];

export function Sidebar({
  page,
  setPage,
  dark,
  toggleTheme,
  guardSwitcher,
}: {
  page: Page;
  setPage: (page: Page) => void;
  dark: boolean;
  toggleTheme: () => void;
  guardSwitcher: ReactNode;
}) {
  function item({ id, label, icon: Icon }: (typeof workspaceItems)[number], index: number) {
    return (
      <button
        key={id}
        className={`nav-item ${page === id ? "active" : ""}`}
        aria-label={label}
        title={`${label} (Alt+${index + 1})`}
        aria-keyshortcuts={`Alt+${index + 1}`}
        aria-current={page === id ? "page" : undefined}
        onClick={() => setPage(id)}
      >
        <Icon size={18} strokeWidth={1.8} aria-hidden="true" />
        <span>{label}</span>
        <kbd className="nav-shortcut" aria-hidden="true">{index + 1}</kbd>
      </button>
    );
  }
  return (
    <aside className="sidebar">
      <div className="brand">
        <div className="brand-mark" aria-hidden="true">
          <span />
          <span />
          <span />
        </div>
        <div className="brand-copy">
          <strong>FrontDesk</strong>
          <small>210 Simcoe St, TSCC 2430</small>
        </div>
      </div>
      {guardSwitcher}
      <nav aria-label="Main navigation">
        <div className="nav-label">Workspace</div>
        {workspaceItems.slice(0, 3).map(item)}
        <div className="nav-label nav-label-spaced">Records</div>
        {workspaceItems.slice(3).map((entry, index) => item(entry, index + 3))}
      </nav>
      <div className="sidebar-bottom">
        <div className="local-indicator">
          <span /> Saved on this device
        </div>
        <button
          className="theme-toggle"
          aria-label={
            dark ? "Switch to light appearance" : "Switch to dark appearance"
          }
          title={dark ? "Switch to light appearance" : "Switch to dark appearance"}
          onClick={toggleTheme}
        >
          {dark ? <Sun size={17} /> : <Moon size={17} />}{" "}
          <span>{dark ? "Light appearance" : "Dark appearance"}</span>
        </button>
      </div>
    </aside>
  );
}
