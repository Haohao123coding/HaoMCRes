export default function SaveSelect({ label, value, options, unknownLabel = value, disabled, onChange }: {
  label: string;
  value: string;
  options: readonly (readonly [string, string])[];
  unknownLabel?: string;
  disabled: boolean;
  onChange: (value: string) => void;
}) {
  return (
    <>
      <dt>{label}</dt>
      <dd>
        <div className="select-picker save-setting-picker">
          <select
            className="save-setting"
            aria-label={label}
            value={value}
            disabled={disabled}
            onChange={(event) => onChange(event.target.value)}
          >
            {!options.some(([option]) => option === value) && (
              <option value={value} disabled>{unknownLabel}</option>
            )}
            {options.map(([option, text]) => <option key={option} value={option}>{text}</option>)}
          </select>
        </div>
      </dd>
    </>
  );
}
