import { invoke } from "@tauri-apps/api/core";
import { useEffect, useRef, useState, type KeyboardEvent, type PointerEvent } from "react";
import { createBlockRenderer, type SchematicMesh } from "./SchematicBlockRenderer";

type Vector = readonly [x: number, y: number, z: number];
type View = { yaw: number; pitch: number; zoom: number; panX: number; panY: number };
type Size = { width: number; height: number };
type Project = (point: Vector) => { x: number; y: number; depth: number };

const initialView: View = { yaw: Math.PI / 4, pitch: Math.PI / 6, zoom: 1, panX: 0, panY: 0 };
const pitchLimit = Math.PI / 2;
const keyboardRotation = Math.PI / 18;
const arrowDirections = new Map<string, readonly [number, number]>([
  ["ArrowLeft", [-1, 0]],
  ["ArrowRight", [1, 0]],
  ["ArrowUp", [0, -1]],
  ["ArrowDown", [0, 1]],
]);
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

function panBy(view: View, x: number, y: number): View {
  return { ...view, panX: view.panX + x / view.zoom, panY: view.panY + y / view.zoom };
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

function drawBlocks(renderer: NonNullable<ReturnType<typeof createBlockRenderer>>, { width, height }: Size, view: View, project: Project) {
  const [x, y, z] = renderer.extent;
  const topPadding = Math.min(30, height * 0.2);
  const availableHeight = height - topPadding;
  const diagonal = Math.hypot(x, y, z);
  const scale = 0.84 * view.zoom * Math.min(width / Math.hypot(x, z), availableHeight / diagonal);
  const matrix = axes.flatMap(({ direction }) => {
    const point = project(direction);
    return [2 * point.x * scale / width, -2 * point.y * scale / height, -2 * point.depth / diagonal];
  });
  renderer.draw(
    matrix,
    2 * view.panX * view.zoom / width,
    -(topPadding + 2 * view.panY * view.zoom) / height,
  );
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

export default function SchematicPreview({ instancePath, relativePath, replacement }: {
  instancePath: string;
  relativePath: string;
  replacement?: SchematicMesh;
}) {
  const [started, setStarted] = useState(false);
  const [preview, setPreview] = useState<SchematicMesh>();
  const [error, setError] = useState("");
  const [original, setOriginal] = useState(false);
  const panel = useRef<HTMLDetailsElement>(null);

  useEffect(() => {
    if (!replacement || !panel.current) return;
    setOriginal(false);
    panel.current.open = true;
    panel.current.scrollIntoView({ block: "nearest" });
  }, [replacement]);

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

  const visible = replacement && !original ? replacement : preview;
  return (
    <details ref={panel} className="resource-preview" onToggle={(event) => {
      if (event.currentTarget.open) setStarted(true);
    }}>
      <summary>投影预览</summary>
      {replacement && (
        <div className="resource-preview-controls">
          <button type="button" aria-pressed={original} disabled={!preview} onClick={() => setOriginal(true)}>原始投影</button>
          <button type="button" aria-pressed={!original} onClick={() => setOriginal(false)}>替换后</button>
          <span>预览中，尚未保存</span>
        </div>
      )}
      {visible ? <SchematicViewport preview={visible} />
        : error ? <p className="resource-preview-controls" role="alert">{error}</p>
        : <p className="resource-preview-controls" role="status">正在读取投影方块…</p>}
    </details>
  );
}

function SchematicViewport({ preview }: { preview: SchematicMesh }) {
  const { dimensions } = preview;
  const hasFaces = preview.faces.length > 0 || preview.halfFaces.length > 0 || preview.modelFaces.length > 0;
  const [view, setView] = useState(initialView);
  const [size, setSize] = useState<Size>({ width: 0, height: 0 });
  const [contextVersion, setContextVersion] = useState(0);
  const [renderError, setRenderError] = useState(false);
  const viewport = useRef<HTMLDivElement>(null);
  const blockCanvas = useRef<HTMLCanvasElement>(null);
  const axisCanvas = useRef<HTMLCanvasElement>(null);
  const renderer = useRef<ReturnType<typeof createBlockRenderer>>(null);
  const drag = useRef<{ id: number; x: number; y: number; view: View; pan: boolean } | null>(null);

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
    if (renderer.current) drawBlocks(renderer.current, size, view, project);

    const context = directions.getContext("2d");
    if (!context) return;

    context.setTransform(pixelWidth / width, 0, 0, pixelHeight / height, 0, 0);
    context.clearRect(0, 0, width, height);
    drawAxes(context, size, project);
  }, [contextVersion, preview, size, view]);

  function startDrag(event: PointerEvent<HTMLDivElement>) {
    if (!event.isPrimary || event.button < 0 || event.button > 2 || drag.current) return;
    const pan = event.button !== 0 || event.shiftKey;
    if (event.button === 1) event.preventDefault();
    event.currentTarget.focus({ preventScroll: true });
    event.currentTarget.setPointerCapture(event.pointerId);
    drag.current = { id: event.pointerId, x: event.clientX, y: event.clientY, view, pan };
  }

  function moveDrag(event: PointerEvent<HTMLDivElement>) {
    const start = drag.current;
    if (start?.id !== event.pointerId) return;
    const x = event.clientX - start.x;
    const y = event.clientY - start.y;
    setView(start.pan ? panBy(start.view, x, y) : rotate(start.view, -x * 0.01, y * 0.01));
  }

  function endDrag(event: PointerEvent<HTMLDivElement>) {
    if (drag.current?.id === event.pointerId) drag.current = null;
  }

  function changeViewWithKeyboard(event: KeyboardEvent<HTMLDivElement>) {
    const direction = arrowDirections.get(event.key);
    if (direction) {
      const [x, y] = direction;
      const pan = event.shiftKey;
      setView((current) => pan ? panBy(current, x * 24, y * 24) : rotate(current, x * keyboardRotation, y * keyboardRotation));
      event.preventDefault();
      return;
    }
    switch (event.key) {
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
        {preview.hasMissingTextures && <span role="status">有方块纹理错误</span>}
        {hasFaces && (
          <span>{preview.textureSource
            ? `纹理版本 ${preview.textureSource.version}${preview.textureSource.fallback ? "（回退）" : ""}`
            : "未找到可用的客户端纹理，使用备用材质"}</span>
        )}
        {renderError && <span role="status">无法初始化 3D 渲染。</span>}
      </div>
      <div
        ref={viewport}
        className="resource-preview-viewport schematic-preview-viewport"
        role="group"
        aria-label="投影预览，Y 轴为高度。左键拖动或按方向键旋转，中键或右键拖动、Shift 加左键拖动或 Shift 加方向键平移，滚轮或加减键缩放"
        tabIndex={0}
        onPointerDown={startDrag}
        onPointerMove={moveDrag}
        onPointerUp={endDrag}
        onPointerCancel={endDrag}
        onLostPointerCapture={endDrag}
        onContextMenu={(event) => event.preventDefault()}
        onKeyDown={changeViewWithKeyboard}
      >
        <canvas ref={blockCanvas} className="schematic-preview-canvas" aria-hidden="true" hidden={!hasFaces || renderError} />
        <canvas ref={axisCanvas} className="schematic-preview-canvas" aria-hidden="true" />
        <div className="resource-preview-readout"><span>X {dimensions[0]} × Y {dimensions[1]} × Z {dimensions[2]} 方块</span></div>
      </div>
    </>
  );
}
