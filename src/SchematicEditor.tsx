import { invoke } from "@tauri-apps/api/core";
import { useEffect, useId, useLayoutEffect, useMemo, useRef, useState } from "react";
import type { ResourceFile } from "./App";
import type { SchematicMesh } from "./SchematicBlockRenderer";
import SchematicPreview from "./SchematicPreview";
import "./SchematicEditor.css";

type Properties = Record<string, string>;
type Values = Record<string, string[]>;
type BlockState = { name: string; properties: Properties };
type Catalog = {
  revision: string;
  names: Properties;
  states: [BlockState, number][];
  registry: { version: string; fallback: boolean; blocks: Record<string, number>; schemas: [Values, Properties][] };
};
type ResultInfo = {
  matched: number;
  changed: number;
  removedEntities: number;
  removedTicks: number;
  preview: SchematicMesh | null;
  previewError: string | null;
  saved: ResourceFile | null;
};
type Operation = { action: "preview" } | { action: "overwrite" } | { action: "saveAs"; name: string };
type Props = {
  instancePath: string;
  item: ResourceFile;
  disabled: boolean;
  onBusy: (busy: boolean) => void;
  onSaved: (file: ResourceFile) => void;
};

const blank = { source: "", target: "", filter: "", overrides: "", inherit: true };
const blockId = (s: string) => !s.trim() || s.includes(":") ? s.trim() : "minecraft:" + s.trim();
const formatProperties = (props: Properties) => Object.entries(props).map(([k, v]) => k + "=" + v).join(",");

function properties(text: string): Properties | null {
  const result: Properties = Object.create(null);
  if (!text.trim()) return result;
  for (const pair of text.split(",")) {
    const match = /^\s*([a-z0-9_.-]+)\s*=\s*([a-z0-9_.-]+)\s*$/.exec(pair);
    if (!match || match[1] in result) return null;
    result[match[1]] = match[2];
  }
  return result;
}

function BlockPicker({ label, value, options, names, onChange }: {
  label: string; value: string; options: string[]; names: Properties; onChange: (id: string) => void;
}) {
  const id = useId();
  // Native datalist popups can truncate a large block registry in WebView.
  const list = useRef<HTMLDivElement>(null);
  const [popup, setPopup] = useState<{ above: boolean; query: string }>();
  const [active, setActive] = useState(-1);
  const query = popup?.query ?? value.trim().toLowerCase();
  const matches = useMemo(() => query ? options.filter(name =>
    name.includes(query) || names[name]?.toLowerCase().includes(query)
  ) : options, [options, names, query]);
  const open = !!popup && matches.length > 0;

  function show(input: HTMLInputElement, action: "click" | "type" | "ArrowUp" | "ArrowDown") {
    const bounds = input.getBoundingClientRect();
    const panel = input.closest(".panel-scroll")?.getBoundingClientRect();
    const below = (panel?.bottom ?? window.innerHeight) - bounds.bottom;
    const above = bounds.top - (panel?.top ?? 0);
    const index = action === "type" ? -1 : options.indexOf(blockId(input.value));
    if (index < 0 && action === "ArrowDown") setActive(0);
    else if (index < 0 && action === "ArrowUp") setActive(matches.length - 1);
    else setActive(index);
    setPopup({
      above: below < 280 && above > below,
      query: index < 0 ? input.value.trim().toLowerCase() : "",
    });
  }

  function pick(name: string) {
    setPopup(undefined);
    if (name !== value) onChange(name);
  }

  useLayoutEffect(() => {
    if (!open || !list.current) return;
    if (active < 0) list.current.scrollTop = 0;
    else list.current.children[active]?.scrollIntoView({ block: "nearest" });
  }, [active, open, query]);

  return (
    <div className="block-field">
      <label htmlFor={id}>{label}</label>
      <div className="block-picker">
        <input id={id} role="combobox" aria-autocomplete="list" aria-expanded={open}
          aria-controls={open ? id + "-list" : undefined}
          aria-activedescendant={open && active >= 0 ? id + "-" + active : undefined}
          value={value} autoComplete="off" spellCheck={false}
          placeholder={label === "源方块" ? "minecraft:oak_stairs" : "minecraft:spruce_stairs"}
          onClick={event => { if (!open) show(event.currentTarget, "click"); }}
          onBlur={() => setPopup(undefined)}
          onChange={event => {
            show(event.currentTarget, "type");
            onChange(event.currentTarget.value);
          }}
          onKeyDown={event => {
            if (event.nativeEvent.isComposing) return;
            const { key } = event;
            if (key === "ArrowDown" || key === "ArrowUp") {
              if (!open) show(event.currentTarget, key);
              else if (key === "ArrowDown") setActive((active + 1) % matches.length);
              else setActive(active <= 0 ? matches.length - 1 : active - 1);
            } else if (open && key === "Escape") setPopup(undefined);
            else if (open && key === "Enter" && (active >= 0 || matches.length === 1)) {
              pick(matches[Math.max(active, 0)]);
            } else if (open && (!value || active >= 0) && (key === "Home" || key === "End")) {
              setActive(key === "Home" ? 0 : matches.length - 1);
            } else return;
            event.preventDefault();
          }} />
        {open && <div ref={list} id={id + "-list"} className="block-options" data-above={popup.above}
          role="listbox" aria-label={label} onMouseDown={event => event.preventDefault()}>
          {matches.map((name, index) => (
            <div key={name} id={id + "-" + index} role="option" aria-selected={index === active}
              onClick={() => pick(name)}>
              {name}
              {names[name] && <small>{names[name]}</small>}
            </div>
          ))}
        </div>}
      </div>
    </div>
  );
}

function StateFields({ label, value, choices, empty, onChange }: {
  label: string; value: string; choices?: Values; empty: string; onChange: (text: string) => void;
}) {
  const parsed = properties(value);
  return (
    <>
      <label className="block-field">
        {label}（可选）
        <input placeholder="facing=east,half=top" value={value} spellCheck={false}
          aria-invalid={!parsed} onChange={event => onChange(event.currentTarget.value)} />
      </label>
      {!parsed && <span role="alert">请用英文逗号分隔属性，例如 facing=east,half=top，属性名不能重复。</span>}
      {parsed && choices && Object.keys(choices).length > 0 && (
        <div className="block-choices">
          {Object.entries(choices).map(([key, values]) => (
            <label key={key}>{key}
              <select aria-label={label + " " + key} value={parsed[key] ?? ""} onChange={event => {
                const next = { ...parsed };
                if (event.target.value) next[key] = event.target.value;
                else delete next[key];
                onChange(formatProperties(next));
              }}>
                <option value="">{empty}</option>
                {values.map(v => <option key={v}>{v}</option>)}
              </select>
            </label>
          ))}
        </div>
      )}
    </>
  );
}

function blockOptions(catalog: Catalog) {
  const counts = new Map<string, number>();
  for (const [state, count] of catalog.states) {
    counts.set(state.name, (counts.get(state.name) ?? 0) + count);
  }
  const sources = [...counts.keys()].sort((a, b) => counts.get(b)! - counts.get(a)!);
  const targets = [...new Set([...Object.keys(catalog.registry.blocks), ...sources])].sort();
  const names: Properties = {};
  const sourceNames: Properties = {};
  for (const name of targets) {
    const translation = catalog.names["block." + name.replace(/[:/]/g, ".")];
    if (translation) names[name] = translation;
    if (counts.has(name)) sourceNames[name] = (translation ?? "") + " × " + counts.get(name)!.toLocaleString();
  }
  return { sources, targets, names, sourceNames };
}

function BlockList({ states, names, onPick }: {
  states: Catalog["states"];
  names: Properties;
  onPick: (source: string, filter: string) => void;
}) {
  const [search, setSearch] = useState("");
  const [open, setOpen] = useState(false);
  const rows = useMemo(() => [...states].sort((a, b) => b[1] - a[1]), [states]);
  const query = search.trim().toLowerCase();
  const visible = open && query ? rows.filter(([state]) =>
    state.name.includes(query) || names[state.name]?.includes(query) || formatProperties(state.properties).includes(query)
  ) : rows;
  return (
    <details className="block-variants" open={open} onToggle={event => setOpen(event.currentTarget.open)}>
      <summary>从投影中选择源方块（{states.length} 种状态）</summary>
      {open && <>
        <input type="search" aria-label="搜索投影方块" placeholder="搜索名称、ID 或属性" value={search}
          onChange={e => setSearch(e.target.value)} />
        <div>
          {!visible.length && <span role="status">没有匹配的方块</span>}
          {visible.map(([state, count]) => {
            const props = formatProperties(state.properties);
            return (
              <button type="button" key={state.name + "[" + props + "]"} onClick={() => {
                onPick(state.name, props);
                setOpen(false);
                setSearch("");
              }}>
                <span>{names[state.name]} {state.name}</span>
                <small>{props || "无属性"}</small>
                <span>× {count.toLocaleString()}</span>
              </button>
            );
          })}
        </div>
      </>}
    </details>
  );
}

function ReplacementForm({ catalog, item, instancePath, disabled, onBusy, onSaved, showPreview }: Props & {
  catalog: Catalog; showPreview: (preview?: SchematicMesh) => void;
}) {
  const [draft, setDraft] = useState(blank);
  const [result, setResult] = useState<ResultInfo>();
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [confirm, setConfirm] = useState(false);
  const dot = item.name.lastIndexOf(".");
  const extension = item.name.slice(dot);
  const [copy, setCopy] = useState(item.name.slice(0, dot) + " - 替换");
  const options = useMemo(() => blockOptions(catalog), [catalog]);
  const source = blockId(draft.source);
  const target = blockId(draft.target);
  const filter = properties(draft.filter);
  const overrides = properties(draft.overrides);
  const states = catalog.states.filter(([state]) => state.name === source);
  const available: Values = Object.create(null);
  let matched = 0;
  for (const [state, count] of states) {
    if (filter && Object.entries(filter).every(([k, v]) => state.properties[k] === v)) matched += count;
    for (const [key, v] of Object.entries(state.properties)) {
      const list = available[key] ??= [];
      if (!list.includes(v)) list.push(v);
    }
  }
  const schema = catalog.registry.schemas[catalog.registry.blocks[target]];
  const unknown = target && !schema;
  const invalidTarget = unknown && target.startsWith("minecraft:") && !catalog.registry.fallback;
  const invalidProperty = overrides && schema && Object.entries(overrides).find(([k, v]) =>
    !Array.isArray(schema[0][k]) || !schema[0][k].includes(v)
  );

  function change(fields: Partial<typeof blank>) {
    setDraft({ ...draft, ...fields });
    setError("");
    setConfirm(false);
    setResult(undefined);
    showPreview();
  }

  async function apply(operation: Operation) {
    if (disabled || busy || !filter || !overrides || !target || !matched) return;
    setBusy(true);
    onBusy(true);
    setError("");
    try {
      const response = await invoke<ResultInfo>("replace_schematic_blocks", {
        instancePath, relativePath: item.relativePath, revision: catalog.revision, operation,
        rule: { source, target, filter, overrides, inherit: draft.inherit },
      });
      if (response.saved) onSaved(response.saved);
      else {
        setResult(response);
        showPreview(response.preview ?? undefined);
      }
    } catch (reason) {
      setError(String(reason));
    } finally {
      setBusy(false);
      onBusy(false);
    }
  }

  return (
    <fieldset className="replace-form" disabled={busy || disabled}>
      <BlockList states={catalog.states} names={options.names} onPick={(source, filter) => change({ source, filter })} />
      <div className="replace-columns">
        <div>
          <BlockPicker label="源方块" value={draft.source} options={options.sources} names={options.sourceNames}
            onChange={source => change({ source, filter: "" })} />
          {draft.source && !states.length && <span role="status">投影中没有该方块</span>}
          <StateFields label="源属性限定" value={draft.filter} choices={available} empty="不限"
            onChange={filter => change({ filter })} />
        </div>
        <div>
          <BlockPicker label="目标方块" value={draft.target} options={options.targets} names={options.names}
            onChange={target => change({ target, overrides: "" })} />
          {invalidTarget ? <span role="alert">此版本没有该原版方块。</span>
            : unknown && <span role="status">无法验证此方块。跨类型替换仅写入手动指定的属性。</span>}
          <StateFields label="目标属性覆盖" value={draft.overrides} choices={schema?.[0]}
            empty={draft.inherit ? "继承或默认" : "默认"} onChange={overrides => change({ overrides })} />
          {invalidProperty && <span role="alert">目标不支持 {invalidProperty.join("=")}</span>}
        </div>
      </div>
      <label className="inherit-block">
        <input type="checkbox" checked={draft.inherit} onChange={e => change({ inherit: e.target.checked })} />
        继承源方块中目标也支持的属性
      </label>
      <small>方块数据 {catalog.registry.version}{catalog.registry.fallback && "（回退版本，请核对属性）"} · 包含全部区域</small>
      <div className="replace-actions">
        <button type="button" className="replace-primary" onClick={() => apply({ action: "preview" })}
          disabled={!matched || !target || !overrides || !!invalidTarget || !!invalidProperty}>预览替换</button>
        <button type="button" onClick={() => {
          change(blank);
          setCopy(item.name.slice(0, dot) + " - 替换");
        }}>重置</button>
        <span role="status">{busy ? "正在处理…" : "匹配 " + matched.toLocaleString() + " 个方块"}
          {!busy && result && "，实际变化 " + result.changed.toLocaleString() + " 个"}
        </span>
      </div>
      {result?.previewError && <span role="alert">无法显示三维预览。{result.previewError}</span>}
      {result && result.changed > 0 && (
        <div className="replace-save">
          {result.removedEntities > 0 && <strong role="alert">将删除 {result.removedEntities} 个方块实体的数据，包括其中的物品和自定义内容。</strong>}
          {result.removedTicks > 0 && <span>将移除 {result.removedTicks} 条相关计划刻。</span>}
          <div className="replace-actions">
            <label>副本名称<input value={copy} onChange={e => setCopy(e.target.value)} />{extension}</label>
            <button type="button" className="replace-primary" disabled={!copy.trim()}
              onClick={() => apply({ action: "saveAs", name: copy.trim() })}>另存为</button>
            <button type="button" onClick={() => setConfirm(true)}>覆盖原文件</button>
          </div>
          {confirm && <div className="replace-actions">
            <strong>确认覆盖 {item.name}？此操作无法撤销。</strong>
            <button type="button" onClick={() => setConfirm(false)}>取消</button>
            <button type="button" onClick={() => apply({ action: "overwrite" })}>确认覆盖</button>
          </div>}
        </div>
      )}
      {error && <span role="alert">{error}</span>}
    </fieldset>
  );
}

export default function SchematicEditor(props: Props) {
  const { item, instancePath } = props;
  const [started, setStarted] = useState(false);
  const [refresh, setRefresh] = useState(0);
  const [catalog, setCatalog] = useState<Catalog>();
  const [preview, setPreview] = useState<SchematicMesh>();
  const [error, setError] = useState("");
  const supported = /\.(litematic|schem|nbt)$/i.test(item.name);

  useEffect(() => {
    if (!started || !supported) return;
    let active = true;
    void invoke<Catalog>("schematic_block_catalog", { instancePath, relativePath: item.relativePath })
      .then(data => { if (active) setCatalog(data); })
      .catch(reason => { if (active) setError(String(reason)); });
    return () => { active = false; };
  }, [started, supported, refresh, instancePath, item.relativePath]);

  return (
    <>
      <SchematicPreview key={refresh} instancePath={instancePath} relativePath={item.relativePath} replacement={preview} />
      <details className="resource-preview block-replacement" onToggle={e => { if (e.currentTarget.open) setStarted(true); }}>
        <summary>方块替换</summary>
        {!supported ? <p className="resource-preview-controls">当前支持 .litematic、.schem 和单调色板结构 .nbt。</p> : (
          <>
            {catalog ? <ReplacementForm {...props} catalog={catalog} showPreview={setPreview} />
              : <p className="resource-preview-controls" role="status">{error || "正在读取方块列表…"}</p>}
            {(catalog || error) && <div className="resource-preview-controls">
              <button type="button" disabled={props.disabled} onClick={() => {
                setPreview(undefined);
                setError("");
                setCatalog(undefined);
                setRefresh(n => n + 1);
              }}>重新加载方块列表</button>
            </div>}
          </>
        )}
      </details>
    </>
  );
}
