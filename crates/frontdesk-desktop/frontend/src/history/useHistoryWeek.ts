import { useRef, useState } from "react";
import { api, sameShift, type HistoryDetail, type HistoryWeek, type WeekSpan } from "../api";
import { rowFromDetail } from "./shiftRecords";

/** What to ask the host for. This week is asked for without a date, so it follows midnight. */
export function weekDate(week: WeekSpan): string | null {
  return week.weeksAgo === 0 ? null : week.start;
}

/** The week open in History. */
export function useHistoryWeek() {
  const [week, setWeek] = useState<HistoryWeek | null>(null);
  const [loading, setLoading] = useState(false);
  // Only the latest request may change the open week.
  const request = useRef(0);
  const shown = useRef<HistoryWeek | null>(null);
  const pending = useRef<{ date: string | null } | null>(null);

  /**
   * Opens the week holding `date`. Resolves to null when a later request has
   * replaced this one. A failure keeps the week that was already open.
   */
  async function load(date: string | null): Promise<HistoryWeek | null> {
    const token = ++request.current;
    pending.current = { date };
    setLoading(true);
    try {
      const next = await api.historyWeek(date);
      if (token !== request.current) return null;
      shown.current = next;
      setWeek(next);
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

  /** Drop a load that is still on its way. */
  function cancel() {
    request.current += 1;
    pending.current = null;
    setLoading(false);
  }

  function updateRow(detail: HistoryDetail) {
    setWeek((value) =>
      value && {
        ...value,
        rows: value.rows.map((row) => (sameShift(row.shift, detail.shift) ? rowFromDetail(row, detail) : row)),
      },
    );
  }

  return { week, loading, load, current, cancel, updateRow };
}
