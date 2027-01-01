import { useEffect, useRef, useState } from "react";
import { api, errorText, sameShift, type HistoryDetail, type Shift, type ShiftReportResult } from "../api";
import { lookupState, needsLookup, shiftKey, type Lookup } from "./shiftRecords";

const idle: Lookup = { kind: "idle" };

/**
 * The shift open in History. Selecting one with nothing saved looks for its
 * report file without any further step from the guard.
 */
export function useShiftDetail({ active, onLoaded, onError }: {
  /** False while another page is shown. */
  active: boolean;
  /** A lookup may have changed this shift, even if it is no longer selected. */
  onLoaded: (detail: HistoryDetail) => void;
  onError: (message: string) => void;
}) {
  const [shift, setShift] = useState<Shift | null>(null);
  const [detail, setDetail] = useState<HistoryDetail | null>(null);
  const [lookup, setLookup] = useState<Lookup>(idle);
  // Only the latest request may change what the pane shows.
  const request = useRef(0);
  const running = useRef(new Map<string, Promise<ShiftReportResult>>());
  // Shifts with no report file are not searched for again until asked.
  const missing = useRef(new Map<string, Lookup>());

  function show(next: HistoryDetail) {
    request.current += 1;
    setShift(next.shift);
    setDetail(next);
    setLookup(idle);
  }

  function clear() {
    request.current += 1;
    setShift(null);
    setDetail(null);
    setLookup(idle);
  }

  /** Replace the pane's records after a report action, if the shift is still open. */
  function refresh(next: HistoryDetail) {
    setDetail((current) => (current && sameShift(current.shift, next.shift) ? next : current));
  }

  function loadReport(target: Shift) {
    const key = shiftKey(target);
    let pending = running.current.get(key);
    if (!pending) {
      pending = api.loadShiftReport(target);
      running.current.set(key, pending);
      const done = () => running.current.delete(key);
      void pending.then(done, done);
    }
    return pending;
  }

  async function lookUp(target: Shift, token: number) {
    const key = shiftKey(target);
    const known = missing.current.get(key);
    if (known) {
      setLookup(known);
      return;
    }
    setLookup({ kind: "loading" });
    try {
      const state = lookupState(await loadReport(target));
      if (state) {
        if (state.kind === "missing") missing.current.set(key, state);
        if (token === request.current) setLookup(state);
        return;
      }
      const next = await api.historyDetail(target);
      onLoaded(next);
      if (token !== request.current) return;
      setDetail(next);
      setLookup(idle);
    } catch (err) {
      if (token === request.current) setLookup({ kind: "failed", reason: errorText(err) });
    }
  }

  async function select(target: Shift) {
    const token = ++request.current;
    setShift(target);
    setDetail((current) => (current && sameShift(current.shift, target) ? current : null));
    setLookup(idle);
    let next: HistoryDetail;
    try {
      next = await api.historyDetail(target);
    } catch (err) {
      if (token !== request.current) return;
      setShift(null);
      setDetail(null);
      onError(errorText(err));
      return;
    }
    if (token !== request.current) return;
    setDetail(next);
    if (needsLookup(next)) await lookUp(target, token);
  }

  /** Read the open shift's records again without changing what the pane is doing. */
  async function reload() {
    // A shift that is still loading or being looked up will show fresh records.
    if (!shift || !detail || lookup.kind === "loading") return;
    const token = request.current;
    try {
      const next = await api.historyDetail(shift);
      if (token !== request.current) return;
      setDetail(next);
      if (!needsLookup(next)) setLookup(idle);
    } catch (err) {
      if (token === request.current) onError(errorText(err));
    }
  }

  function lookAgain() {
    if (!shift) return;
    missing.current.delete(shiftKey(shift));
    void lookUp(shift, ++request.current);
  }

  /** Looking for the week's Word reports may have changed what some shifts have to show. */
  function afterWeekLookup(changed: Shift[], unreadable: Shift[]) {
    // What was missing before may be there now.
    for (const target of [...changed, ...unreadable]) missing.current.delete(shiftKey(target));
    if (!shift) return;
    if (changed.some((target) => sameShift(target, shift))) void reload();
    else if (lookup.kind === "missing" && unreadable.some((target) => sameShift(target, shift))) lookAgain();
  }

  // Leaving History drops what is still on its way. Coming back asks again.
  const unfinished = shift && (!detail || lookup.kind === "loading") ? shift : null;
  const resume = useRef(unfinished);
  resume.current = unfinished;
  useEffect(() => {
    if (!active) return;
    if (resume.current) void select(resume.current);
    return () => {
      request.current += 1;
    };
  }, [active]);

  return { shift, detail, lookup, select, reload, afterWeekLookup, lookAgain, show, clear, refresh };
}
