import { useLayoutEffect, useRef } from "react";
import { chunkSide, type MapChunk, type MapChunkSurface } from "./useMapChunks";

export default function SaveMapTerrain({ width, height, blockSize, worldX, worldZ, visible, chunks }: {
  width: number;
  height: number;
  blockSize: number;
  worldX: number;
  worldZ: number;
  visible: MapChunk[];
  chunks: ReadonlyMap<string, MapChunkSurface | null>;
}) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const images = useRef(new WeakMap<MapChunkSurface, HTMLCanvasElement>());
  const pixelRatio = window.devicePixelRatio;

  useLayoutEffect(() => {
    const target = canvas.current;
    const context = target?.getContext("2d");
    if (!target || !context || !width || !height) return;

    context.setTransform(target.width / width, 0, 0, target.height / height, 0, 0);
    context.clearRect(0, 0, width, height);
    context.imageSmoothingEnabled = false;
    const tileSize = chunkSide * blockSize;

    for (const tile of visible) {
      const surface = chunks.get(tile.key);
      if (!surface?.grassColumns.length) continue;

      let image = images.current.get(surface);
      if (!image) {
        image = document.createElement("canvas");
        image.width = image.height = chunkSide;
        const tileContext = image.getContext("2d");
        if (!tileContext) continue;
        tileContext.fillStyle = "#55aa33";
        for (const column of surface.grassColumns) {
          tileContext.fillRect(column % chunkSide, Math.floor(column / chunkSide), 1, 1);
        }
        images.current.set(surface, image);
      }

      const left = width / 2 + (tile.x * chunkSide - worldX) * blockSize;
      const top = height / 2 + (tile.z * chunkSide - worldZ) * blockSize;
      context.drawImage(image, left, top, tileSize, tileSize);
    }
  }, [width, height, pixelRatio, blockSize, worldX, worldZ, visible, chunks]);

  return (
    <canvas
      ref={canvas}
      className="save-map-terrain"
      width={Math.round(width * pixelRatio)}
      height={Math.round(height * pixelRatio)}
      aria-hidden="true"
    />
  );
}
