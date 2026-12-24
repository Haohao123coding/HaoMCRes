import { type FormEvent, useState } from "react";

export default function InlineTextEdit({
  value, displayValue, fieldLabel, buttonLabel, actionLabel, suffix, placeholder, disabled = false, allowEmpty = false, onSave,
}: {
  value: string;
  displayValue: string;
  fieldLabel: string;
  buttonLabel: string;
  actionLabel: string;
  suffix?: string;
  placeholder?: string;
  disabled?: boolean;
  allowEmpty?: boolean;
  onSave: (value: string) => Promise<void | boolean>;
}) {
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState("");
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");
  const canSave = !disabled && !saving && (allowEmpty || Boolean(draft.trim()));

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!canSave) return;
    setSaving(true);
    setError("");
    try {
      if (await onSave(draft) !== false) setEditing(false);
    } catch (error) {
      setError(String(error));
    } finally {
      setSaving(false);
    }
  }

  if (!editing) {
    return (
      <span className="save-name">
        <span title={displayValue}>{displayValue}</span>
        <button type="button" aria-label={actionLabel} disabled={disabled} onClick={() => {
          setDraft(value);
          setError("");
          setEditing(true);
        }}>{buttonLabel}</button>
      </span>
    );
  }

  return (
    <>
      <form className="save-name save-name-edit" onSubmit={submit}>
        <input
          aria-label={fieldLabel}
          aria-description={placeholder}
          placeholder={placeholder}
          value={draft}
          onChange={(event) => setDraft(event.target.value)}
          disabled={saving}
          required={!allowEmpty}
          autoFocus
        />
        {suffix && <span className="save-name-suffix">{suffix}</span>}
        <button type="submit" disabled={!canSave}>{saving ? "保存中…" : "保存"}</button>
        <button type="button" disabled={saving} onClick={() => setEditing(false)}>取消</button>
      </form>
      {error && <p role="alert">{error}</p>}
    </>
  );
}
