import { useLayoutEffect, useRef, type Ref } from "react";
import type { HistoryWeek, Shift } from "../api";
import { emptyShiftLabel, isEmptyRow, shiftKey } from "../history/shiftRecords";
import { dayName, groupByDay, weekName, weekTitle, weekTotalLabel } from "../history/weeks";
import { ShiftRow, type ShiftRowActions } from "./ShiftRow";
import "./week-list.css";

/** Every shift of the open week in one scrolling list, grouped by day. */
export function WeekShiftList({ week, loading, looking, unreadable, concealed, sectionRef, actions, onThisWeek, onRetry }: {
  week: HistoryWeek | null;
  loading: boolean;
  /** The week's Word reports are being looked for. */
  looking: boolean;
  unreadable: Shift[];
  /** The list is not on screen, so it must get its scroll position back later. */
  concealed: boolean;
  sectionRef: Ref<HTMLElement>;
  actions: ShiftRowActions;
  onThisWeek: () => void;
  onRetry: () => void;
}) {
  const scroller = useRef<HTMLDivElement>(null);
  const scrollTop = useRef(0);
  const start = week?.week.start;

  useLayoutEffect(() => {
    scrollTop.current = 0;
    if (scroller.current) scroller.current.scrollTop = 0;
  }, [start]);

  useLayoutEffect(() => {
    if (!concealed && scroller.current) scroller.current.scrollTop = scrollTop.current;
  }, [concealed]);

  return (
    <section className="history-results week-results" ref={sectionRef}>
      {!week ? (
        <div className="week-empty">
          <h2>{loading ? "Loading shifts…" : "Shifts could not be loaded"}</h2>
          {!loading && <button type="button" className="button" onClick={onRetry}>Try again</button>}
        </div>
      ) : (
        <>
          <div className="week-heading">
            <h2>{weekTitle(week.week)}</h2>
            <p className="week-summary">{weekName(week.week.weeksAgo)} · {weekTotalLabel(week.shiftCount)}</p>
            {/* The compact week bar already names the week. */}
            <p className="week-summary-compact">
              {weekTotalLabel(week.shiftCount)}{week.shiftCount > 0 && ". Select one to view details."}
            </p>
          </div>
          <div className="week-scroll" ref={scroller} aria-busy={loading}
            onScroll={(event) => {
              if (event.currentTarget.clientHeight) scrollTop.current = event.currentTarget.scrollTop;
            }}>
            {week.rows.length === 0 && (
              <div className="week-empty">
                <h3>No shifts recorded this week</h3>
                <p>Choose another week, or use Find local report if you have the file.</p>
                {week.week.weeksAgo !== 0 && (
                  <button type="button" className="button" onClick={onThisWeek}>Go to this week</button>
                )}
              </div>
            )}
            {groupByDay(week.rows).map((day) => (
              <div className="week-day" key={day.date}>
                <h3 id={`history-day-${day.date}`}>{dayName(day.date)}{day.date === week.today && " · Today"}</h3>
                <ul aria-labelledby={`history-day-${day.date}`}>
                  {day.rows.map((row) => (
                    <ShiftRow key={shiftKey(row.shift)} row={row} name={`Shift ${row.shift.code}`}
                      showSource={false} actions={actions}
                      emptyText={isEmptyRow(row)
                        ? emptyShiftLabel(row.shift, week.today, looking, unreadable) : undefined} />
                  ))}
                </ul>
              </div>
            ))}
          </div>
        </>
      )}
    </section>
  );
}
