import { open } from "@tauri-apps/plugin-dialog";
import { useState, type Dispatch, type RefObject, type SetStateAction } from "react";
import { api, errorText, type Shift } from "../api";
import { addFiles, applyResults, canPublish, failPublishing, startPublishing, updateFile, type BulkFile } from "./bulkFiles";

/** What bulk publishing shares with the other report actions. */
interface ReportWork {
  reportsFolder: string;
  archiveFolder: string;
  currentShift: RefObject<Shift>;
  pendingWork: RefObject<number>;
  beginWork: () => void;
  endWork: () => void;
  setStatus: Dispatch<SetStateAction<string>>;
  setError: Dispatch<SetStateAction<string>>;
  refreshJobs: (shift: Shift) => Promise<void>;
}

// The one file type bulk publishing takes, whether picked or dropped.
const wordExtension = "docx";
const batchFailed = "Could not publish the selected reports.";

export function useBulkPublish({
  reportsFolder,
  archiveFolder,
  currentShift,
  pendingWork,
  beginWork,
  endWork,
  setStatus,
  setError,
  refreshJobs,
}: ReportWork) {
  const [files, setFiles] = useState<BulkFile[]>([]);
  const [addError, setAddError] = useState("");
  const [notice, setNotice] = useState("");
  const [batchError, setBatchError] = useState("");

  // The status bar carries bulk messages to the other tabs. `notice` is what it
  // shows for the latest one, so Reports can hide it where the list says the same.
  function report(status: string, error?: string) {
    setStatus(status);
    if (error !== undefined) setError(error);
    setNotice(error || status);
  }

  async function chooseFiles() {
    setAddError("");
    try {
      const paths = await open({
        multiple: true,
        filters: [{ name: "Dated Word reports", extensions: [wordExtension] }],
      });
      const chosen = typeof paths === "string" ? [paths] : paths ?? [];
      if (chosen.length) setFiles((current) => addFiles(current, chosen));
    } catch (err) {
      setAddError(`Could not open the file picker: ${errorText(err)}`);
    }
  }

  /** Unlike the picker, a drop can hold anything, so only its Word files are added. */
  function dropFiles(paths: string[]) {
    const words = paths.filter((path) => path.toLowerCase().endsWith(`.${wordExtension}`));
    const skipped = paths.length - words.length;
    setAddError(
      skipped
        ? `Skipped ${skipped} ${skipped === 1 ? "item" : "items"}. Only .${wordExtension} Word files can be added.`
        : "",
    );
    if (words.length) setFiles((current) => addFiles(current, words));
  }

  function removeFile(source: string) {
    setFiles((current) => current.filter((file) => file.source !== source));
  }

  /** Clear the published files first. With none of those, clear the whole list. */
  function clear() {
    setAddError("");
    // The bar still shows why a batch failed. Leave any newer message from elsewhere.
    setError((current) => (current === batchError ? "" : current));
    setStatus((current) => (current === batchFailed ? "" : current));
    setFiles((current) =>
      current.some((file) => file.state === "published") ? current.filter((file) => file.state !== "published") : [],
    );
  }

  async function publish() {
    const sources = files.filter(canPublish).map((file) => file.source);
    const reports = reportsFolder.trim();
    const archive = archiveFolder.trim();
    if (pendingWork.current || !sources.length || !reports || !archive) return;
    beginWork();
    setAddError("");
    report(`Publishing ${sources.length} Word report${sources.length === 1 ? "" : "s"}…`, "");
    setFiles(startPublishing);
    try {
      const results = await api.publishWordBatch(sources, reports, archive);
      setFiles((current) => applyResults(current, results));
      const published = results.filter((result) => result.success).length;
      report(
        `Finished publishing: ${published} of ${results.length} report${results.length === 1 ? "" : "s"} completed.`,
      );
      void refreshJobs(currentShift.current);
    } catch (err) {
      const message = errorText(err);
      setFiles((current) => failPublishing(current, message));
      // The whole batch failed. Leaving no notice keeps the bar up in Bulk Word as
      // well, where it announces the failure as an alert.
      setError(message);
      setStatus(batchFailed);
      setNotice("");
      setBatchError(message);
      void refreshJobs(currentShift.current);
    } finally {
      endWork();
    }
  }

  async function retry(source: string) {
    const file = files.find((item) => item.source === source);
    if (pendingWork.current || file?.jobId == null) return;
    beginWork();
    setFiles((current) => updateFile(current, source, { state: "publishing", detail: "" }));
    try {
      const detail = await api.retryJob(currentShift.current, file.jobId);
      setFiles((current) => updateFile(current, source, { state: "published", detail }));
      report(`${file.fileName} was published successfully.`, "");
      void refreshJobs(currentShift.current);
    } catch (err) {
      const message = errorText(err);
      setFiles((current) => updateFile(current, source, { state: "failed", detail: message }));
      report(`Retry failed for ${file.fileName}.`, message);
      void refreshJobs(currentShift.current);
    } finally {
      endWork();
    }
  }

  return {
    files,
    notice,
    addError,
    chooseFiles: () => void chooseFiles(),
    dropFiles,
    removeFile,
    clear,
    publish: () => void publish(),
    retry: (source: string) => void retry(source),
  };
}

export type BulkPublishControl = ReturnType<typeof useBulkPublish>;
