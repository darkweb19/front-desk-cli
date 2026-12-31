import { CalendarDays, ChevronDown, ChevronLeft, ChevronRight } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import type { HistoryWeek, MonthWeek } from "../api";
import { weekDate } from "../history/useHistoryWeek";
import { weekName, weekRange } from "../history/weeks";
import { WeekPicker } from "./WeekPicker";
import "./week-bar.css";

export function WeekBar({ week, active, recordOpen, onOpen }: {
  week: HistoryWeek;
  /** False while another page is shown. */
  active: boolean;
  /** A one-pane window showing a record hides the bar with the list. */
  recordOpen: boolean;
  onOpen: (date: string | null) => void;
}) {
  const open = week.week;
  const [picking, setPicking] = useState(false);
  const chooser = useRef<HTMLButtonElement>(null);
  // The open week is older or newer than the four named ones.
  const elsewhere = !week.recent.some((span) => span.start === open.start);

  useEffect(() => {
    if (!active || recordOpen) setPicking(false);
  }, [active, recordOpen]);

  function closePicker(restoreFocus: boolean) {
    setPicking(false);
    if (restoreFocus) chooser.current?.focus();
  }

  function choose(chosen: MonthWeek) {
    closePicker(true);
    onOpen(weekDate(chosen));
  }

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
    <>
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
        <button type="button" ref={chooser} className={`week-choose ${elsewhere ? "selected" : ""}`}
          aria-haspopup="dialog" aria-expanded={picking} title="Choose week"
          aria-label={elsewhere
            ? `Choose week. Showing ${weekRange(open.start, open.end)}, ${weekName(open.weeksAgo)}`
            : "Choose week"}
          onClick={() => setPicking((value) => !value)}>
          <CalendarDays size={17} aria-hidden="true" />
          <span className="week-choose-text">
            <span className="week-name">{elsewhere ? weekRange(open.start, open.end) : "Choose week"}</span>
            <span className="week-range">{elsewhere ? weekName(open.weeksAgo) : "Any earlier week"}</span>
          </span>
          <ChevronDown className="week-choose-chevron" size={14} aria-hidden="true" />
        </button>
      </div>
    </div>
    {/* Outside the frame, whose containment would capture its fixed position. */}
    {picking && (
      <WeekPicker openStart={open.start} initialMonth={open.weeksAgo === 0 ? null : open.start.slice(0, 7)}
        anchorRef={chooser} onChoose={choose} onClose={closePicker} />
    )}
    </>
  );
}
