import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { useState } from "react";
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

  return (
    <main>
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

      <div className="save-workspace">
        <section className="saves" aria-labelledby="saves-heading">
          {error && <p role="alert">{error}</p>}
          <h2 id="saves-heading">存档</h2>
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
        </section>

        <section className="save-details" aria-labelledby="save-details-heading">
          <h2 id="save-details-heading">存档信息</h2>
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
        </section>
      </div>
    </main>
  );
}

export default App;
