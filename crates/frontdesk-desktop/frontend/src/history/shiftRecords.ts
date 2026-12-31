import type { HistoryDetail, HistoryRow, ImportedReport, Shift, ShiftReportResult } from "../api";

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

export interface ShiftRecords {
  source: "saved" | "report" | "none";
  /** The file the pane's records come from, when they come from a report. */
  fileName: string | null;
  /** True when the only thing to show is report text that has no records. */
  unsplit: boolean;
  facts: { label: string; value: string }[];
  activities: { key: string; time: string; message: string }[];
  notes: { key: string; message: string }[];
}

function facts(report: ImportedReport | undefined) {
  const records = report?.records;
  if (!records) return [];
  const times = [records.startTime, records.endTime].filter(Boolean).join("–");
  return [
    ["Guard", records.guard],
    ["Relieved", records.relieved],
    ["Relieved by", records.relievedBy],
    ["Shift time", times],
    ["Weather", records.weather],
  ].flatMap(([label, value]) => (label && value ? [{ label, value }] : []));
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
      facts: [],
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
    facts: facts(report),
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
