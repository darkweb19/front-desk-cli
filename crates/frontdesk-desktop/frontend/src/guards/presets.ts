import type { GuardPreset, ShiftGuards } from "../api";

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

export function groupGuardPresets(presets: GuardPreset[]) {
  const groups = new Map<string, { name: string; presets: GuardPreset[] }>();
  for (const preset of presets) {
    const name = preset.details.onDuty;
    const key = name.toLowerCase();
    const group = groups.get(key);
    if (group) group.presets.push(preset);
    else groups.set(key, { name, presets: [preset] });
  }
  return [...groups.values()].sort((a, b) => a.name.localeCompare(b.name));
}
