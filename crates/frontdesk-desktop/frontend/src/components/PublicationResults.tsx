import { CircleAlert, CircleCheck, Clock3, RotateCw } from "lucide-react";
import type { BatchPublicationResult } from "../api";

export type BatchResult = BatchPublicationResult & {
  state: "pending" | "published" | "failed";
};

const states = {
  pending: { label: "In progress", icon: Clock3 },
  published: { label: "Published", icon: CircleCheck },
  failed: { label: "Needs attention", icon: CircleAlert },
};

export function PublicationResults({ results, busy, onRetry }: {
  results: BatchResult[];
  busy: boolean;
  onRetry: (index: number) => void;
}) {
  const published = results.filter(({ state }) => state === "published").length;
  const failed = results.filter(({ state }) => state === "failed").length;
  const pending = results.length - published - failed;
  return (
    <section className="publication-card batch-outcomes" aria-labelledby="publication-results-heading">
      <header className="publication-heading">
        <h2 id="publication-results-heading">Publication results</h2>
        <p aria-live="polite">
          {published} published{failed > 0 && ` · ${failed} need attention`}{pending > 0 && ` · ${pending} in progress`}
        </p>
      </header>
      <ul className="publication-results-list">
        {results.map((result, index) => {
          const { label, icon: Icon } = states[result.state];
          return (
            <li key={result.source} className={`publication-result ${result.state}`}>
              <div className="publication-result-icon"><Icon size={20} aria-hidden="true" /></div>
              <div className="publication-result-content">
                <div className="publication-result-title">
                  <strong title={result.source}>{result.fileName}</strong>
                  <span className="publication-result-label">{label}</span>
                </div>
                <p>{result.detail}</p>
                {result.jobId !== null && <span className="publication-job-id">Job #{result.jobId}</span>}
              </div>
              {result.state === "failed" && result.jobId !== null && (
                <button
                  type="button"
                  className="button"
                  aria-label={`Retry ${result.fileName}`}
                  onClick={() => onRetry(index)}
                  disabled={busy}
                >
                  <RotateCw size={16} aria-hidden="true" /> Retry
                </button>
              )}
            </li>
          );
        })}
      </ul>
    </section>
  );
}
