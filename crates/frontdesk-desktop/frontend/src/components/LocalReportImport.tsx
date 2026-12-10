import { open } from "@tauri-apps/plugin-dialog";
import { FolderOpen, Search } from "lucide-react";
import { useRef, useState, type FormEvent } from "react";
import { api, errorText, type Shift } from "../api";
import { Modal } from "./Modal";
import "./local-report-import.css";

export function LocalReportImport({
  onClose,
  onImported,
}: {
  onClose: () => void;
  onImported: (result: { shift: Shift; imported: boolean }) => void;
}) {
  const [name, setName] = useState("");
  const [folder, setFolder] = useState<string | null>(null);
  const [result, setResult] = useState<{ paths: string[]; incomplete: boolean } | null>(null);
  const [selectedPath, setSelectedPath] = useState("");
  const [working, setWorking] = useState<"search" | "import" | "picker" | null>(null);
  const [error, setError] = useState("");
  const pending = useRef(false);

  function resetResults() {
    setResult(null);
    setSelectedPath("");
    setError("");
  }

  async function chooseFolder() {
    if (pending.current) return;
    pending.current = true;
    setWorking("picker");
    setError("");
    try {
      const path = await open({ directory: true, multiple: false });
      if (typeof path === "string") {
        setFolder(path);
        resetResults();
      }
    } catch (err) {
      setError(`Could not open the folder picker: ${errorText(err)}`);
    } finally {
      pending.current = false;
      setWorking(null);
    }
  }

  async function find(event: FormEvent) {
    event.preventDefault();
    if (pending.current) return;
    pending.current = true;
    setWorking("search");
    resetResults();
    try {
      const found = await api.findLocalReports(name.trim(), folder);
      // The same location can be reached from more than one default folder.
      setResult({ ...found, paths: [...new Set(found.paths)] });
    } catch (err) {
      setError(errorText(err));
    } finally {
      pending.current = false;
      setWorking(null);
    }
  }

  async function importSelected() {
    if (pending.current || !selectedPath) return;
    pending.current = true;
    setWorking("import");
    setError("");
    try {
      const imported = await api.importLocalReport(selectedPath);
      onImported(imported);
    } catch (err) {
      setError(errorText(err));
    } finally {
      pending.current = false;
      setWorking(null);
    }
  }

  return (
    <Modal title="Find a local report" className="local-report-dialog" onClose={() => {
      if (!pending.current) onClose();
    }}>
      <form className="local-report-form" onSubmit={(event) => void find(event)}>
        <p>Find a dated Word or PDF report by its exact file name, then import its text into History. The original file stays in place.</p>
        <label className="field">
          <span>Report file name</span>
          <input
            autoFocus
            value={name}
            onChange={(event) => { setName(event.target.value); resetResults(); }}
            placeholder="202608152.docx or 202608152.pdf"
            autoComplete="off"
            spellCheck={false}
            required
            disabled={Boolean(working)}
          />
        </label>
        <div className="local-report-scope">
          <div>
            <strong>Search in</strong>
            <p>{folder ?? "Desktop, Documents, and Downloads"}</p>
            <small>Subfolders are included.</small>
          </div>
          <div className="local-report-scope-actions">
            <button type="button" className="button small" onClick={() => void chooseFolder()} disabled={Boolean(working)}>
              <FolderOpen size={16} aria-hidden="true" /> Choose folder
            </button>
            {folder && <button type="button" className="text-button" disabled={Boolean(working)} onClick={() => {
              setFolder(null);
              resetResults();
            }}>Use default folders</button>}
          </div>
        </div>
        <div className="local-report-search-actions">
          <button className="button" disabled={Boolean(working) || !name.trim()}>
            <Search size={16} aria-hidden="true" /> {working === "search" ? "Searching…" : "Find report"}
          </button>
        </div>
        {working === "search" && <p className="muted" role="status">Searching the selected locations…</p>}
        {working === "import" && <p className="muted" role="status">Importing report text…</p>}
        {error && <p className="form-error" role="alert">{error}</p>}
        {result && <div className="local-report-results">
          {result.incomplete && <p className="local-report-notice" role="status">Search was incomplete, so some matches may not be shown. Try another folder if needed.</p>}
          {result.paths.length ? <fieldset>
            <legend>{result.paths.length} {result.paths.length === 1 ? "match" : "matches"}. Select a file to import.</legend>
            <div className="local-report-paths">
              {result.paths.map((path) => <label className="local-report-path" key={path}>
                <input type="radio" name="local-report-path" value={path} checked={selectedPath === path}
                  onChange={() => setSelectedPath(path)} disabled={Boolean(working)} />
                <span>{path}</span>
              </label>)}
            </div>
          </fieldset> : <p role="status">No matching reports found. Check the file name or choose another folder.</p>}
        </div>}
        <div className="modal-actions">
          <button type="button" className="button" onClick={onClose} disabled={Boolean(working)}>Cancel</button>
          <button type="button" className="button primary" onClick={() => void importSelected()} disabled={Boolean(working) || !selectedPath}>
            {working === "import" ? "Importing…" : "Import selected report"}
          </button>
        </div>
      </form>
    </Modal>
  );
}
