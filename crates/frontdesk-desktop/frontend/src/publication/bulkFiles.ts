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
