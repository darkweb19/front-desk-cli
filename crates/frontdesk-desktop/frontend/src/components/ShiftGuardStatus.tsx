import { Pencil, UserRound } from "lucide-react";
import type { GuardPreset, ShiftGuards } from "../api";
import { presetStatus } from "../guards/presets";

export function ShiftGuardStatus({
  assignment,
  presets,
  loading,
  unavailable,
  disabled,
  onEdit,
}: {
  assignment: ShiftGuards | null;
  presets: GuardPreset[];
  loading: boolean;
  unavailable: boolean;
  disabled: boolean;
  onEdit: () => void;
}) {
  const preset = presets.find(({ id }) => assignment?.presetId === id);
  const context = preset && presetStatus(assignment, preset) === "Applied"
    ? preset.name ? `Preset applied · ${preset.name}` : "Preset applied"
    : assignment?.presetId != null
      ? "Saved preset snapshot"
      : assignment?.saved ? "Custom details" : "";
  const name = unavailable ? "Details unavailable" : loading ? "Loading…"
    : assignment?.saved ? assignment.details.onDuty : "Set guard";
  const hint = assignment?.saved
    ? `Edit guard details · ${name} · From ${assignment.details.relieved} · To ${assignment.details.relieving}`
    : "Set guard details for this shift";

  return (
    <div className="shift-guard-status" role="status">
      <button type="button" className="shift-guard-action" title={hint}
        aria-haspopup="dialog" disabled={disabled || loading}
        onClick={(event) => {
          event.currentTarget.focus();
          onEdit();
        }}>
        <span className="shift-guard-icon"><UserRound size={17} aria-hidden="true" /></span>
        <span className="shift-guard-copy">
          <span>On duty</span>
          <strong>{name}</strong>
          {context && <small>{context}</small>}
        </span>
        <Pencil size={14} aria-hidden="true" />
      </button>
    </div>
  );
}
