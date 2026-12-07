import { CalendarDays, ChevronDown, DatabaseBackup, Expand, FileStack, Info, RefreshCw } from "lucide-react";
import { useEffect, useRef, useState, type FormEvent } from "react";
import {
  api,
  errorText,
  sameShift,
  type Activity,
  type AppInfo,
  type MutationResult,
  type Note,
  type Shift,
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

export default function App() {
  const [info, setInfo] = useState<AppInfo | null>(null);
  const [page, setPage] = useState<Page>("activity");
  const [activityPane, setActivityPane] = useState<"compose" | "saved">("compose");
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
  const [view, setView] = useState<ShiftView | null>(null);
  const [ready, setReady] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [status, setStatus] = useState("Loading shift…");
  const [date, setDate] = useState("");
  const [code, setCode] = useState("");
  const [draft, setDraft] = useState("");
  const [time, setTime] = useState("");
  const [noteDraft, setNoteDraft] = useState("");
  const [templateName, setTemplateName] = useState("");
  const [templateMessage, setTemplateMessage] = useState("");
  const [edit, setEdit] = useState<EditTarget | null>(null);
  const [deleting, setDeleting] = useState<DeleteTarget | null>(null);
  const [dialogError, setDialogError] = useState("");
  const [about, setAbout] = useState(false);
  const [backupOpen, setBackupOpen] = useState(false);
  const [shiftPickerOpen, setShiftPickerOpen] = useState(false);
  const [shiftPickerError, setShiftPickerError] = useState("");
  const [reportsVisited, setReportsVisited] = useState(false);
  const [reportRevision, setReportRevision] = useState(0);
  const [historyVisited, setHistoryVisited] = useState(false);
  const inputRef = useRef<HTMLInputElement>(null);
  const busyRef = useRef(false);
  const probePending = useRef(false);
  const probeVersion = useRef(0);
  const invalidateProbe = () => {
    probeVersion.current += 1;
  };

  const hasDraft = Boolean(
    draft ||
      time ||
      noteDraft ||
      templateName ||
      templateMessage ||
      edit ||
      deleting,
  );
  const canFollow = Boolean(
    view &&
      ready &&
      !busy &&
      !hasDraft &&
      date === view.shift.date &&
      code === String(view.shift.code),
  );
  const latest = useRef({ canFollow, view });
  latest.current = { canFollow, view };
  busyRef.current = busy;

  function applyView(next: ShiftView, updatePicker = false) {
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
      const result = await api.loadShift(shift);
      applyView(result, true);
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
      await api.restoreBackup(path);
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
        if (active) setInfo(result);
      })
      .catch((err) => {
        if (active) {
          setInfo({ version: "", buildRevision: null, quickCapture: false });
          setError(errorText(err));
        }
      });
    void load();
    return () => {
      active = false;
    };
  }, []);

  // Probe without blocking typing; re-check the current state after the await so
  // a draft started during the request never moves to another shift.
  useEffect(() => {
    const timer = window.setInterval(() => {
      const snapshot = latest.current;
      if (!snapshot.canFollow || !snapshot.view || probePending.current) return;
      const original = snapshot.view.shift;
      const version = probeVersion.current;
      probePending.current = true;
      void api
        .probeShift(original)
        .then((next) => {
          const current = latest.current;
          if (
            next &&
            version === probeVersion.current &&
            !busyRef.current &&
            current.canFollow &&
            current.view &&
            sameShift(current.view.shift, original)
          ) {
            applyView(next, true);
            setStatus("Active shift updated.");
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
    if (busyRef.current || hasDraft) return;
    setShiftPickerError("");
    invalidateProbe();
    busyRef.current = true;
    setBusy(true);
    setError("");
    setStatus("Opening shift…");
    try {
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
    operation: (shift: Shift) => Promise<MutationResult>,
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
      const result = await operation(target);
      // A committed mutation is never retried just because refreshing failed.
      if (affectsReport) setReportRevision((revision) => revision + 1);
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
    if (!draft.trim()) return;
    void mutate(
      (shift) => api.record(shift, draft, time),
      () => {
        setDraft("");
        setTime("");
        window.setTimeout(() => inputRef.current?.focus(), 0);
      },
      "Activity saved.",
    );
  }
  function saveEdit(message: string, newTime: string, name: string) {
    if (!edit) return;
    const target = edit;
    void mutate(
      (shift) =>
        target.kind === "activity"
          ? api.editActivity(shift, target.row.id, message, newTime)
          : target.kind === "note"
            ? api.editNote(shift, target.row.id, message)
            : api.saveTemplate(shift, target.row.id, name, message),
      () => setEdit(null),
      "Changes saved.",
      { inDialog: true, affectsReport: target.kind !== "template" },
    );
  }
  function confirmDelete() {
    if (!deleting) return;
    const target = deleting;
    void mutate(
      (shift) =>
        target.kind === "activity"
          ? api.deleteActivity(shift, target.row.id)
          : target.kind === "note"
            ? api.deleteNote(shift, target.row.id)
            : api.deleteTemplate(shift, target.row.id),
      () => setDeleting(null),
      "Item deleted.",
      { inDialog: true, affectsReport: target.kind !== "template" },
    );
  }
  function navigate(next: Page) {
    setPage(next);
    if (next === "reports") setReportsVisited(true);
    if (next === "history") setHistoryVisited(true);
  }
  function openEdit(target: EditTarget) {
    invalidateProbe();
    setDialogError("");
    setEdit(target);
  }
  function openDelete(target: DeleteTarget) {
    invalidateProbe();
    setDialogError("");
    setDeleting(target);
  }
  function useTemplate(template: Template) {
    if (draft || time) {
      setError("Save or clear the current activity before using a template.");
      return;
    }
    invalidateProbe();
    setDraft(template.message);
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
      if (document.querySelector("dialog[open]")) return;
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "k") {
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
      } else if (
        event.altKey &&
        /^[1-5]$/.test(event.key) &&
        !info?.quickCapture
      ) {
        event.preventDefault();
        navigate(workspaceItems[Number(event.key) - 1].id);
        window.requestAnimationFrame(() => document.getElementById("main-content")?.focus());
      }
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  useEffect(() => {
    if (ready && info && !edit && !deleting && !about) {
      const timer = window.setTimeout(() => inputRef.current?.focus(), 0);
      return () => window.clearTimeout(timer);
    }
  }, [ready, info?.quickCapture]);

  const capture = (
    <Capture
      view={view}
      draft={draft}
      setDraft={(value) => {
        invalidateProbe();
        setDraft(value);
      }}
      time={time}
      setTime={(value) => {
        invalidateProbe();
        setTime(value);
      }}
      onSubmit={submitActivity}
      busy={busy}
      ready={ready}
      inputRef={inputRef}
      quick={info?.quickCapture}
    />
  );
  const banner = error && (
    <div className="alert" role="alert">
      <div>
        <strong>Action needed</strong>
        <span>{error}</span>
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
      <button
        className="dismiss"
        aria-label="Dismiss message"
        onClick={() => setError("")}
      >
        ×
      </button>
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
      />
      <div className="main-shell">
        <header className="topbar">
          <div className="current-shift">
            <div className="calendar-icon">
              <CalendarDays size={18} />
            </div>
            <div>
              <span>Selected shift</span>
              <strong>{view?.label || "Loading shift…"}</strong>
            </div>
          </div>
          <button
            type="button"
            className="button small change-shift-button"
            aria-haspopup="dialog"
            onClick={() => {
              setDate(view?.shift.date ?? "");
              setCode(view ? String(view.shift.code) : "");
              setShiftPickerError("");
              setShiftPickerOpen(true);
            }}
          >
            Change shift <ChevronDown size={15} aria-hidden="true" />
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
            className="icon-button about-button"
            aria-label="About FrontDesk"
            title="About FrontDesk"
            onClick={() => setAbout(true)}
          >
            <Info size={18} />
          </button>
        </header>
        <main className="main-content" id="main-content" tabIndex={-1}>
          {banner}
          {hasDraft && (
            <div className="draft-indicator">
              <span className="draft-dot" />
              <span className="draft-full">Draft stays with {view?.label || "the selected shift"}. Save or clear it to change shifts.</span>
              <span className="draft-compact">Unsaved draft · shift selection locked.</span>
            </div>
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
              notes={view?.notes ?? []}
              draft={noteDraft}
              setDraft={(value) => {
                invalidateProbe();
                setNoteDraft(value);
              }}
              busy={busy}
              ready={ready}
              onAdd={() =>
                void mutate(
                  (shift) => api.addNote(shift, noteDraft),
                  () => setNoteDraft(""),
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
              name={templateName}
              setName={(value) => {
                invalidateProbe();
                setTemplateName(value);
              }}
              message={templateMessage}
              setMessage={(value) => {
                invalidateProbe();
                setTemplateMessage(value);
              }}
              busy={busy}
              ready={ready}
              onAdd={() =>
                void mutate(
                  (shift) =>
                    api.saveTemplate(
                      shift,
                      null,
                      templateName,
                      templateMessage,
                    ),
                  () => {
                    setTemplateName("");
                    setTemplateMessage("");
                  },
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
              />
            </div>
          )}
          {historyVisited && (
            <div className="workspace-view" hidden={page !== "history"}>
              <History />
            </div>
          )}
        </main>
        <footer className="app-footer">
          <span role="status">
            <span className={`status-dot ${ready ? "" : "inactive"}`} />
            {status}
          </span>
          <span>
            <kbd>Ctrl</kbd> + <kbd>K</kbd> capture{" "}
            <span className="footer-separator">·</span> <kbd>Alt</kbd> +{" "}
            <kbd>1–5</kbd> navigate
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
                disabled={busy || hasDraft}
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
                disabled={busy || hasDraft}
              />
            </label>
            {hasDraft && <p>Save or clear your draft before changing shifts.</p>}
            {shiftPickerError && <p className="form-error" role="alert">{shiftPickerError}</p>}
            <div className="modal-actions">
              <button type="button" className="button" disabled={busy || hasDraft}
                onClick={() => void changeShift(api.followToday)}>
                Today
              </button>
              <button className="button primary" disabled={busy || hasDraft || !date}>
                Open shift
              </button>
            </div>
          </form>
        </Modal>
      )}
      {edit && (
        <EditDialog
          target={edit}
          busy={busy}
          error={dialogError}
          onClose={() => {
            if (!busy) setEdit(null);
          }}
          onSave={saveEdit}
        />
      )}
      {deleting && (
        <DeleteDialog
          target={deleting}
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
          hasUnsavedWork={busy || hasDraft}
          onClose={() => setAbout(false)}
        />
      )}
      {backupOpen && (
        <Backup
          hasUnsavedWork={busy || hasDraft}
          onRestore={restoreBackup}
          onClose={() => setBackupOpen(false)}
        />
      )}
    </div>
  );
}
