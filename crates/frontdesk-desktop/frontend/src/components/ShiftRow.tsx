import { MoreHorizontal } from "lucide-react";
import type { KeyboardEvent, MouseEvent } from "react";
import { sameShift, shiftName, type HistoryRow, type Shift } from "../api";
import { countsLabel, publicationBadge, shiftKey } from "../history/shiftRecords";
import "./status-badge.css";

/** What every row of a shift list shares. */
export interface ShiftRowActions {
  selected: Shift | null;
  menuShift: Shift | null;
  disabled: boolean;
  onSelect: (shift: Shift) => void;
  /** Right-click, or the Menu key and Shift+F10, on a row. */
  onContextMenu: (event: MouseEvent<HTMLElement>, row: HistoryRow, opener: HTMLElement) => void;
  onMenuKey: (event: KeyboardEvent<HTMLElement>, row: HistoryRow, opener: HTMLElement) => void;
  /** The row's … button. */
  onMenuButton: (row: HistoryRow, opener: HTMLElement) => void;
}

export function ShiftRow({ row, name, showSource, actions }: {
  row: HistoryRow;
  name: string;
  /** Say when the counts came from a report file. */
  showSource: boolean;
  actions: ShiftRowActions;
}) {
  const selected = actions.selected && sameShift(actions.selected, row.shift);
  const expanded = actions.menuShift && sameShift(actions.menuShift, row.shift) ? "true" : undefined;
  const counts = countsLabel(row, showSource);
  const badge = publicationBadge(row);
  return (
    <li className="history-card" onContextMenu={(event) => actions.onContextMenu(event, row, event.currentTarget)}>
      <button
        className={`history-row ${selected ? "selected" : ""}`}
        data-shift={shiftKey(row.shift)}
        onClick={() => actions.onSelect(row.shift)}
        aria-current={selected ? "true" : undefined}
        onContextMenu={(event) => actions.onContextMenu(event, row, event.currentTarget)}
        onKeyDown={(event) => actions.onMenuKey(event, row, event.currentTarget)}
        aria-haspopup="menu"
        aria-expanded={expanded}
        disabled={actions.disabled}
      >
        <strong>{name}</strong>
        <span className="history-row-counts" title={counts}>{counts}</span>
        <span className={`status-badge ${badge.tone}`} title={badge.label}>{badge.label}</span>
      </button>
      <button
        type="button"
        className="icon-button history-actions-trigger"
        aria-label={`Actions for ${shiftName(row.shift)}`}
        aria-haspopup="menu"
        aria-expanded={expanded}
        onClick={(event) => {
          event.stopPropagation();
          actions.onMenuButton(row, event.currentTarget);
        }}
        onContextMenu={(event) => {
          event.preventDefault();
          event.stopPropagation();
        }}
        disabled={actions.disabled}
      >
        <MoreHorizontal size={17} aria-hidden="true" />
      </button>
    </li>
  );
}
