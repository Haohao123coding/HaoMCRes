import { invoke } from "@tauri-apps/api/core";
import { useEffect, useRef, useState, type KeyboardEvent, type PointerEvent } from "react";
import { createBlockRenderer, type SchematicMesh } from "./SchematicBlockRenderer";

type Vector = readonly [x: number, y: number, z: number];
type View = { yaw: number; pitch: number; zoom: number };
type Size = { width: number; height: number };
type Project = (point: Vector) => { x: number; y: number; depth: number };

const initialView: View = { yaw: Math.PI / 4, pitch: Math.PI / 6, zoom: 1 };
const pitchLimit = Math.PI * 0.45;
const keyboardRotation = Math.PI / 18;
const axes: ReadonlyArray<{ label: string; direction: Vector; color: string }> = [
  { label: "X", direction: [1, 0, 0], color: "#ff7777" },
  { label: "Y", direction: [0, 1, 0], color: "#79da79" },
  { label: "Z", direction: [0, 0, 1], color: "#89a5ff" },
];

function rotate(view: View, yaw: number, pitch: number): View {
  return {
    ...view,
    yaw: (view.yaw + yaw) % (2 * Math.PI),
    pitch: Math.max(-pitchLimit, Math.min(pitchLimit, view.pitch + pitch)),
  };
}

function zoomBy(view: View, factor: number): View {
  return { ...view, zoom: Math.max(0.3, Math.min(5, view.zoom * factor)) };
}

function createProjection({ yaw, pitch }: View): Project {
  const sinYaw = Math.sin(yaw);
  const cosYaw = Math.cos(yaw);
  const sinPitch = Math.sin(pitch);
  const cosPitch = Math.cos(pitch);
  return ([x, y, z]) => {
    const forward = x * sinYaw + z * cosYaw;
    return {
      x: x * cosYaw - z * sinYaw,
      y: forward * sinPitch - y * cosPitch,
      depth: forward * cosPitch + y * sinPitch,
    };
  };
}

function drawBlocks(renderer: NonNullable<ReturnType<typeof createBlockRenderer>>, { width, height }: Size, [x, y, z]: Vector, view: View, project: Project) {
  const topPadding = Math.min(30, height * 0.2);
  const availableHeight = height - topPadding;
  const diagonal = Math.hypot(x, y, z);
  const scale = 0.84 * view.zoom * Math.min(width / Math.hypot(x, z), availableHeight / diagonal);
  const matrix = axes.flatMap(({ direction }) => {
    const point = project(direction);
    return [2 * point.x * scale / width, -2 * point.y * scale / height, -2 * point.depth / diagonal];
  });
  renderer.draw(matrix, -topPadding / height);
}

function drawAxes(context: CanvasRenderingContext2D, { width, height }: Size, project: Project) {
  const reach = Math.min(32, width / 6, height / 6);
  const markerRadius = Math.min(11, reach / 3);
  const inset = reach + markerRadius + 5;
  const origin = { x: inset, y: height - inset };
  const endpoints = axes.flatMap(({ label, direction: [x, y, z], color }) => [-1, 1].map((sign) => {
    const point = project([sign * x * reach, sign * y * reach, sign * z * reach]);
    return { ...point, x: origin.x + point.x, y: origin.y + point.y, color, label: (sign > 0 ? "+" : "−") + label };
  })).sort((a, b) => a.depth - b.depth);

  context.fillStyle = "rgb(25 25 25 / 85%)";
  context.beginPath();
  context.arc(origin.x, origin.y, reach + markerRadius + 2, 0, Math.PI * 2);
  context.fill();
  context.lineWidth = 1.5;
  for (const endpoint of endpoints) {
    context.strokeStyle = endpoint.color;
    context.beginPath();
    context.moveTo(origin.x, origin.y);
    context.lineTo(endpoint.x, endpoint.y);
    context.stroke();
  }

  context.font = `600 ${markerRadius}px system-ui, sans-serif`;
  context.textAlign = "center";
  context.textBaseline = "middle";
  for (const endpoint of endpoints) {
    context.fillStyle = endpoint.color;
    context.beginPath();
    context.arc(endpoint.x, endpoint.y, markerRadius, 0, Math.PI * 2);
    context.fill();
    context.fillStyle = "#181818";
    context.fillText(endpoint.label, endpoint.x, endpoint.y);
  }
}

export default function SchematicPreview({ instancePath, relativePath }: { instancePath: string; relativePath: string }) {
  const [started, setStarted] = useState(false);
  const [preview, setPreview] = useState<SchematicMesh>();
  const [error, setError] = useState("");

  useEffect(() => {
    if (!started) return;

    let active = true;
    invoke<SchematicMesh>("read_schematic_preview", { instancePath, relativePath })
      .then((result) => { if (active) setPreview(result); })
      .catch((error) => {
        if (active) setError(typeof error === "string" ? error : "无法读取投影方块。");
      });
    return () => { active = false; };
  }, [started, instancePath, relativePath]);

  return (
    <details className="resource-preview" onToggle={(event) => {
      if (event.currentTarget.open) setStarted(true);
    }}>
      <summary>投影预览</summary>
      {error ? <p className="resource-preview-controls" role="alert">{error}</p>
        : preview ? <SchematicViewport preview={preview} />
        : <p className="resource-preview-controls" role="status">正在读取投影方块…</p>}
    </details>
  );
}

function SchematicViewport({ preview }: { preview: SchematicMesh }) {
  const { dimensions } = preview;
  const hasFaces = preview.faces.length > 0 || preview.halfFaces.length > 0;
  const [view, setView] = useState(initialView);
  const [size, setSize] = useState<Size>({ width: 0, height: 0 });
  const [contextVersion, setContextVersion] = useState(0);
  const [renderError, setRenderError] = useState(false);
  const viewport = useRef<HTMLDivElement>(null);
  const blockCanvas = useRef<HTMLCanvasElement>(null);
  const axisCanvas = useRef<HTMLCanvasElement>(null);
  const renderer = useRef<ReturnType<typeof createBlockRenderer>>(null);
  const drag = useRef<{ id: number; x: number; y: number; view: View } | null>(null);

  useEffect(() => {
    const element = viewport.current;
    if (!element) return;

    const observer = new ResizeObserver(([entry]) => {
      const { width, height } = entry.contentRect;
      setSize({ width, height });
    });
    observer.observe(element);

    function wheelZoom(event: WheelEvent) {
      if (!event.deltaY) return;

      event.preventDefault();
      if (drag.current) return;

      const units = event.deltaMode === WheelEvent.DOM_DELTA_LINE ? 16
        : event.deltaMode === WheelEvent.DOM_DELTA_PAGE ? (event.currentTarget as HTMLElement).clientHeight : 1;
      setView((current) => zoomBy(current, Math.exp(-event.deltaY * units * 0.002)));
    }

    element.addEventListener("wheel", wheelZoom, { passive: false });
    return () => {
      observer.disconnect();
      element.removeEventListener("wheel", wheelZoom);
    };
  }, []);

  useEffect(() => {
    const element = blockCanvas.current;
    if (!element) return;

    const blocks = hasFaces ? createBlockRenderer(element, preview) : null;
    renderer.current = blocks;
    setRenderError(hasFaces && !blocks);

    function onContextLost(event: Event) {
      event.preventDefault();
      setRenderError(true);
    }
    function onContextRestored() {
      setContextVersion((version) => version + 1);
    }
    element.addEventListener("webglcontextlost", onContextLost);
    element.addEventListener("webglcontextrestored", onContextRestored);
    return () => {
      element.removeEventListener("webglcontextlost", onContextLost);
      element.removeEventListener("webglcontextrestored", onContextRestored);
      blocks?.dispose();
      renderer.current = null;
    };
  }, [preview, contextVersion, hasFaces]);

  useEffect(() => {
    const blocks = blockCanvas.current;
    const directions = axisCanvas.current;
    const { width, height } = size;
    if (!blocks || !directions || width <= 0 || height <= 0) return;

    const dpr = window.devicePixelRatio || 1;
    const pixelWidth = Math.max(1, Math.round(width * dpr));
    const pixelHeight = Math.max(1, Math.round(height * dpr));
    for (const canvas of [blocks, directions]) {
      if (canvas.width !== pixelWidth) canvas.width = pixelWidth;
      if (canvas.height !== pixelHeight) canvas.height = pixelHeight;
    }
    const project = createProjection(view);
    if (renderer.current) drawBlocks(renderer.current, size, dimensions, view, project);

    const context = directions.getContext("2d");
    if (!context) return;

    context.setTransform(pixelWidth / width, 0, 0, pixelHeight / height, 0, 0);
    context.clearRect(0, 0, width, height);
    drawAxes(context, size, project);
  }, [contextVersion, dimensions, preview, size, view]);

  function startDrag(event: PointerEvent<HTMLDivElement>) {
    if (!event.isPrimary || event.button !== 0 || drag.current) return;
    event.currentTarget.setPointerCapture(event.pointerId);
    drag.current = { id: event.pointerId, x: event.clientX, y: event.clientY, view };
  }

  function moveDrag(event: PointerEvent<HTMLDivElement>) {
    const start = drag.current;
    if (start?.id !== event.pointerId) return;
    setView(rotate(start.view, (start.x - event.clientX) * 0.01, (event.clientY - start.y) * 0.01));
  }

  function endDrag(event: PointerEvent<HTMLDivElement>) {
    if (drag.current?.id === event.pointerId) drag.current = null;
  }

  function changeViewWithKeyboard(event: KeyboardEvent<HTMLDivElement>) {
    switch (event.key) {
      case "ArrowLeft": setView((current) => rotate(current, -keyboardRotation, 0)); break;
      case "ArrowRight": setView((current) => rotate(current, keyboardRotation, 0)); break;
      case "ArrowUp": setView((current) => rotate(current, 0, -keyboardRotation)); break;
      case "ArrowDown": setView((current) => rotate(current, 0, keyboardRotation)); break;
      case "+":
      case "=": setView((current) => zoomBy(current, 1.2)); break;
      case "-": setView((current) => zoomBy(current, 1 / 1.2)); break;
      default: return;
    }
    event.preventDefault();
  }

  return (
    <>
      <div className="resource-preview-controls">
        <button type="button" onClick={() => setView(initialView)}>重置视角</button>
        {!hasFaces && <span>没有可显示的方块</span>}
        {hasFaces && (
          <span>{preview.textureSource
            ? `纹理版本 ${preview.textureSource.version}${preview.textureSource.fallback ? "（回退）" : ""}`
            : "未找到可用的客户端纹理，使用白色材质"}</span>
        )}
        {renderError && <span role="status">无法初始化 3D 渲染。</span>}
      </div>
      <div
        ref={viewport}
        className="resource-preview-viewport schematic-preview-viewport"
        role="group"
        aria-label="投影预览，Y 轴为高度。拖动或按方向键旋转，滚轮或加减键缩放"
        tabIndex={0}
        onPointerDown={startDrag}
        onPointerMove={moveDrag}
        onPointerUp={endDrag}
        onPointerCancel={endDrag}
        onLostPointerCapture={endDrag}
        onKeyDown={changeViewWithKeyboard}
      >
        <canvas ref={blockCanvas} className="schematic-preview-canvas" aria-hidden="true" />
        <canvas ref={axisCanvas} className="schematic-preview-canvas" aria-hidden="true" />
        <div className="resource-preview-readout"><span>X {dimensions[0]} × Y {dimensions[1]} × Z {dimensions[2]} 方块</span></div>
      </div>
    </>
  );
}
