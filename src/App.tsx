import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { openUrl } from "@tauri-apps/plugin-opener";
import { Fragment, type CSSProperties, type KeyboardEvent, type PointerEvent, useEffect, useRef, useState } from "react";
import "./App.css";
import GameLogPreview from "./GameLogPreview";
import HelpDialog from "./HelpDialog";
import GameOptions, { FieldOfViewOption, gameOptionCategories, type GameOption, type GameOptionCategory } from "./GameOptions";
import InlineTextEdit from "./InlineTextEdit";
import ModIcon from "./ModIcon";
import SaveMap from "./SaveMap";
import SaveSelect from "./SaveSelect";
import SchematicEditor from "./SchematicEditor";

type VersionInstance = {
  name: string;
  folder: string;
};

const resourceLabels = {
  saves: "存档",
  mods: "模组",
  resourcepacks: "资源包",
  schematics: "投影",
  backups: "游戏备份",
  "crash-reports": "游戏日志",
  options: "选项",
};
type ResourceCategory = keyof typeof resourceLabels;
export type ResourceFile = { name: string; relativePath: string; sizeBytes: number; disabled: boolean };
type SaveSummary = { name: string; worldName: string | null };
type ResourcePack = { name: string; relativePath: string; sizeBytes: number | null };
type Resource =
  | { kind: "prediction"; name: string }
  | (SaveSummary & { kind: "save" })
  | (ResourceFile & { kind: "file" })
  | (ResourcePack & { kind: "pack" });
const seedPrediction: Resource = { kind: "prediction", name: "种子预测" };
type ResourcePackDetails = {
  name: string | null;
  description: string | null;
  packFormat: number | null;
  supportedFormats: string | null;
  minFormat: string | null;
  maxFormat: string | null;
};
type SchematicDetails = {
  sizeBytes: number;
  modifiedAt: number | null;
  metadata: {
    name: string | null;
    author: string | null;
    description: string | null;
    dimensions: [number, number, number] | null;
    totalBlocks: number | null;
    entityCount: number;
    regionCount: number | null;
    dataVersion: number | null;
    formatVersion: number | null;
  } | null;
};
type ModCompatibility = {
  loaders: { loader: string; minecraft: string[] }[];
  incomplete: boolean;
  mods: ModDeclaration[];
};
type ModDeclaration = {
  id: string;
  loader: string;
  name: string | null;
  version: string | null;
  description: string | null;
  authors: string[];
  contributors: string[];
  licenses: string[];
  environment: string | null;
  links: { homepage: string | null; sources: string | null; issues: string | null };
  dependencies: { kind: string; target: string; versions: string[]; side: string | null }[];
};

const dependencyLabels = {
  depends: "必需依赖",
  optional: "可选依赖",
  recommends: "推荐依赖",
  suggests: "建议依赖",
  conflicts: "不建议搭配",
  breaks: "不兼容",
};

type WorldPack = { path: string; name: string | null; description: string | null };

type SaveDetails = {
  name: string | null;
  seed: string | null;
  version: string | null;
  dataVersion: number | null;
  gameMode: number | null;
  difficulty: string;
  hardcore: boolean;
  difficultyLocked: boolean;
  allowCommands: boolean;
  spawn: {
    dimension: string;
    pos: [number, number, number];
    pitch: number;
    yaw: number;
  };
  timeTicks: string;
  lastPlayed: number | null;
  wasModded: boolean;
  resourcePacks: WorldPack[] | null;
  dataPacks: WorldPack[] | null;
};

type SaveClientResources = {
  clientJarPath: string | null;
  biomeNames: Record<string, string>;
};

type SelectedResource = {
  item: Resource;
  schematicRevision?: number;
  details?: SaveDetails | null;
};

type SaveEdit =
  | { field: "name"; value: string }
  | { field: "gameMode"; value: number }
  | { field: "difficulty"; value: string }
  | { field: "hardcore" | "difficultyLocked" | "allowCommands"; value: boolean };

const gameModes = [
  ["0", "生存"],
  ["1", "创造"],
  ["2", "冒险"],
  ["3", "旁观"],
] as const;
const difficultyOptions = [
  ["peaceful", "和平"],
  ["easy", "简单"],
  ["normal", "普通"],
  ["hard", "困难"],
] as const;
const yesNoOptions = [["true", "是"], ["false", "否"]] as const;
const onOffOptions = [["true", "开启"], ["false", "关闭"]] as const;
const minListWidth = 25;
const maxListWidth = 75;
const dateTimeFormat = new Intl.DateTimeFormat("zh-CN", {
  dateStyle: "medium",
  timeStyle: "short",
});
const sizeFormat = new Intl.NumberFormat("zh-CN");

function resourceKey(resource: Resource) {
  return "relativePath" in resource ? resource.relativePath : `${resource.kind}:${resource.name}`;
}

function compareResourceFiles(left: Resource, right: Resource) {
  const leftDisabled = left.kind === "file" && left.disabled;
  const rightDisabled = right.kind === "file" && right.disabled;
  return Number(leftDisabled) - Number(rightDisabled)
    || left.name.localeCompare(right.name)
    || resourceKey(left).localeCompare(resourceKey(right));
}

async function readResources(instancePath: string, category: Exclude<ResourceCategory, "options">): Promise<Resource[]> {
  if (category === "saves") {
    const saves = await invoke<SaveSummary[]>("list_saves", { instancePath });
    return saves.map((save) => ({ ...save, kind: "save" }));
  }

  if (category === "resourcepacks") {
    const packs = await invoke<ResourcePack[]>("list_resource_packs", { instancePath });
    return packs.map((pack): Resource => ({ ...pack, kind: "pack" })).sort(compareResourceFiles);
  }

  const files = await invoke<ResourceFile[]>("list_resource_files", { instancePath, kind: category });
  const items = files.map((file): Resource => ({ ...file, kind: "file" }));
  if (category === "crash-reports") {
    const isLatestLog = (item: Resource) => resourceKey(item) === "logs/latest.log";
    return items.sort((left, right) =>
      Number(isLatestLog(right)) - Number(isLatestLog(left)) || compareResourceFiles(left, right)
    );
  }
  return items.sort(compareResourceFiles);
}

function formatTimestamp(timestamp: number | null) {
  if (timestamp === null || timestamp <= 0) {
    return "未知";
  }
  const date = new Date(timestamp);
  return Number.isNaN(date.getTime()) ? "未知" : dateTimeFormat.format(date);
}

function clampListWidth(width: number) {
  return Math.min(maxListWidth, Math.max(minListWidth, width));
}

function SaveInfo({ details, folder, instancePath, onEdit, showDebugInfo }: {
  details: SaveDetails;
  folder: string;
  instancePath: string;
  onEdit: (edit: SaveEdit) => Promise<void>;
  showDebugInfo: boolean;
}) {
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");
  const [mapOpen, setMapOpen] = useState(false);
  const [clientResources, setClientResources] = useState<SaveClientResources>();
  const { version: saveVersion, dataVersion } = details;
  const version = saveVersion || (dataVersion === null
    ? "未知"
    : `数据版本 ${dataVersion}`);
  const needsClientResources = mapOpen || showDebugInfo;
  const hasClientResources = clientResources !== undefined;

  useEffect(() => {
    if (!needsClientResources || hasClientResources) return;

    let active = true;
    void invoke<SaveClientResources>("read_save_client_resources", {
      instancePath,
      version: saveVersion,
      dataVersion,
    }).catch(() => ({ clientJarPath: null, biomeNames: {} })).then((resources) => {
      if (active) setClientResources(resources);
    });
    return () => { active = false; };
  }, [instancePath, saveVersion, dataVersion, needsClientResources, hasClientResources]);

  async function save(edit: SaveEdit) {
    setSaving(true);
    setError("");
    try {
      await onEdit(edit);
    } finally {
      setSaving(false);
    }
  }

  function changeSetting(edit: SaveEdit) {
    void save(edit).catch((error) => setError(String(error)));
  }

  const fields = [
    <Fragment key="name">
      <dt>世界名称</dt>
      <dd className="world-name-field">
        <InlineTextEdit
          value={details.name ?? folder}
          displayValue={details.name || "未知"}
          fieldLabel="世界名称"
          buttonLabel="重命名"
          actionLabel="重命名世界"
          disabled={saving}
          onSave={(value) => save({ field: "name", value })}
        />
      </dd>
    </Fragment>,
    <Fragment key="seed">
      <dt>世界种子</dt>
      <dd>{details.seed ?? "未知"}</dd>
    </Fragment>,
    <Fragment key="version">
      <dt>游戏版本</dt>
      <dd>{version}</dd>
    </Fragment>,
    <Fragment key="data-version">
      <dt>数据版本</dt>
      <dd>{details.dataVersion ?? -1}</dd>
    </Fragment>,
    <SaveSelect key="game-mode"
      label="默认游戏模式"
      value={String(details.gameMode)}
      options={gameModes}
      unknownLabel="未知"
      disabled={saving}
      onChange={(value) => changeSetting({ field: "gameMode", value: Number(value) })}
    />,
    <SaveSelect key="difficulty"
      label="难度"
      value={details.difficulty}
      options={difficultyOptions}
      disabled={saving}
      onChange={(value) => changeSetting({ field: "difficulty", value })}
    />,
    <SaveSelect key="hardcore"
      label="极限模式"
      value={String(details.hardcore)}
      options={onOffOptions}
      disabled={saving}
      onChange={(value) => changeSetting({ field: "hardcore", value: value === "true" })}
    />,
    <SaveSelect key="difficulty-locked"
      label="难度锁定"
      value={String(details.difficultyLocked)}
      options={yesNoOptions}
      disabled={saving}
      onChange={(value) => changeSetting({ field: "difficultyLocked", value: value === "true" })}
    />,
    <SaveSelect key="allow-commands"
      label="允许命令"
      value={String(details.allowCommands)}
      options={yesNoOptions}
      disabled={saving}
      onChange={(value) => changeSetting({ field: "allowCommands", value: value === "true" })}
    />,
    <Fragment key="spawn-dimension">
      <dt>出生点维度</dt>
      <dd>{details.spawn.dimension}</dd>
    </Fragment>,
    <Fragment key="spawn-position">
      <dt>出生点坐标</dt>
      <dd>{details.spawn.pos.join(", ")}</dd>
    </Fragment>,
    <Fragment key="spawn-pitch">
      <dt>出生点俯仰角</dt>
      <dd>{details.spawn.pitch}°</dd>
    </Fragment>,
    <Fragment key="spawn-yaw">
      <dt>出生点偏航角</dt>
      <dd>{details.spawn.yaw}°</dd>
    </Fragment>,
    <Fragment key="time">
      <dt>游戏时间</dt>
      <dd>{details.timeTicks} 刻</dd>
    </Fragment>,
    <Fragment key="last-played">
      <dt>上次游玩</dt>
      <dd>{formatTimestamp(details.lastPlayed)}</dd>
    </Fragment>,
    <Fragment key="was-modded">
      <dt title="WasModded">曾由修改版保存</dt>
      <dd>{details.wasModded ? "是" : "否"}</dd>
    </Fragment>,
  ];
  if (showDebugInfo) {
    fields.push(
      <Fragment key="client-jar">
        <dt>原版 JAR 路径</dt>
        <dd>{clientResources ? (clientResources.clientJarPath ?? "未找到") : "正在查找…"}</dd>
      </Fragment>,
    );
  }
  const midpoint = Math.ceil(fields.length / 2);

  return (
    <>
      <div className="save-field-columns">
        <dl className="save-fields">{fields.slice(0, midpoint)}</dl>
        <dl className="save-fields">{fields.slice(midpoint)}</dl>
      </div>
      <dl className="save-fields">
        {([
          ["世界指定资源包", details.resourcePacks],
          ["世界指定数据包", details.dataPacks],
        ] as const).map(([label, packs]) => (
          <Fragment key={label}>
            <dt>{label}</dt>
            <dd>
              {packs === null ? "读取失败" : packs.length === 0 ? "无" : (
                <ul className="save-pack-list">
                  {packs.map(({ path, name, description }) => (
                    <li key={path} title={path}>
                      {name ?? path}
                      {description && <span className="save-pack-description">{description}</span>}
                    </li>
                  ))}
                </ul>
              )}
            </dd>
          </Fragment>
        ))}
      </dl>
      {saving && <p role="status">正在保存存档设置…</p>}
      {error && <p role="alert">保存失败。{error}</p>}
      <SaveMap
        spawnX={details.spawn.pos[0]}
        spawnZ={details.spawn.pos[2]}
        spawnDimension={details.spawn.dimension}
        instancePath={instancePath}
        saveFolder={folder}
        seed={details.seed}
        version={details.version}
        biomeNames={clientResources?.biomeNames}
        clientJarPath={clientResources?.clientJarPath}
        open={mapOpen}
        onOpenChange={setMapOpen}
      />
    </>
  );
}

function ModToggle({ disabled, onToggle }: { disabled: boolean; onToggle: () => Promise<void> }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  async function toggle() {
    setBusy(true);
    setError("");
    try {
      await onToggle();
    } catch (error) {
      setError(String(error));
    } finally {
      setBusy(false);
    }
  }

  return (
    <>
      <button type="button" onClick={toggle} disabled={busy}>
        {busy ? "正在切换…" : disabled ? "启用模组" : "禁用模组"}
      </button>
      {error && <p role="alert">{error}</p>}
    </>
  );
}

function SchematicInfo({ instancePath, item, onRename, onSaved }: {
  instancePath: string;
  item: ResourceFile;
  onRename: (name: string) => Promise<void>;
  onSaved: (file: ResourceFile) => void;
}) {
  const [details, setDetails] = useState<SchematicDetails | null>();
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    let active = true;
    invoke<SchematicDetails>("read_schematic_details", { instancePath, relativePath: item.relativePath })
      .then((result) => { if (active) setDetails(result); })
      .catch((error) => {
        if (active) {
          console.error("Failed to read schematic details", error);
          setDetails(null);
        }
      });
    return () => { active = false; };
  }, [instancePath, item.relativePath]);

  async function save(change: () => Promise<void>) {
    setSaving(true);
    try {
      await change();
    } finally {
      setSaving(false);
    }
  }

  async function saveAuthor(author: string) {
    const updated = await invoke<SchematicDetails>("set_schematic_author", {
      instancePath,
      relativePath: item.relativePath,
      author,
    });
    setDetails(updated);
  }

  const extensionStart = item.name.lastIndexOf(".");
  const extension = item.name.slice(extensionStart);
  const metadata = details?.metadata;
  const basicFields = [
    ["相对路径", item.relativePath],
    ["文件大小", `${sizeFormat.format(details?.sizeBytes ?? item.sizeBytes)} 字节`],
    ["文件格式", extension.toLowerCase()],
    ["修改时间", details?.modifiedAt == null ? null : formatTimestamp(details.modifiedAt)],
    ["投影名称", metadata?.name],
    ["作者", metadata && (
      <InlineTextEdit
        value={metadata.author ?? ""}
        displayValue={metadata.author || "未填写"}
        fieldLabel="投影作者"
        buttonLabel="修改"
        actionLabel="修改投影作者"
        disabled={saving}
        allowEmpty
        onSave={(author) => save(() => saveAuthor(author))}
      />
    )],
    ["描述", metadata?.description],
  ] as const;
  const specificationFields = [
    ["尺寸（X × Y × Z）", metadata?.dimensions?.join(" × ")],
    ["方块数", metadata?.totalBlocks == null ? null : sizeFormat.format(metadata.totalBlocks)],
    ["实体数", metadata?.entityCount == null ? null : sizeFormat.format(metadata.entityCount)],
    ["区域数", metadata?.regionCount],
    ["游戏数据版本", metadata?.dataVersion],
    ["投影格式版本", metadata?.formatVersion],
  ] as const;

  return (
    <>
      <div className="save-folder">
        <InlineTextEdit
          value={item.name.slice(0, extensionStart)}
          displayValue={item.name}
          fieldLabel="投影文件名"
          buttonLabel="重命名"
          actionLabel="重命名投影"
          suffix={extension}
          disabled={saving}
          onSave={(name) => save(() => onRename(name))}
        />
      </div>
      <div className="save-field-columns">
        {[basicFields, specificationFields].map((fields) => {
          const visibleFields = fields.filter(([, value]) => value != null && value !== "");
          if (visibleFields.length === 0) return null;
          return (
            <dl className="save-fields" key={fields[0][0]}>
              {visibleFields.map(([label, value]) => (
                <Fragment key={label}>
                  <dt>{label}</dt>
                  <dd>{value}</dd>
                </Fragment>
              ))}
            </dl>
          );
        })}
      </div>
      {details === undefined ? <p role="status">正在读取投影信息…</p> : null}
      {details === null ? <p role="alert">无法读取投影详情。</p> : null}
      {details && <SchematicEditor key={details.modifiedAt} instancePath={instancePath} item={item}
        disabled={saving} onBusy={setSaving} onSaved={onSaved} />}
    </>
  );
}

function modEnvironment(value: string | null) {
  switch (value?.toLowerCase()) {
    case "client": return "客户端";
    case "server":
    case "dedicated_server": return "服务端";
    case "both":
    case "*": return "客户端和服务端";
    default: return value;
  }
}

function webLink(value: string | null) {
  if (!value) return null;
  try {
    const url = new URL(value);
    return url.protocol === "https:" || url.protocol === "http:" ? url.href : null;
  } catch {
    return null;
  }
}

function ModMetadata({ mod, showHeading }: { mod: ModDeclaration; showHeading: boolean }) {
  const [linkError, setLinkError] = useState(false);
  const fields = [
    ["模组 ID", mod.id],
    ["模组版本", mod.version],
    ["作者", mod.authors.join("、")],
    ["贡献者", mod.contributors.join("、")],
    ["许可证", mod.licenses.join("、")],
    ["运行环境", modEnvironment(mod.environment)],
  ];
  const links = [
    { label: "项目主页", url: webLink(mod.links.homepage) },
    { label: "源代码", url: webLink(mod.links.sources) },
    { label: "问题反馈", url: webLink(mod.links.issues) },
  ];

  return (
    <div className="mod-metadata">
      {showHeading && <h3>{mod.name || mod.id} <small>{mod.loader}</small></h3>}
      <dl className="save-fields">
        {fields.filter(([, value]) => value?.trim()).map(([label, value]) => (
          <Fragment key={label}><dt>{label}</dt><dd>{value}</dd></Fragment>
        ))}
        {links.some(({ url }) => url) && (
          <>
            <dt>项目链接</dt>
            <dd className="mod-links">
              {links.map(({ label, url }) => url && (
                <button key={label} type="button" title={url} onClick={() => {
                  setLinkError(false);
                  void openUrl(url).catch(() => setLinkError(true));
                }}>{label}</button>
              ))}
            </dd>
          </>
        )}
      </dl>
      {linkError && <p role="alert">无法打开项目链接。</p>}
    </div>
  );
}

function ModNotes({ mod, showHeading }: { mod: ModDeclaration; showHeading: boolean }) {
  const description = mod.description?.trim() ? mod.description : null;
  if (!description && mod.dependencies.length === 0) return null;

  return (
    <div className="mod-metadata">
      {showHeading && <h3>{mod.name || mod.id} <small>{mod.loader}</small></h3>}
      {description && (
        <details className="resource-preview" open={description.length <= 180}>
          <summary>简介</summary>
          <p className="mod-description">{description}</p>
        </details>
      )}
      {mod.dependencies.length > 0 && (
        <details className="resource-preview">
          <summary>依赖与冲突</summary>
          <dl className="save-fields">
            {Object.entries(dependencyLabels).map(([kind, label]) => {
              const dependencies = mod.dependencies.filter((dependency) => dependency.kind === kind);
              return dependencies.length > 0 && (
                <Fragment key={kind}>
                  <dt>{label}</dt>
                  <dd>
                    <ul className="mod-dependencies">
                      {dependencies.map(({ target, versions, side }, index) => (
                        <li key={index}>
                          {target}{versions.length > 0 && <> · {versions.join("；")}</>}
                          {side && <> · {modEnvironment(side)}</>}
                        </li>
                      ))}
                    </ul>
                  </dd>
                </Fragment>
              );
            })}
          </dl>
        </details>
      )}
    </div>
  );
}

function ModInfo({ instancePath, item, onToggle }: {
  instancePath: string;
  item: ResourceFile;
  onToggle?: () => Promise<void>;
}) {
  const [compatibility, setCompatibility] = useState<ModCompatibility | null>();
  const { name } = item;

  useEffect(() => {
    let active = true;
    invoke<ModCompatibility>("read_mod_compatibility", { instancePath, name })
      .then((result) => { if (active) setCompatibility(result); })
      .catch((error) => {
        if (active) {
          console.error("Failed to read mod compatibility", error);
          setCompatibility(null);
        }
      });
    return () => { active = false; };
  }, [instancePath, name]);

  const mods = compatibility?.mods ?? [];
  const title = mods.find((mod) => mod.name?.trim())?.name ?? name;
  return (
    <>
      <p className="save-folder mod-title">
        <ModIcon instancePath={instancePath} mod={item} />
        <span>{title}</span>
      </p>
      {onToggle && <ModToggle disabled={item.disabled} onToggle={onToggle} />}
      <div className="save-field-columns mod-field-columns">
        {mods.length > 0 && (
          <div>
            {mods.map((mod, index) => <ModMetadata key={index} mod={mod} showHeading={mods.length > 1} />)}
          </div>
        )}
        <dl className="save-fields">
          {title !== name && <><dt>文件名</dt><dd>{name}</dd></>}
          <dt>相对路径</dt>
          <dd>{item.relativePath}</dd>
          <dt>文件大小</dt>
          <dd>{sizeFormat.format(item.sizeBytes)} 字节</dd>
          {compatibility?.loaders.length === 0 && (
            <>
              <dt>加载器</dt>
              <dd>未识别</dd>
              <dt>Minecraft 版本</dt>
              <dd>未声明</dd>
            </>
          )}
          {compatibility?.loaders.map(({ loader, minecraft }) => (
            <Fragment key={loader}>
              <dt>加载器</dt>
              <dd>{loader}</dd>
              <dt>Minecraft 版本</dt>
              <dd>{minecraft.length ? minecraft.join("；") : "未声明"}</dd>
            </Fragment>
          ))}
        </dl>
      </div>
      {compatibility === undefined && <p role="status">正在读取模组元数据…</p>}
      {compatibility === null && <p role="alert">无法读取模组元数据。</p>}
      {compatibility?.incomplete && <p role="alert">部分模组元数据无法读取。</p>}
      {mods.map((mod, index) => <ModNotes key={index} mod={mod} showHeading={mods.length > 1} />)}
    </>
  );
}

function ResourcePackInfo({ instancePath, item }: { instancePath: string; item: ResourcePack }) {
  const [details, setDetails] = useState<ResourcePackDetails | null>();
  const { name } = item;

  useEffect(() => {
    let active = true;
    invoke<ResourcePackDetails>("read_resource_pack_details", { instancePath, name })
      .then((result) => { if (active) setDetails(result); })
      .catch((error) => {
        if (active) {
          console.error("Failed to read resource pack details", error);
          setDetails(null);
        }
      });
    return () => { active = false; };
  }, [instancePath, name]);

  const formats = [
    ["格式版本", details?.packFormat],
    ["支持的格式范围", details?.supportedFormats],
    ["最低格式版本", details?.minFormat],
    ["最高格式版本", details?.maxFormat],
  ] as const;

  return (
    <>
      <p className="save-folder">{details?.name ?? name}</p>
      <dl className="save-fields">
        <dt>相对路径</dt>
        <dd>{item.relativePath}</dd>
        <dt>类型</dt>
        <dd>{item.sizeBytes === null ? "文件夹" : "ZIP 压缩包"}</dd>
        {item.sizeBytes !== null && (
          <>
            <dt>文件大小</dt>
            <dd>{sizeFormat.format(item.sizeBytes)} 字节</dd>
          </>
        )}
        {formats.map(([label, value]) => value != null && (
          <Fragment key={label}>
            <dt>{label}</dt>
            <dd>{value}</dd>
          </Fragment>
        ))}
        {details && formats.every(([, value]) => value == null) && (
          <><dt>格式版本</dt><dd>未声明</dd></>
        )}
        {details?.description && (
          <>
            <dt>简介</dt>
            <dd className="save-pack-description">{details.description}</dd>
          </>
        )}
      </dl>
      {details === undefined && <p role="status">正在读取 pack.mcmeta…</p>}
      {details === null && <p role="alert">无法读取该资源包的 pack.mcmeta。</p>}
    </>
  );
}

function ResourceInfo({ selection, instancePath, category, onEditSave, onRenameSchematic, onSchematicSaved, onToggleMod, showDebugInfo }: {
  selection: SelectedResource;
  instancePath: string;
  category: ResourceCategory;
  onEditSave: (edit: SaveEdit) => Promise<void>;
  showDebugInfo: boolean;
  onRenameSchematic?: (name: string) => Promise<void>;
  onSchematicSaved: (file: ResourceFile) => void;
  onToggleMod?: () => Promise<void>;
}) {
  const { item, details } = selection;
  if (item.kind === "prediction") {
    return <SaveMap instancePath={instancePath} open />;
  }
  if (item.kind === "pack") {
    return <ResourcePackInfo instancePath={instancePath} item={item} />;
  }
  if (item.kind === "file") {
    if (category === "backups" || category === "crash-reports") {
      return (
        <>
          <dl className="save-fields">
            <dt>文件名</dt>
            <dd>{item.name}</dd>
            <dt>文件大小</dt>
            <dd>{sizeFormat.format(item.sizeBytes)} 字节</dd>
          </dl>
          {category === "crash-reports" && (
            <GameLogPreview instancePath={instancePath} relativePath={item.relativePath} />
          )}
        </>
      );
    }
    if (onRenameSchematic) {
      return (
        <>
          {selection.schematicRevision && <p role="status">方块替换已保存至 {item.name}</p>}
          <SchematicInfo key={selection.schematicRevision} instancePath={instancePath} item={item}
            onRename={onRenameSchematic} onSaved={onSchematicSaved} />
        </>
      );
    }
    return <ModInfo instancePath={instancePath} item={item} onToggle={onToggleMod} />;
  }
  if (details === undefined) {
    return <p role="status">正在读取存档信息…</p>;
  }
  if (details === null) {
    return <p role="alert">无法读取该存档的 level.dat。</p>;
  }
  return <SaveInfo details={details} folder={item.name} instancePath={instancePath} onEdit={onEditSave} showDebugInfo={showDebugInfo} />;
}

function App() {
  const [gameFolder, setGameFolder] = useState<{ path: string } | null>(null);
  const [versionInstances, setVersionInstances] = useState<VersionInstance[]>([]);
  const [versionFolder, setVersionFolder] = useState<string | null>(null);
  const [category, setCategory] = useState<ResourceCategory>("saves");
  const [showDebugInfo, setShowDebugInfo] = useState(false);
  const [resources, setResources] = useState<Resource[] | null>();
  const [selection, setSelection] = useState<SelectedResource | null>(null);
  const [optionCategory, setOptionCategory] = useState<GameOptionCategory | null>(null);
  const [gameOptions, setGameOptions] = useState<GameOption[] | "missing" | "error">();
  const [savingGameOption, setSavingGameOption] = useState(false);
  const [gameOptionError, setGameOptionError] = useState<{ options: GameOption[]; message: string }>();
  const [isChoosing, setIsChoosing] = useState(false);
  const [error, setError] = useState("");
  const [listWidth, setListWidth] = useState(40);
  const [isResizing, setIsResizing] = useState(false);
  const workspaceRef = useRef<HTMLDivElement>(null);
  const resizeOffset = useRef(0);
  const resourceLabel = resourceLabels[category];
  const instancePath = versionFolder ?? gameFolder?.path;
  const predicting = selection?.item === seedPrediction;
  const listItems = category === "saves" ? [seedPrediction, ...(resources ?? [])] : resources;

  useEffect(() => {
    if (!gameFolder) {
      return;
    }

    let active = true;
    invoke<VersionInstance[]>("list_version_instances", { gameFolder: gameFolder.path })
      .then((instances) => {
        if (active) setVersionInstances(instances);
      })
      .catch((error) => {
        if (active) {
          console.error("Failed to discover version instances", error);
          setError("无法读取版本实例列表。");
        }
      });

    return () => { active = false; };
  }, [gameFolder]);

  useEffect(() => {
    if (!instancePath || category === "options") {
      return;
    }

    let active = true;
    readResources(instancePath, category)
      .then((items) => {
        if (active) setResources(items);
      })
      .catch((error) => {
        if (active) {
          console.error("Failed to read instance resources", error);
          setResources(null);
        }
      });

    return () => { active = false; };
  }, [gameFolder, instancePath, category]);

  useEffect(() => {
    if (!instancePath || category !== "options") return;

    let active = true;
    invoke<GameOption[] | null>("read_game_options", { instancePath })
      .then((options) => {
        if (active) setGameOptions(options ?? "missing");
      })
      .catch((error) => {
        if (active) {
          console.error("Failed to read options.txt", error);
          setGameOptions("error");
        }
      });

    return () => { active = false; };
  }, [gameFolder, instancePath, category]);

  function resetResources() {
    setResources(undefined);
    setSelection(null);
    setGameOptions(undefined);
    setOptionCategory(null);
    setGameOptionError(undefined);
  }

  async function editGameOption(key: string, expected: string, value: string) {
    if (!instancePath || !Array.isArray(gameOptions) || savingGameOption) return false;
    setSavingGameOption(true);
    setGameOptionError(undefined);
    try {
      const updated = await invoke<GameOption[]>("set_game_option", { instancePath, key, expected, value });
      setGameOptions((current) => current === gameOptions ? updated : current);
      return true;
    } catch (error) {
      setGameOptionError({ options: gameOptions, message: String(error) });
      return false;
    } finally {
      setSavingGameOption(false);
    }
  }

  async function chooseGameFolder() {
    setIsChoosing(true);
    setError("");

    try {
      const selected = await open({
        title: "选择游戏文件夹",
        directory: true,
      });

      if (!selected) {
        return;
      }

      setGameFolder({ path: selected });
      setVersionInstances([]);
      setVersionFolder(null);
      setError("");
      resetResources();
    } catch (error) {
      console.error("Failed to open the instance folder picker", error);
      setError("无法打开文件夹选择器，请重试。");
    } finally {
      setIsChoosing(false);
    }
  }

  function clearGameFolder() {
    setGameFolder(null);
    setVersionInstances([]);
    setVersionFolder(null);
    setError("");
    resetResources();
  }

  async function selectResource(instancePath: string, item: Resource) {
    const nextSelection: SelectedResource = { item };
    setSelection(nextSelection);
    if (item.kind !== "save") {
      return;
    }

    let details: SaveDetails | null = null;
    try {
      details = await invoke<SaveDetails>("read_save_details", { instancePath, saveFolder: item.name });
    } catch (error) {
      console.error("Failed to read save details", error);
    }
    setSelection((current) => current === nextSelection ? { item, details } : current);
  }

  async function editSave(edit: SaveEdit) {
    if (!instancePath || selection?.item.kind !== "save") return;
    const item = selection.item;
    const details = await invoke<SaveDetails>("edit_save", {
      instancePath,
      saveFolder: item.name,
      edit,
    });
    const updatedItem = details.name === item.worldName ? item : { ...item, worldName: details.name };
    if (updatedItem !== item) {
      setResources((current) => current?.map((resource) => resource === item ? updatedItem : resource) ?? current);
    }
    setSelection((current) => current?.item === item ? { item: updatedItem, details } : current);
  }

  function updateResourceFile(item: Resource, updated: ResourceFile) {
    const updatedItem: Resource = { ...updated, kind: "file" };
    setResources((current) => current?.includes(item)
      ? current.map((resource) => resource === item ? updatedItem : resource).sort(compareResourceFiles)
      : current);
    setSelection((current) => current?.item === item ? { item: updatedItem } : current);
  }

  async function renameSchematic(name: string) {
    if (!instancePath || category !== "schematics" || selection?.item.kind !== "file") return;
    const item = selection.item;
    const updated = await invoke<ResourceFile>("rename_schematic", {
      instancePath,
      relativePath: item.relativePath,
      name,
    });
    updateResourceFile(item, updated);
  }

  function schematicSaved(file: ResourceFile) {
    if (selection?.item.kind !== "file") return;
    const original = selection.item;
    const item: Resource = { ...file, kind: "file" };
    setResources(current => current?.includes(original)
      ? [...current.filter(entry => resourceKey(entry) !== item.relativePath), item].sort(compareResourceFiles)
      : current);
    setSelection(current => current?.item === original
      ? { item, schematicRevision: (current.schematicRevision ?? 0) + 1 }
      : current);
  }

  async function toggleMod() {
    if (!instancePath || category !== "mods" || selection?.item.kind !== "file") return;
    const item = selection.item;
    const updated = await invoke<ResourceFile>("set_mod_disabled", {
      instancePath,
      name: item.name,
      disabled: !item.disabled,
    });
    updateResourceFile(item, updated);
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
      <div>
        <header className="instance-bar">
          <h1>已选游戏文件夹</h1>
          <button type="button" onClick={chooseGameFolder} disabled={isChoosing}>
            选择游戏文件夹
          </button>
          {gameFolder && (
            <>
              <span className="instance-path" title={gameFolder.path}>{gameFolder.path}</span>
              <button type="button" onClick={clearGameFolder}>
                取消选择
              </button>
            </>
          )}
          <HelpDialog />
        </header>
      </div>
      <hr className="section-divider" />

      <div
        className="save-workspace"
        ref={workspaceRef}
        style={{ "--save-list-width": `${listWidth}%` } as CSSProperties}
        data-resizing={isResizing || undefined}
      >
        <section className="saves" id="save-list-panel" aria-label={category === "options" ? "选项分类" : "资源列表"}>
          <div className="select-picker instance-picker">
            <select
              className="workspace-select"
              aria-label="选择实例"
              value={versionFolder ?? ""}
              onChange={(event) => {
                setVersionFolder(event.target.value || null);
                resetResources();
              }}
            >
              <option value="">根目录</option>
              {versionInstances.map(({ name, folder }) => (
                <option key={folder} value={folder}>{name}</option>
              ))}
            </select>
          </div>

          <div className="select-picker resource-picker">
            <select
              className="workspace-select"
              aria-label="资源类型"
              value={category}
              onChange={(event) => {
                setCategory(event.target.value as ResourceCategory);
                resetResources();
              }}
            >
              {Object.entries(resourceLabels).map(([value, label]) => (
                <option key={value} value={value}>{label}</option>
              ))}
            </select>
          </div>

          <div className="panel-scroll" key={JSON.stringify([instancePath, category])}>
            {error && <p role="alert">{error}</p>}
            {category === "options" && instancePath ? (
              <ul>
                <FieldOfViewOption options={gameOptions} saving={savingGameOption} onChange={editGameOption} />
                {gameOptionCategories.map(({ id, label }) => (
                  <li key={id}>
                    <button type="button" aria-pressed={optionCategory === id} onClick={() => setOptionCategory(id)}>
                      {label}
                    </button>
                  </li>
                ))}
              </ul>
            ) : listItems?.length ? (
              <ul>
                {listItems.map((item) => (
                  <li key={resourceKey(item)}>
                    <button
                      type="button"
                      aria-pressed={selection?.item === item}
                      className={item.kind === "file" && item.disabled ? "mod-disabled" : undefined}
                      title={"relativePath" in item && category !== "backups" && category !== "crash-reports"
                        ? item.relativePath
                        : undefined}
                      onClick={() => selectResource(instancePath ?? "", item)}
                    >
                      {category === "mods" && item.kind === "file" && instancePath ? (
                        <span className="mod-title">
                          <ModIcon instancePath={instancePath} mod={item} />
                          <span>
                            {item.name}
                            {item.disabled && <span className="mod-status">已禁用</span>}
                          </span>
                        </span>
                      ) : item.name}
                      {item.kind === "save" && item.worldName && (
                        <span className="world-name">{item.worldName}</span>
                      )}
                    </button>
                  </li>
                ))}
              </ul>
            ) : null}
            {!instancePath ? (
              <p>{category === "saves" ? "选择游戏文件夹可查看已有存档。" : "请先选择游戏文件夹。"}</p>
            ) : category === "options" ? null : resources === undefined ? (
              <p role="status">正在读取{resourceLabel}…</p>
            ) : resources === null ? (
              <p role="alert">无法读取{resourceLabel}目录。</p>
            ) : resources.length === 0 && <p>该游戏文件夹中没有{resourceLabel}。</p>}
          </div>
        </section>

        <div
          className="panel-divider"
          role="separator"
          aria-label="调整左侧列表宽度"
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
          <div className="save-details-header">
            <h2 id="save-details-heading">
              {predicting ? "种子预测" : category === "options"
                ? (gameOptionCategories.find(({ id }) => id === optionCategory)?.label ?? resourceLabel)
                : `${resourceLabel}信息`}
            </h2>
            {category === "saves" && !predicting && (
              <button
                type="button"
                className="debug-toggle"
                aria-pressed={showDebugInfo}
                onClick={() => setShowDebugInfo((current) => !current)}
              >
                调试模式
              </button>
            )}
          </div>
          <div className="panel-scroll" key={category === "options" ? `options:${optionCategory}` : selection && resourceKey(selection.item)} tabIndex={selection || optionCategory ? 0 : undefined}>
            {category === "options" ? (
              instancePath && (
                <>
                  {gameOptionError && gameOptionError.options === gameOptions && (
                    <p role="alert">无法保存选项。{gameOptionError.message}</p>
                  )}
                  <GameOptions options={gameOptions} category={optionCategory} saving={savingGameOption} onChange={editGameOption} />
                </>
              )
            ) : selection ? (
              <>
                {category === "saves" && !predicting && <p className="save-folder">{selection.item.name}</p>}
                <ResourceInfo
                  selection={selection}
                  instancePath={instancePath ?? ""}
                  category={category}
                  onEditSave={editSave}
                  showDebugInfo={showDebugInfo}
                  onRenameSchematic={category === "schematics" ? renameSchematic : undefined}
                  onSchematicSaved={schematicSaved}
                  onToggleMod={category === "mods" ? toggleMod : undefined}
                />
              </>
            ) : (
              <p>选择一个{resourceLabel}查看信息。</p>
            )}
          </div>
        </section>
      </div>
    </main>
  );
}

export default App;
