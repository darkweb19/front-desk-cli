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
const mainItems: { id: Page; label: string; icon: LucideIcon }[] = [
  { id: "activity", label: "Activity log", icon: ClipboardList },
  { id: "handover", label: "Handover", icon: BookOpen },
  { id: "templates", label: "Templates", icon: LayoutTemplate },
];
const otherItems: { id: Page; label: string; icon: LucideIcon }[] = [
  { id: "reports", label: "Reports", icon: FileStack },
  { id: "history", label: "History", icon: History },
];

export function Sidebar({
  page,
  setPage,
  dark,
  toggleTheme,
}: {
  page: Page;
  setPage: (page: Page) => void;
  dark: boolean;
  toggleTheme: () => void;
}) {
  function item({ id, label, icon: Icon }: (typeof mainItems)[number]) {
    return (
      <button
        key={id}
        className={`nav-item ${page === id ? "active" : ""}`}
        aria-label={label}
        title={label}
        aria-current={page === id ? "page" : undefined}
        onClick={() => setPage(id)}
      >
        <Icon size={18} strokeWidth={1.8} />
        <span>{label}</span>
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
        <div>
          <strong>FrontDesk</strong>
          <small>Shift workspace</small>
        </div>
      </div>
      <nav aria-label="Main navigation">
        <div className="nav-label">Workspace</div>
        {mainItems.map(item)}
        <div className="nav-label nav-label-spaced">Records</div>
        {otherItems.map(item)}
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
