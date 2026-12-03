import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { type CSSProperties, type FormEvent, type KeyboardEvent, type PointerEvent, useEffect, useRef, useState } from "react";
import "./App.css";

type Instance = {
  folder: string;
};

const resourceLabels = { saves: "存档", mods: "模组", blueprints: "蓝图" };
type ResourceCategory = keyof typeof resourceLabels;
type ResourceFile = { name: string; relativePath: string; sizeBytes: number; disabled: boolean };
type SaveSummary = { name: string; worldName: string | null };
type Resource = (SaveSummary & { kind: "save" }) | (ResourceFile & { kind: "file" });

type SaveDetails = {
  name: string | null;
  version: string | null;
  dataVersion: number | null;
  gameMode: number | null;
  difficulty: string;
  hardcore: boolean;
  difficultyLocked: boolean;
  allowCommands: boolean;
  spawn: {
    dimension: string;
    pos: [number, number, number];
    pitch: number;
    yaw: number;
  };
  timeTicks: string;
  lastPlayed: number | null;
};

type SelectedResource = {
  item: Resource;
  details?: SaveDetails | null;
};

const gameModes = ["生存", "创造", "冒险", "旁观"];
const difficultyNames = new Map([
  ["peaceful", "和平"],
  ["easy", "简单"],
  ["normal", "普通"],
  ["hard", "困难"],
]);
const minListWidth = 25;
const maxListWidth = 75;
const dateTimeFormat = new Intl.DateTimeFormat("zh-CN", {
  dateStyle: "medium",
  timeStyle: "short",
});
const sizeFormat = new Intl.NumberFormat("zh-CN");

function resourceKey(resource: Resource) {
  return resource.kind === "save" ? resource.name : resource.relativePath;
}

function compareMods(left: Resource, right: Resource) {
  const leftDisabled = left.kind === "file" && left.disabled;
  const rightDisabled = right.kind === "file" && right.disabled;
  return Number(leftDisabled) - Number(rightDisabled) || left.name.localeCompare(right.name);
}

async function readResources(instancePath: string, category: ResourceCategory): Promise<Resource[]> {
  if (category === "saves") {
    const saves = await invoke<SaveSummary[]>("list_saves", { instancePath });
    return saves.map((save) => ({ ...save, kind: "save" }));
  }

  const files = await invoke<ResourceFile[]>("list_resource_files", { instancePath, kind: category });
  const items = files.map((file): Resource => ({ ...file, kind: "file" }));
  return category === "mods" ? items.sort(compareMods) : items;
}

function formatLastPlayed(timestamp: number | null) {
  if (timestamp === null || timestamp <= 0) {
    return "未知";
  }
  const date = new Date(timestamp);
  return Number.isNaN(date.getTime()) ? "未知" : dateTimeFormat.format(date);
}

function clampListWidth(width: number) {
  return Math.min(maxListWidth, Math.max(minListWidth, width));
}

function SaveInfo({ details }: { details: SaveDetails }) {
  const version = details.version || (details.dataVersion === null
    ? "未知"
    : `数据版本 ${details.dataVersion}`);
  const mode = details.gameMode === null ? "未知" : (gameModes[details.gameMode] ?? "未知");

  return (
    <dl className="save-fields">
      <dt>世界名称</dt>
      <dd>{details.name || "未知"}</dd>
      <dt>游戏版本</dt>
      <dd>{version}</dd>
      <dt>数据版本</dt>
      <dd>{details.dataVersion ?? -1}</dd>
      <dt>默认游戏模式</dt>
      <dd>{mode}</dd>
      <dt>难度</dt>
      <dd>{difficultyNames.get(details.difficulty) ?? details.difficulty}</dd>
      <dt>极限模式</dt>
      <dd>{details.hardcore ? "开启" : "关闭"}</dd>
      <dt>难度锁定</dt>
      <dd>{details.difficultyLocked ? "是" : "否"}</dd>
      <dt>允许命令</dt>
      <dd>{details.allowCommands ? "是" : "否"}</dd>
      <dt>出生点维度</dt>
      <dd>{details.spawn.dimension}</dd>
      <dt>出生点坐标</dt>
      <dd>{details.spawn.pos.join(", ")}</dd>
      <dt>出生点俯仰角</dt>
      <dd>{details.spawn.pitch}°</dd>
      <dt>出生点偏航角</dt>
      <dd>{details.spawn.yaw}°</dd>
      <dt>游戏时间</dt>
      <dd>{details.timeTicks} 刻</dd>
      <dt>上次游玩</dt>
      <dd>{formatLastPlayed(details.lastPlayed)}</dd>
    </dl>
  );
}

function RenameWorld({ name, onRename }: { name: string; onRename: (name: string) => Promise<void> }) {
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState("");
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (saving || !draft.trim()) return;
    setSaving(true);
    setError("");
    try {
      await onRename(draft);
      setEditing(false);
    } catch (error) {
      setError(String(error));
    } finally {
      setSaving(false);
    }
  }

  if (!editing) {
    return <button type="button" onClick={() => {
      setDraft(name);
      setError("");
      setEditing(true);
    }}>重命名世界</button>;
  }

  return (
    <div className="rename-world-box">
      <form className="rename-world" onSubmit={submit}>
        <label>
          新的世界名称
          <input value={draft} onChange={(event) => setDraft(event.target.value)} disabled={saving} required autoFocus />
        </label>
        <p>请先退出游戏中的这个世界。</p>
        {error && <p role="alert">{error}</p>}
        <button type="submit" disabled={saving || !draft.trim()}>{saving ? "正在保存…" : "保存名称"}</button>
        <button type="button" disabled={saving} onClick={() => setEditing(false)}>取消</button>
      </form>
    </div>
  );
}

function ModToggle({ disabled, onToggle }: { disabled: boolean; onToggle: () => Promise<void> }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  async function toggle() {
    setBusy(true);
    setError("");
    try {
      await onToggle();
    } catch (error) {
      setError(String(error));
    } finally {
      setBusy(false);
    }
  }

  return (
    <>
      <button type="button" onClick={toggle} disabled={busy}>
        {busy ? "正在切换…" : disabled ? "启用模组" : "禁用模组"}
      </button>
      {error && <p role="alert">{error}</p>}
    </>
  );
}

function ResourceInfo({ selection, onRename, onToggleMod }: {
  selection: SelectedResource;
  onRename: (name: string) => Promise<void>;
  onToggleMod?: () => Promise<void>;
}) {
  const { item, details } = selection;
  if (item.kind === "file") {
    return (
      <>
        {onToggleMod && <ModToggle disabled={item.disabled} onToggle={onToggleMod} />}
        <dl className="save-fields">
          <dt>相对路径</dt>
          <dd>{item.relativePath}</dd>
          <dt>文件大小</dt>
          <dd>{sizeFormat.format(item.sizeBytes)} 字节</dd>
        </dl>
      </>
    );
  }
  if (details === undefined) {
    return <p role="status">正在读取存档信息…</p>;
  }
  if (details === null) {
    return <p role="alert">无法读取该存档的 level.dat。</p>;
  }
  return (
    <>
      <RenameWorld name={details.name ?? item.name} onRename={onRename} />
      <SaveInfo details={details} />
    </>
  );
}

function App() {
  const [instance, setInstance] = useState<Instance | null>(null);
  const [category, setCategory] = useState<ResourceCategory>("saves");
  const [resources, setResources] = useState<Resource[] | null>();
  const [selection, setSelection] = useState<SelectedResource | null>(null);
  const [isChoosing, setIsChoosing] = useState(false);
  const [error, setError] = useState("");
  const [listWidth, setListWidth] = useState(40);
  const [isResizing, setIsResizing] = useState(false);
  const workspaceRef = useRef<HTMLDivElement>(null);
  const resizeOffset = useRef(0);
  const resourceLabel = resourceLabels[category];

  useEffect(() => {
    if (!instance) {
      return;
    }

    let active = true;
    readResources(instance.folder, category)
      .then((items) => {
        if (active) setResources(items);
      })
      .catch((error) => {
        if (active) {
          console.error("Failed to read instance resources", error);
          setResources(null);
        }
      });

    return () => { active = false; };
  }, [instance, category]);

  function resetResources() {
    setResources(undefined);
    setSelection(null);
  }

  async function chooseInstance() {
    setIsChoosing(true);
    setError("");

    try {
      const selected = await open({
        title: "选择游戏实例文件夹",
        directory: true,
      });

      if (!selected) {
        return;
      }

      setInstance({ folder: selected });
      resetResources();
    } catch (error) {
      console.error("Failed to open the instance folder picker", error);
      setError("无法打开文件夹选择器，请重试。");
    } finally {
      setIsChoosing(false);
    }
  }

  function clearInstance() {
    setInstance(null);
    resetResources();
  }

  async function selectResource(instancePath: string, item: Resource) {
    const nextSelection: SelectedResource = { item };
    setSelection(nextSelection);
    if (item.kind === "file") {
      return;
    }

    let details: SaveDetails | null = null;
    try {
      details = await invoke<SaveDetails>("read_save_details", { instancePath, saveFolder: item.name });
    } catch (error) {
      console.error("Failed to read save details", error);
    }
    setSelection((current) => current === nextSelection ? { item, details } : current);
  }

  async function renameWorld(name: string) {
    if (!instance || selection?.item.kind !== "save") return;
    const item = selection.item;
    const renamed = await invoke<string>("rename_world", {
      instancePath: instance.folder,
      saveFolder: item.name,
      name,
    });
    const updatedItem = { ...item, worldName: renamed };
    setResources((current) => current?.map((resource) => resource === item ? updatedItem : resource) ?? current);
    setSelection((current) => current?.item === item && current.details
      ? { item: updatedItem, details: { ...current.details, name: renamed } }
      : current);
  }

  async function toggleMod() {
    if (!instance || category !== "mods" || selection?.item.kind !== "file") return;
    const item = selection.item;
    const updated = await invoke<ResourceFile>("set_mod_disabled", {
      instancePath: instance.folder,
      name: item.name,
      disabled: !item.disabled,
    });
    const updatedItem: Resource = { ...updated, kind: "file" };
    setResources((current) => current?.includes(item)
      ? current.map((resource) => resource === item ? updatedItem : resource).sort(compareMods)
      : current);
    setSelection((current) => current?.item === item ? { item: updatedItem } : current);
  }

  function startResize(event: PointerEvent<HTMLDivElement>) {
    if (!event.isPrimary || event.button !== 0) {
      return;
    }

    const divider = event.currentTarget;
    resizeOffset.current = event.clientX - divider.getBoundingClientRect().left;
    divider.setPointerCapture(event.pointerId);
    setIsResizing(true);
  }

  function resizeFromPointer(event: PointerEvent<HTMLDivElement>) {
    if (!event.currentTarget.hasPointerCapture(event.pointerId) || !workspaceRef.current) {
      return;
    }

    const workspace = workspaceRef.current.getBoundingClientRect();
    const listPixels = event.clientX - workspace.left - resizeOffset.current;
    setListWidth(clampListWidth((listPixels / workspace.width) * 100));
  }

  function resizeFromKeyboard(event: KeyboardEvent<HTMLDivElement>) {
    switch (event.key) {
      case "ArrowLeft":
        setListWidth((width) => clampListWidth(width - 2));
        break;
      case "ArrowRight":
        setListWidth((width) => clampListWidth(width + 2));
        break;
      case "Home":
        setListWidth(minListWidth);
        break;
      case "End":
        setListWidth(maxListWidth);
        break;
      default:
        return;
    }
    event.preventDefault();
  }

  return (
    <main className="app">
      <header className="instance-bar">
        <h1>已选游戏实例</h1>
        <button type="button" onClick={chooseInstance} disabled={isChoosing}>
          选择游戏实例文件夹
        </button>
        {instance && (
          <>
            <span className="instance-path" title={instance.folder}>{instance.folder}</span>
            <button type="button" onClick={clearInstance}>
              取消选择
            </button>
          </>
        )}
      </header>
      <hr className="section-divider" />

      <div
        className="save-workspace"
        ref={workspaceRef}
        style={{ "--save-list-width": `${listWidth}%` } as CSSProperties}
        data-resizing={isResizing || undefined}
      >
        <section className="saves" id="save-list-panel" aria-label="资源列表">
          <div className="resource-picker">
            <select
              className="resource-category"
              aria-label="资源类型"
              value={category}
              onChange={(event) => {
                setCategory(event.target.value as ResourceCategory);
                resetResources();
              }}
            >
              {Object.entries(resourceLabels).map(([value, label]) => (
                <option key={value} value={value}>{label}</option>
              ))}
            </select>
          </div>
          <div className="panel-scroll" key={JSON.stringify([instance?.folder, category])}>
            {error && <p role="alert">{error}</p>}
            {!instance ? (
              <p>请先选择游戏实例。</p>
            ) : resources === undefined ? (
              <p role="status">正在读取{resourceLabel}…</p>
            ) : resources === null ? (
              <p role="alert">无法读取{resourceLabel}目录。</p>
            ) : resources.length === 0 ? (
              <p>该实例没有{resourceLabel}。</p>
            ) : (
              <ul>
                {resources.map((item) => (
                  <li key={resourceKey(item)}>
                    <button
                      type="button"
                      aria-pressed={selection?.item === item}
                      className={item.kind === "file" && item.disabled ? "mod-disabled" : undefined}
                      title={item.kind === "file" ? item.relativePath : undefined}
                      onClick={() => selectResource(instance.folder, item)}
                    >
                      {item.name}
                      {item.kind === "save" && item.worldName && (
                        <span className="world-name">{item.worldName}</span>
                      )}
                      {item.kind === "file" && item.disabled && (
                        <span className="mod-status">已禁用</span>
                      )}
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </div>
        </section>

        <div
          className="panel-divider"
          role="separator"
          aria-label="调整资源列表宽度"
          aria-orientation="vertical"
          aria-controls="save-list-panel"
          aria-valuemin={minListWidth}
          aria-valuemax={maxListWidth}
          aria-valuenow={Math.round(listWidth)}
          tabIndex={0}
          onPointerDown={startResize}
          onPointerMove={resizeFromPointer}
          onLostPointerCapture={() => setIsResizing(false)}
          onKeyDown={resizeFromKeyboard}
        />

        <section className="save-details" aria-labelledby="save-details-heading">
          <h2 id="save-details-heading">{resourceLabel}信息</h2>
          <div className="panel-scroll" key={selection ? resourceKey(selection.item) : undefined} tabIndex={selection ? 0 : undefined}>
            {selection ? (
              <>
                <p className="save-folder">{selection.item.name}</p>
                <ResourceInfo selection={selection} onRename={renameWorld} onToggleMod={category === "mods" ? toggleMod : undefined} />
              </>
            ) : (
              <p>选择一个{resourceLabel}查看信息。</p>
            )}
          </div>
        </section>
      </div>
    </main>
  );
}

export default App;
