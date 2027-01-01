import { useRef, useState } from "react";
import {
  api,
  errorText,
  type HistoryDetail,
  type HistoryWeek,
  type Shift,
  type WeekReports,
  type WeekSpan,
} from "../api";
import { weekFromDetail } from "./shiftRecords";

/** What to ask the host for. This week is asked for without a date, so it follows midnight. */
export function weekDate(week: WeekSpan): string | null {
  return week.weeksAgo === 0 ? null : week.start;
}

/**
 * The week open in History. It is shown as soon as it loads, and then its Word
 * reports are looked for in the background.
 */
export function useHistoryWeek({ onReports, onError }: {
  /** The open week's reports were looked for. `before` is the week as it was shown until now. */
  onReports: (reports: WeekReports, before: HistoryWeek) => void;
  onError: (message: string) => void;
}) {
  const [week, setWeek] = useState<HistoryWeek | null>(null);
  const [loading, setLoading] = useState(false);
  // The first days of the weeks whose reports are being looked for.
  const [lookingFor, setLookingFor] = useState<string[]>([]);
  const [unreadable, setUnreadable] = useState<Shift[]>([]);
  // Only the latest request may change the open week.
  const request = useRef(0);
  const shown = useRef<HistoryWeek | null>(null);
  const pending = useRef<{ date: string | null } | null>(null);
  // Settles when the latest load does.
  const latestLoad = useRef<Promise<unknown>>(Promise.resolve());
  // Known at once, unlike `lookingFor`, so a week opened again shares its lookup.
  const lookups = useRef(new Set<string>());
  const lookupStarted = useRef(-Infinity);
  // Set by cancel(), so that a lookup still on its way changes nothing.
  const dropped = useRef(false);

  function show(next: HistoryWeek) {
    shown.current = next;
    setWeek(next);
  }

  /**
   * Only the week asked for last may change what is shown, so a result that
   * arrives while a week loads waits to see which week that leaves open.
   */
  async function afterLoads() {
    while (pending.current) await latestLoad.current;
  }

  function lookForReports(next: HistoryWeek) {
    const { start } = next.week;
    if (lookups.current.has(start)) return;
    lookups.current.add(start);
    lookupStarted.current = performance.now();
    setLookingFor((weeks) => [...weeks, start]);
    // What a lookup finds counts only while its week is the one shown.
    const stillShown = () => !dropped.current && shown.current?.week.start === start;
    void api
      .weekReports(weekDate(next.week))
      .then(
        async (reports) => {
          await afterLoads();
          const before = shown.current;
          // "This week" may have turned over between the two requests.
          if (!before || !stillShown() || reports.week.week.start !== start) return;
          show(reports.week);
          setUnreadable(reports.unreadable);
          onReports(reports, before);
        },
        async (err) => {
          await afterLoads();
          if (stillShown()) onError(`Could not look for Word reports: ${errorText(err)}`);
        },
      )
      .finally(() => {
        lookups.current.delete(start);
        setLookingFor((weeks) => weeks.filter((other) => other !== start));
      });
  }

  /**
   * Opens the week holding `date`. Resolves to null when a later request has
   * replaced this one. A failure keeps the week that was already open.
   */
  function load(date: string | null): Promise<HistoryWeek | null> {
    const loaded = read(date);
    latestLoad.current = loaded.catch(() => null);
    return loaded;
  }

  async function read(date: string | null): Promise<HistoryWeek | null> {
    const token = ++request.current;
    pending.current = { date };
    dropped.current = false;
    setLoading(true);
    try {
      const next = await api.historyWeek(date);
      if (token !== request.current) return null;
      show(next);
      lookForReports(next);
      return next;
    } catch (err) {
      if (token !== request.current) return null;
      throw err;
    } finally {
      if (token === request.current) {
        pending.current = null;
        setLoading(false);
      }
    }
  }

  /** The date that loads again whatever was asked for last. */
  function current(): string | null {
    if (pending.current) return pending.current.date;
    return shown.current ? weekDate(shown.current.week) : null;
  }

  /** Milliseconds since the week's reports were last looked for. */
  function lookupAge(): number {
    return performance.now() - lookupStarted.current;
  }

  /** Drop a load, and a report lookup, that are still on their way. */
  function cancel() {
    request.current += 1;
    pending.current = null;
    dropped.current = true;
    setLoading(false);
  }

  function updateRow(detail: HistoryDetail) {
    if (shown.current) show(weekFromDetail(shown.current, detail));
  }

  return {
    week,
    loading,
    /** True while the open week's reports are being looked for. */
    looking: week !== null && lookingFor.includes(week.week.start),
    /** Shifts without records whose report could not be read. */
    unreadable,
    load,
    current,
    lookupAge,
    cancel,
    updateRow,
  };
}
