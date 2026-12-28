import { CalendarDays, Clock3, Folder, LogIn, LogOut, Plus, UserPlus, UserRound, UsersRound } from "lucide-react";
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
import { groupGuardPresets, presetLabel } from "../guards/presets";
import { GuardDirectory } from "./GuardDirectory";
import { PathField } from "./Fields";
import { Modal } from "./Modal";
import "./guard-details.css";

// Matches the 24-hour HH:MM times that the core accepts.
const clockTime = "([01][0-9]|2[0-3]):[0-5][0-9]";
const emptyDetails: GuardDetails = { onDuty: "", relieved: "", relieving: "", startTime: "", endTime: "" };

type PresetForm = {
  id: number | null;
  profileId: number | null;
  name: string;
  details: GuardDetails;
  wordFolder: string;
};
type Screen = "shift" | "presets" | "preset-form" | "profile-form";
type InitialScreen = "shift" | "presets";

function DetailsFields({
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
      {includeOnDuty && <label className="field guard-on-duty">
        <span><UserRound size={16} aria-hidden="true" /> On-duty guard</span>
        <input value={value.onDuty} onChange={(event) => onChange({ ...value, onDuty: event.target.value })}
          required maxLength={80} disabled={disabled} autoComplete="off" />
      </label>}
      <label className="field">
        <span><LogIn size={16} aria-hidden="true" /> Previous guard</span>
        <input aria-describedby="guard-previous" value={value.relieved} onChange={(event) => onChange({ ...value, relieved: event.target.value })}
          required maxLength={80} disabled={disabled} autoComplete="off" />
        <small id="guard-previous">Relieved at shift start</small>
      </label>
      <label className="field">
        <span><LogOut size={16} aria-hidden="true" /> Next guard</span>
        <input aria-describedby="guard-next" value={value.relieving} onChange={(event) => onChange({ ...value, relieving: event.target.value })}
          required maxLength={80} disabled={disabled} autoComplete="off" />
        <small id="guard-next">Receives the handoff note</small>
      </label>
      <label className="field">
        <span><Clock3 size={16} aria-hidden="true" /> Shift start</span>
        <input aria-describedby="guard-start" value={value.startTime} onChange={(event) => onChange({ ...value, startTime: event.target.value })}
          required pattern={clockTime} title="24-hour time, for example 07:00" placeholder="HH:MM" disabled={disabled} autoComplete="off" />
        <small id="guard-start">24-hour time, such as 07:00</small>
      </label>
      <label className="field">
        <span><Clock3 size={16} aria-hidden="true" /> Shift end</span>
        <input aria-describedby="guard-end" value={value.endTime} onChange={(event) => onChange({ ...value, endTime: event.target.value })}
          required pattern={clockTime} title="24-hour time, for example 15:00" placeholder="HH:MM" disabled={disabled} autoComplete="off" />
        <small id="guard-end">Can be the next morning</small>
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
  // A late assignment may seed an untouched review, never replace a chosen preset or edits.
  const [draft, setDraft] = useState<Pick<ShiftGuards, "details" | "presetId"> | null>(null);
  const { details, presetId } = draft ?? assignment ?? { details: emptyDetails, presetId: null };
  const [screen, setScreen] = useState<Screen>(initialScreen);
  const [form, setForm] = useState<PresetForm>(() => ({
    id: null,
    profileId: null,
    name: "",
    details: emptyDetails,
    wordFolder: "",
  }));
  const [presetBackScreen, setPresetBackScreen] = useState<InitialScreen>("presets");
  const [profileName, setProfileName] = useState("");
  const [profileBackScreen, setProfileBackScreen] = useState<"preset-form" | "presets">("presets");
  const [working, setWorking] = useState(false);
  const [message, setMessage] = useState("");
  const [error, setError] = useState("");
  const pending = useRef(false);
  const screenHeading = useRef<HTMLHeadingElement>(null);
  const profileInput = useRef<HTMLInputElement>(null);

  useEffect(() => {
    (profileInput.current ?? screenHeading.current)?.focus();
  }, [screen]);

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
      setDraft({ details, presetId: null });
      setMessage("");
      return;
    }
    const chosen = presets.find((preset) => preset.id === Number(value));
    if (!chosen) return;
    review(chosen);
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

  function newProfile(from: "preset-form" | "presets") {
    setProfileBackScreen(from);
    if (from === "presets") {
      setPresetBackScreen("presets");
      setForm({ id: null, profileId: null, name: "", details: emptyDetails, wordFolder: "" });
    }
    setProfileName(from === "preset-form" && form.profileId === null ? form.details.onDuty : "");
    navigate("profile-form");
  }

  function createPreset(profile?: GuardProfile) {
    setPresetBackScreen(profile ? "presets" : "shift");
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
    navigate("preset-form");
  }

  function editPreset(preset: GuardPreset) {
    setPresetBackScreen("presets");
    setForm({
      id: preset.id,
      profileId: preset.profileId,
      name: preset.name,
      details: { ...preset.details },
      wordFolder: preset.wordFolder,
    });
    navigate("preset-form");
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
      if (form.id === null) {
        review(saved);
        setMessage("Preset saved. Review the details before saving this shift.");
      } else {
        navigate("presets");
        setMessage("Preset updated. Saved shifts keep their details and folder.");
      }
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
      setMessage(profileBackScreen === "presets" ? "Profile saved. Add a handoff now or close to finish." : "Profile saved and selected.");
    });
  }

  function deletePreset(id: number) {
    if (presetsUnavailable) return;
    void perform(async () => {
      await api.deleteGuardPreset(id);
      if (presetId === id) setDraft({ details, presetId: null });
      onPresetDeleted(id);
      setMessage("Preset removed. Saved shifts keep their details and folder.");
    });
  }

  function navigate(to: Screen) {
    setScreen(to);
    setMessage("");
    setError("");
  }

  function review(preset: GuardPreset) {
    setDraft({ details: preset.details, presetId: preset.id });
    navigate("shift");
  }

  return (
    <Modal className="guard-dialog" title={screen === "shift" ? "Guard details" : "Guard profiles"} onClose={() => { if (!pending.current) onClose(); }}>
      <div className="modal-form guard-dialog-content">
        {screen === "shift" ? (
          <form className="guard-form" onSubmit={saveShift}>
            <div className="guard-intro">
              <h3 ref={screenHeading} tabIndex={-1} className="guard-shift">
                <CalendarDays size={17} aria-hidden="true" />{shiftName(shift)}
              </h3>
              <p>Review the names and times for this report. Edits apply only to this shift.</p>
            </div>
            {loading ? <p role="status">Loading guard details…</p> : loadError || !assignment ? (
              <div className="guard-notice" role="alert">
                <p>Could not load guard details. {loadError}</p>
                <button type="button" className="button small" onClick={onReload}>Try again</button>
              </div>
            ) : (
              <>
                {message && <p className="guard-message" role="status">{message}</p>}
                <div className="guard-choice">
                  <label className="field">
                    <span>Saved preset</span>
                    <select value={presetId ?? ""} onChange={(event) => selectPreset(event.target.value)}
                      disabled={mutationsDisabled}>
                      <option value="">No preset</option>
                      {presetId !== null && !selected && <option value={presetId}>Selected preset</option>}
                      {groupGuardPresets(profiles, presets).map(({ profile, presets: forGuard }) =>
                        forGuard.length > 0 && <optgroup key={profile.id} label={profile.name}>
                          {forGuard.map((preset) => (
                            <option key={preset.id} value={preset.id}>
                              {presetLabel(preset)}
                            </option>
                          ))}
                        </optgroup>
                      )}
                    </select>
                  </label>
                  <button type="button" className="button" disabled={mutationsDisabled} onClick={() => navigate("presets")}>
                    <UsersRound size={16} aria-hidden="true" /> Manage presets
                  </button>
                </div>
                {listStatus}
                {!assignment.saved && !draft && <p className="guard-note">These details come from the report template. Check them before saving.</p>}
                <DetailsFields value={details} onChange={(details) => setDraft({ details, presetId })} disabled={working} />
                {effectiveFolder && <p className="guard-folder">
                  <span><Folder size={16} aria-hidden="true" /> Personal Word folder</span><code>{effectiveFolder}</code>
                </p>}
                <button type="button" className="text-button guard-manage" disabled={mutationsDisabled} onClick={() => createPreset()}>
                  <Plus size={16} aria-hidden="true" /> Save current details as preset
                </button>
              </>
            )}
            {error && <p className="form-error" role="alert">{error}</p>}
            <div className="modal-actions">
              <button type="button" className="button" onClick={onClose} disabled={working}>Cancel</button>
              <button className="button primary" disabled={working || loading || !assignment}>{working ? "Saving…" : "Save for this shift"}</button>
            </div>
          </form>
        ) : screen === "presets" ? (
          <GuardDirectory
            shift={shift} assignment={assignment} profiles={profiles} presets={presets}
            listStatus={listStatus} working={working} error={error} message={message}
            onNewProfile={() => newProfile("presets")}
            onAdd={createPreset} onEdit={editPreset} onDelete={deletePreset}
            onReview={review} onShift={() => navigate("shift")}
          />
        ) : screen === "profile-form" ? (
          <form className="guard-form" onSubmit={createProfile}>
            <div className="guard-intro">
              <h3 className="guard-form-title"><UserPlus size={19} aria-hidden="true" /> New guard profile</h3>
              <p id="guard-name-help">Enter the on-duty guard’s name as it should appear in the report.</p>
            </div>
            {listStatus}
            <label className="field">
              <span>Guard name</span>
              <input ref={profileInput} aria-describedby="guard-name-help" value={profileName} onChange={(event) => setProfileName(event.target.value)}
                required maxLength={80} disabled={working} autoComplete="off" />
            </label>
            {error && <p className="form-error" role="alert">{error}</p>}
            <div className="modal-actions">
              <button type="button" className="button" disabled={working} onClick={() => {
                navigate(profileBackScreen);
              }}>Back</button>
              <button className="button primary" disabled={mutationsDisabled}>
                {working ? "Saving…" : "Save profile and continue"}
              </button>
            </div>
          </form>
        ) : (
          <form className="guard-form" onSubmit={savePreset}>
            <div className="guard-intro">
              <h3 ref={screenHeading} tabIndex={-1} className="guard-form-title">
                {form.id === null ? "New preset" : "Edit preset"}
              </h3>
              {message ? <p className="guard-message" role="status">{message}</p> : (
                <p>{form.id === null
                  ? "Save a reusable handoff, then review it before applying it to this shift."
                  : "Changes apply to future handoffs. Saved shifts keep their details and folder."}</p>
              )}
            </div>
            {listStatus}
            <div className="guard-choice">
              <label className="field">
                <span>Guard profile · On duty</span>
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
              </label>
              {form.id === null && <button type="button" className="button"
                disabled={mutationsDisabled} onClick={() => newProfile("preset-form")}>
                <UserPlus size={16} aria-hidden="true" /> New guard profile
              </button>}
            </div>
            <label className="field">
              <span>Preset name (optional)</span>
              <input value={form.name} onChange={(event) => setForm((current) => ({ ...current, name: event.target.value }))}
                placeholder="For example, Weekday morning" maxLength={80} disabled={working} autoComplete="off" />
            </label>
            <DetailsFields value={form.details} onChange={(details) => setForm((current) => ({ ...current, details }))}
              disabled={working} includeOnDuty={false} />
            <PathField label="Personal Word folder (optional)" value={form.wordFolder}
              onChange={(wordFolder) => setForm((current) => ({ ...current, wordFolder }))} disabled={working}
              description="Choose a folder or enter a full path for personal exports." />
            {error && <p className="form-error" role="alert">{error}</p>}
            <div className="modal-actions">
              <button type="button" className="button" disabled={working} onClick={() => {
                navigate(presetBackScreen);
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
