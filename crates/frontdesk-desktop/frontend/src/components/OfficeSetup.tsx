import type { OfficeProgress } from "../api";
import type { OfficeSetupControl } from "../office/useOfficeSetup";
import { Modal } from "./Modal";
import "./office-setup.css";

const megabytes = (bytes: number) => Math.round(bytes / 1_000_000);

function downloadNote(size: number | null) {
  return size ? `The download is about ${Math.round(size / 10_000_000) * 10} MB.` : "";
}

function Progress({ progress }: { progress: OfficeProgress | null }) {
  const download = progress?.phase === "downloading" ? progress : null;
  const label = download ? "Downloading LibreOffice"
    : progress?.phase === "verifying" ? "Checking the download"
    : progress?.phase === "installing" ? "Installing LibreOffice"
    : "Starting setup";
  return (
    <div className="office-progress">
      <div className="office-progress-text">
        <span role="status">{label}…</span>
        {download && <span>{megabytes(download.done)} of {megabytes(download.total)} MB</span>}
      </div>
      {/* Without a value the bar shows activity of unknown length. */}
      <progress aria-label={label} max={download?.total} value={download?.done} />
    </div>
  );
}

export function OfficeSetupDialog({ office, onClose }: { office: OfficeSetupControl; onClose: () => void }) {
  const { current } = office;
  return (
    <Modal title="Set up report publishing" onClose={onClose}>
      <div className="modal-form office-setup">
        {current.state === "done" ? (
          <p role="status">LibreOffice is installed. Report publishing is ready.</p>
        ) : (
          <>
            <p>LibreOffice (free) is needed only to publish reports. Preview and PDF export already work without it.</p>
            <p>{downloadNote(office.downloadSize)} You can keep logging activities while it installs. Keep FrontDesk open until it finishes.</p>
          </>
        )}
        {current.state === "running" && <Progress progress={current.progress} />}
        {current.state === "failed" && <p className="form-error" role="alert">{current.error}</p>}
        <div className="modal-actions">
          {/* Keys remount the buttons between states so that autoFocus applies. */}
          {current.state === "running" || current.state === "done" ? (
            <button key="close" type="button" className="button" autoFocus onClick={onClose}>
              {current.state === "done" ? "Done" : "Hide"}
            </button>
          ) : (
            <>
              <button key="later" type="button" className="button" onClick={onClose}>Not now</button>
              <button key="install" type="button" className="button primary" autoFocus={current.state === "failed"} onClick={office.install}>
                {current.state === "failed" ? "Try again" : "Install LibreOffice"}
              </button>
            </>
          )}
        </div>
      </div>
    </Modal>
  );
}

/** Keeps setup reachable in Reports > Publish until LibreOffice is ready. */
export function OfficeSetupNotice({ office }: { office: OfficeSetupControl }) {
  const { current } = office;
  if (current.state === "done" || (!office.offered && current.state !== "running")) return null;
  return (
    <div className="publication-notice office-notice" tabIndex={-1}>
      {current.state === "running" ? (
        <Progress progress={current.progress} />
      ) : (
        <>
          <div>
            <p>Publishing needs LibreOffice (free). {downloadNote(office.downloadSize)}</p>
            {current.state === "failed" && <p className="form-error" role="alert">{current.error}</p>}
          </div>
          <button type="button" className="button" onClick={(event) => {
            // The button gives way to the progress bar, so keep keyboard focus here.
            event.currentTarget.closest<HTMLElement>(".office-notice")?.focus();
            office.install();
          }}>
            {current.state === "failed" ? "Try again" : "Install LibreOffice"}
          </button>
        </>
      )}
    </div>
  );
}
