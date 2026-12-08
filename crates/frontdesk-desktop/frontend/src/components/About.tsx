import { useEffect, useState } from "react";
import { api, errorText, type InstalledRelease, type UpdateCheck } from "../api";
import { Modal } from "./Modal";

interface AboutProps {
  version: string;
  revision: string | null;
  hasUnsavedWork: boolean;
  onClose: () => void;
}

export function About({ version, revision, hasUnsavedWork, onClose }: AboutProps) {
  const [release, setRelease] = useState<InstalledRelease | null>(null);
  const [releaseLoading, setReleaseLoading] = useState(true);
  const [check, setCheck] = useState<UpdateCheck | null>(null);
  const [working, setWorking] = useState(false);
  const [message, setMessage] = useState("");
  const [installerPath, setInstallerPath] = useState("");

  useEffect(() => {
    let active = true;
    void api
      .installedRelease()
      .then((result) => {
        if (active) setRelease(result);
      })
      .catch(() => {
        // Local builds and offline sessions simply use the installed metadata.
      })
      .finally(() => {
        if (active) setReleaseLoading(false);
      });
    return () => {
      active = false;
    };
  }, []);

  async function checkForUpdates() {
    setWorking(true);
    setCheck(null);
    setInstallerPath("");
    setMessage("Checking the latest published build…");
    try {
      const result = await api.checkUpdate();
      const revision = result.revision.slice(0, 8);
      setCheck(result);
      switch (result.status) {
        case "current":
          setMessage(`You're running the latest published build (${revision}).`);
          break;
        case "pending":
          setMessage(`The published build ${revision} has no installer for this platform.`);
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

  const fallbackTitle = version ? `FrontDesk ${version}` : "FrontDesk development build";
  const identityTitle = release?.title || fallbackTitle;
  const identityTag = release?.tag || (revision ? `build ${revision.slice(0, 8)}` : "local build");

  return (
    <Modal className="fixed-actions-dialog about-dialog" title="About FrontDesk" onClose={() => { if (!working) onClose(); }}>
      <div className="modal-form fixed-actions-form about-form">
        <div className="modal-fields">
          <section className="about-identity" aria-labelledby="about-identity-heading">
            <span className="brand-mark about-mark" aria-hidden="true">
              <span />
              <span />
              <span />
            </span>
            <div className="about-identity-copy">
              <span className="about-eyebrow">Installed build</span>
              <h3 id="about-identity-heading">{identityTitle}</h3>
              <code className="about-tag">{identityTag}</code>
            </div>
          </section>
          <dl className="about-details">
            <div>
              <dt>Data</dt>
              <dd>Saved on this device</dd>
            </div>
            <div>
              <dt>Release identity</dt>
              <dd>{release ? "GitHub release" : releaseLoading ? "Checking…" : "Unavailable"}</dd>
            </div>
          </dl>
          <section className="about-updates" aria-labelledby="about-updates-heading">
            <div className="about-section-heading">
              <div>
                <h3 id="about-updates-heading">Updates</h3>
                <p>Check the GitHub release channel for a newer build.</p>
              </div>
              {check?.status === "available" ? (
                <span className="about-update-badge">Update ready</span>
              ) : null}
            </div>
            {message && <div className="about-status" role="status" aria-live="polite">{message}</div>}
            {installerPath && <code className="about-installer-path">{installerPath}</code>}
            {check?.status === "available" && hasUnsavedWork && <p className="about-warning">Finish saving your draft or active operation before installing.</p>}
          </section>
        </div>
        <div className="modal-actions">
          {check?.status === "available" ?
            <button type="button" className="button primary" disabled={working || hasUnsavedWork} onClick={() => void install()}>{working ? "Preparing installer…" : "Download and open installer"}</button> :
            <button type="button" className="button primary" disabled={working} onClick={() => void checkForUpdates()}>{working ? "Checking…" : "Check for updates"}</button>}
          <button type="button" className="button" disabled={working} onClick={onClose}>Close</button>
        </div>
      </div>
    </Modal>
  );
}
