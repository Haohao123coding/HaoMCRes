import { invoke } from "@tauri-apps/api/core";
import { useEffect, useRef, useState, type KeyboardEvent, type PointerEvent } from "react";

type MapPoint = { x: number; z: number };

const initialBlockSize = 16;
const minBlockSize = 2;
const maxBlockSize = 128;
const chunkSide = 16;
const maxCachedChunks = 64;
const keyboardSteps = new Map<string, MapPoint>([
  ["ArrowLeft", { x: -1, z: 0 }],
  ["ArrowRight", { x: 1, z: 0 }],
  ["ArrowUp", { x: 0, z: -1 }],
  ["ArrowDown", { x: 0, z: 1 }],
]);

export default function SaveMap({ spawnX, spawnZ, instancePath, saveFolder, biomeNames, open, onOpenChange }: {
  spawnX: number;
  spawnZ: number;
  instancePath: string;
  saveFolder: string;
  biomeNames?: Readonly<Record<string, string>>;
  open: boolean;
  onOpenChange: (open: boolean) => void;
}) {
  const [{ blockSize, offset }, setView] = useState({
    blockSize: initialBlockSize,
    offset: { x: 0, z: 0 },
  });
  const [pointer, setPointer] = useState<MapPoint | null>(null);
  const [biomeChunks, setBiomeChunks] = useState(() => new Map<string, (string | null)[]>());
  const preview = useRef<HTMLDivElement>(null);
  const drag = useRef<{ id: number; start: MapPoint; offset: MapPoint } | null>(null);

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
        const size = Math.min(maxBlockSize, Math.max(minBlockSize, current.blockSize * factor));
        if (size === current.blockSize) return current;

        const scale = size / current.blockSize;
        return {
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
  }, []);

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

  const halfBlock = blockSize / 2;
  const x = spawnX + Math.floor(((pointer?.x ?? 0) - offset.x + halfBlock) / blockSize);
  const z = spawnZ + Math.floor(((pointer?.z ?? 0) - offset.z + halfBlock) / blockSize);
  const chunkX = Math.floor(x / chunkSide);
  const chunkZ = Math.floor(z / chunkSide);
  const chunkKey = `${chunkX},${chunkZ}`;
  const chunk = biomeChunks.get(chunkKey);
  const localX = x - chunkX * chunkSide;
  const localZ = z - chunkZ * chunkSide;
  const biome = chunk?.[localZ * chunkSide + localX];
  const biomeName = biome && biomeNames ? (biomeNames[`biome.${biome.replace(/[:/]/g, ".")}`] || biome) : null;

  useEffect(() => {
    if (!open || chunk !== undefined) return;

    let active = true;
    const timer = window.setTimeout(() => {
      void invoke<(string | null)[] | null>("read_map_biomes", { instancePath, saveFolder, chunkX, chunkZ })
        .catch(() => null)
        .then((biomes) => {
          if (!active || !biomes?.some((biome) => biome !== null)) return;
          setBiomeChunks((current) => {
            const next = new Map(current).set(chunkKey, biomes);
            if (next.size > maxCachedChunks) {
              const oldest = next.keys().next();
              if (!oldest.done) next.delete(oldest.value);
            }
            return next;
          });
        });
    }, 40);
    return () => {
      active = false;
      window.clearTimeout(timer);
    };
  }, [open, chunk, chunkKey, chunkX, chunkZ, instancePath, saveFolder]);

  // The repeated texture is two blocks wide. Shift by one block for odd world parity.
  const patternShift = (spawnX + spawnZ) % 2 === 0 ? 0 : blockSize;

  return (
    <details className="save-map" onToggle={(event) => onOpenChange(event.currentTarget.open)}>
      <summary>存档地图</summary>
      <div
        ref={preview}
        className="save-map-preview"
        role="group"
        aria-label="地图，可拖动或用方向键移动，用滚轮缩放"
        tabIndex={0}
        style={{
          backgroundSize: `${2 * blockSize}px ${2 * blockSize}px`,
          backgroundPosition: `calc(50% + ${offset.x + halfBlock - patternShift}px) calc(50% + ${offset.z + halfBlock}px)`,
        }}
        onPointerDown={startDrag}
        onPointerMove={movePointer}
        onPointerUp={endDrag}
        onPointerCancel={endDrag}
        onLostPointerCapture={endDrag}
        onPointerLeave={() => setPointer(null)}
        onKeyDown={panWithKeyboard}
      >
        <div className="save-map-position">
          <span>X: {x}　Z: {z}</span>
          {biomeName && <span>{biomeName}</span>}
        </div>
      </div>
    </details>
  );
}
