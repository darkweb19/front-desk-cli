import { Pencil, Plus, Trash2 } from "lucide-react";
import { useEffect, useRef, useState, type FormEvent } from "react";
import {
  api,
  errorText,
  shiftName,
  type GuardDetails,
  type GuardPreset,
  type GuardProfile,
  type Shift,
  type ShiftGuards,
} from "../api";
import { filterGuardPresets, presetLabel, presetStatus } from "../guards/presets";
import { PathField } from "./Fields";
import { Modal } from "./Modal";
import "./guard-details.css";

const emptyDetails: GuardDetails = { onDuty: "", relieved: "", relieving: "" };

type PresetForm = {
  id: number | null;
  profileId: number | null;
  name: string;
  details: GuardDetails;
  wordFolder: string;
};
type Screen = "shift" | "presets" | "preset-form" | "profile-form";
type InitialScreen = "shift" | "presets";

function NamesFields({
  value,
  onChange,
  disabled,
  includeOnDuty = true,
}: {
  value: GuardDetails;
  onChange: (value: GuardDetails) => void;
  disabled: boolean;
  includeOnDuty?: boolean;
}) {
  return (
    <div className="guard-names">
      {includeOnDuty && <label className="field">
        <span>On-duty guard</span>
        <input value={value.onDuty} onChange={(event) => onChange({ ...value, onDuty: event.target.value })}
          required maxLength={80} disabled={disabled} autoComplete="off" />
      </label>}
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
  onPresetSaved,
  onProfileSaved,
  initialScreen = "shift",
  profiles,
  presets,
  presetsLoading,
  presetsError,
  onReloadPresets,
  onClose,
}: {
  shift: Shift;
  assignment: ShiftGuards | null;
  loading: boolean;
  loadError: string;
  onReload: () => void;
  onSaved: (target: Shift, saved: ShiftGuards) => void;
  onPresetDeleted: (id: number) => void;
  onPresetSaved: (preset: GuardPreset) => void;
  onProfileSaved: (profile: GuardProfile) => void;
  initialScreen?: InitialScreen;
  profiles: GuardProfile[];
  presets: GuardPreset[];
  presetsLoading: boolean;
  presetsError: string;
  onReloadPresets: () => void;
  onClose: () => void;
}) {
  const [details, setDetails] = useState<GuardDetails>(assignment?.details ?? emptyDetails);
  const [presetId, setPresetId] = useState<number | null>(assignment?.presetId ?? null);
  const [initialized, setInitialized] = useState(Boolean(assignment));
  const [screen, setScreen] = useState<Screen>(initialScreen);
  const [form, setForm] = useState<PresetForm>(() => ({
    id: null,
    profileId: null,
    name: "",
    details: { ...emptyDetails, onDuty: "" },
    wordFolder: "",
  }));
  const [profileName, setProfileName] = useState("");
  const [profileBackScreen, setProfileBackScreen] = useState<"preset-form" | "presets">("presets");
  const [confirmDelete, setConfirmDelete] = useState<number | null>(null);
  const [presetSearch, setPresetSearch] = useState("");
  const [working, setWorking] = useState(false);
  const [message, setMessage] = useState("");
  const [error, setError] = useState("");
  const pending = useRef(false);
  const screenHeading = useRef<HTMLHeadingElement>(null);
  const presetSearchInput = useRef<HTMLInputElement>(null);
  const deleteConfirmKeep = useRef<HTMLButtonElement>(null);
  const deleteActionButtons = useRef(new Map<number, HTMLButtonElement>());
  const returnDeleteFocusTo = useRef<number | null>(null);
  const focusHeadingAfterDelete = useRef(false);

  useEffect(() => {
    (screen === "presets" ? presetSearchInput.current ?? screenHeading.current : screenHeading.current)?.focus();
  }, [screen]);

  useEffect(() => {
    if (confirmDelete !== null) {
      deleteConfirmKeep.current?.focus();
    } else if (focusHeadingAfterDelete.current) {
      focusHeadingAfterDelete.current = false;
      screenHeading.current?.focus();
    } else if (returnDeleteFocusTo.current !== null) {
      const id = returnDeleteFocusTo.current;
      returnDeleteFocusTo.current = null;
      deleteActionButtons.current.get(id)?.focus();
    }
  }, [confirmDelete]);

  useEffect(() => {
    if (assignment && !initialized) {
      setDetails(assignment.details);
      setPresetId(assignment.presetId);
      setInitialized(true);
    }
  }, [assignment, initialized]);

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
  const presetsUnavailable = presetsLoading || Boolean(presetsError);
  const mutationsDisabled = working || presetsUnavailable;
  const matchingPresetGroups = screen === "presets"
    ? filterGuardPresets(profiles, presets, presetSearch)
    : [];
  // The assignment is a snapshot: editing a preset does not change the
  // folder already copied to a saved shift.
  const effectiveFolder = assignment && presetId === assignment.presetId
    ? assignment.wordFolder
    : selected?.wordFolder ?? "";
  const listStatus = presetsLoading ? <p role="status">Loading guard profiles and presets…</p> : presetsError ? (
    <div className="guard-notice" role="alert">
      <p>Could not load guard profiles or presets. {presetsError}</p>
      <button type="button" className="button small" onClick={onReloadPresets}>Try again</button>
    </div>
  ) : null;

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

  function createPreset(profile?: GuardProfile) {
    const matchingProfiles = profiles.filter((profile) =>
      profile.name.trim().toLocaleLowerCase() === details.onDuty.trim().toLocaleLowerCase(),
    );
    setForm({
      id: null,
      profileId: profile?.id ?? (matchingProfiles.length === 1 ? matchingProfiles[0].id : null),
      name: "",
      details: profile ? { ...emptyDetails, onDuty: profile.name } : { ...details },
      wordFolder: profile ? "" : effectiveFolder,
    });
    setPresetSearch("");
    setConfirmDelete(null);
    setScreen("preset-form");
    setError("");
    setMessage("");
  }

  function editPreset(preset: GuardPreset) {
    setForm({
      id: preset.id,
      profileId: preset.profileId,
      name: preset.name,
      details: { ...preset.details },
      wordFolder: preset.wordFolder,
    });
    setPresetSearch("");
    setConfirmDelete(null);
    setScreen("preset-form");
    setError("");
    setMessage("");
  }

  function savePreset(event: FormEvent) {
    event.preventDefault();
    if (presetsUnavailable) return;
    if (form.profileId === null) {
      setError("Choose a guard profile for this preset.");
      return;
    }
    const profileId = form.profileId;
    void perform(async () => {
      const saved = await api.saveProfileGuardPreset(form.id, profileId, form.name, form.details, form.wordFolder);
      onPresetSaved(saved);
      setScreen("presets");
      setMessage(form.id === null
        ? "Preset saved. Select Use, then save for this shift to apply it."
        : "Preset saved. Existing shifts keep their saved details and folder.");
    });
  }

  function createProfile(event: FormEvent) {
    event.preventDefault();
    if (presetsUnavailable) return;
    void perform(async () => {
      const saved = await api.createGuardProfile(profileName);
      onProfileSaved(saved);
      setForm((current) => ({
        ...current,
        profileId: saved.id,
        details: { ...current.details, onDuty: saved.name },
      }));
      setProfileName("");
      setScreen("preset-form");
      setMessage("Guard profile saved. Add a preset now or close to finish.");
    });
  }

  function deletePreset(id: number) {
    if (presetsUnavailable) return;
    void perform(async () => {
      await api.deleteGuardPreset(id);
      if (presetId === id) setPresetId(null);
      onPresetDeleted(id);
      focusHeadingAfterDelete.current = true;
      setConfirmDelete(null);
      setMessage("Preset removed. Saved shifts keep their details and folder.");
    });
  }

  function keepPreset(id: number) {
    returnDeleteFocusTo.current = id;
    setConfirmDelete(null);
  }

  return (
    <Modal className="guard-dialog" title={screen === "shift" ? "Guard details" : "Guard profiles"} onClose={() => { if (!pending.current) onClose(); }}>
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
                {listStatus}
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
              <h3 ref={screenHeading} tabIndex={-1}>{shiftName(shift)}</h3>
              <p>Select <strong>Use</strong> to review a preset before saving it for this shift.</p>
              <p>Editing or removing a preset leaves saved shifts unchanged.</p>
            </div>
            <button type="button" className="button guard-new-preset" disabled={mutationsDisabled} onClick={() => {
              setProfileBackScreen("presets");
              setForm({ id: null, profileId: null, name: "", details: emptyDetails, wordFolder: "" });
              setProfileName("");
              setScreen("profile-form");
              setError("");
              setMessage("");
            }}><Plus size={16} aria-hidden="true" /> New guard profile</button>
            <button type="button" className="button guard-new-preset" onClick={() => createPreset()} disabled={mutationsDisabled}>
              <Plus size={16} aria-hidden="true" /> Save current details as preset
            </button>
            {presetsUnavailable ? listStatus : profiles.length ? (
              <>
                <label className="field guard-preset-search">
                  <span>Find a guard or preset</span>
                  <input ref={presetSearchInput} type="search" value={presetSearch} onChange={(event) => {
                    setPresetSearch(event.target.value);
                    setConfirmDelete(null);
                  }}
                    placeholder="Search guard, preset, or handover" autoComplete="off" />
                </label>
                {matchingPresetGroups.length ? <div className="guard-preset-groups">
                  {matchingPresetGroups.map(({ profile, presets: profilePresets }) => (
                    <section className="guard-preset-group" key={profile.id} aria-labelledby={`guard-preset-group-${profile.id}`}>
                      <h4 id={`guard-preset-group-${profile.id}`}>{profile.name}
                        <button type="button" className="text-button" aria-label={`Add a preset for ${profile.name}`}
                          disabled={mutationsDisabled} onClick={() => createPreset(profile)}>Add preset</button>
                      </h4>
                      {!profilePresets.length && <p>No presets yet.</p>}
                      <ul className="guard-preset-list">
                        {profilePresets.map((preset) => <li key={preset.id}>
                          <div className="guard-preset-copy">
                            <div className="guard-preset-title">
                              <strong>{preset.name || "Unnamed preset"}</strong>
                              {presetStatus(assignment, preset) && <span className="guard-preset-selected">{presetStatus(assignment, preset)}</span>}
                            </div>
                            <span>Relieved: {preset.details.relieved} · Relieving: {preset.details.relieving}</span>
                            {preset.wordFolder && <code>{preset.wordFolder}</code>}
                          </div>
                          {confirmDelete === preset.id ? (
                            <div className="guard-delete-confirm" role="group" aria-label={`Remove ${preset.name || "unnamed preset"}`}>
                              <div className="guard-delete-copy">
                                <strong>Remove {preset.name ? `“${preset.name}”` : "this preset"}?</strong>
                                <span>It will no longer be available to reuse. Saved shifts keep their details.</span>
                              </div>
                              <div className="guard-delete-actions">
                                <button ref={deleteConfirmKeep} type="button" className="button small" disabled={working} onClick={() => keepPreset(preset.id)}>Keep preset</button>
                                <button type="button" className="button danger small" disabled={mutationsDisabled} onClick={() => deletePreset(preset.id)}>Remove preset</button>
                              </div>
                            </div>
                          ) : <div className="guard-preset-actions">
                            <button type="button" className="button small" aria-label={`Use preset for ${presetLabel(preset)}`} disabled={mutationsDisabled} onClick={() => {
                              setPresetId(preset.id);
                              setDetails({ ...preset.details });
                              setPresetSearch("");
                              setConfirmDelete(null);
                              setScreen("shift");
                              setMessage("Preset selected. Save for this shift to use it in this report.");
                            }}>Use</button>
                            <button type="button" className="icon-button" aria-label={`Edit preset for ${presetLabel(preset)}`} title="Edit preset" disabled={mutationsDisabled} onClick={() => editPreset(preset)}><Pencil size={16} aria-hidden="true" /></button>
                            <button ref={(element) => {
                              if (element) deleteActionButtons.current.set(preset.id, element);
                              else deleteActionButtons.current.delete(preset.id);
                            }} type="button" className="icon-button danger-icon" aria-label={`Remove preset for ${presetLabel(preset)}`} title="Remove preset" disabled={mutationsDisabled} onClick={() => setConfirmDelete(preset.id)}><Trash2 size={16} aria-hidden="true" /></button>
                          </div>}
                        </li>)}
                      </ul>
                    </section>
                  ))}
                </div> : <div className="guard-note guard-preset-no-results">
                  <p>No profiles or presets match “{presetSearch}”.</p>
                  <button type="button" className="text-button" onClick={() => {
                    setPresetSearch("");
                    presetSearchInput.current?.focus();
                  }}>Clear search</button>
                </div>}
              </>
            ) : <p className="guard-note">Create a guard profile to start saving presets.</p>}
            {message && <p className="guard-message" role="status">{message}</p>}
            {error && <p className="form-error" role="alert">{error}</p>}
            <div className="modal-actions">
              <button type="button" className="button" disabled={working} onClick={() => { setScreen("shift"); setPresetSearch(""); setConfirmDelete(null); setMessage(""); setError(""); }}>Shift details</button>
            </div>
          </div>
        ) : screen === "profile-form" ? (
          <form className="guard-form" onSubmit={createProfile}>
            <div className="guard-intro">
              <h3 ref={screenHeading} tabIndex={-1}>New guard profile</h3>
              <p>A profile groups handovers by the on-duty guard and does not change the selected shift.</p>
              <p>After saving, you can add a preset for future reuse.</p>
            </div>
            {listStatus}
            <label className="field">
              <span>Guard name</span>
              <small>This name becomes the on-duty guard in each preset.</small>
              <input value={profileName} onChange={(event) => setProfileName(event.target.value)}
                required maxLength={80} disabled={working} autoComplete="off" />
            </label>
            {error && <p className="form-error" role="alert">{error}</p>}
            <div className="modal-actions">
              <button type="button" className="button" disabled={working} onClick={() => {
                setScreen(profileBackScreen);
                setError("");
              }}>Back</button>
              <button className="button primary" disabled={mutationsDisabled}>
                {working ? "Saving…" : "Save profile and continue"}
              </button>
            </div>
          </form>
        ) : (
          <form className="guard-form" onSubmit={savePreset}>
            <div className="guard-intro">
              <h3 ref={screenHeading} tabIndex={-1}>{form.id === null ? "New preset" : "Edit preset"}</h3>
              {form.id === null ? (
                <>
                  <p>Choose a guard profile and enter handover details to reuse them on future shifts.</p>
                  <p>Saving a preset does not apply it to the selected shift.</p>
                </>
              ) : (
                <p>Changes update this preset for future use. Shifts already saved keep their original details and folder.</p>
              )}
            </div>
            {listStatus}
            <label className="field">
              <span>Guard profile</span>
              <select value={form.profileId ?? ""} required disabled={working || form.id !== null || presetsUnavailable}
                onChange={(event) => {
                  const profile = profiles.find((item) => item.id === Number(event.target.value));
                  setForm((current) => ({
                    ...current,
                    profileId: profile?.id ?? null,
                    details: { ...current.details, onDuty: profile?.name ?? "" },
                  }));
                }}>
                <option value="">Choose a guard profile</option>
                {form.profileId !== null && !profiles.some((profile) => profile.id === form.profileId) &&
                  <option value={form.profileId}>{form.details.onDuty} (profile unavailable)</option>}
                {profiles.map((profile) => <option key={profile.id} value={profile.id}>{profile.name}</option>)}
              </select>
              <small>{form.id === null ? "The profile name is saved as the on-duty guard." : "This preset stays grouped with its guard profile."}</small>
            </label>
            {form.id === null && <button type="button" className="text-button guard-manage"
              disabled={mutationsDisabled} onClick={() => {
                setProfileBackScreen("preset-form");
                setProfileName("");
                setScreen("profile-form");
                setError("");
                setMessage("");
              }}><Plus size={15} aria-hidden="true" /> New guard profile</button>}
            <label className="field">
              <span>Preset name (optional)</span>
              <input value={form.name} onChange={(event) => setForm((current) => ({ ...current, name: event.target.value }))}
                placeholder="For example, Weekday morning" maxLength={80} disabled={working} autoComplete="off" />
            </label>
            <NamesFields value={form.details} onChange={(details) => setForm((current) => ({ ...current, details }))}
              disabled={working} includeOnDuty={false} />
            <PathField label="Personal Word folder (optional)" value={form.wordFolder}
              onChange={(wordFolder) => setForm((current) => ({ ...current, wordFolder }))} disabled={working}
              description="Use an absolute folder path. This does not change shared publication destinations." />
            {message && <p className="guard-message" role="status">{message}</p>}
            {error && <p className="form-error" role="alert">{error}</p>}
            <div className="modal-actions">
              <button type="button" className="button" disabled={working} onClick={() => {
                setScreen("presets");
                setError("");
                setMessage("");
              }}>Back</button>
              <button className="button primary" disabled={mutationsDisabled || !profiles.some((profile) => profile.id === form.profileId)}>
                {working ? "Saving…" : "Save preset"}
              </button>
            </div>
          </form>
        )}
      </div>
    </Modal>
  );
}
