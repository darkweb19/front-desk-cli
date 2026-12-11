import { UserRound } from "lucide-react";
import type { GuardPreset, ShiftGuards } from "../api";
import { matchesPreset, presetLabel } from "../guards/presets";

export function ShiftGuardStatus({
  assignment,
  presets,
  loading,
  unavailable,
}: {
  assignment: ShiftGuards | null;
  presets: GuardPreset[];
  loading: boolean;
  unavailable: boolean;
}) {
  const preset = presets.find(({ id }) => assignment?.presetId === id);
  const context = preset && matchesPreset(assignment, preset)
    ? preset.name ? `Preset applied · ${preset.name}` : "Preset applied"
    : assignment?.presetId != null
      ? "Saved preset snapshot"
      : assignment?.saved ? "Custom details" : "";
  const name = assignment?.saved
    ? assignment.details.onDuty
    : unavailable ? "Details unavailable" : loading ? "Loading…" : "Unassigned";

  return (
    <div className="shift-guard-status" role="status">
      <span className="shift-guard-icon"><UserRound size={17} aria-hidden="true" /></span>
      <div className="shift-guard-copy">
        <span>On duty for selected shift</span>
        <strong title={name}>{name}</strong>
        {context && <small title={preset ? presetLabel(preset) : context}>{context}</small>}
      </div>
    </div>
  );
}
