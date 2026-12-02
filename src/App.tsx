import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { type CSSProperties, type KeyboardEvent, type PointerEvent, useRef, useState } from "react";
import "./App.css";

type Instance = {
  folder: string;
  saves?: string[] | null;
};

type SaveDetails = {
  name: string | null;
  version: string | null;
  dataVersion: number | null;
  gameMode: number | null;
  hardcore: boolean;
  lastPlayed: number | null;
};

type SelectedSave = {
  folder: string;
  details?: SaveDetails | null;
};

const gameModes = ["生存", "创造", "冒险", "旁观"];
const minListWidth = 25;
const maxListWidth = 75;
const dateTimeFormat = new Intl.DateTimeFormat("zh-CN", {
  dateStyle: "medium",
  timeStyle: "short",
});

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
      <dt>默认游戏模式</dt>
      <dd>{details.hardcore ? `${mode}（极限）` : mode}</dd>
      <dt>上次游玩</dt>
      <dd>{formatLastPlayed(details.lastPlayed)}</dd>
    </dl>
  );
}

function App() {
  const [instance, setInstance] = useState<Instance | null>(null);
  const [selectedSave, setSelectedSave] = useState<SelectedSave | null>(null);
  const [isChoosing, setIsChoosing] = useState(false);
  const [error, setError] = useState("");
  const [listWidth, setListWidth] = useState(40);
  const [isResizing, setIsResizing] = useState(false);
  const workspaceRef = useRef<HTMLDivElement>(null);
  const resizeOffset = useRef(0);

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
      setSelectedSave(null);
      let saves: string[] | null = null;
      try {
        saves = await invoke<string[]>("list_saves", { instancePath: selected });
      } catch (error) {
        console.error("Failed to read instance saves", error);
      }
      setInstance((current) => current?.folder === selected ? { folder: selected, saves } : current);
    } catch (error) {
      console.error("Failed to open the instance folder picker", error);
      setError("无法打开文件夹选择器，请重试。");
    } finally {
      setIsChoosing(false);
    }
  }

  function clearInstance() {
    setInstance(null);
    setSelectedSave(null);
  }

  async function selectSave(instancePath: string, folder: string) {
    const selection: SelectedSave = { folder };
    setSelectedSave(selection);

    let details: SaveDetails | null = null;
    try {
      details = await invoke<SaveDetails>("read_save_details", { instancePath, saveFolder: folder });
    } catch (error) {
      console.error("Failed to read save details", error);
    }
    setSelectedSave((current) => current === selection ? { folder, details } : current);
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
        <section className="saves" id="save-list-panel" aria-labelledby="saves-heading">
          <h2 id="saves-heading">存档</h2>
          <div className="panel-scroll" key={instance?.folder}>
            {error && <p role="alert">{error}</p>}
            {!instance ? (
              <p>请先选择游戏实例。</p>
            ) : instance.saves === undefined ? (
              <p role="status">正在读取存档…</p>
            ) : instance.saves === null ? (
              <p role="alert">无法读取存档目录。</p>
            ) : instance.saves.length === 0 ? (
              <p>该实例没有存档。</p>
            ) : (
              <ul>
                {instance.saves.map((save) => (
                  <li key={save}>
                    <button
                      type="button"
                      aria-pressed={selectedSave?.folder === save}
                      onClick={() => selectSave(instance.folder, save)}
                    >
                      {save}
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
          aria-label="调整存档列表宽度"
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
          <h2 id="save-details-heading">存档信息</h2>
          <div className="panel-scroll" key={selectedSave?.folder} tabIndex={selectedSave ? 0 : undefined}>
            {selectedSave ? (
              <>
                <p className="save-folder">{selectedSave.folder}</p>
                {selectedSave.details === undefined ? (
                  <p role="status">正在读取存档信息…</p>
                ) : selectedSave.details === null ? (
                  <p role="alert">无法读取该存档的 level.dat。</p>
                ) : (
                  <SaveInfo details={selectedSave.details} />
                )}
              </>
            ) : (
              <p>选择一个存档查看信息。</p>
            )}
          </div>
        </section>
      </div>
    </main>
  );
}

export default App;
