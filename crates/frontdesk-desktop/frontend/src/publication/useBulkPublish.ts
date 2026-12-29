import { open } from "@tauri-apps/plugin-dialog";
import { useState, type RefObject } from "react";
import { api, errorText, type Shift } from "../api";
import type { BatchResult } from "../components/PublicationResults";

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

export function fileName(path: string): string {
  const parts = path.split(/[\\/]/).filter(Boolean);
  return parts[parts.length - 1] ?? path;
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
  const [sources, setSources] = useState<string[]>([]);
  const [results, setResults] = useState<BatchResult[]>([]);
  const [pickerError, setPickerError] = useState("");

  async function chooseFiles() {
    setPickerError("");
    try {
      const paths = await open({
        multiple: true,
        filters: [{ name: "Dated Word reports", extensions: ["docx"] }],
      });
      const chosen = typeof paths === "string" ? [paths] : paths ?? [];
      if (chosen.length) {
        setSources((current) => [...new Set([...current, ...chosen])]);
      }
    } catch (err) {
      setPickerError(`Could not open the file picker: ${errorText(err)}`);
    }
  }

  function removeFile(path: string) {
    setSources((current) => current.filter((item) => item !== path));
  }

  async function publish() {
    const reports = reportsFolder.trim();
    const archive = archiveFolder.trim();
    if (pendingWork.current || !sources.length || !reports || !archive) return;
    const submittedSources = [...sources];
    beginWork();
    setError("");
    setStatus(`Publishing ${submittedSources.length} Word report${submittedSources.length === 1 ? "" : "s"}…`);
    setResults(
      submittedSources.map((source) => ({
        source,
        fileName: fileName(source),
        jobId: null,
        success: false,
        detail: "Waiting for the publication result…",
        state: "pending",
      })),
    );
    try {
      const outcomes = await api.publishWordBatch(submittedSources, reports, archive);
      setResults(
        outcomes.map((result) => ({
          ...result,
          state: result.success ? "published" : "failed",
        })),
      );
      const published = outcomes.filter((result) => result.success).length;
      const submitted = new Set(outcomes.filter((result) => result.success || result.jobId !== null).map((result) => result.source));
      setSources((current) => current.filter((source) => !submitted.has(source)));
      setStatus(
        `Finished publishing: ${published} of ${outcomes.length} report${outcomes.length === 1 ? "" : "s"} completed.`,
      );
      void refreshJobs(currentShift.current);
    } catch (err) {
      const message = errorText(err);
      setResults(
        submittedSources.map((source) => ({
          source,
          fileName: fileName(source),
          jobId: null,
          success: false,
          detail: message,
          state: "failed",
        })),
      );
      setError(message);
      setStatus("Could not publish the selected reports.");
      void refreshJobs(currentShift.current);
    } finally {
      endWork();
    }
  }

  function updateResult(source: string, update: Partial<BatchResult>) {
    setResults((current) =>
      current.map((result) => (result.source === source ? { ...result, ...update } : result)),
    );
  }

  async function retry(source: string) {
    const result = results.find((item) => item.source === source);
    if (pendingWork.current || result?.jobId == null) return;
    beginWork();
    updateResult(source, { state: "pending", detail: "Retrying publication…" });
    try {
      const detail = await api.retryJob(currentShift.current, result.jobId);
      updateResult(source, { state: "published", success: true, detail });
      setStatus(`${result.fileName} was published successfully.`);
      setError("");
      void refreshJobs(currentShift.current);
    } catch (err) {
      const message = errorText(err);
      updateResult(source, { state: "failed", success: false, detail: message });
      setError(message);
      setStatus(`Retry failed for ${result.fileName}.`);
      void refreshJobs(currentShift.current);
    } finally {
      endWork();
    }
  }

  return {
    sources,
    results,
    pickerError,
    chooseFiles: () => void chooseFiles(),
    removeFile,
    clear: () => setSources([]),
    publish: () => void publish(),
    retry: (source: string) => void retry(source),
  };
}

export type BulkPublishControl = ReturnType<typeof useBulkPublish>;
