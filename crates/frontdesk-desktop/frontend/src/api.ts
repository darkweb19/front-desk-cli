import { Channel, invoke } from "@tauri-apps/api/core";

export interface Shift {
  date: string;
  code: number;
}
export interface Activity {
  id: number;
  time: string;
  message: string;
}
export interface Note {
  id: number;
  message: string;
}
export interface Template {
  id: number;
  name: string;
  message: string;
}
export interface DraftEdit {
  kind: "activity" | "note" | "template";
  id: number;
  message: string;
  time: string;
  name: string;
}
export interface ShiftDraft {
  activity: string;
  time: string;
  note: string;
  templateName: string;
  templateMessage: string;
  edit: DraftEdit | null;
}
export function emptyDraft(): ShiftDraft {
  return { activity: "", time: "", note: "", templateName: "", templateMessage: "", edit: null };
}
export interface ShiftView {
  shift: Shift;
  label: string;
  activities: Activity[];
  notes: Note[];
  templates: Template[];
  draft: ShiftDraft;
}
export interface MutationResult {
  view: ShiftView | null;
  warning: string | null;
}
export interface ReportPreview {
  shift: Shift;
  text: string;
  previewId: number;
  pdfAvailable: boolean;
  pdfError: string | null;
}
export interface GuardDetails {
  onDuty: string;
  relieved: string;
  relieving: string;
  startTime: string;
  endTime: string;
}
export interface GuardProfile {
  id: number;
  name: string;
}
export interface GuardPreset {
  id: number;
  profileId: number;
  name: string;
  details: GuardDetails;
  wordFolder: string;
}
export interface ShiftGuards {
  details: GuardDetails;
  presetId: number | null;
  wordFolder: string;
  saved: boolean;
}
export interface PublicationJob {
  id: number;
  fileName: string;
  stage: string;
  canRetry?: boolean;
}
export interface PublicationDefaults {
  reportsFolder: string | null;
  archiveFolder: string;
  discoveryError: string | null;
}
export interface BatchPublicationResult {
  source: string;
  fileName: string;
  jobId: number | null;
  success: boolean;
  detail: string;
}
export interface HistoryRow {
  shift: Shift;
  activityCount: number;
  noteCount: number;
  publicationCount: number;
  publishedCount: number;
  importedCount: number;
  reportActivityCount: number;
  reportNoteCount: number;
}
export interface WeekSpan {
  start: string;
  end: string;
  /** 0 is this week; negative is a future week. */
  weeksAgo: number;
}
export interface HistoryWeek {
  /** The Toronto date the weeks are counted from. */
  today: string;
  week: WeekSpan;
  /** Three weeks ago through this week, oldest first. */
  recent: WeekSpan[];
  earlier: string | null;
  later: string | null;
  /** Shifts of the week with records. `rows` also lists regular shifts that have none. */
  shiftCount: number;
  /** Newest day first, then ascending shift code. */
  rows: HistoryRow[];
}
/** What a search of the open week's Word reports found. */
export interface WeekReports {
  /** The same week, read after the imports. */
  week: HistoryWeek;
  /** Shifts whose report was imported or updated. */
  changed: Shift[];
  /** Shifts without records whose report file could not be read. */
  unreadable: Shift[];
  /** Part of the searched folders could not be read. */
  incomplete: boolean;
}
export interface MonthWeek extends WeekSpan {
  shiftCount: number;
  /** False only for a future week with no shifts. */
  available: boolean;
}
export interface HistoryMonth {
  month: string;
  previous: string | null;
  next: string | null;
  weeks: MonthWeek[];
}
export interface HistoryPage {
  rows: HistoryRow[];
  hasMore: boolean;
  offset: number;
}
export interface ImportedReport {
  id: number;
  fileName: string;
  text: string;
  records: ReportRecords | null;
}
export interface ReportRecords {
  guard: string | null;
  relieved: string | null;
  relievedBy: string | null;
  startTime: string | null;
  endTime: string | null;
  address: string | null;
  weather: string | null;
  activities: { time: string; message: string }[];
  notes: string[];
}
export interface ShiftDetails {
  guard: string | null;
  relieved: string | null;
  relievedBy: string | null;
  startTime: string | null;
  endTime: string | null;
  address: string | null;
  weather: string | null;
}
export interface ShiftReportResult {
  status: "imported" | "unneeded" | "missing" | "unreadable";
  fileName: string | null;
  reason: string | null;
  incomplete: boolean;
}
export interface HistoryDetail {
  shift: Shift;
  activities: Activity[];
  notes: Note[];
  publications: PublicationJob[];
  importedReports: ImportedReport[];
  details: ShiftDetails | null;
}
export interface HistoryFilters {
  text: string;
  from: string;
  through: string;
  code: string;
  publication: string;
}

// This module only transports requests. All validation, persistence and report
// generation remain in the native host and its shared Rust core.
export interface AppInfo {
  version: string;
  buildRevision: string | null;
  quickCapture: boolean;
}

export interface InstalledRelease {
  title: string;
  tag: string;
}

export interface UpdateCheck {
  status: "available" | "current" | "pending";
  revision: string;
}

export interface OfficeSetup {
  ready: boolean;
  offered: boolean;
  downloadSize: number | null;
}

export type OfficeProgress =
  | { phase: "downloading"; done: number; total: number }
  | { phase: "verifying" }
  | { phase: "installing" };

export const api = {
  officeSetup: () => invoke<OfficeSetup>("get_office_setup"),
  installOffice: (onProgress: (progress: OfficeProgress) => void) => {
    const channel = new Channel<OfficeProgress>();
    channel.onmessage = onProgress;
    return invoke<void>("install_office", { onProgress: channel });
  },
  guardProfiles: () => invoke<GuardProfile[]>("list_guard_profiles"),
  createGuardProfile: (name: string) => invoke<GuardProfile>("create_guard_profile", { name }),
  guardPresets: () => invoke<GuardPreset[]>("list_guard_presets"),
  saveProfileGuardPreset: (id: number | null, profileId: number, name: string, details: GuardDetails, wordFolder: string) =>
    invoke<GuardPreset>("save_profile_guard_preset", { id, profileId, name, details, wordFolder }),
  deleteGuardPreset: (id: number) => invoke<void>("delete_guard_preset", { id }),
  shiftGuards: (shift: Shift) => invoke<ShiftGuards>("get_shift_guards", { shift }),
  saveShiftGuards: (shift: Shift, details: GuardDetails, presetId: number | null) =>
    invoke<ShiftGuards>("save_shift_guards", { shift, details, presetId }),
  checkUpdate: () => invoke<UpdateCheck>("check_desktop_update"),
  installedRelease: () => invoke<InstalledRelease | null>("get_installed_release"),
  installUpdate: (revision: string) =>
    invoke<{ path: string; opened: boolean }>("install_desktop_update", { revision }),
  info: () => invoke<AppInfo>("get_app_info"),
  openFullLog: () => invoke<void>("open_full_log"),
  exportBackup: (path: string) => invoke<void>("export_backup", { path }),
  restoreBackup: (path: string) => invoke<void>("restore_backup", { path }),
  loadShift: (shift?: Shift) =>
    invoke<ShiftView>("load_shift", {
      date: shift?.date ?? null,
      code: shift?.code ?? null,
    }),
  selectShift: (date: string, code: number) =>
    invoke<ShiftView>("select_shift", { date, code }),
  followToday: () => invoke<ShiftView>("follow_today"),
  probeShift: (shift: Shift) =>
    invoke<ShiftView | null>("probe_active_shift", {
      displayedDate: shift.date,
      displayedCode: shift.code,
    }),
  saveDraft: (shift: Shift, draft: ShiftDraft) =>
    invoke<void>("save_shift_draft", { shift, draft }),
  record: (shift: Shift, message: string, time: string, draft: ShiftDraft) =>
    invoke<MutationResult>("record_activity", { shift, message, time, draft }),
  editActivity: (shift: Shift, id: number, message: string, time: string, draft: ShiftDraft) =>
    invoke<MutationResult>("edit_activity", { shift, id, message, time, draft }),
  deleteActivity: (shift: Shift, id: number, draft: ShiftDraft) =>
    invoke<MutationResult>("delete_activity", { shift, id, draft }),
  addNote: (shift: Shift, message: string, draft: ShiftDraft) =>
    invoke<MutationResult>("add_note", { shift, message, draft }),
  editNote: (shift: Shift, id: number, message: string, draft: ShiftDraft) =>
    invoke<MutationResult>("edit_note", { shift, id, message, draft }),
  deleteNote: (shift: Shift, id: number, draft: ShiftDraft) =>
    invoke<MutationResult>("delete_note", { shift, id, draft }),
  saveTemplate: (
    shift: Shift,
    id: number | null,
    name: string,
    message: string,
    draft: ShiftDraft,
  ) => invoke<MutationResult>("save_template", { shift, id, name, message, draft }),
  deleteTemplate: (shift: Shift, id: number, draft: ShiftDraft) =>
    invoke<MutationResult>("delete_template", { shift, id, draft }),
  refreshReport: (shift: Shift, force: boolean) =>
    invoke<ReportPreview>("refresh_report", { shift, force }),
  reportPreviewPdf: (shift: Shift, previewId: number) =>
    invoke<ArrayBuffer>("get_report_preview_pdf", { shift, previewId }),
  jobs: (shift: Shift) =>
    invoke<PublicationJob[]>("list_publication_jobs", { shift }),
  publicationDefaults: () =>
    invoke<PublicationDefaults>("get_publication_defaults"),
  exportWord: (shift: Shift, directory: string) =>
    invoke<string>("export_word_report", { shift, directory }),
  exportPdf: (shift: Shift, directory: string) =>
    invoke<string>("export_pdf_report", { shift, directory }),
  generateAndPublish: (shift: Shift, reports: string, archive: string) =>
    invoke<string>("generate_and_publish_report", { shift, reports, archive }),
  publishWord: (
    shift: Shift,
    source: string,
    reports: string,
    archive: string,
  ) =>
    invoke<string>("publish_word_report", { shift, source, reports, archive }),
  publishWordBatch: (sources: string[], reports: string, archive: string) =>
    invoke<BatchPublicationResult[]>("publish_word_batch", {
      sources,
      reports,
      archive,
    }),
  retryJob: (shift: Shift, id: number) =>
    invoke<string>("retry_publication_job", { shift, id }),
  searchHistory: (filters: HistoryFilters, offset: number) =>
    invoke<HistoryPage>("search_history", { ...filters, offset }),
  historyWeek: (date: string | null) => invoke<HistoryWeek>("load_history_week", { date }),
  // Slow: may search folders for the week's Word reports.
  weekReports: (date: string | null) => invoke<WeekReports>("load_week_reports", { date }),
  historyWeeks: (month: string | null) => invoke<HistoryMonth>("list_history_weeks", { month }),
  findLocalReports: (name: string, folder: string | null) =>
    invoke<{ paths: string[]; incomplete: boolean }>("find_local_reports", { name, folder }),
  importLocalReport: (path: string) =>
    invoke<{ shift: Shift; imported: boolean }>("import_local_report", { path }),
  historyDetail: (shift: Shift) =>
    invoke<HistoryDetail>("get_history_detail", { shift }),
  loadShiftReport: (shift: Shift) =>
    invoke<ShiftReportResult>("load_shift_report", { shift }),
  exportHistoryWord: (shift: Shift, directory: string) =>
    invoke<string>("export_history_word_report", { shift, directory }),
  exportHistoryPdf: (shift: Shift, directory: string) =>
    invoke<string>("export_history_pdf_report", { shift, directory }),
  publishHistory: (shift: Shift, reports: string, archive: string) =>
    invoke<string>("publish_history_report", { shift, reports, archive }),
};

export function errorText(error: unknown): string {
  return typeof error === "string"
    ? error
    : error instanceof Error
      ? error.message
      : String(error);
}

export function shiftName(shift: Shift): string {
  return `${shift.date} / Shift ${shift.code}`;
}

export function sameShift(a: Shift, b: Shift): boolean {
  return a.date === b.date && a.code === b.code;
}
