import { CalendarDays, ChevronDown, DatabaseBackup, Expand, FileStack, Info, RefreshCw } from "lucide-react";
import { useEffect, useRef, useState, type FormEvent } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  api,
  errorText,
  emptyDraft,
  sameShift,
  type Activity,
  type AppInfo,
  type MutationResult,
  type Note,
  type Shift,
  type ShiftDraft,
  type ShiftView,
  type Template,
} from "./api";
import { Capture, ActivityTimeline } from "./components/Activity";
import {
  DeleteDialog,
  EditDialog,
  type DeleteTarget,
  type EditTarget,
} from "./components/EditDialog";
import { Handover, Templates } from "./components/Lists";
import { History } from "./components/History";
import { Reports } from "./components/Reports";
import { Sidebar, workspaceItems, type Page } from "./components/Sidebar";
import { Modal } from "./components/Modal";
import { About } from "./components/About";
import { Backup } from "./components/Backup";
import { ShiftGuardStatus } from "./components/ShiftGuardStatus";
import { GuardSwitcher } from "./components/GuardSwitcher";
import { GuardDetailsDialog } from "./components/GuardDetails";
import { useGuardProfiles, useShiftGuards } from "./guards/useGuards";
import { OfficeSetupDialog, OfficeSetupNotice } from "./components/OfficeSetup";
import { useOfficeSetup } from "./office/useOfficeSetup";

type GuardEditor = { screen: "shift" | "presets" };

const UI_SCALE_STORAGE_KEY = "frontdesk.fontScale";
const UI_SCALE_STEPS = [0.8, 0.9, 1, 1.1, 1.2, 1.3, 1.4];
const DESKTOP_STARTED_KEY = "frontdesk.desktopStarted";
const OFFICE_PROMPTED_KEY = "frontdesk.officeSetupPrompted";
const isMac = /Macintosh/.test(navigator.userAgent);

function isFirstDesktopLaunch() {
  try {
    return !window.localStorage.getItem(DESKTOP_STARTED_KEY);
  } catch {
    return false;
  }
}

function wasOfficeSetupPrompted() {
  try {
    return Boolean(window.localStorage.getItem(OFFICE_PROMPTED_KEY));
  } catch {
    return false;
  }
}

function readUiScale() {
  try {
    const stored = window.localStorage.getItem(UI_SCALE_STORAGE_KEY);
    if (stored !== null) {
      const saved = Number(stored);
      if (Number.isFinite(saved)) {
        return UI_SCALE_STEPS.reduce((closest, step) =>
          Math.abs(step - saved) < Math.abs(closest - saved) ? step : closest,
        );
      }
    }
  } catch {
    // The default still applies when persistence is unavailable.
  }
  return 1;
}

export default function App() {
  const [info, setInfo] = useState<AppInfo | null>(null);
  const [page, setPage] = useState<Page>("activity");
  const [activityPane, setActivityPane] = useState<"compose" | "saved">("compose");
  const [uiScale, setUiScale] = useState(readUiScale);
  const [appearance, setAppearance] = useState(() => {
    try {
      return window.localStorage.getItem("frontdesk.appearance");
    } catch {
      return null;
    }
  });
  const [systemDark, setSystemDark] = useState(
    () => window.matchMedia("(prefers-color-scheme: dark)").matches,
  );
  const dark = appearance ? appearance === "dark" : systemDark;
  useEffect(() => {
    const preference = window.matchMedia("(prefers-color-scheme: dark)");
    const onChange = () => setSystemDark(preference.matches);
    preference.addEventListener("change", onChange);
    return () => preference.removeEventListener("change", onChange);
  }, []);
  function toggleTheme() {
    const next = dark ? "light" : "dark";
    setAppearance(next);
    try {
      window.localStorage.setItem("frontdesk.appearance", next);
    } catch {
      // The current window still applies the user's choice.
    }
  }
  useEffect(() => {
    document.documentElement.style.setProperty("--frontdesk-ui-scale", String(uiScale));
    try {
      window.localStorage.setItem(UI_SCALE_STORAGE_KEY, String(uiScale));
    } catch {
      // The current window still applies the user's choice.
    }
  }, [uiScale]);
  function changeUiScale(direction: -1 | 1) {
    setUiScale((current) => {
      const index = UI_SCALE_STEPS.findIndex((step) => Math.abs(step - current) < 0.001);
      const nextIndex = Math.min(
        UI_SCALE_STEPS.length - 1,
        Math.max(0, (index < 0 ? 2 : index) + direction),
      );
      return UI_SCALE_STEPS[nextIndex];
    });
  }
  const [view, setView] = useState<ShiftView | null>(null);
  const [guardEditor, setGuardEditor] = useState<(GuardEditor & { shift: Shift }) | null>(null);
  const guards = useShiftGuards(info && !info.quickCapture ? view?.shift ?? null : null);
  const guardProfiles = useGuardProfiles(Boolean(info && !info.quickCapture));
  const [ready, setReady] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [status, setStatus] = useState("Loading shift…");
  const [date, setDate] = useState("");
  const [code, setCode] = useState("");
  const [draftState, setDraftState] = useState<ShiftDraft>(emptyDraft);
  const draftRef = useRef<{ shift: Shift | null; value: ShiftDraft }>({ shift: null, value: emptyDraft() });
  const draftWrites = useRef<Promise<void>>(Promise.resolve());
  const draftVersion = useRef(0);
  const [draftSaving, setDraftSaving] = useState(false);
  const [draftError, setDraftError] = useState("");
  const [editOpen, setEditOpen] = useState(false);
  const [deleting, setDeleting] = useState<DeleteTarget | null>(null);
  const [dialogError, setDialogError] = useState("");
  const [about, setAbout] = useState(false);
  const [backupOpen, setBackupOpen] = useState(false);
  const [shiftPickerOpen, setShiftPickerOpen] = useState(false);
  const [shiftPickerError, setShiftPickerError] = useState("");
  // Owned here so an install continues while the dialog is closed.
  const office = useOfficeSetup(Boolean(info && !info.quickCapture));
  const [officeOpen, setOfficeOpen] = useState(false);
  const officePrompted = useRef(false);
  const [reportsVisited, setReportsVisited] = useState(false);
  const [reportRevision, setReportRevision] = useState(0);
  const [historyVisited, setHistoryVisited] = useState(false);
  const inputRef = useRef<HTMLTextAreaElement>(null);
  const busyRef = useRef(false);
  const startOnToday = useRef(false);
  const probePending = useRef(false);
  const probeVersion = useRef(0);
  const invalidateProbe = () => {
    probeVersion.current += 1;
  };

  const hasDraft = Boolean(
    draftState.activity || draftState.time || draftState.note ||
      draftState.templateName || draftState.templateMessage || draftState.edit,
  );
  const canFollow = Boolean(
    view &&
      ready &&
      !busy &&
      date === view.shift.date &&
      code === String(view.shift.code),
  );
  const latest = useRef({ canFollow, view });
  latest.current = { canFollow, view };
  busyRef.current = busy;

  // Queue writes in input order. Coalesce work that has not started yet, and
  // retain the shift captured at the time of each edit.
  function updateDraft(update: Partial<ShiftDraft>) {
    const { shift, value } = draftRef.current;
    if (!shift) return;
    const next = { ...value, ...update };
    draftRef.current = { shift, value: next };
    setDraftState(next);
    invalidateProbe();
    const version = ++draftVersion.current;
    setDraftSaving(true);
    const write = draftWrites.current.catch(() => {}).then(async () => {
      if (version === draftVersion.current) await api.saveDraft(shift, next);
    });
    draftWrites.current = write;
    void write.then(() => {
      if (version === draftVersion.current) {
        setDraftSaving(false);
        setDraftError("");
      }
    }, (err) => {
      if (version === draftVersion.current) {
        setDraftSaving(false);
        setDraftError(`Draft could not be saved: ${errorText(err)} Your text is still here. Retry saving before closing or changing shifts.`);
      }
    });
  }

  async function flushDraft() {
    for (;;) {
      const pending = draftWrites.current;
      try {
        await pending;
      } catch {
        if (pending !== draftWrites.current) continue;
        const { shift, value } = draftRef.current;
        if (!shift) throw new Error("The draft has no selected shift.");
        // Enqueue retries too, so a later keystroke cannot be overwritten by
        // an older retry that completes out of order.
        const retry = pending.catch(() => {}).then(() => api.saveDraft(shift, value));
        draftWrites.current = retry;
        await retry;
        continue;
      }
      if (pending === draftWrites.current) {
        setDraftError("");
        setDraftSaving(false);
        return;
      }
    }
  }

  function applyView(next: ShiftView, updatePicker = false) {
    if (!draftRef.current.shift || !sameShift(draftRef.current.shift, next.shift)) {
      setEditOpen(false);
      setDeleting(null);
    }
    draftRef.current = { shift: next.shift, value: next.draft };
    setDraftState(next.draft);
    setView(next);
    setReady(true);
    if (updatePicker) {
      setDate(next.shift.date);
      setCode(String(next.shift.code));
    }
  }

  async function load(shift?: Shift) {
    if (busyRef.current) return;
    invalidateProbe();
    busyRef.current = true;
    setBusy(true);
    setError("");
    setStatus("Loading shift…");
    try {
      await flushDraft();
      const firstLaunch = !shift && startOnToday.current;
      const result = firstLaunch ? await api.followToday() : await api.loadShift(shift);
      applyView(result, true);
      if (!info?.quickCapture && view && sameShift(view.shift, result.shift)) guards.reload();
      if (firstLaunch) {
        startOnToday.current = false;
        try {
          window.localStorage.setItem(DESKTOP_STARTED_KEY, "1");
        } catch {
          // The current launch is still initialized.
        }
      }
      setStatus("Shift loaded.");
    } catch (err) {
      setReady(false);
      setError(`${errorText(err)} Your unsaved text is still here.`);
      setStatus("Could not load the shift.");
    } finally {
      busyRef.current = false;
      setBusy(false);
    }
  }

  async function restoreBackup(path: string) {
    if (busyRef.current || hasDraft) {
      throw new Error("Finish your changes before restoring a backup.");
    }
    invalidateProbe();
    busyRef.current = true;
    setBusy(true);
    setError("");
    try {
      await flushDraft();
      await api.restoreBackup(path);
      guards.reload();
      guardProfiles.reload();
      setReportsVisited(false);
      setHistoryVisited(false);
      setPage("activity");
      setStatus("Backup restored.");
      try {
        applyView(await api.loadShift(), true);
        return "Backup restored.";
      } catch (err) {
        setView(null);
        setReady(false);
        const warning = "Backup restored. Close this dialog and reload the shift to see your records.";
        setError(`${warning} ${errorText(err)}`);
        return warning;
      }
    } finally {
      busyRef.current = false;
      setBusy(false);
    }
  }

  useEffect(() => {
    let active = true;
    void api
      .info()
      .then((result) => {
        if (!active) return;
        setInfo(result);
        startOnToday.current = !result.quickCapture && isFirstDesktopLaunch();
        void load();
      })
      .catch((err) => {
        if (active) {
          setInfo({ version: "", buildRevision: null, quickCapture: false });
          void load();
          setError(errorText(err));
        }
      });
    return () => {
      active = false;
    };
  }, []);

  // The native window may otherwise close while a queued keystroke is saving.
  useEffect(() => {
    let remove: (() => void) | undefined;
    let closed = false;
    let closing = false;
    void getCurrentWindow().onCloseRequested(async (event) => {
      event.preventDefault();
      if (closed || closing) return;
      if (busyRef.current) {
        setError("Wait for the current operation to finish before closing FrontDesk.");
        return;
      }
      closing = true;
      busyRef.current = true;
      setBusy(true);
      try {
        await flushDraft();
        closed = true;
        await getCurrentWindow().destroy();
      } catch (err) {
        closed = false;
        setDraftError(`Draft could not be saved: ${errorText(err)} Your text is still here. Retry saving before closing.`);
      } finally {
        closing = false;
        busyRef.current = false;
        setBusy(false);
      }
    }).then((unlisten) => { remove = unlisten; }).catch((err) => {
      setDraftError(`Could not protect draft saving when the window closes: ${errorText(err)}`);
    });
    return () => remove?.();
  }, []);

  // Probe without blocking typing; flush the displayed shift before opening a
  // newly selected shift. Keystrokes and open dialogs keep the displayed shift
  // in place while the user finishes their edit.
  useEffect(() => {
    const dialogOpen = () => document.querySelector("dialog[open]") !== null;
    const timer = window.setInterval(() => {
      const snapshot = latest.current;
      if (!snapshot.canFollow || !snapshot.view || probePending.current || dialogOpen()) return;
      const original = snapshot.view.shift;
      const version = probeVersion.current;
      probePending.current = true;
      void api
        .probeShift(original)
        .then(async (next) => {
          const current = latest.current;
          if (
            next &&
            version === probeVersion.current &&
            !busyRef.current &&
            !dialogOpen() &&
            current.canFollow &&
            current.view &&
            sameShift(current.view.shift, original)
          ) {
            busyRef.current = true;
            setBusy(true);
            try {
              await flushDraft();
              if (version === probeVersion.current && !dialogOpen()) {
                applyView(next, true);
                setStatus("Active shift updated.");
              }
            } catch (err) {
              setDraftError(`Draft could not be saved: ${errorText(err)} Your text is still here.`);
            } finally {
              busyRef.current = false;
              setBusy(false);
            }
          }
        })
        .catch(() => {
          /* A later probe or manual reload can retry. */
        })
        .finally(() => {
          probePending.current = false;
        });
    }, 30_000);
    return () => window.clearInterval(timer);
  }, []);

  async function changeShift(action: () => Promise<ShiftView>) {
    if (busyRef.current) return;
    setShiftPickerError("");
    invalidateProbe();
    busyRef.current = true;
    setBusy(true);
    setError("");
    setStatus("Opening shift…");
    try {
      await flushDraft();
      applyView(await action(), true);
      setShiftPickerOpen(false);
      setStatus("Shift opened.");
    } catch (err) {
      setShiftPickerError(errorText(err));
      setStatus("Could not open the shift.");
    } finally {
      busyRef.current = false;
      setBusy(false);
    }
  }
  function selectShift(event: FormEvent) {
    event.preventDefault();
    if (!/^\d$/.test(code)) {
      setShiftPickerError("Enter a shift code from 0 to 9.");
      return;
    }
    void changeShift(() => api.selectShift(date, Number(code)));
  }

  async function mutate(
    operation: (shift: Shift, draft: ShiftDraft) => Promise<MutationResult>,
    clearDraft: (draft: ShiftDraft) => ShiftDraft,
    onSaved: () => void,
    label: string,
    { inDialog = false, affectsReport = true } = {},
  ) {
    if (!view || !ready || busyRef.current) return;
    const target = view.shift;
    invalidateProbe();
    busyRef.current = true;
    setBusy(true);
    setError("");
    setDialogError("");
    setStatus("Saving…");
    try {
      await flushDraft();
      const nextDraft = clearDraft(draftRef.current.value);
      const result = await operation(target, nextDraft);
      // A committed mutation is never retried just because refreshing failed.
      if (affectsReport) setReportRevision((revision) => revision + 1);
      draftRef.current = { shift: target, value: nextDraft };
      setDraftState(nextDraft);
      onSaved();
      if (result.view) {
        applyView(result.view);
        setStatus(label);
      } else {
        setReady(false);
        setError(
          result.warning ||
            `${label}, but the shift could not be refreshed. Reload the log.`,
        );
        setStatus(`${label} Reload the shift to continue.`);
      }
    } catch (err) {
      const message = `${errorText(err)} Your unsaved text is still here.`;
      if (inDialog) setDialogError(message);
      else setError(message);
      setStatus("Change not saved.");
    } finally {
      busyRef.current = false;
      setBusy(false);
    }
  }

  function submitActivity() {
    if (!draftState.activity.trim()) return;
    void mutate(
      (shift, next) => api.record(shift, draftState.activity, draftState.time, next),
      (current) => ({ ...current, activity: "", time: "" }),
      () => {
        window.setTimeout(() => inputRef.current?.focus(), 0);
      },
      "Activity saved.",
    );
  }
  function saveEdit(message: string, newTime: string, name: string) {
    if (!draftState.edit) return;
    const target = draftState.edit;
    void mutate(
      (shift, next) =>
        target.kind === "activity"
          ? api.editActivity(shift, target.id, message, newTime, next)
          : target.kind === "note"
            ? api.editNote(shift, target.id, message, next)
            : api.saveTemplate(shift, target.id, name, message, next),
      (current) => ({ ...current, edit: null }),
      () => setEditOpen(false),
      "Changes saved.",
      { inDialog: true, affectsReport: target.kind !== "template" },
    );
  }
  function confirmDelete() {
    if (!deleting) return;
    const target = deleting;
    void mutate(
      (shift, next) =>
        target.kind === "activity"
          ? api.deleteActivity(shift, target.row.id, next)
          : target.kind === "note"
            ? api.deleteNote(shift, target.row.id, next)
            : api.deleteTemplate(shift, target.row.id, next),
      (current) => ({ ...current, edit:
        current.edit?.kind === target.kind && current.edit.id === target.row.id ? null : current.edit }),
      () => setDeleting(null),
      "Item deleted.",
      { inDialog: true, affectsReport: target.kind !== "template" },
    );
  }
  function openGuardEditor(editor: GuardEditor) {
    if (!view || !ready || busyRef.current) return;
    invalidateProbe();
    setGuardEditor({ shift: view.shift, ...editor });
  }

  function navigate(next: Page) {
    setPage(next);
    if (next === "reports") setReportsVisited(true);
    if (next === "history") setHistoryVisited(true);
  }
  function openEdit(target: EditTarget) {
    invalidateProbe();
    setDialogError("");
    if (draftState.edit && (draftState.edit.kind !== target.kind || draftState.edit.id !== target.row.id)) {
      setError("Finish or discard the saved edit before editing another item.");
      return;
    }
    if (!draftState.edit) updateDraft({ edit: {
      kind: target.kind,
      id: target.row.id,
      message: target.row.message,
      name: target.kind === "template" ? target.row.name : "",
      time: "",
    } });
    setEditOpen(true);
  }
  function openDelete(target: DeleteTarget) {
    invalidateProbe();
    setDialogError("");
    setDeleting(target);
  }
  function useTemplate(template: Template) {
    if (draftState.activity || draftState.time) {
      setError("Save or clear the current activity before using a template.");
      return;
    }
    invalidateProbe();
    updateDraft({ activity: template.message });
    setActivityPane("compose");
    setError("");
    navigate("activity");
    window.setTimeout(() => inputRef.current?.focus(), 0);
  }
  async function openFullLog() {
    try {
      await api.openFullLog();
      setInfo((previous) =>
        previous ? { ...previous, quickCapture: false } : previous,
      );
    } catch (err) {
      setError(errorText(err));
    }
  }

  useEffect(() => {
    function onKey(event: KeyboardEvent) {
      const modifier = event.ctrlKey || event.metaKey;
      const increase = event.key === "+" || event.key === "=" || event.code === "NumpadAdd";
      const decrease = event.key === "-" || event.key === "_" || event.code === "NumpadSubtract";
      if (modifier && increase) {
        event.preventDefault();
        changeUiScale(1);
        return;
      }
      if (modifier && decrease) {
        event.preventDefault();
        changeUiScale(-1);
        return;
      }
      if (document.querySelector("dialog[open]")) return;
      if (modifier && event.key.toLowerCase() === "k") {
        event.preventDefault();
        setActivityPane("compose");
        navigate("activity");
        window.setTimeout(() => inputRef.current?.focus(), 0);
      } else if (
        (event.ctrlKey || event.metaKey) &&
        event.key === "Enter" &&
        (page === "activity" || info?.quickCapture)
      ) {
        event.preventDefault();
        submitActivity();
      } else if (event.altKey && /^Digit[1-5]$/.test(event.code) && !info?.quickCapture) {
        event.preventDefault();
        navigate(workspaceItems[Number(event.code.slice(-1)) - 1].id);
        window.requestAnimationFrame(() => document.getElementById("main-content")?.focus());
      }
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  useEffect(() => {
    if (ready && info && !editOpen && !deleting && !about) {
      const timer = window.setTimeout(() => inputRef.current?.focus(), 0);
      return () => window.clearTimeout(timer);
    }
  }, [ready, info?.quickCapture]);

  // Offer setup once per device, after launch focus settles and never over
  // another dialog.
  useEffect(() => {
    if (!ready || !info || info.quickCapture || !office.offered || officePrompted.current) return;
    const timer = window.setTimeout(() => {
      if (document.querySelector("dialog[open]")) return;
      officePrompted.current = true;
      if (wasOfficeSetupPrompted()) return;
      try {
        window.localStorage.setItem(OFFICE_PROMPTED_KEY, "1");
      } catch {
        // The offer is still limited to once for this launch.
      }
      setOfficeOpen(true);
    }, 0);
    return () => window.clearTimeout(timer);
  }, [ready, info?.quickCapture, office.offered, shiftPickerOpen, editOpen, deleting, about, backupOpen, guardEditor]);

  const capture = (
    <Capture
      view={view}
      draft={draftState.activity}
      setDraft={(value) => updateDraft({ activity: value })}
      time={draftState.time}
      setTime={(value) => updateDraft({ time: value })}
      onSubmit={submitActivity}
      busy={busy}
      ready={ready}
      inputRef={inputRef}
      quick={info?.quickCapture}
    />
  );
  const banner = (draftError || error) && (
    <div className="alert" role="alert">
      <div>
        <strong>Action needed</strong>
        <span>{draftError || error}</span>
      </div>
      {!ready && (
        <button
          className="button small"
          disabled={busy}
          onClick={() => void load(view?.shift)}
        >
          <RefreshCw size={15} /> Reload shift
        </button>
      )}
      {draftError ? (
        <button className="button small" onClick={() => void flushDraft().catch((err) => setDraftError(`Draft could not be saved: ${errorText(err)} Your text is still here.`))}>
          Retry saving
        </button>
      ) : (
        <button className="dismiss" aria-label="Dismiss message" onClick={() => setError("")}>×</button>
      )}
    </div>
  );

  if (!info) return <div className="launch-screen">Loading FrontDesk…</div>;
  if (info.quickCapture)
    return (
      <div className={`quick-window ${dark ? "dark" : ""}`}>
        <header className="quick-header">
          <div>
            <div className="quick-brand">
              <span className="brand-mark small-mark" aria-hidden="true">
                <span />
                <span />
                <span />
              </span>
              <strong>Quick capture</strong>
            </div>
            <p>{view?.label || "Loading shift…"}</p>
          </div>
          <button className="button small" onClick={() => void openFullLog()}>
            <Expand size={15} /> Open full log
          </button>
        </header>
        {banner}
        {capture}
        <div className="quick-status" role="status">
          {status}
        </div>
      </div>
    );

  return (
    <div className={`app-shell ${dark ? "dark" : ""}`}>
      <a className="skip-link" href="#main-content">Skip to workspace</a>
      <Sidebar
        page={page}
        setPage={navigate}
        dark={dark}
        toggleTheme={toggleTheme}
        guardSwitcher={<GuardSwitcher
          assignment={guards.assignment}
          disabled={!ready || busy}
          onOpen={() => openGuardEditor({ screen: "presets" })}
        />}
      />
      <div className="main-shell">
        <header className="topbar">
          <div className="header-shift-context">
            <div className="current-shift">
              <div className="calendar-icon">
                <CalendarDays size={18} aria-hidden="true" />
              </div>
              <div>
                <span>Selected shift</span>
                <strong title={view?.label}>{view?.label || "Loading shift…"}</strong>
              </div>
            </div>
            <ShiftGuardStatus
              assignment={guards.assignment}
              presets={guardProfiles.presets}
              loading={guards.loading || !view}
              disabled={!ready || busy}
              onEdit={() => openGuardEditor({ screen: "shift" })}
              unavailable={Boolean(guards.error) || (!ready && Boolean(error))}
            />
          </div>
          <button
            type="button"
            className="button small change-shift-button"
            aria-label="Change shift"
            aria-haspopup="dialog"
            title="Change shift"
            onClick={() => {
              setDate(view?.shift.date ?? "");
              setCode(view ? String(view.shift.code) : "");
              setShiftPickerError("");
              setShiftPickerOpen(true);
            }}
          >
            <span>Change shift</span>
            <CalendarDays className="compact-shift-icon" size={17} aria-hidden="true" />
            <ChevronDown className="shift-chevron" size={15} aria-hidden="true" />
          </button>
          <button
            type="button"
            className="button small backup-button"
            aria-label="Backup and restore"
            aria-haspopup="dialog"
            title="Backup and restore"
            onClick={() => setBackupOpen(true)}
          >
            <DatabaseBackup size={16} aria-hidden="true" />
            <span>Backup</span>
          </button>
          <button
            type="button"
            className="icon-button about-button"
            aria-label="About FrontDesk"
            aria-haspopup="dialog"
            title="About FrontDesk"
            onClick={(event) => {
              event.currentTarget.focus();
              setAbout(true);
            }}
          >
            <Info size={18} aria-hidden="true" />
          </button>
        </header>
        <main className="main-content" id="main-content" tabIndex={-1}>
          {banner}
          {draftState.edit && !editOpen && (
            <button
              type="button"
              className="text-button continue-edit-button"
              onClick={() => setEditOpen(true)}
            >
              Continue edit
            </button>
          )}
          {page === "activity" && (
            <>
              <header className="page-heading">
                <div>
                  <h1>Activity log</h1>
                  <p>Record what happened during the selected shift.</p>
                </div>
                <button
                  type="button"
                  className="button review-report-button"
                  disabled={!ready}
                  onClick={() => {
                    navigate("reports");
                    window.requestAnimationFrame(() => document.getElementById("main-content")?.focus());
                  }}
                >
                  <FileStack size={16} aria-hidden="true" /> <span>Preview report</span>
                </button>
              </header>
              <div className="compact-pane-tabs" aria-label="Activity views">
                <button type="button" aria-pressed={activityPane === "compose"} onClick={() => setActivityPane("compose")}>Add activity</button>
                <button type="button" aria-pressed={activityPane === "saved"} onClick={() => setActivityPane("saved")}>Timeline ({view?.activities.length ?? 0})</button>
              </div>
              <div className={activityPane !== "compose" ? "compact-pane-hidden" : ""}>{capture}</div>
              <ActivityTimeline
                key={view ? `${view.shift.date}/${view.shift.code}` : undefined}
                className={activityPane !== "saved" ? "compact-pane-hidden" : ""}
                activities={view?.activities ?? []}
                busy={busy || !ready}
                onEdit={(row: Activity) => openEdit({ kind: "activity", row })}
                onDelete={(row: Activity) =>
                  openDelete({ kind: "activity", row })
                }
              />
            </>
          )}
          {page === "handover" && (
            <Handover
              assignment={guards.assignment}
              notes={view?.notes ?? []}
              draft={draftState.note}
              setDraft={(value) => updateDraft({ note: value })}
              busy={busy}
              ready={ready}
              onAdd={() =>
                void mutate(
                  (shift, next) => api.addNote(shift, draftState.note, next),
                  (current) => ({ ...current, note: "" }),
                  () => {},
                  "Handover note saved.",
                )
              }
              onEdit={(row: Note) => openEdit({ kind: "note", row })}
              onDelete={(row: Note) => openDelete({ kind: "note", row })}
            />
          )}
          {page === "templates" && (
            <Templates
              templates={view?.templates ?? []}
              name={draftState.templateName}
              setName={(value) => updateDraft({ templateName: value })}
              message={draftState.templateMessage}
              setMessage={(value) => updateDraft({ templateMessage: value })}
              busy={busy}
              ready={ready}
              onAdd={() =>
                void mutate(
                  (shift, next) =>
                    api.saveTemplate(
                      shift,
                      null,
                      draftState.templateName,
                      draftState.templateMessage,
                      next,
                    ),
                  (current) => ({ ...current, templateName: "", templateMessage: "" }),
                  () => {},
                  "Template saved.",
                  { affectsReport: false },
                )
              }
              onUse={useTemplate}
              onEdit={(row: Template) => openEdit({ kind: "template", row })}
              onDelete={(row: Template) =>
                openDelete({ kind: "template", row })
              }
            />
          )}
          {reportsVisited && view && (
            <div className="workspace-view" hidden={page !== "reports"}>
              <Reports
                shift={view.shift}
                active={page === "reports"}
                revision={reportRevision}
                guardDetails={guards.assignment}
                onEditGuards={() => openGuardEditor({ screen: "shift" })}
                officeNotice={<OfficeSetupNotice office={office} />}
              />
            </div>
          )}
          {historyVisited && (
            <div className="workspace-view" hidden={page !== "history"}>
              <History active={page === "history"} />
            </div>
          )}
        </main>
        <footer className="app-footer">
          <span role="status">
            <span className={`status-dot ${ready ? "" : "inactive"}`} />
            {status}
          </span>
          <span>
            <kbd>{isMac ? "⌘" : "Ctrl"}</kbd> + <kbd>K</kbd> capture{" "}
            <span className="footer-separator">·</span> <kbd>{isMac ? "⌥" : "Alt"}</kbd> +{" "}
            <kbd>1–5</kbd> navigate{" "}
            <span className="footer-separator">·</span> <kbd>{isMac ? "⌘" : "Ctrl"}</kbd> + <kbd>＋/−</kbd> text size
          </span>
        </footer>
      </div>
      {shiftPickerOpen && (
        <Modal
          title="Change shift"
          onClose={() => {
            if (busy) return;
            setDate(view?.shift.date ?? "");
            setCode(view ? String(view.shift.code) : "");
            setShiftPickerOpen(false);
          }}
        >
          <form
            className="modal-form shift-dialog"
            onSubmit={selectShift}
          >
            <label className="field">
              <span>Shift date</span>
              <input
                type="date"
                value={date}
                onChange={(event) => {
                  invalidateProbe();
                  setDate(event.target.value);
                }}
                disabled={busy}
              />
            </label>
            <label className="field">
              <span>Shift code</span>
              <input
                value={code}
                onChange={(event) => {
                  invalidateProbe();
                  setCode(event.target.value);
                }}
                inputMode="numeric"
                maxLength={1}
                disabled={busy}
              />
            </label>
            {hasDraft && <p>Your draft stays with this shift.</p>}
            {shiftPickerError && <p className="form-error" role="alert">{shiftPickerError}</p>}
            <div className="modal-actions">
              <button type="button" className="button" disabled={busy}
                onClick={() => void changeShift(api.followToday)}>
                Today
              </button>
              <button className="button primary" disabled={busy || !date}>
                Open shift
              </button>
            </div>
          </form>
        </Modal>
      )}
      {editOpen && draftState.edit && (
        <EditDialog
          target={draftState.edit}
          busy={busy}
          error={dialogError}
          onChange={(target) => updateDraft({ edit: target })}
          onClose={() => {
            if (!busy) setEditOpen(false);
          }}
          onDiscard={() => { if (!busy) { updateDraft({ edit: null }); setEditOpen(false); } }}
          onChangeShift={() => {
            if (busy) return;
            setEditOpen(false);
            setDate(view?.shift.date ?? "");
            setCode(view ? String(view.shift.code) : "");
            setShiftPickerError("");
            setShiftPickerOpen(true);
          }}
          onSave={saveEdit}
        />
      )}
      {deleting && (
        <DeleteDialog
          target={deleting}
          hasEdit={draftState.edit?.kind === deleting.kind && draftState.edit.id === deleting.row.id}
          busy={busy}
          error={dialogError}
          onClose={() => {
            if (!busy) setDeleting(null);
          }}
          onConfirm={confirmDelete}
        />
      )}
      {about && (
        <About
          version={info.version}
          revision={info.buildRevision}
          hasUnsavedWork={busy || draftSaving || Boolean(draftError)}
          onClose={() => setAbout(false)}
        />
      )}
      {guardEditor && view && sameShift(guardEditor.shift, view.shift) && (
        <GuardDetailsDialog
          shift={guardEditor.shift}
          initialScreen={guardEditor.screen}
          assignment={guards.assignment}
          loading={guards.loading}
          loadError={guards.error}
          onReload={guards.reload}
          profiles={guardProfiles.profiles}
          presets={guardProfiles.presets}
          presetsLoading={guardProfiles.loading}
          presetsError={guardProfiles.error}
          onReloadPresets={guardProfiles.reload}
          onProfileSaved={guardProfiles.addProfile}
          onPresetSaved={guardProfiles.save}
          onPresetDeleted={(id) => {
            guardProfiles.remove(id);
            if (guards.assignment?.presetId === id) {
              guards.save(guardEditor.shift, { ...guards.assignment, presetId: null });
            }
          }}
          onSaved={(target, saved) => {
            if (!guards.save(target, saved)) return;
            setReportRevision((revision) => revision + 1);
            setStatus("Guard details saved.");
          }}
          onClose={() => setGuardEditor(null)}
        />
      )}
      {officeOpen && <OfficeSetupDialog office={office} onClose={() => setOfficeOpen(false)} />}
      {backupOpen && (
        <Backup
          hasUnsavedWork={busy || hasDraft || draftSaving || Boolean(draftError)}
          onExport={async (path) => { await flushDraft(); await api.exportBackup(path); }}
          onRestore={restoreBackup}
          onClose={() => setBackupOpen(false)}
        />
      )}
    </div>
  );
}
