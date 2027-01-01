import { ArrowLeft } from "lucide-react";
import { useLayoutEffect, useRef, type Ref, type ReactNode } from "react";
import { shiftName, type HistoryDetail, type ImportedReport, type Shift } from "../api";
import { jobTone, shiftKey, shiftRecords, type Lookup, type ShiftRecords } from "../history/shiftRecords";
import "./status-badge.css";
import "./shift-detail.css";

function sourceLine(records: ShiftRecords) {
  if (records.source === "saved") return "Saved records for this shift.";
  if (records.fileName) return `From ${records.fileName}`;
  return "No saved records for this shift.";
}

function RecordSection({ title, count, empty, children }: {
  title: string;
  count: number;
  empty: string;
  children: ReactNode;
}) {
  return (
    <section>
      <h3>
        {title} {count > 0 && <span className="detail-count">{count}</span>}
      </h3>
      {count > 0 ? children : <p className="detail-empty">{empty}</p>}
    </section>
  );
}

function OriginalText({ report, open }: { report: ImportedReport; open: boolean }) {
  return (
    <details className="original-report" open={open}>
      <summary>Original text of {report.fileName}</summary>
      {!report.records && <p className="detail-empty">This report could not be split into activities.</p>}
      <pre>{report.text}</pre>
    </details>
  );
}

function lookupMessage(lookup: Exclude<Lookup, { kind: "idle" | "loading" }>, isToday: boolean) {
  if (lookup.kind === "missing") {
    return {
      // Today's report may not be written yet.
      title: isToday ? "No report file found for this shift yet" : "No report file found for this shift",
      lines: [
        "Checked Desktop, Documents, Downloads, and the saved Word folders.",
        ...(lookup.incomplete ? ["Part of those folders could not be read, so the file may have been missed."] : []),
      ],
    };
  }
  if (lookup.kind === "unreadable") {
    return {
      title: lookup.fileName ? `Could not read ${lookup.fileName}` : "Could not read the report file",
      lines: lookup.reason ? [lookup.reason] : [],
    };
  }
  return { title: "Could not look for this shift's report", lines: [lookup.reason] };
}

function ReportLookup({ lookup, isToday, onLookAgain, onFindManually }: {
  lookup: Lookup;
  isToday: boolean;
  onLookAgain: () => void;
  onFindManually: () => void;
}) {
  if (lookup.kind === "idle") return null;
  const message = lookup.kind === "loading" ? null : lookupMessage(lookup, isToday);
  return (
    <section>
      <h3>Activities</h3>
      <div role="status" className={message ? `lookup-result ${lookup.kind}` : undefined}>
        {message ? (
          <>
            <p className="lookup-title">{message.title}</p>
            {message.lines.map((line) => <p className="detail-empty" key={line}>{line}</p>)}
          </>
        ) : (
          <p className="detail-empty">Looking for this shift's report…</p>
        )}
      </div>
      {message ? (
        <div className="lookup-actions">
          <button type="button" className="button small" onClick={onLookAgain}>Look again</button>
          <button type="button" className="button small" onClick={onFindManually}>Find it manually</button>
        </div>
      ) : (
        <div className="lookup-skeleton" aria-hidden="true">
          <span />
          <span />
          <span />
        </div>
      )}
    </section>
  );
}

function DetailBody({ detail, records, lookup, isToday, onLookAgain, onFindManually }: {
  detail: HistoryDetail;
  records: ShiftRecords;
  lookup: Lookup;
  isToday: boolean;
  onLookAgain: () => void;
  onFindManually: () => void;
}) {
  return (
    <>
      {records.facts.length > 0 && (
        <dl className="detail-facts">
          {records.facts.map(({ label, value, missing }) => (
            <div key={label} className={label === "Address" ? "wide" : undefined}>
              <dt>{label}</dt>
              <dd className={missing ? "missing" : undefined}>{value}</dd>
            </div>
          ))}
        </dl>
      )}
      <ReportLookup lookup={lookup} isToday={isToday} onLookAgain={onLookAgain} onFindManually={onFindManually} />
      {lookup.kind === "idle" && !records.unsplit && (
        <>
          <RecordSection title="Activities" count={records.activities.length} empty="No activities.">
            <ul className="record-list">
              {records.activities.map((activity) => (
                <li key={activity.key}>
                  <time>{activity.time}</time>
                  <span>{activity.message}</span>
                </li>
              ))}
            </ul>
          </RecordSection>
          <RecordSection title="Handover notes" count={records.notes.length} empty="No handover notes.">
            <ul className="record-list notes">
              {records.notes.map((note) => (
                <li key={note.key}>{note.message}</li>
              ))}
            </ul>
          </RecordSection>
        </>
      )}
      {detail.importedReports.map((report, index) => (
        <OriginalText key={report.id} report={report} open={records.unsplit && index === 0} />
      ))}
      <RecordSection title="Publication jobs" count={detail.publications.length} empty="No publication jobs.">
        <ul className="record-list jobs">
          {detail.publications.map((job) => (
            <li key={job.id}>
              <span>{job.fileName}</span>
              <span className={`status-badge ${jobTone(job)}`}>{job.stage}</span>
            </li>
          ))}
        </ul>
      </RecordSection>
    </>
  );
}

export function ShiftDetail({ shift, today, detail, lookup, headingRef, onBack, onLookAgain, onFindManually }: {
  shift: Shift | null;
  /** The Toronto date, once a week has loaded. */
  today: string | undefined;
  detail: HistoryDetail | null;
  lookup: Lookup;
  headingRef: Ref<HTMLHeadingElement>;
  onBack: () => void;
  onLookAgain: () => void;
  onFindManually: () => void;
}) {
  const pane = useRef<HTMLElement>(null);
  const records = detail ? shiftRecords(detail) : null;
  const key = shift ? shiftKey(shift) : "";

  useLayoutEffect(() => {
    if (pane.current) pane.current.scrollTop = 0;
  }, [key]);

  return (
    <section className="history-detail" ref={pane}>
      <button className="button small history-back" onClick={onBack}>
        <ArrowLeft size={15} aria-hidden="true" /> Back to shifts
      </button>
      <div className="section-heading">
        <div>
          <h2 ref={headingRef} tabIndex={-1}>{shift ? shiftName(shift) : "Shift details"}</h2>
          {/* Nothing is known about the source until the search ends. */}
          {lookup.kind !== "loading" && (
            <p>
              {records ? sourceLine(records) : shift ? "Loading shift…" : "Select a shift from the results."}
            </p>
          )}
        </div>
      </div>
      {detail && records && <DetailBody key={key} detail={detail} records={records} lookup={lookup}
          isToday={shift?.date === today} onLookAgain={onLookAgain} onFindManually={onFindManually} />}
    </section>
  );
}
