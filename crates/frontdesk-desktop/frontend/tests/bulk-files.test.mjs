import assert from "node:assert/strict";
import test from "node:test";
import { addFiles, applyResults, attentionFirst, canPublish, countFiles, failPublishing, folderLabels, startPublishing } from "../src/publication/bulkFiles.ts";

const first = "/reports/a/202612102.docx";
const second = "/reports/a/202612103.docx";
const third = "/reports/b/202612104.docx";
const fourth = "/reports/b/202612105.docx";
const fifth = "/reports/c/202612106.docx";

function bulkFile(source, state, extra = {}) {
  return { source, fileName: source.split(/[\\/]/).pop(), state, jobId: null, detail: "", ...extra };
}

test("choosing paths adds each one once, even when one pick repeats it", () => {
  const files = addFiles([], [first, first, second]);
  assert.deepEqual(files.map((file) => file.source), [first, second]);
});

test("new paths follow the files already listed, in the order they were chosen", () => {
  assert.deepEqual(addFiles([bulkFile(first, "ready")], [third, second, first]), [
    bulkFile(first, "ready"),
    bulkFile(third, "ready"),
    bulkFile(second, "ready"),
  ]);
});

test("choosing a file that is ready or publishing again leaves it as it is", () => {
  const files = [bulkFile(first, "ready"), bulkFile(second, "publishing")];
  assert.deepEqual(addFiles(files, [first, second]), files);
});

test("choosing a published or failed file again makes it ready with no job and no detail", () => {
  const published = bulkFile(first, "published", { jobId: 41, detail: "Archived" });
  const failed = bulkFile(second, "failed", { jobId: 42, detail: "Could not convert" });
  const failedBeforeJob = bulkFile(third, "failed", { detail: "LibreOffice did not start" });
  assert.deepEqual(addFiles([published, failed, failedBeforeJob], [first, second, third]), [
    bulkFile(first, "ready"),
    bulkFile(second, "ready"),
    bulkFile(third, "ready"),
  ]);
  assert.deepEqual(addFiles([published], [third]), [published, bulkFile(third, "ready")]);
});

test("file names come from both forward slashes and backslashes", () => {
  const files = addFiles([], ["C:\\reports\\a\\202612104.docx", "/reports/b/202612105.docx", "reports\\c/202612106.docx"]);
  assert.deepEqual(files.map((file) => file.fileName), ["202612104.docx", "202612105.docx", "202612106.docx"]);
});

test("ready files and failed files without a job can be published", () => {
  const files = [
    bulkFile(first, "ready"),
    bulkFile(second, "failed", { detail: "LibreOffice did not start" }),
    bulkFile(third, "published", { jobId: 7, detail: "Archived" }),
    bulkFile(fourth, "failed", { jobId: 8, detail: "Could not convert" }),
    bulkFile(fifth, "publishing"),
  ];
  assert.deepEqual(files.map(canPublish), [true, true, false, false, false]);
});

test("starting a publication submits ready and job-less failed files, and leaves the rest alone", () => {
  const files = [
    bulkFile(first, "ready"),
    bulkFile(second, "failed", { detail: "LibreOffice did not start" }),
    bulkFile(third, "published", { jobId: 7, detail: "Archived" }),
    bulkFile(fourth, "failed", { jobId: 8, detail: "Could not convert" }),
    bulkFile(fifth, "publishing"),
  ];
  assert.deepEqual(startPublishing(files), [
    bulkFile(first, "publishing"),
    bulkFile(second, "publishing"),
    files[2],
    files[3],
    files[4],
  ]);
});

test("results match files by source even when they arrive in another order", () => {
  const files = [bulkFile(first, "publishing"), bulkFile(second, "publishing"), bulkFile(third, "publishing")];
  const results = [
    { source: third, fileName: "202612104.docx", jobId: 3, success: true, detail: "Archived" },
    { source: first, fileName: "202612102.docx", jobId: 1, success: false, detail: "Could not convert" },
    { source: second, fileName: "202612103.docx", jobId: 2, success: true, detail: "" },
  ];
  assert.deepEqual(applyResults(files, results), [
    bulkFile(first, "failed", { jobId: 1, detail: "Could not convert" }),
    bulkFile(second, "published", { jobId: 2 }),
    bulkFile(third, "published", { jobId: 3, detail: "Archived" }),
  ]);
});

test("a file missing from the results keeps its state", () => {
  const published = bulkFile(third, "published", { jobId: 4, detail: "Archived" });
  const files = [bulkFile(first, "publishing"), bulkFile(second, "ready"), published];
  assert.deepEqual(
    applyResults(files, [{ source: first, fileName: "202612102.docx", jobId: 5, success: true, detail: "" }]),
    [bulkFile(first, "published", { jobId: 5 }), bulkFile(second, "ready"), published],
  );
});

test("a failed batch marks only the publishing files as failed, and they can be published again", () => {
  const published = bulkFile(third, "published", { jobId: 6, detail: "Archived" });
  const failed = bulkFile(fourth, "failed", { jobId: 9, detail: "Bad file" });
  const files = [bulkFile(first, "publishing"), bulkFile(second, "ready"), published, failed];
  const result = failPublishing(files, "LibreOffice did not start");
  assert.deepEqual(result, [
    bulkFile(first, "failed", { detail: "LibreOffice did not start" }),
    bulkFile(second, "ready"),
    published,
    failed,
  ]);
  assert.equal(canPublish(result[0]), true);
  assert.deepEqual(startPublishing([result[0]]), [bulkFile(first, "publishing")]);
});

test("counts files in each state, with zero for states that are empty", () => {
  const files = [
    bulkFile(first, "ready"),
    bulkFile(second, "publishing"),
    bulkFile(third, "published", { jobId: 1 }),
    bulkFile(fourth, "published", { jobId: 2 }),
    bulkFile(fifth, "failed", { detail: "Bad file" }),
  ];
  assert.deepEqual(countFiles(files), { ready: 1, publishing: 1, published: 2, failed: 1 });
  assert.deepEqual(countFiles([]), { ready: 0, publishing: 0, published: 0, failed: 0 });
});

test("files that need attention come first, and the rest keep their order", () => {
  const files = [
    bulkFile(first, "ready"),
    bulkFile(second, "failed", { jobId: 3, detail: "Could not convert" }),
    bulkFile(third, "published", { jobId: 4, detail: "Archived" }),
    bulkFile(fourth, "failed", { detail: "LibreOffice did not start" }),
  ];
  assert.deepEqual(attentionFirst(files).map((file) => file.source), [second, fourth, first, third]);
});

test("a file being retried stays at the top, but a first-time publishing file does not", () => {
  const files = [
    bulkFile(first, "ready"),
    bulkFile(second, "publishing"),
    bulkFile(third, "publishing", { jobId: 9 }),
    bulkFile(fourth, "ready"),
  ];
  assert.deepEqual(attentionFirst(files).map((file) => file.source), [third, first, second, fourth]);
});

test("ordering files does not change the list it is given", () => {
  const files = [
    bulkFile(first, "ready"),
    bulkFile(second, "failed", { jobId: 3, detail: "Could not convert" }),
    bulkFile(third, "publishing", { jobId: 9 }),
  ];
  const before = structuredClone(files);
  const ordered = attentionFirst(files);
  assert.notEqual(ordered, files);
  assert.deepEqual(files, before);
});

test("files with different names get no folder labels", () => {
  const labels = folderLabels([bulkFile(first, "ready"), bulkFile(third, "ready")]);
  assert.equal(labels.size, 0);
});

test("the last folder labels same-named files when that tells them apart", () => {
  const labels = folderLabels([
    bulkFile("/reports/a/202612102.docx", "ready"),
    bulkFile("/reports/b/202612102.docx", "ready"),
    bulkFile("/reports/c/202612103.docx", "ready"),
  ]);
  assert.equal(labels.get("/reports/a/202612102.docx"), "a");
  assert.equal(labels.get("/reports/b/202612102.docx"), "b");
  assert.equal(labels.has("/reports/c/202612103.docx"), false);
});

test("the label goes deeper when the last folders match", () => {
  const labels = folderLabels([
    bulkFile("/a/reports/202612102.docx", "ready"),
    bulkFile("/b/reports/202612102.docx", "ready"),
  ]);
  assert.equal(labels.get("/a/reports/202612102.docx"), "a/reports");
  assert.equal(labels.get("/b/reports/202612102.docx"), "b/reports");
});

test("file names are compared without regard to case", () => {
  const labels = folderLabels([
    bulkFile("/reports/a/202612102.DOCX", "ready"),
    bulkFile("/reports/b/202612102.docx", "ready"),
  ]);
  assert.equal(labels.get("/reports/a/202612102.DOCX"), "a");
  assert.equal(labels.get("/reports/b/202612102.docx"), "b");
});

test("a much shorter path still gets a label that tells it apart", () => {
  const labels = folderLabels([
    bulkFile("/202612102.docx", "ready"),
    bulkFile("/reports/archive/2026/202612102.docx", "ready"),
    bulkFile("/a/202612103.docx", "ready"),
    bulkFile("/reports/archive/2026/a/202612103.docx", "ready"),
  ]);
  // A file at the top of the folders has an empty label.
  assert.equal(labels.get("/202612102.docx"), "");
  assert.equal(labels.get("/reports/archive/2026/202612102.docx"), "2026");
  assert.equal(labels.get("/a/202612103.docx"), "a");
  assert.equal(labels.get("/reports/archive/2026/a/202612103.docx"), "2026/a");
});
