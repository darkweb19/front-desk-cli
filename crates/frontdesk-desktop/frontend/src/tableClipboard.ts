import type { ClipboardEvent } from "react";

export function pasteTable(
  event: ClipboardEvent<HTMLTextAreaElement>,
  setValue: (value: string) => void,
) {
  const html = event.clipboardData.getData("text/html");
  const markdown = html && tableMarkdown(html);
  if (!markdown) return;

  event.preventDefault();
  const field = event.currentTarget;
  const before = field.value.slice(0, field.selectionStart);
  const after = field.value.slice(field.selectionEnd);
  const prefix = before.trim() ? "\n\n".slice(before.match(/\n*$/)?.[0].length ?? 0) : "";
  const suffix = after.trim() ? "\n\n".slice(after.match(/^\n*/)?.[0].length ?? 0) : "";
  field.setRangeText(`${prefix}${markdown}${suffix}`, field.selectionStart, field.selectionEnd, "end");
  setValue(field.value);
}

function tableMarkdown(html: string): string | null {
  // Template contents stay detached and inert while reading clipboard HTML.
  const template = document.createElement("template");
  template.innerHTML = html;
  const { content } = template;
  content.querySelectorAll("script, style, title").forEach((element) => element.remove());
  const tables = content.querySelectorAll("table");
  if (tables.length !== 1) return null;
  const table = tables[0];
  const rows = Array.from(table.rows, (row) => Array.from(row.cells));
  const columns = rows[0]?.length;
  if (!columns || rows.some((row) =>
    row.length !== columns || row.some((cell) => cell.colSpan !== 1 || cell.rowSpan !== 1),
  )) return null;

  table.remove();
  if (content.textContent?.trim()) return null;

  const separator = rows[0].map((cell) => {
    switch (cell.style.textAlign || cell.getAttribute("align")) {
      case "center": return ":---:";
      case "right": return "---:";
      default: return "---";
    }
  });
  const [header, ...body] = rows.map((row) => row.map((cell) =>
    Array.from(cell.childNodes, (node) => cellMarkup(node)).join("")
      .replace(/ *<br> */g, "<br>").replace(/(?:<br>)+$/, "").trim(),
  ));
  return [header, separator, ...body].map((row) => `| ${row.join(" | ")} |`).join("\n");
}

function cellMarkup(node: Node, inBold = false): string {
  if (node.nodeType === Node.TEXT_NODE) {
    return (node.nodeValue ?? "").replace(/\s+/g, " ").replace(/\|/g, "\\|");
  }
  if (!(node instanceof HTMLElement)) return "";
  if (node.tagName === "BR") return "<br>";
  const weight = node.style.fontWeight;
  const bold = !inBold && (node.matches("b, strong") || weight === "bold" || Number(weight) >= 600);
  const children = Array.from(node.childNodes, (child) => cellMarkup(child, inBold || bold)).join("");
  const text = bold && children.trim() ? `**${children}**` : children;
  return text && node.matches("p, div") ? `${text}<br>` : text;
}
