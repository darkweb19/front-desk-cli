import { open, save } from "@tauri-apps/plugin-dialog";
import { useRef, useState } from "react";
import { errorText } from "../api";
import { Modal } from "./Modal";

const filters = [{ name: "FrontDesk backup", extensions: ["frontdesk-backup"] }];

interface BackupProps {
  hasUnsavedWork: boolean;
  onExport: (path: string) => Promise<void>;
  onRestore: (path: string) => Promise<string>;
  onClose: () => void;
}

export function Backup({ hasUnsavedWork, onExport, onRestore, onClose }: BackupProps) {
  const [source, setSource] = useState<string | null>(null);
  const [working, setWorking] = useState(false);
  const [status, setStatus] = useState("");
  const [error, setError] = useState("");
  const pending = useRef(false);

  async function perform(action: () => Promise<void>) {
    if (pending.current) return;
    pending.current = true;
    setWorking(true);
    setError("");
    setStatus("");
    try {
      await action();
    } catch (err) {
      setError(errorText(err));
      setStatus("");
    } finally {
      pending.current = false;
      setWorking(false);
    }
  }

  function exportBackup() {
    void perform(async () => {
      const path = await save({
        title: "Save FrontDesk backup",
        defaultPath: `FrontDesk-${new Date().toISOString().slice(0, 10)}.frontdesk-backup`,
        filters,
      });
      if (!path) return;
      setStatus("Saving backup…");
      await onExport(path);
      setStatus(`Backup saved to ${path}`);
    });
  }

  function chooseBackup() {
    void perform(async () => {
      const path = await open({ title: "Choose a FrontDesk backup", multiple: false, filters });
      if (path) setSource(path);
    });
  }

  function restoreBackup() {
    if (!source || hasUnsavedWork) return;
    void perform(async () => {
      setStatus("Restoring backup…");
      setStatus(await onRestore(source));
      setSource(null);
    });
  }

  return (
    <Modal
      className="fixed-actions-dialog"
      title="Backup and restore"
      onClose={() => { if (!pending.current) onClose(); }}
    >
      <div className="modal-form fixed-actions-form">
        <div className="modal-fields">
          {source ? (
            <>
              <p>Restore from this file? FrontDesk only restores into an empty installation.</p>
              <code style={{ overflowWrap: "anywhere", userSelect: "text" }}>{source}</code>
            </>
          ) : (
            <>
              <p>Back up your shift records, drafts, notes, templates, and publication queue. Save the backup somewhere you can get to after uninstalling FrontDesk.</p>
              <p>To bring your records back, choose a backup file in a fresh installation.</p>
            </>
          )}
          {hasUnsavedWork && !working && <p>Restore requires an empty installation. Clear any drafts and finish active operations first.</p>}
          <div role="status" style={{ overflowWrap: "anywhere" }}>{status}</div>
          {error && <p className="form-error" role="alert">{error}</p>}
        </div>
        <div className="modal-actions">
          {source ? (
            <>
              <button className="button" autoFocus disabled={working} onClick={() => {
                setSource(null);
                setError("");
              }}>Back</button>
              <button className="button primary" disabled={working || hasUnsavedWork} onClick={restoreBackup}>
                Restore backup
              </button>
            </>
          ) : (
            <>
              <button className="button" disabled={working || hasUnsavedWork} onClick={chooseBackup}>Choose backup to restore</button>
              <button className="button primary" disabled={working} onClick={exportBackup}>Export backup</button>
            </>
          )}
        </div>
      </div>
    </Modal>
  );
}
