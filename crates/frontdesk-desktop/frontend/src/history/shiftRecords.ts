import type {
  HistoryDetail, HistoryRow, HistoryWeek, ReportRecords, Shift, ShiftDetails, ShiftReportResult,
} from "../api";

export type Lookup =
  | { kind: "idle" }
  | { kind: "loading" }
  | { kind: "missing"; incomplete: boolean }
  | { kind: "unreadable"; fileName: string | null; reason: string | null }
  | { kind: "failed"; reason: string };

export function shiftKey(shift: Shift): string {
  return `${shift.date}/${shift.code}`;
}

function hasSavedRecords(detail: HistoryDetail) {
  return detail.activities.length > 0 || detail.notes.length > 0;
}

/** Only a shift with nothing to show needs its report file found. */
export function needsLookup(detail: HistoryDetail): boolean {
  return !hasSavedRecords(detail) && detail.importedReports.length === 0;
}

/** The state to show for a lookup result, or null when the shift should be reloaded. */
export function lookupState(result: ShiftReportResult): Lookup | null {
  if (result.status === "missing") return { kind: "missing", incomplete: result.incomplete };
  if (result.status === "unreadable") {
    return { kind: "unreadable", fileName: result.fileName, reason: result.reason };
  }
  return null;
}

export interface ShiftFact {
  label: string;
  value: string;
  /** True when the value is a placeholder for something the shift does not have. */
  missing: boolean;
}

export interface ShiftRecords {
  source: "saved" | "report" | "none";
  /** The file the pane's records come from, when they come from a report. */
  fileName: string | null;
  /** True when the only thing to show is report text that has no records. */
  unsplit: boolean;
  facts: ShiftFact[];
  activities: { key: string; time: string; message: string }[];
  notes: { key: string; message: string }[];
}

type FactFields = Pick<ShiftDetails, "guard" | "relieved" | "relievedBy" | "startTime" | "endTime" | "weather" | "address">;

/**
 * The details card for a shift, in one order for both kinds of shift. A shift's
 * own details show "Not set" or "Not recorded" for what is missing. An imported
 * report leaves out what it does not state.
 */
function factsFor(fields: FactFields | null | undefined, ownDetails: boolean): ShiftFact[] {
  if (!fields) return [];
  const { guard, relieved, relievedBy, startTime, endTime, weather, address } = fields;
  const times = ownDetails
    ? startTime && endTime ? `${startTime}–${endTime}` : null
    : [startTime, endTime].filter(Boolean).join("–") || null;
  const rows: [string, string | null, string | null][] = [
    ["Guard", guard, "Not set"],
    ["Relieved", relieved, "Not set"],
    ["Relieved by", relievedBy, "Not set"],
    ["Shift time", times, "Not set"],
    ["Weather", weather, "Not recorded"],
    ["Address", address, null],
  ];
  return rows.flatMap(([label, value, placeholder]): ShiftFact[] => {
    if (value) return [{ label, value, missing: false }];
    if (!ownDetails || placeholder === null) return [];
    return [{ label, value: placeholder, missing: true }];
  });
}

function reportFacts(records: ReportRecords | null | undefined): ShiftFact[] {
  return factsFor(records, false);
}

function savedFacts(details: ShiftDetails | null): ShiftFact[] {
  return factsFor(details, true);
}

/**
 * Which records fill the Activities and Handover notes sections. A shift's own
 * records win. Otherwise the newest report that could be split supplies them.
 * Imported reports arrive newest first.
 */
export function shiftRecords(detail: HistoryDetail): ShiftRecords {
  if (hasSavedRecords(detail)) {
    return {
      source: "saved",
      fileName: null,
      unsplit: false,
      facts: savedFacts(detail.details),
      activities: detail.activities.map(({ id, time, message }) => ({ key: `saved-${id}`, time, message })),
      notes: detail.notes.map(({ id, message }) => ({ key: `saved-${id}`, message })),
    };
  }
  const report = detail.importedReports.find((item) => item.records);
  const shown = report ?? detail.importedReports[0];
  return {
    source: shown ? "report" : "none",
    fileName: shown?.fileName ?? null,
    unsplit: Boolean(shown) && !report,
    facts: reportFacts(report?.records),
    activities: report?.records?.activities.map((activity, index) => ({ key: `report-${index}`, ...activity })) ?? [],
    notes: report?.records?.notes.map((message, index) => ({ key: `report-${index}`, message })) ?? [],
  };
}

function isPublished(stage: string, canRetry?: boolean) {
  return canRetry === false || stage.startsWith("Published");
}

export function jobTone(job: { stage: string; canRetry?: boolean }): "published" | "pending" {
  return isPublished(job.stage, job.canRetry) ? "published" : "pending";
}

/** A list row brought up to date with the shift's newly loaded detail. */
export function rowFromDetail(row: HistoryRow, detail: HistoryDetail): HistoryRow {
  const records = hasSavedRecords(detail) ? null : detail.importedReports[0]?.records;
  return {
    ...row,
    activityCount: detail.activities.length,
    noteCount: detail.notes.length,
    importedCount: detail.importedReports.length,
    reportActivityCount: records?.activities.length ?? 0,
    reportNoteCount: records?.notes.length ?? 0,
    publicationCount: detail.publications.length,
    publishedCount: detail.publications.filter((job) => isPublished(job.stage, job.canRetry)).length,
  };
}

/** A listed shift with nothing recorded, imported, or published. */
export function isEmptyRow(row: HistoryRow): boolean {
  return !row.activityCount && !row.noteCount && !row.publicationCount && !row.importedCount;
}

/** The week with one shift's row brought up to date, counting the shift once it has records. */
export function weekFromDetail(week: HistoryWeek, detail: HistoryDetail): HistoryWeek {
  let { shiftCount } = week;
  const rows = week.rows.map((row) => {
    if (shiftKey(row.shift) !== shiftKey(detail.shift)) return row;
    const next = rowFromDetail(row, detail);
    shiftCount += Number(isEmptyRow(row)) - Number(isEmptyRow(next));
    return next;
  });
  return { ...week, shiftCount, rows };
}

/** What an empty shift's row says in place of record counts. */
export function emptyShiftLabel(shift: Shift, today: string, looking: boolean, unreadable: Shift[]): string {
  if (looking) return "Looking for report…";
  if (unreadable.some((other) => shiftKey(other) === shiftKey(shift))) return "Report can't be read";
  // Today's report may not be written yet.
  return shift.date === today ? "No report yet" : "No report found";
}

function counted(activities: number, notes: number) {
  return `${activities} ${activities === 1 ? "activity" : "activities"} · ${notes} ${notes === 1 ? "note" : "notes"}`;
}

/** `showSource` also says when the counts were read from a report file. */
export function countsLabel(row: HistoryRow, showSource = true): string {
  if (row.activityCount || row.noteCount) return counted(row.activityCount, row.noteCount);
  if (row.reportActivityCount || row.reportNoteCount) {
    const counts = counted(row.reportActivityCount, row.reportNoteCount);
    return showSource ? `${counts} · from report file` : counts;
  }
  return row.importedCount || row.publicationCount ? "Report file" : "No records";
}

export function publicationBadge(row: HistoryRow): { label: string; tone: "published" | "pending" | "none" } {
  if (!row.publicationCount) return { label: "Unpublished", tone: "none" };
  const tone = row.publishedCount >= row.publicationCount ? "published" : "pending";
  const name = tone === "published" ? "Published" : "Pending";
  return {
    label: row.publicationCount > 1 ? `${name} · ${row.publishedCount} of ${row.publicationCount}` : name,
    tone,
  };
}
