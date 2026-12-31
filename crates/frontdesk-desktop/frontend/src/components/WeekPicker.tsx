import { ChevronLeft, ChevronRight } from "lucide-react";
import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type KeyboardEvent as ReactKeyboardEvent,
  type RefObject,
} from "react";
import { api, errorText, type HistoryMonth, type MonthWeek } from "../api";
import { monthName, shiftsLabel, weekDays, weekRange } from "../history/weeks";
import { uiScale } from "../uiScale";
import "./week-picker.css";

const weekdays = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"];

/**
 * A small month calendar where each row is a week. It is not modal: Escape, a
 * press outside, or moving focus away closes it.
 */
export function WeekPicker({ openStart, initialMonth, anchorRef, onChoose, onClose }: {
  /** The first day of the week now open. */
  openStart: string;
  /** "YYYY-MM", or null for the current month. */
  initialMonth: string | null;
  anchorRef: RefObject<HTMLButtonElement | null>;
  onChoose: (week: MonthWeek) => void;
  onClose: (restoreFocus: boolean) => void;
}) {
  const [month, setMonth] = useState(initialMonth);
  const [attempt, setAttempt] = useState(0);
  const [data, setData] = useState<HistoryMonth | null>(null);
  const [error, setError] = useState("");
  const dialog = useRef<HTMLDivElement>(null);
  const close = useRef(onClose);
  close.current = onClose;
  const loading = !error && (!data || (month !== null && data.month !== month));
  const ready = !loading && !error;
  const shownMonth = month ?? data?.month;

  useEffect(() => {
    // A reply for a month no longer wanted is ignored.
    let stale = false;
    setError("");
    api.historyWeeks(month).then(
      (next) => { if (!stale) setData(next); },
      (err) => { if (!stale) setError(errorText(err)); },
    );
    return () => { stale = true; };
  }, [month, attempt]);

  function weekButtons() {
    return Array.from(dialog.current?.querySelectorAll<HTMLButtonElement>(".week-row:not(:disabled)") ?? []);
  }

  useEffect(() => dialog.current?.focus(), []);

  // Once the weeks arrive, move on from the dialog itself to a week.
  useEffect(() => {
    if (!ready || document.activeElement !== dialog.current) return;
    const rows = weekButtons();
    (rows.find((row) => row.getAttribute("aria-pressed") === "true") ?? rows[0])?.focus();
  }, [ready, data]);

  useEffect(() => {
    const outside = (event: PointerEvent) => {
      const target = event.target as Node;
      if (!dialog.current?.contains(target) && !anchorRef.current?.contains(target)) close.current(false);
    };
    const escape = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      close.current(true);
    };
    document.addEventListener("pointerdown", outside);
    document.addEventListener("keydown", escape);
    return () => {
      document.removeEventListener("pointerdown", outside);
      document.removeEventListener("keydown", escape);
    };
  }, []);

  // Sit under the button, moved as far as needed to stay inside the window.
  function place() {
    const element = dialog.current;
    const anchor = anchorRef.current?.getBoundingClientRect();
    if (!element || !anchor) return;
    const scale = uiScale();
    const width = window.innerWidth / scale;
    const height = window.innerHeight / scale;
    element.style.maxWidth = `${width - 16}px`;
    element.style.maxHeight = `${height - 16}px`;
    const left = Math.min(anchor.right / scale - element.offsetWidth, width - element.offsetWidth - 8);
    const top = Math.min(anchor.bottom / scale + 8, height - element.offsetHeight - 8);
    element.style.left = `${Math.max(8, left)}px`;
    element.style.top = `${Math.max(8, top)}px`;
  }

  useLayoutEffect(place);
  // A resized window or a new text size moves the button.
  useEffect(() => {
    const observer = new ResizeObserver(place);
    if (anchorRef.current?.parentElement) observer.observe(anchorRef.current.parentElement);
    window.addEventListener("resize", place);
    return () => {
      observer.disconnect();
      window.removeEventListener("resize", place);
    };
  }, []);

  function moveBetweenWeeks(event: ReactKeyboardEvent) {
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
    const rows = weekButtons();
    if (!rows.length) return;
    event.preventDefault();
    const current = rows.indexOf(document.activeElement as HTMLButtonElement);
    const next = current < 0 ? 0 : current + (event.key === "ArrowDown" ? 1 : -1);
    rows[Math.min(Math.max(next, 0), rows.length - 1)].focus();
  }

  function monthStep(label: string, target: string | null | undefined, Icon: typeof ChevronLeft) {
    const available = !loading && Boolean(target);
    return (
      <button type="button" className="icon-button" aria-label={label} title={label}
        aria-disabled={!available || undefined}
        onClick={() => {
          if (!available || !target) return;
          setError("");
          setMonth(target);
          setAttempt((value) => value + 1);
        }}>
        <Icon size={16} aria-hidden="true" />
      </button>
    );
  }

  return (
    <div className="week-picker" role="dialog" aria-label="Choose a week" tabIndex={-1} ref={dialog}
      onKeyDown={moveBetweenWeeks}
      onBlur={(event) => {
        const next = event.relatedTarget;
        if (next && !event.currentTarget.contains(next) && next !== anchorRef.current) onClose(false);
      }}>
      <div className="week-picker-month">
        {monthStep("Previous month", data?.previous, ChevronLeft)}
        <strong aria-live="polite">{shownMonth ? monthName(shownMonth) : "Choose a week"}</strong>
        {monthStep("Next month", data?.next, ChevronRight)}
      </div>
      <div className="week-picker-columns" aria-hidden="true">
        {weekdays.map((day) => <span key={day}>{day}</span>)}
        <span>Shifts</span>
      </div>
      <div className="week-picker-body">
        {error ? (
          <div className="week-picker-message" role="alert">
            <p>{error}</p>
            <button type="button" className="button small" onClick={() => {
              // The button goes away while the month is read again.
              dialog.current?.focus();
              setError("");
              setData(null);
              setAttempt((value) => value + 1);
            }}>Try again</button>
          </div>
        ) : loading ? (
          <div className="week-picker-message" role="status"><p>Loading weeks…</p></div>
        ) : data?.weeks.map((week) => (
          <button type="button" className="week-row" key={week.start} disabled={!week.available}
            aria-pressed={week.start === openStart}
            aria-label={`Week of ${weekRange(week.start, week.end)}${week.available ? `, ${shiftsLabel(week.shiftCount)}` : ""}`}
            onClick={() => onChoose(week)}>
            {weekDays(week.start, data.month).map(({ day, inMonth }, index) => (
              <span key={index} className={inMonth ? undefined : "outside"}>{day}</span>
            ))}
            <span className="week-count">{week.available ? week.shiftCount || "None" : ""}</span>
          </button>
        ))}
      </div>
      <p className="week-picker-hint">Pick any row to open that week.</p>
    </div>
  );
}
