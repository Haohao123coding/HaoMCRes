import { invoke } from "@tauri-apps/api/core";
import { useEffect, useMemo, useRef, useState, type FormEvent, type KeyboardEvent, type PointerEvent } from "react";
import { biomeColor, predictedBiomeName } from "./mapBiomeColors";
import SaveMapTerrain, { type HeightRange, type MapDisplayMode, type TerrainSlopeMode } from "./SaveMapTerrain";
import SeedMapControls, { useSeedVersion } from "./SeedMapControls";
import { chunkSide, predictionSamples, type MapChunk, useMapChunks } from "./useMapChunks";

type MapPoint = { x: number; z: number };

const defaultHeightRange = { min: 0, max: 256 };
const initialBlockSize = 16;
const minBlockSize = 0.5;
const minPredictionBlockSize = 1 / 128;
const maxBlockSize = 128;
const coordinateLimit = 30_000_000;
const maxLoadingIndicators = 32;
const dimensionNames = new Map([
  ["minecraft:overworld", "主世界"],
  ["minecraft:the_nether", "下界"],
  ["minecraft:the_end", "末地"],
]);
const keyboardSteps = new Map<string, MapPoint>([
  ["ArrowLeft", { x: -1, z: 0 }],
  ["ArrowRight", { x: 1, z: 0 }],
  ["ArrowUp", { x: 0, z: -1 }],
  ["ArrowDown", { x: 0, z: 1 }],
]);

function BiomeHeightControls({ value, onApply }: {
  value: number | null;
  onApply: (y: number | null) => void;
}) {
  const [fixed, setFixed] = useState(value !== null);
  const [draft, setDraft] = useState(String(value ?? 64));

  return (
    <form className="save-map-biome-height" onSubmit={(event) => {
      event.preventDefault();
      if (fixed) onApply(Number(draft));
    }}>
      <label>
        高度
        <select value={fixed ? "fixed" : "surface"} onChange={(event) => {
          const useFixed = event.currentTarget.value === "fixed";
          setFixed(useFixed);
          if (!useFixed) onApply(null);
        }}>
          <option value="surface">高度图</option>
          <option value="fixed">指定高度</option>
        </select>
      </label>
      {fixed && (
        <>
          <label>
            Y
            <input type="number" required min={-2048} max={2047} step={1}
              value={draft} onChange={(event) => setDraft(event.currentTarget.value)} />
          </label>
          <button type="submit">应用</button>
        </>
      )}
    </form>
  );
}

function HeightRangeControls({ range, onApply }: {
  range: HeightRange;
  onApply: (range: HeightRange) => void;
}) {
  const [{ min, max, error }, setFields] = useState({
    min: String(range.min), max: String(range.max), error: "",
  });

  function applyRange() {
    const low = Number(min);
    const high = Number(max);
    const error = !min || !max || !Number.isSafeInteger(low) || !Number.isSafeInteger(high)
      ? "上下限需填写整数"
      : low >= high ? "下限必须小于上限" : "";
    setFields({ min, max, error });
    if (!error && (low !== range.min || high !== range.max)) onApply({ min: low, max: high });
  }

  function resetRange() {
    setFields({ min: String(defaultHeightRange.min), max: String(defaultHeightRange.max), error: "" });
    onApply(defaultHeightRange);
  }

  return (
    <div className="resource-preview-controls save-map-height-range" role="group" aria-label="地形高度范围">
      <label>
        下限
        <input type="number" value={min} onChange={(event) => setFields({ min: event.currentTarget.value, max, error: "" })} />
      </label>
      <span className="save-map-height-scale" aria-hidden="true" />
      <label>
        上限
        <input type="number" value={max} onChange={(event) => setFields({ min, max: event.currentTarget.value, error: "" })} />
      </label>
      <div className="save-map-height-actions">
        <button type="button" onClick={applyRange}>应用</button>
        <button type="button" title="重置地形高度范围" onClick={resetRange}>重置</button>
      </div>
      {error && <span role="alert">{error}</span>}
    </div>
  );
}

export default function SaveMap({
  spawnX = 0, spawnZ = 0, spawnDimension = "minecraft:overworld", instancePath, saveFolder,
  seed, version, biomeNames, clientJarPath, open, onOpenChange,
}: {
  spawnX?: number;
  spawnZ?: number;
  spawnDimension?: string;
  instancePath: string;
  saveFolder?: string;
  seed?: string | null;
  version?: string | null;
  biomeNames?: Readonly<Record<string, string>>;
  clientJarPath?: string | null;
  open: boolean;
  onOpenChange?: (open: boolean) => void;
}) {
  const standalone = saveFolder === undefined;
  const [{ blockSize, offset, dimension }, setView] = useState({
    blockSize: standalone ? 1 : initialBlockSize,
    offset: { x: 0, z: 0 },
    dimension: spawnDimension,
  });
  const [dimensions, setDimensions] = useState(() => [...dimensionNames.keys()]);
  const [dimensionError, setDimensionError] = useState(false);
  const [displayMode, setDisplayMode] = useState<MapDisplayMode>(standalone ? "prediction" : "blocks");
  const predicting = displayMode === "prediction";
  const [manualSeed, setManualSeed] = useState("");
  const predictionSeed = standalone ? manualSeed : seed ?? null;
  const [predictionVersion, setPredictionVersion] = useSeedVersion(instancePath, version);
  const [predictionY, setPredictionY] = useState<number | null>(null);
  const predictionScale = blockSize >= 1 / 4 ? 4 : blockSize >= 1 / 16 ? 16 : blockSize >= 1 / 64 ? 64 : 256;
  const prediction = useMemo(() => predicting && predictionSeed && predictionVersion && dimensionNames.has(dimension)
    ? { seed: predictionSeed, version: predictionVersion, y: predictionY, scale: predictionScale }
    : null, [predicting, predictionSeed, predictionVersion, predictionY, predictionScale, dimension]);
  const [showSlimeChunks, setShowSlimeChunks] = useState(false);
  const [heightRange, setHeightRange] = useState(defaultHeightRange);
  const [fixedBiomeY, setFixedBiomeY] = useState<number | null>(null);
  const terrainSlope = useState<TerrainSlopeMode>(2);
  const biomeSlope = useState<TerrainSlopeMode>(0);
  const [slopeMode, setSlopeMode] = displayMode === "biomes" ? biomeSlope : terrainSlope;
  const [pointer, setPointer] = useState<MapPoint | null>(null);
  const [copyStatus, setCopyStatus] = useState("");
  const [size, setSize] = useState({ width: 0, height: 0 });
  const preview = useRef<HTMLDivElement>(null);
  const drag = useRef<{ id: number; start: MapPoint; offset: MapPoint } | null>(null);

  useEffect(() => {
    if (!open || saveFolder === undefined) return;

    let active = true;
    void invoke<string[]>("list_map_dimensions", { instancePath, saveFolder }).then((ids) => {
      if (!active) return;
      setDimensions(ids);
      setDimensionError(false);
    }).catch(() => {
      if (active) setDimensionError(true);
    });
    return () => { active = false; };
  }, [instancePath, saveFolder, open]);

  useEffect(() => {
    const element = preview.current;
    if (!element) return;

    const observer = new ResizeObserver(([entry]) => {
      const { width, height } = entry.contentRect;
      setSize({ width, height });
    });
    observer.observe(element);
    return () => observer.disconnect();
  }, []);

  useEffect(() => {
    const element = preview.current;
    if (!element) return;

    function zoom(event: WheelEvent) {
      if (!event.deltaY) return;

      event.preventDefault();
      if (drag.current) return;

      const bounds = (event.currentTarget as HTMLDivElement).getBoundingClientRect();
      const anchor = {
        x: event.clientX - bounds.left - bounds.width / 2,
        z: event.clientY - bounds.top - bounds.height / 2,
      };
      const units = event.deltaMode === WheelEvent.DOM_DELTA_LINE ? 16
        : event.deltaMode === WheelEvent.DOM_DELTA_PAGE ? bounds.height : 1;
      const factor = Math.exp(-event.deltaY * units * 0.002);

      setPointer(anchor);
      setView((current) => {
        const minimum = predicting ? minPredictionBlockSize : minBlockSize;
        const size = Math.min(maxBlockSize, Math.max(minimum, current.blockSize * factor));
        if (size === current.blockSize) return current;

        const scale = size / current.blockSize;
        return {
          ...current,
          blockSize: size,
          offset: {
            x: anchor.x + (current.offset.x - anchor.x) * scale,
            z: anchor.z + (current.offset.z - anchor.z) * scale,
          },
        };
      });
    }

    element.addEventListener("wheel", zoom, { passive: false });
    return () => element.removeEventListener("wheel", zoom);
  }, [predicting]);

  function changeDisplayMode(mode: MapDisplayMode) {
    // Keep the center fixed and bound the number of MCA chunks requested.
    if (mode !== "prediction" && blockSize < minBlockSize) {
      const scale = minBlockSize / blockSize;
      setView({ blockSize: minBlockSize, dimension, offset: { x: offset.x * scale, z: offset.z * scale } });
    }
    setDisplayMode(mode);
  }

  function movePointer(event: PointerEvent<HTMLDivElement>) {
    if (!event.isPrimary) return;

    const { clientX, clientY, currentTarget } = event;
    const activeDrag = drag.current;
    if (activeDrag?.id === event.pointerId) {
      setView((current) => ({
        ...current,
        offset: {
          x: activeDrag.offset.x + clientX - activeDrag.start.x,
          z: activeDrag.offset.z + clientY - activeDrag.start.z,
        },
      }));
    }

    const bounds = currentTarget.getBoundingClientRect();
    const x = clientX - bounds.left;
    const z = clientY - bounds.top;
    setPointer(x >= 0 && x < bounds.width && z >= 0 && z < bounds.height
      ? { x: x - bounds.width / 2, z: z - bounds.height / 2 }
      : null);
  }

  function startDrag(event: PointerEvent<HTMLDivElement>) {
    if (!event.isPrimary || event.button !== 0 || drag.current) return;

    event.currentTarget.setPointerCapture(event.pointerId);
    drag.current = {
      id: event.pointerId,
      start: { x: event.clientX, z: event.clientY },
      offset,
    };
    movePointer(event);
  }

  function endDrag(event: PointerEvent<HTMLDivElement>) {
    if (drag.current?.id !== event.pointerId) return;

    if (event.type === "pointerup") movePointer(event);
    drag.current = null;
    if (event.type !== "pointerup" || event.pointerType !== "mouse") setPointer(null);
  }

  function panWithKeyboard(event: KeyboardEvent<HTMLDivElement>) {
    const step = keyboardSteps.get(event.key);
    if (!step) return;

    event.preventDefault();
    setPointer(null);
    setView((current) => ({
      ...current,
      offset: {
        x: current.offset.x - step.x * current.blockSize,
        z: current.offset.z - step.z * current.blockSize,
      },
    }));
  }

  function centerOn(x: number, z: number, targetDimension = dimension) {
    setPointer(null);
    setCopyStatus("");
    setView((current) => ({
      ...current,
      dimension: targetDimension,
      offset: {
        x: (spawnX - x) * current.blockSize,
        z: (spawnZ - z) * current.blockSize,
      },
    }));
  }

  function jumpToCoordinates(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const fields = new FormData(event.currentTarget);
    centerOn(Number(fields.get("x")), Number(fields.get("z")));
  }

  async function copyCoordinates() {
    const coordinates = `${Math.floor(worldX)} ${Math.floor(worldZ)}`;
    setPointer(null);
    try {
      await navigator.clipboard.writeText(coordinates);
      setCopyStatus(`已复制 ${coordinates}`);
    } catch {
      setCopyStatus("复制坐标失败");
    }
  }

  const halfBlock = blockSize / 2;
  const worldX = spawnX + (halfBlock - offset.x) / blockSize;
  const worldZ = spawnZ + (halfBlock - offset.z) / blockSize;
  const x = Math.floor(worldX + (pointer?.x ?? 0) / blockSize);
  const z = Math.floor(worldZ + (pointer?.z ?? 0) / blockSize);
  const tileSide = predicting ? predictionSamples * predictionScale : chunkSide;
  const minX = Math.floor((worldX - size.width / (2 * blockSize)) / tileSide);
  const maxX = Math.ceil((worldX + size.width / (2 * blockSize)) / tileSide) - 1;
  const minZ = Math.floor((worldZ - size.height / (2 * blockSize)) / tileSide);
  const maxZ = Math.ceil((worldZ + size.height / (2 * blockSize)) / tileSide) - 1;
  const visibleChunks = useMemo(() => {
    if (size.width === 0 || size.height === 0) return [];
    const tiles: MapChunk[] = [];
    for (let z = minZ; z <= maxZ; z++) {
      for (let x = minX; x <= maxX; x++) {
        if (predicting && (x * tileSide > coordinateLimit || (x + 1) * tileSide < -coordinateLimit
          || z * tileSide > coordinateLimit || (z + 1) * tileSide < -coordinateLimit)) continue;
        tiles.push({ x, z, key: `${x},${z}` });
      }
    }
    const centerX = (minX + maxX) / 2;
    const centerZ = (minZ + maxZ) / 2;
    const distance = (chunk: MapChunk) => (chunk.x - centerX) ** 2 + (chunk.z - centerZ) ** 2;
    return tiles.sort((left, right) => distance(left) - distance(right));
  }, [size.width, size.height, minX, maxX, minZ, maxZ, predicting, tileSide]);
  const sampleStep = predicting ? predictionScale : blockSize < 2 ? 2 : 1;
  const compactTiles = tileSide * blockSize < 24;
  const biomeY = displayMode === "biomes" ? fixedBiomeY : null;
  const canRender = open && (!predicting || !!prediction);
  const mapChunks = useMapChunks(instancePath, saveFolder ?? "", dimension, sampleStep, canRender,
    visibleChunks, clientJarPath, biomeY, prediction);
  const slimeUnavailable = useMemo(() => {
    if (dimension !== "minecraft:overworld") return "仅主世界可用";
    for (const tile of mapChunks.values()) {
      if (tile && tile !== "error") return tile.slimeChunk === null ? "无法读取世界种子" : "";
    }
    return "";
  }, [dimension, mapChunks]);
  const chunkX = Math.floor(x / tileSide);
  const chunkZ = Math.floor(z / tileSide);
  const chunkKey = `${chunkX},${chunkZ}`;
  const chunk = canRender ? mapChunks.get(chunkKey) : null;
  const localX = x - chunkX * tileSide;
  const localZ = z - chunkZ * tileSide;
  const surface = chunk && chunk !== "error" ? chunk : null;
  const sampleSide = surface ? Math.sqrt(surface.biomes.length) : tileSide;
  const blocksPerSample = tileSide / sampleSide;
  const sample = Math.floor(localZ / blocksPerSample) * sampleSide + Math.floor(localX / blocksPerSample);
  const biome = surface?.biomes[sample];
  const y = predicting ? predictionY : biomeY ?? surface?.surfaceHeights[sample];
  const sampleOffset = Math.floor(blocksPerSample / 2);
  const approximateY = !predicting && biomeY === null
    && (localX % blocksPerSample !== sampleOffset || localZ % blocksPerSample !== sampleOffset);
  const biomeName = biome && (biomeNames?.[`biome.${biome.replace(/[:/]/g, ".")}`]
    || (predicting ? predictedBiomeName(biome) : biome));
  const dimensionOptions = new Set([...dimensions, spawnDimension, dimension]);
  let loadingIndicators = 0;

  const seedControls = predicting && (
    <SeedMapControls seed={predictionSeed} onGenerate={standalone ? setManualSeed : undefined}
      version={predictionVersion} onVersionChange={setPredictionVersion}
      y={predictionY} onHeightChange={setPredictionY} />
  );
  const content = (
    <>
      {standalone && seedControls}
      <form className="resource-preview-controls" onSubmit={jumpToCoordinates}>
        <label>
          维度
          <select
            value={dimension}
            onChange={(event) => {
              const target = event.currentTarget.value;
              if (target === spawnDimension) centerOn(spawnX, spawnZ, target);
              else centerOn(0, 0, target);
            }}
          >
            {[...dimensionOptions].map((id) => (
              <option key={id} value={id}>{dimensionNames.get(id) ?? id}</option>
            ))}
          </select>
        </label>
        {!standalone && <label>
          模式
          <select value={displayMode} onChange={(event) => changeDisplayMode(event.currentTarget.value as MapDisplayMode)}>
            <option value="blocks">方块</option>
            <option value="height">地形高度</option>
            <option value="biomes">生物群系（存档）</option>
            <option value="prediction">生物群系（种子）</option>
          </select>
        </label>}
        {!predicting && <label>
          地形坡度
          <select value={slopeMode} onChange={(event) => setSlopeMode(Number(event.currentTarget.value) as TerrainSlopeMode)}>
            <option value={0}>Off</option>
            <option value={1}>2D</option>
            <option value={2}>3D</option>
          </select>
        </label>}
        <label>
          X
          <input name="x" type="number" required min={-coordinateLimit} max={coordinateLimit} />
        </label>
        <label>
          Z
          <input name="z" type="number" required min={-coordinateLimit} max={coordinateLimit} />
        </label>
        <button type="submit">跳转</button>
        <button type="button" onClick={() => centerOn(spawnX, spawnZ, standalone ? dimension : spawnDimension)}>
          {standalone ? "回原点" : "回出生点"}
        </button>
        <button type="button" title="复制地图中心的 X Z 坐标" onClick={copyCoordinates}>复制坐标</button>
        <span role="status">{copyStatus}</span>
        {dimensionError && <span role="status">无法读取存档维度列表</span>}
      </form>
      {!standalone && seedControls}
      {predicting ? (
        <div className="resource-preview-controls seed-map-note">
          {!dimensionNames.has(dimension) ? "种子预测仅支持主世界、下界和末地"
            : !standalone && !seed ? "无法读取存档种子"
            : !predictionVersion ? "无法识别存档版本，请手动选择"
            : `按原版默认世界生成规则预测，每格 ${predictionScale}×${predictionScale} 方块`}
        </div>
      ) : displayMode === "height" ? (
        <HeightRangeControls range={heightRange} onApply={setHeightRange} />
      ) : (
        <div className="resource-preview-controls">
          {displayMode === "biomes" && <BiomeHeightControls value={fixedBiomeY} onApply={setFixedBiomeY} />}
          <label>
            <input
              type="checkbox"
              checked={showSlimeChunks && !slimeUnavailable}
              disabled={!!slimeUnavailable}
              onChange={(event) => setShowSlimeChunks(event.currentTarget.checked)}
            />
            显示史莱姆区块
          </label>
          {slimeUnavailable && <span role="status">{slimeUnavailable}</span>}
        </div>
      )}
      <div
        ref={preview}
        data-empty={standalone && !predictionSeed || undefined}
        className="resource-preview-viewport"
        role="group"
        aria-label="地图，可拖动或用方向键移动，用滚轮缩放"
        tabIndex={0}
        onPointerDown={startDrag}
        onPointerMove={movePointer}
        onPointerUp={endDrag}
        onPointerCancel={endDrag}
        onLostPointerCapture={endDrag}
        onPointerLeave={() => setPointer(null)}
        onKeyDown={panWithKeyboard}
      >
        {canRender && (
          <SaveMapTerrain
            width={size.width}
            height={size.height}
            blockSize={blockSize}
            tileSide={tileSide}
            worldX={worldX}
            worldZ={worldZ}
            chunks={mapChunks}
            displayMode={displayMode}
            heightRange={heightRange}
            showSlimeChunks={!predicting && displayMode !== "height" && showSlimeChunks && !slimeUnavailable}
            slopeMode={predicting ? 0 : slopeMode}
          />
        )}
        {canRender && (
          <div className="save-map-tile-status-layer" data-compact={compactTiles || undefined} aria-hidden="true">
            {visibleChunks.map((tile) => {
              const result = mapChunks.get(tile.key);
              if (result !== undefined && result !== "error") return null;
              if (result === undefined) {
                if (compactTiles || loadingIndicators >= maxLoadingIndicators) return null;
                loadingIndicators++;
              }

              return (
                <span
                  className={result === "error" ? "save-map-tile-status error" : "save-map-tile-status loading"}
                  key={tile.key}
                  style={{
                    left: `calc(50% + ${((tile.x + 0.5) * tileSide - worldX) * blockSize}px)`,
                    top: `calc(50% + ${((tile.z + 0.5) * tileSide - worldZ) * blockSize}px)`,
                  }}
                >
                  {result === "error" ? "×" : null}
                </span>
              );
            })}
          </div>
        )}
        <div className="resource-preview-readout">
          {canRender && <span>X: {x}{y != null ? `　Y: ${approximateY ? "≈" : ""}${y}` : predicting ? "　地表" : ""}　Z: {z}</span>}
          {biomeName && (
            <span>
              {(displayMode === "biomes" || predicting) && biome && (
                <span
                  className="save-map-biome-color"
                  aria-hidden="true"
                  style={{ backgroundColor: `#${biomeColor(biome).toString(16).padStart(6, "0")}` }}
                />
              )}
              {biomeName}
            </span>
          )}
          {biomeY !== null && surface && !biome && <span>该高度无生物群系数据</span>}
          {chunk === "error" && <span>{predicting ? "生物群系预测失败" : "区块读取失败"}</span>}
          {standalone && !predictionSeed && <span>输入种子，或点击「随机」生成地图</span>}
        </div>
      </div>
    </>
  );
  return standalone ? <div className="seed-map">{content}</div> : (
    <details className="resource-preview" onToggle={(event) => onOpenChange?.(event.currentTarget.open)}>
      <summary>存档地图</summary>
      {content}
    </details>
  );
}
