import { ChevronLeft, ChevronRight } from "lucide-react";
import type { HistoryWeek } from "../api";
import { weekDate } from "../history/useHistoryWeek";
import { weekName, weekRange } from "../history/weeks";
import "./week-bar.css";

export function WeekBar({ week, recordOpen, onOpen }: {
  week: HistoryWeek;
  /** A one-pane window showing a record hides the bar with the list. */
  recordOpen: boolean;
  onOpen: (date: string | null) => void;
}) {
  const open = week.week;

  // An arrow at the end stays focusable, so stepping there keeps your place.
  function step(label: string, date: string | null, Icon: typeof ChevronLeft) {
    return (
      <button type="button" className="week-step" aria-label={label} title={label}
        aria-disabled={date === null || undefined} onClick={() => { if (date !== null) onOpen(date); }}>
        <Icon size={17} aria-hidden="true" />
      </button>
    );
  }

  return (
    <div className={`week-bar-frame ${recordOpen ? "record-open" : ""}`}>
      <div className="week-bar" role="group" aria-label="Week">
        {step("Earlier week", week.earlier, ChevronLeft)}
        <div className="week-recent">
          {week.recent.map((span) => (
            <button type="button" key={span.start} aria-pressed={span.start === open.start}
              onClick={() => onOpen(weekDate(span))}>
              <span className="week-name">{weekName(span.weeksAgo)}</span>
              <span className="week-range">{weekRange(span.start, span.end)}</span>
            </button>
          ))}
        </div>
        {/* Small windows show only the open week, between the arrows. */}
        <div className="week-current">
          <span className="week-name">{weekName(open.weeksAgo)}</span>
          <span className="week-range">{weekRange(open.start, open.end)}</span>
        </div>
        {step("Later week", week.later, ChevronRight)}
      </div>
    </div>
  );
}
