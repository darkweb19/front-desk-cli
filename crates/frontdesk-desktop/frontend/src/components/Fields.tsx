import { open } from "@tauri-apps/plugin-dialog";
import { FolderOpen } from "lucide-react";
import { useId, useState } from "react";

export function PathField({
  label,
  value,
  onChange,
  directory = true,
  description,
  disabled = false,
}: {
  label: string;
  value: string;
  onChange: (value: string) => void;
  directory?: boolean;
  description?: string;
  disabled?: boolean;
}) {
  const [pickerError, setPickerError] = useState("");
  const id = useId();
  async function choose() {
    setPickerError("");
    try {
      const path = await open(
        directory
          ? { directory: true, multiple: false }
          : {
              multiple: false,
              filters: [{ name: "Word reports", extensions: ["doc", "docx"] }],
            },
      );
      if (typeof path === "string") onChange(path);
    } catch (error) {
      // The field remains editable when a platform picker is unavailable.
      setPickerError(`Could not open the file picker: ${String(error)}`);
    }
  }
  return (
    <div className="field">
      <label htmlFor={id}>{label}</label>
      {description && <p id={`${id}-description`} className="field-description">{description}</p>}
      <span className="path-input">
        <input
          id={id}
          value={value}
          onChange={(event) => onChange(event.target.value)}
          placeholder={directory ? "Choose a folder" : "Choose a Word report"}
          aria-describedby={[
            description && `${id}-description`,
            pickerError && `${id}-error`,
          ].filter(Boolean).join(" ") || undefined}
          disabled={disabled}
        />
        <button
          type="button"
          className="icon-button"
          aria-label={`Browse for ${label.toLowerCase()}`}
          onClick={choose}
          disabled={disabled}
        >
          <FolderOpen size={18} />
        </button>
      </span>
      {pickerError && (
        <small id={`${id}-error`} className="form-error" role="alert">
          {pickerError}
        </small>
      )}
    </div>
  );
}
