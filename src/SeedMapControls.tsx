import { invoke } from "@tauri-apps/api/core";
import { memo, useEffect, useState } from "react";

// Each group uses one Cubiomes generator. The first entry is its version key.
const versions = [
  ["26.4"], ["26.3"], ["26.2"], ["26.1"],
  ["1.21.11"], ["1.21.9", "1.21.10"], ["1.21.6", "1.21.7", "1.21.8"],
  ["1.21.5"], ["1.21.4"], ["1.21.3", "1.21.2"], ["1.21.1", "1.21"],
  ["1.20"], ["1.19.4", "1.19.3"], ["1.19.2", "1.19.1", "1.19"],
  ["1.18"], ["1.17"], ["1.16.5", "1.16.4", "1.16.3", "1.16.2"], ["1.16.1", "1.16"],
  ...Array.from({ length: 16 }, (_, i) => [`1.${15 - i}`]),
].map(group => {
  const ordered = group.slice().sort((a, b) => a.localeCompare(b, "en", { numeric: true }));
  const label = group.length === 1 ? group[0] : `${ordered[0]} – ${ordered[ordered.length - 1]}`;
  return { key: group[0], group, label };
});

function generatorVersion(value: string | null) {
  const release = value?.match(/(?:^|[^\d.])((?:1|26)\.\d+(?:\.\d+)?)(?![\d.])/u)?.[1];
  if (!release) return "";
  const minor = release.split(".").slice(0, 2).join(".");
  return versions.find(({ group, key }) => group.includes(release) || key === minor)?.key ?? "";
}

export function useSeedVersion(instancePath: string, saveVersion: string | null | undefined) {
  const [chosen, setChosen] = useState<string>();
  const [instanceVersion, setInstanceVersion] = useState<string | null>(null);
  useEffect(() => {
    if (saveVersion !== undefined || !instancePath) return;
    let active = true;
    void invoke<string | null>("seed_map_version", { instancePath })
      .then(version => { if (active) setInstanceVersion(version); })
      .catch(() => {});
    return () => { active = false; };
  }, [instancePath, saveVersion]);
  const detected = saveVersion === undefined
    ? generatorVersion(instanceVersion) || versions[0].key
    : generatorVersion(saveVersion);
  return [chosen ?? detected, setChosen] as const;
}

export default memo(function SeedMapControls({ seed, onGenerate, version, onVersionChange, y, onHeightChange }: {
  seed: string | null;
  onGenerate?: (seed: string) => void;
  version: string;
  onVersionChange: (value: string) => void;
  y: number | null;
  onHeightChange: (value: number | null) => void;
}) {
  const [draft, setDraft] = useState(seed ?? "");
  const [height, setHeight] = useState(String(y ?? 64));

  function randomize() {
    const value = crypto.getRandomValues(new BigInt64Array(1))[0].toString();
    setDraft(value);
    onGenerate?.(value);
  }

  return (
    <div className="seed-map-controls">
      {onGenerate && (
        <form className="resource-preview-controls seed-map-input" onSubmit={event => {
          event.preventDefault();
          onGenerate(draft.trim());
        }}>
          <label>
            种子
            <input required value={draft} placeholder="数字或文本种子" autoComplete="off"
              onChange={event => setDraft(event.currentTarget.value)} />
          </label>
          <button type="button" onClick={randomize}>随机</button>
          <button type="submit" disabled={!draft.trim()}>生成</button>
          {seed && draft.trim() !== seed && <span role="status">当前种子 {seed}</span>}
        </form>
      )}
      <form className="resource-preview-controls" onSubmit={event => {
        event.preventDefault();
        if (y !== null) onHeightChange(Number(height));
      }}>
        <label>
          版本
          <select value={version} onChange={event => onVersionChange(event.currentTarget.value)}>
            {!version && <option value="" disabled>请选择版本</option>}
            {versions.map(({ key, label }) => (
              <option key={key} value={key}>{label}</option>
            ))}
          </select>
        </label>
        <label>
          高度
          <select value={y === null ? "surface" : "fixed"} onChange={event => {
            if (event.currentTarget.value === "surface") {
              setHeight(String(y));
              onHeightChange(null);
            } else {
              onHeightChange(Number(height));
            }
          }}>
            <option value="surface">地表（Surface）</option>
            <option value="fixed">指定高度</option>
          </select>
        </label>
        {y !== null && (
          <>
            <label>
              Y
              <input type="number" min={-2048} max={2047} required step={1}
                value={height} onChange={event => setHeight(event.currentTarget.value)} />
            </label>
            <button type="submit">应用</button>
          </>
        )}
      </form>
    </div>
  );
});
