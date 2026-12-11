import { useEffect, useRef, useState } from "react";
import { api, errorText, sameShift, type GuardPreset, type GuardProfile, type Shift, type ShiftGuards } from "../api";

type AssignmentState = { shift: Shift; assignment: ShiftGuards } | { shift: Shift; error: string };

export function useShiftGuards(shift: Shift | null) {
  const [result, setResult] = useState<AssignmentState | null>(null);
  const [attempt, setAttempt] = useState(0);
  const request = useRef(0);
  const current = useRef(shift);
  current.current = shift;
  const visible = shift && result && sameShift(shift, result.shift) ? result : null;

  useEffect(() => {
    if (!shift) return;
    const id = ++request.current;
    void api.shiftGuards(shift).then(
      (assignment) => {
        if (request.current === id) setResult({ shift, assignment });
      },
      (err) => {
        if (request.current === id) setResult({ shift, error: errorText(err) });
      },
    );
    return () => { request.current += 1; };
  }, [shift?.date, shift?.code, attempt]);

  return {
    assignment: visible && "assignment" in visible ? visible.assignment : null,
    loading: Boolean(shift && !visible),
    error: visible && "error" in visible ? visible.error : "",
    reload() {
      request.current += 1;
      setResult(null);
      setAttempt((value) => value + 1);
    },
    save(target: Shift, assignment: ShiftGuards) {
      if (!current.current || !sameShift(current.current, target)) return false;
      request.current += 1;
      setResult({ shift: target, assignment });
      return true;
    },
  };
}

export function useGuardProfiles(enabled: boolean) {
  const [profiles, setProfiles] = useState<GuardProfile[]>([]);
  const [presets, setPresets] = useState<GuardPreset[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");
  const [attempt, setAttempt] = useState(0);
  const request = useRef(0);

  useEffect(() => {
    if (!enabled) return;
    const id = ++request.current;
    void Promise.all([api.guardProfiles(), api.guardPresets()]).then(
      ([profiles, presets]) => {
        if (id !== request.current) return;
        setProfiles(profiles);
        setPresets(presets);
      },
      (err) => { if (id === request.current) setError(errorText(err)); },
    ).finally(() => { if (id === request.current) setLoading(false); });
    return () => { request.current += 1; };
  }, [enabled, attempt]);

  return {
    profiles,
    presets,
    loading,
    error,
    reload() {
      request.current += 1;
      setLoading(true);
      setError("");
      setAttempt((value) => value + 1);
    },
    addProfile(profile: GuardProfile) {
      setProfiles((items) => [...items.filter(({ id }) => id !== profile.id), profile]);
    },
    save(preset: GuardPreset) {
      setPresets((items) => [...items.filter(({ id }) => id !== preset.id), preset]
        .sort((a, b) => a.details.onDuty.localeCompare(b.details.onDuty) || a.id - b.id));
    },
    remove(id: number) {
      setPresets((items) => items.filter((preset) => preset.id !== id));
    },
  };
}
