import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { useState } from "react";
import "./App.css";

type Instance = {
  folder: string;
  saves?: string[] | null;
};

function App() {
  const [instance, setInstance] = useState<Instance | null>(null);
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
            <button type="button" onClick={() => setInstance(null)}>
              取消选择
            </button>
          </>
        )}
      </header>
      <hr className="section-divider" />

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
            {instance.saves.map((save) => <li key={save}>{save}</li>)}
          </ul>
        )}
      </section>
    </main>
  );
}

export default App;
