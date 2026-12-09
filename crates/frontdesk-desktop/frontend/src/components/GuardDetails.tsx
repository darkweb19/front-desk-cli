import { Pencil, Plus, Trash2 } from "lucide-react";
import { useEffect, useRef, useState, type FormEvent } from "react";
import {
  api,
  errorText,
  shiftName,
  type GuardDetails,
  type GuardPreset,
  type Shift,
  type ShiftGuards,
} from "../api";
import { PathField } from "./Fields";
import { Modal } from "./Modal";
import "./guard-details.css";

const emptyDetails: GuardDetails = { onDuty: "", relieved: "", relieving: "" };

type PresetForm = { id: number | null; details: GuardDetails; wordFolder: string };
type Screen = "shift" | "presets" | "preset-form";

function presetLabel(preset: GuardPreset) {
  return `${preset.details.onDuty} · relieved ${preset.details.relieved} · relieving ${preset.details.relieving}`;
}

function NamesFields({
  value,
  onChange,
  disabled,
}: {
  value: GuardDetails;
  onChange: (value: GuardDetails) => void;
  disabled: boolean;
}) {
  return (
    <div className="guard-names">
      <label className="field">
        <span>On-duty guard</span>
        <input value={value.onDuty} onChange={(event) => onChange({ ...value, onDuty: event.target.value })}
          required maxLength={80} disabled={disabled} autoComplete="off" />
      </label>
      <label className="field">
        <span>Relieved guard</span>
        <input value={value.relieved} onChange={(event) => onChange({ ...value, relieved: event.target.value })}
          required maxLength={80} disabled={disabled} autoComplete="off" />
      </label>
      <label className="field">
        <span>Relieving guard</span>
        <input value={value.relieving} onChange={(event) => onChange({ ...value, relieving: event.target.value })}
          required maxLength={80} disabled={disabled} autoComplete="off" />
      </label>
    </div>
  );
}

export function GuardDetailsDialog({
  shift,
  assignment,
  loading,
  loadError,
  onReload,
  onSaved,
  onPresetDeleted,
  onClose,
}: {
  shift: Shift;
  assignment: ShiftGuards | null;
  loading: boolean;
  loadError: string;
  onReload: () => void;
  onSaved: (target: Shift, saved: ShiftGuards) => void;
  onPresetDeleted: (id: number) => void;
  onClose: () => void;
}) {
  const [details, setDetails] = useState<GuardDetails>(assignment?.details ?? emptyDetails);
  const [presetId, setPresetId] = useState<number | null>(assignment?.presetId ?? null);
  const [initialized, setInitialized] = useState(Boolean(assignment));
  const [presets, setPresets] = useState<GuardPreset[]>([]);
  const [presetsLoading, setPresetsLoading] = useState(true);
  const [presetsError, setPresetsError] = useState("");
  const [presetLoadAttempt, setPresetLoadAttempt] = useState(0);
  const [screen, setScreen] = useState<Screen>("shift");
  const [form, setForm] = useState<PresetForm>({ id: null, details: emptyDetails, wordFolder: "" });
  const [confirmDelete, setConfirmDelete] = useState<number | null>(null);
  const [working, setWorking] = useState(false);
  const [message, setMessage] = useState("");
  const [error, setError] = useState("");
  const pending = useRef(false);
  const screenHeading = useRef<HTMLHeadingElement>(null);

  useEffect(() => {
    screenHeading.current?.focus();
  }, [screen]);

  useEffect(() => {
    if (assignment && !initialized) {
      setDetails(assignment.details);
      setPresetId(assignment.presetId);
      setInitialized(true);
    }
  }, [assignment, initialized]);

  useEffect(() => {
    let active = true;
    setPresetsLoading(true);
    setPresetsError("");
    void api.guardPresets().then((items) => {
      if (active) setPresets(items);
    }).catch((err) => {
      if (active) setPresetsError(errorText(err));
    }).finally(() => {
      if (active) setPresetsLoading(false);
    });
    return () => { active = false; };
  }, [presetLoadAttempt]);

  async function perform(action: () => Promise<void>) {
    if (pending.current) return;
    pending.current = true;
    setWorking(true);
    setError("");
    setMessage("");
    try {
      await action();
    } catch (err) {
      setError(errorText(err));
    } finally {
      pending.current = false;
      setWorking(false);
    }
  }

  const selected = presets.find((preset) => preset.id === presetId);
  // The assignment is a snapshot: editing a preset does not change the
  // folder already copied to a saved shift.
  const effectiveFolder = assignment && presetId === assignment.presetId
    ? assignment.wordFolder
    : selected?.wordFolder ?? "";

  function selectPreset(value: string) {
    if (!value) {
      setPresetId(null);
      return;
    }
    const chosen = presets.find((preset) => preset.id === Number(value));
    if (!chosen) return;
    setPresetId(chosen.id);
    setDetails({ ...chosen.details });
  }

  function saveShift(event: FormEvent) {
    event.preventDefault();
    // The target is the shift shown in the dialog, never a later selection.
    const target = shift;
    void perform(async () => {
      const saved = await api.saveShiftGuards(target, details, presetId);
      onSaved(target, saved);
      onClose();
    });
  }

  function createPreset() {
    setForm({ id: null, details: { ...details }, wordFolder: effectiveFolder });
    setScreen("preset-form");
    setError("");
    setMessage("");
  }

  function editPreset(preset: GuardPreset) {
    setForm({ id: preset.id, details: { ...preset.details }, wordFolder: preset.wordFolder });
    setScreen("preset-form");
    setError("");
    setMessage("");
  }

  function savePreset(event: FormEvent) {
    event.preventDefault();
    void perform(async () => {
      const saved = await api.saveGuardPreset(form.id, form.details, form.wordFolder);
      setPresets((current) => [...current.filter((item) => item.id !== saved.id), saved]
        .sort((a, b) => a.details.onDuty.localeCompare(b.details.onDuty)));
      if (form.id === null) {
        setPresetId(saved.id);
        setDetails({ ...saved.details });
        setScreen("shift");
        setMessage("Preset saved. Save for this shift to use it in this report.");
      } else {
        setScreen("presets");
        setMessage("Preset saved. Existing shifts keep their saved details and folder.");
      }
    });
  }

  function deletePreset(id: number) {
    void perform(async () => {
      await api.deleteGuardPreset(id);
      setPresets((current) => current.filter((item) => item.id !== id));
      if (presetId === id) setPresetId(null);
      onPresetDeleted(id);
      setConfirmDelete(null);
      setMessage("Preset removed. Saved shifts keep their details and folder.");
    });
  }

  return (
    <Modal className="guard-dialog" title="Guard details" onClose={() => { if (!pending.current) onClose(); }}>
      <div className="modal-form guard-dialog-content">
        {screen === "shift" ? (
          <form className="guard-form" onSubmit={saveShift}>
            <div className="guard-intro">
              <h3 ref={screenHeading} tabIndex={-1}>Shift details</h3>
              <p>For <strong>{shiftName(shift)}</strong></p>
              <p>Choose a saved preset or enter names for this shift. Changes here do not alter a preset.</p>
            </div>
            {loading ? <p role="status">Loading guard details…</p> : loadError || !assignment ? (
              <div className="guard-notice" role="alert">
                <p>Could not load guard details. {loadError}</p>
                <button type="button" className="button small" onClick={onReload}>Try again</button>
              </div>
            ) : (
              <>
                {!assignment.saved && <p className="guard-note">Showing the existing report template names. Save to set them for this shift.</p>}
                <label className="field">
                  <span>Saved preset</span>
                  <select value={presetId ?? ""} onChange={(event) => selectPreset(event.target.value)} disabled={working || presetsLoading || Boolean(presetsError)}>
                    <option value="">No preset</option>
                    {presetId !== null && !selected && <option value={presetId}>Selected preset</option>}
                    {presets.map((preset) => <option key={preset.id} value={preset.id}>{presetLabel(preset)}</option>)}
                  </select>
                </label>
                {presetsError && <div className="guard-notice" role="alert">
                  <p>Could not load presets. {presetsError}</p>
                  <button type="button" className="button small" onClick={() => setPresetLoadAttempt((attempt) => attempt + 1)}>Try again</button>
                </div>}
                <NamesFields value={details} onChange={setDetails} disabled={working} />
                {effectiveFolder && <p className="guard-folder"><span>Personal Word folder</span><code>{effectiveFolder}</code></p>}
                <button type="button" className="text-button guard-manage" disabled={working || presetsLoading || Boolean(presetsError)} onClick={() => { setScreen("presets"); setError(""); setMessage(""); }}>
                  Manage presets
                </button>
              </>
            )}
            {message && <p className="guard-message" role="status">{message}</p>}
            {error && <p className="form-error" role="alert">{error}</p>}
            <div className="modal-actions">
              <button type="button" className="button" onClick={onClose} disabled={working}>Cancel</button>
              <button className="button primary" disabled={working || loading || !assignment}>{working ? "Saving…" : "Save for this shift"}</button>
            </div>
          </form>
        ) : screen === "presets" ? (
          <div className="guard-form">
            <div className="guard-intro">
              <h3 ref={screenHeading} tabIndex={-1}>Saved presets</h3>
              <p>Presets are saved on this device and can be reused for other shifts.</p>
              <p>Changing or removing one does not change a shift already saved.</p>
            </div>
            <button type="button" className="button guard-new-preset" onClick={createPreset} disabled={working}>
              <Plus size={16} aria-hidden="true" /> Save current details as preset
            </button>
            {presets.length ? <ul className="guard-preset-list" aria-label="Saved guard presets">
              {presets.map((preset) => <li key={preset.id}>
                <div className="guard-preset-copy">
                  <strong>{preset.details.onDuty}</strong>
                  <span>Relieved: {preset.details.relieved} · Relieving: {preset.details.relieving}</span>
                  {preset.wordFolder && <code>{preset.wordFolder}</code>}
                </div>
                {confirmDelete === preset.id ? (
                  <div className="guard-delete-confirm">
                    <span>Remove this preset?</span>
                    <button type="button" className="button small" disabled={working} onClick={() => setConfirmDelete(null)}>Keep</button>
                    <button type="button" className="button danger small" disabled={working} onClick={() => deletePreset(preset.id)}>Remove</button>
                  </div>
                ) : <div className="guard-preset-actions">
                  <button type="button" className="button small" aria-label={`Use preset for ${presetLabel(preset)}`} disabled={working} onClick={() => {
                    setPresetId(preset.id);
                    setDetails({ ...preset.details });
                    setScreen("shift");
                    setMessage("Preset selected. Save for this shift to use it in this report.");
                  }}>Use</button>
                  <button type="button" className="icon-button" aria-label={`Edit preset for ${presetLabel(preset)}`} title="Edit preset" disabled={working} onClick={() => editPreset(preset)}><Pencil size={16} aria-hidden="true" /></button>
                  <button type="button" className="icon-button danger-icon" aria-label={`Remove preset for ${presetLabel(preset)}`} title="Remove preset" disabled={working} onClick={() => setConfirmDelete(preset.id)}><Trash2 size={16} aria-hidden="true" /></button>
                </div>}
              </li>)}
            </ul> : <p className="guard-note">No saved presets yet. Save the current details to create one.</p>}
            {message && <p className="guard-message" role="status">{message}</p>}
            {error && <p className="form-error" role="alert">{error}</p>}
            <div className="modal-actions">
              <button type="button" className="button" disabled={working} onClick={() => { setScreen("shift"); setConfirmDelete(null); setMessage(""); setError(""); }}>Back to shift</button>
            </div>
          </div>
        ) : (
          <form className="guard-form" onSubmit={savePreset}>
            <div className="guard-intro">
              <h3 ref={screenHeading} tabIndex={-1}>{form.id === null ? "New preset" : "Edit preset"}</h3>
              <p>Save names and an optional personal Word/export folder for future shifts.</p>
            </div>
            <NamesFields value={form.details} onChange={(details) => setForm((current) => ({ ...current, details }))} disabled={working} />
            <PathField label="Personal Word folder (optional)" value={form.wordFolder}
              onChange={(wordFolder) => setForm((current) => ({ ...current, wordFolder }))} disabled={working}
              description="Use an absolute folder path. This does not change shared publication destinations." />
            {error && <p className="form-error" role="alert">{error}</p>}
            <div className="modal-actions">
              <button type="button" className="button" disabled={working} onClick={() => { setScreen("presets"); setError(""); }}>Back</button>
              <button className="button primary" disabled={working}>{working ? "Saving…" : "Save preset"}</button>
            </div>
          </form>
        )}
      </div>
    </Modal>
  );
}
