import type { BatchPublicationResult } from "../api";

/** One Word file in the bulk list, from being chosen to its publication outcome. */
export interface BulkFile {
  source: string;
  fileName: string;
  state: "ready" | "publishing" | "published" | "failed";
  jobId: number | null;
  detail: string;
}

function pathParts(path: string): string[] {
  return path.split(/[\\/]/).filter(Boolean);
}

function readyFile(source: string): BulkFile {
  return { source, fileName: pathParts(source).pop() ?? source, state: "ready", jobId: null, detail: "" };
}

/** Add chosen paths once each. Choosing a finished file again makes it ready to publish again. */
export function addFiles(files: BulkFile[], sources: string[]): BulkFile[] {
  const chosen = new Set(sources);
  const kept = files.map((file) =>
    chosen.has(file.source) && (file.state === "published" || file.state === "failed")
      ? readyFile(file.source)
      : file,
  );
  const listed = new Set(files.map((file) => file.source));
  return [...kept, ...[...chosen].filter((source) => !listed.has(source)).map(readyFile)];
}

/** A failed file without a job never reached the queue, so publishing submits it again. */
export function canPublish(file: BulkFile): boolean {
  return file.state === "ready" || (file.state === "failed" && file.jobId === null);
}

export function updateFile(files: BulkFile[], source: string, update: Partial<BulkFile>): BulkFile[] {
  return files.map((file) => (file.source === source ? { ...file, ...update } : file));
}

export function startPublishing(files: BulkFile[]): BulkFile[] {
  return files.map((file) => (canPublish(file) ? { ...file, state: "publishing", detail: "" } : file));
}

/** Results arrive for the whole batch. Files outside it keep their state. */
export function applyResults(files: BulkFile[], results: BatchPublicationResult[]): BulkFile[] {
  const bySource = new Map(results.map((result) => [result.source, result]));
  return files.map((file) => {
    const result = bySource.get(file.source);
    return result
      ? { ...file, state: result.success ? "published" : "failed", jobId: result.jobId, detail: result.detail }
      : file;
  });
}

/** The batch itself could not run, so its files keep no job and can be published again. */
export function failPublishing(files: BulkFile[], detail: string): BulkFile[] {
  return files.map((file) => (file.state === "publishing" ? { ...file, state: "failed", detail } : file));
}

export function countFiles(files: BulkFile[]): Record<BulkFile["state"], number> {
  const counts = { ready: 0, publishing: 0, published: 0, failed: 0 };
  for (const file of files) counts[file.state] += 1;
  return counts;
}

/** Files that need attention come first. One being retried has a job already, and stays there until it finishes. */
export function attentionFirst(files: BulkFile[]): BulkFile[] {
  const needsAttention = (file: BulkFile) =>
    file.state === "failed" || (file.state === "publishing" && file.jobId !== null);
  return [...files.filter(needsAttention), ...files.filter((file) => !needsAttention(file))];
}

/** Label files that share a name with the shortest folder path that tells them apart. */
export function folderLabels(files: BulkFile[]): Map<string, string> {
  const labels = new Map<string, string>();
  const byName = new Map<string, BulkFile[]>();
  for (const file of files) {
    const key = file.fileName.toLowerCase();
    byName.set(key, [...(byName.get(key) ?? []), file]);
  }
  for (const group of byName.values()) {
    if (group.length < 2) continue;
    const folders = group.map((file) => pathParts(file.source).slice(0, -1));
    const deepest = Math.max(...folders.map((folder) => folder.length));
    let depth = 1;
    const label = (folder: string[]) => folder.slice(-depth).join("/");
    while (depth < deepest && new Set(folders.map(label)).size < group.length) depth += 1;
    group.forEach((file, index) => labels.set(file.source, label(folders[index])));
  }
  return labels;
}
