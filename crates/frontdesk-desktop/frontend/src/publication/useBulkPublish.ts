import { open } from "@tauri-apps/plugin-dialog";
import { useState, type RefObject } from "react";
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
  setStatus: (status: string) => void;
  setError: (error: string) => void;
  refreshJobs: (shift: Shift) => Promise<void>;
}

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
  const [pickerError, setPickerError] = useState("");

  async function chooseFiles() {
    setPickerError("");
    try {
      const paths = await open({
        multiple: true,
        filters: [{ name: "Dated Word reports", extensions: ["docx"] }],
      });
      const chosen = typeof paths === "string" ? [paths] : paths ?? [];
      if (chosen.length) setFiles((current) => addFiles(current, chosen));
    } catch (err) {
      setPickerError(`Could not open the file picker: ${errorText(err)}`);
    }
  }

  function removeFile(source: string) {
    setFiles((current) => current.filter((file) => file.source !== source));
  }

  /** Clear the published files first. With none of those, clear the whole list. */
  function clear() {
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
    setError("");
    setStatus(`Publishing ${sources.length} Word report${sources.length === 1 ? "" : "s"}…`);
    setFiles(startPublishing);
    try {
      const results = await api.publishWordBatch(sources, reports, archive);
      setFiles((current) => applyResults(current, results));
      const published = results.filter((result) => result.success).length;
      setStatus(
        `Finished publishing: ${published} of ${results.length} report${results.length === 1 ? "" : "s"} completed.`,
      );
      void refreshJobs(currentShift.current);
    } catch (err) {
      const message = errorText(err);
      setFiles((current) => failPublishing(current, message));
      setError(message);
      setStatus("Could not publish the selected reports.");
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
      setStatus(`${file.fileName} was published successfully.`);
      setError("");
      void refreshJobs(currentShift.current);
    } catch (err) {
      const message = errorText(err);
      setFiles((current) => updateFile(current, source, { state: "failed", detail: message }));
      setError(message);
      setStatus(`Retry failed for ${file.fileName}.`);
      void refreshJobs(currentShift.current);
    } finally {
      endWork();
    }
  }

  return {
    files,
    pickerError,
    chooseFiles: () => void chooseFiles(),
    removeFile,
    clear,
    publish: () => void publish(),
    retry: (source: string) => void retry(source),
  };
}

export type BulkPublishControl = ReturnType<typeof useBulkPublish>;
