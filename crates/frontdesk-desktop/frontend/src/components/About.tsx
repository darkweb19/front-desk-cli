import { useState } from "react";
import { api, errorText, type UpdateCheck } from "../api";
import { Modal } from "./Modal";

interface AboutProps {
  version: string;
  revision: string | null;
  hasUnsavedWork: boolean;
  onClose: () => void;
}

export function About({ version, revision, hasUnsavedWork, onClose }: AboutProps) {
  const [check, setCheck] = useState<UpdateCheck | null>(null);
  const [working, setWorking] = useState(false);
  const [message, setMessage] = useState("");
  const [installerPath, setInstallerPath] = useState("");

  async function checkForUpdates() {
    setWorking(true);
    setCheck(null);
    setInstallerPath("");
    setMessage("Checking GitHub main…");
    try {
      const result = await api.checkUpdate();
      const revision = result.revision.slice(0, 8);
      setCheck(result);
      switch (result.status) {
        case "current":
          setMessage(`You're running the current main build (${revision}).`);
          break;
        case "pending":
          setMessage(`The installer for main build ${revision} hasn't been published yet. Check again later.`);
          break;
        case "available":
          setMessage(`Main build ${revision} is available. The installer may ask you to close FrontDesk.`);
          break;
      }
    } catch (error) {
      setMessage(errorText(error));
    } finally {
      setWorking(false);
    }
  }

  async function install() {
    if (check?.status !== "available" || working || hasUnsavedWork) return;
    setWorking(true);
    setMessage("Downloading and verifying the installer…");
    try {
      const result = await api.installUpdate(check.revision);
      setMessage(result.opened
        ? "Finish the upgrade in the installer, then reopen FrontDesk."
        : "Open the verified package below to finish the upgrade.");
      setInstallerPath(result.path);
    } catch (error) {
      setMessage(errorText(error));
    } finally {
      setCheck(null);
      setWorking(false);
    }
  }

  return (
    <Modal className="fixed-actions-dialog" title="About FrontDesk" onClose={() => { if (!working) onClose(); }}>
      <div className="modal-form fixed-actions-form">
        <div className="modal-fields">
        <p>FrontDesk {version}{revision && <> · build <code>{revision.slice(0, 8)}</code></>}</p>
        <p>Shift records are stored on this device.</p>
        <div role="status">{message}</div>
        {installerPath && <code style={{ overflowWrap: "anywhere", userSelect: "text" }}>{installerPath}</code>}
        {check?.status === "available" && hasUnsavedWork && <p>Save or clear your draft and finish any active operation before installing.</p>}
        </div>
        <div className="modal-actions">
          {check?.status === "available" ?
            <button className="button" disabled={working || hasUnsavedWork} onClick={() => void install()}>Download and open installer</button> :
            <button className="button" disabled={working} onClick={() => void checkForUpdates()}>Check for updates</button>}
          <button className="button" disabled={working} onClick={onClose}>Close</button>
        </div>
      </div>
    </Modal>
  );
}
