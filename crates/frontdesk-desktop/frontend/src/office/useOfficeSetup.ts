import { useEffect, useRef, useState } from "react";
import { api, errorText, type OfficeProgress, type OfficeSetup } from "../api";

type Install =
  | { state: "idle" | "done" }
  | { state: "running"; progress: OfficeProgress | null }
  | { state: "failed"; error: string };

export function useOfficeSetup(enabled: boolean) {
  const [setup, setSetup] = useState<OfficeSetup | null>(null);
  const [current, setCurrent] = useState<Install>({ state: "idle" });
  const pending = useRef(false);

  useEffect(() => {
    if (!enabled) return;
    // Without a status there is nothing to offer; publishing reports its own errors.
    void api.officeSetup().then(setSetup, () => {});
  }, [enabled]);

  async function install() {
    if (pending.current) return;
    pending.current = true;
    setCurrent({ state: "running", progress: null });
    try {
      await api.installOffice((progress) => {
        // A late channel message must not reopen a finished install.
        if (pending.current) setCurrent({ state: "running", progress });
      });
      pending.current = false;
      setSetup((value) => value && { ...value, ready: true, offered: false });
      setCurrent({ state: "done" });
    } catch (err) {
      pending.current = false;
      setCurrent({ state: "failed", error: errorText(err) });
    }
  }

  return {
    current,
    offered: Boolean(setup?.offered),
    downloadSize: setup?.downloadSize ?? null,
    install: () => void install(),
  };
}

export type OfficeSetupControl = ReturnType<typeof useOfficeSetup>;
