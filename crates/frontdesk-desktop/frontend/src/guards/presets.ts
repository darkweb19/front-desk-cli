import type { GuardPreset, GuardProfile, ShiftGuards } from "../api";

export function handoffLabel(preset: GuardPreset) {
  return `Relieved ${preset.details.relieved} · Relieving ${preset.details.relieving}`;
}

export function presetLabel(preset: GuardPreset) {
  return [preset.details.onDuty, preset.name, handoffLabel(preset)].filter(Boolean).join(" · ");
}

export function matchesPreset(assignment: ShiftGuards | null, preset: GuardPreset) {
  return assignment?.presetId === preset.id
    && assignment.details.onDuty === preset.details.onDuty
    && assignment.details.relieved === preset.details.relieved
    && assignment.details.relieving === preset.details.relieving
    && assignment.wordFolder === preset.wordFolder;
}

export function groupGuardPresets(profiles: GuardProfile[], presets: GuardPreset[]) {
  const groups = new Map<number, { profile: GuardProfile; presets: GuardPreset[] }>(
    profiles.map((profile) => [profile.id, { profile, presets: [] }]),
  );
  for (const preset of presets) {
    groups.get(preset.profileId)?.presets.push(preset);
  }
  return [...groups.values()].sort((a, b) => a.profile.name.localeCompare(b.profile.name));
}
