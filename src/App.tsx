import { open } from "@tauri-apps/plugin-dialog";
import { useState } from "react";
import "./App.css";

function App() {
  const [folders, setFolders] = useState<string[]>([]);
  const [isChoosing, setIsChoosing] = useState(false);
  const [error, setError] = useState("");

  async function chooseFolders() {
    setIsChoosing(true);
    setError("");

    try {
      const selected = await open({
        title: "选择游戏实例文件夹",
        directory: true,
        multiple: true,
      });

      if (selected?.length) {
        setFolders((current) => [...new Set([...current, ...selected])]);
      }
    } catch (error) {
      console.error("Failed to open the instance folder picker", error);
      setError("无法打开文件夹选择器，请重试。");
    } finally {
      setIsChoosing(false);
    }
  }

  return (
    <main>
      <h1>HaoMCRes</h1>
      <button type="button" onClick={chooseFolders} disabled={isChoosing}>
        选择游戏实例文件夹
      </button>
      {error && <p role="alert">{error}</p>}

      <section className="instances" aria-labelledby="instances-heading">
        <h2 id="instances-heading">已选游戏实例</h2>
        {folders.length === 0 ? (
          <p>尚未选择文件夹。</p>
        ) : (
          <ul>
            {folders.map((folder) => (
              <li key={folder}>
                <span>{folder}</span>
                <button
                  type="button"
                  aria-label={`取消选择 ${folder}`}
                  onClick={() => setFolders((current) => current.filter((path) => path !== folder))}
                >
                  取消选择
                </button>
              </li>
            ))}
          </ul>
        )}
      </section>
    </main>
  );
}

export default App;
