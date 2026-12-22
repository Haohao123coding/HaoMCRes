import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";

type GameLogPage = {
  text: string;
  nextOffset: number | null;
};

export default function GameLogPreview({ instancePath, relativePath }: {
  instancePath: string;
  relativePath: string;
}) {
  const [offsets, setOffsets] = useState([0]);
  const [page, setPage] = useState<GameLogPage | null>();
  const offset = offsets[offsets.length - 1];

  useEffect(() => {
    let active = true;
    invoke<GameLogPage>("read_game_log_page", { instancePath, relativePath, offset })
      .then((result) => { if (active) setPage(result); })
      .catch((error) => {
        if (active) {
          console.error("Failed to read game log page", error);
          setPage(null);
        }
      });
    return () => { active = false; };
  }, [instancePath, relativePath, offset]);

  function changePage(nextOffsets: number[]) {
    setPage(undefined);
    setOffsets(nextOffsets);
  }

  const nextOffset = page?.nextOffset;
  return (
    <section aria-label="日志内容">
      {(offsets.length > 1 || nextOffset != null) && (
        <nav className="game-log-controls" aria-label="日志分页">
          <button type="button" disabled={offsets.length === 1 || page === undefined}
            onClick={() => changePage(offsets.slice(0, -1))}>
            上一页
          </button>
          <span>第 {offsets.length} 页</span>
          <button type="button" disabled={nextOffset == null}
            onClick={() => { if (nextOffset != null) changePage([...offsets, nextOffset]); }}>
            下一页
          </button>
        </nav>
      )}
      {page === undefined && <p role="status">正在读取日志…</p>}
      {page === null && <p role="alert">无法读取该日志文件。</p>}
      {page?.text === "" && <p>没有可显示的日志内容。</p>}
      {page?.text && <pre className="game-log-text panel-scroll" tabIndex={0}>{page.text}</pre>}
    </section>
  );
}
