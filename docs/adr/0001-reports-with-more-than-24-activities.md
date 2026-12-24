# ADR-0001: Render reports with more than 24 activities

**Status:** Accepted
**Date:** 2026-12-24
**Deciders:** Repository owner

## Context

The PDF preview was unavailable as soon as a shift had more than 24 activities. Export and publication were blocked too.

The number comes from the Word template. Its activity table has 24 blank rows between the fixed duty rows and the closing handoff. `render_docx` refused a 25th activity, and the desktop checked the same number before it rendered.

FrontDesk and the legacy Go CLI embed the same `Templates.docx`, so the file has to stay as it is. The preview must also stay identical to the exported PDF.

A spike copied blank rows and rendered the result with the PDF engine FrontDesk already ships.

| Activities | PDF pages | Render time (debug build) |
| ---: | ---: | ---: |
| 24 | 2 | 0.12 s |
| 60 | 3 | 0.10 s |
| 200 | 6 | 0.22 s |
| 500 | 12 | 0.45 s |

Every row was present, with one closing handoff and one signature. Some counts, such as 59 to 62, ended with a blank page. The signature table ends with an empty row, and two empty paragraphs follow it. LibreOffice did the same.

## Decision

Copy a blank activity row in memory for each activity past the 24th, before the report is filled in. The table then continues onto more pages. Word export, PDF preview, PDF export and publication all use this one renderer.

- The template file does not change.
- A report with 24 activities or fewer produces the same document as before.
- Copied rows drop their Word paragraph IDs, which must be unique in a document.
- Validation expects the exact number of rows, so the closing handoff is still checked in its new position.
- A longer report also drops the empty row and paragraphs at the end that cause the blank page. They are kept if the template puts content there.
- There is no replacement limit.

## Options considered

### Option A: Copy blank rows in memory

| Dimension | Assessment |
| --- | --- |
| Complexity | Low. One step before the existing renderer |
| Cost | No new dependency |
| Scalability | 500 activities render in under a second |
| Familiarity | Uses the existing XML edit helpers |

**Pros:** One fix covers every output. Row styling comes from the template.
**Cons:** Row positions after the activities are no longer constant.

### Option B: Add more rows to the template

| Dimension | Assessment |
| --- | --- |
| Complexity | Low |
| Cost | Changes a file shared with the Go CLI |
| Scalability | Moves the limit instead of removing it |
| Familiarity | High |

**Pros:** Very little code.
**Cons:** Short reports gain empty rows and pages. The Go CLI output changes as well.

### Option C: Lift the limit for the preview only

| Dimension | Assessment |
| --- | --- |
| Complexity | Medium. Needs a second layout |
| Cost | Two renderers to maintain |
| Scalability | Good |
| Familiarity | Low |

**Pros:** Export code is untouched.
**Cons:** The preview would show a report that cannot be exported.

## Trade-off analysis

Option B is the smallest change, but it affects every short report and still has a limit. Option C breaks the rule that the preview is the exported file. Option A costs one variable row position, which validation covers.

## Consequences

- Guards can preview, export and publish a shift of any length.
- `canGenerate` only reported this limit, so the desktop no longer needs it.
- The heading row does not repeat on later pages. The template never repeated it.
- The legacy Go CLI keeps its own 24-activity limit.
- Long reports were checked with the built-in PDF engine and LibreOffice. The layout in Microsoft Word still needs a manual check.
