import { openUrl } from "@tauri-apps/plugin-opener";
import { useEffect, useRef, useState } from "react";
import { productName, version } from "../src-tauri/tauri.conf.json";
import "./HelpDialog.css";

const repository = "https://github.com/Haohao123coding/HaoMCRes";
const pages = ["关于", "使用帮助", "第三方依赖"] as const;
const guide = [
  ["选择游戏文件夹", "选择包含 saves 或 versions 的游戏目录。左上角可以在根目录和不同版本实例之间切换。拖动中间的分隔线可调整列表宽度。"],
  ["存档管理", "在「存档」中选择世界，点击世界名称或设置项进行修改。编辑前建议先退出该世界，可以备份存档。"],
  ["存档地图", "展开「存档地图」，按住左键拖动或用方向键平移，滚轮缩放。输入 X、Z 后点击「跳转」。方块、地形高度和生物群系（存档）读取已生成的区块，空白区域可能尚未探索。"],
  ["种子预测", "在存档列表第一行输入数字或文本种子，也可以在存档地图中选择「生物群系（种子）」自动读取种子。选择生成区块时的游戏版本。地表（Surface）显示地表群系，查看地下时选择「指定高度」，输入 Y 后点击「应用」。缩远后每格覆盖更多方块。预测采用原版规则，模组、数据包或跨版本生成的区域可能存在差异。"],
  ["模组与资源包", "选择模组可查看版本、依赖与兼容信息，或切换启用状态。选择资源包可查看包格式、描述等信息。"],
  ["投影", "左键拖动旋转，按住 Shift 再拖动可平移。滚轮缩放。使用键盘时，方向键旋转，Shift 加方向键平移，加减键缩放。"],
  ["投影实体", "在投影预览中勾选「显示实体」查看普通实体。常见实体使用简化模型，其余显示为金色标记。「标记位置」能显示方块遮挡的实体。展开「实体列表」搜索并点击定位。坐标相对整个投影的最小角，乘客按所乘实体的位置显示。箱子等方块实体计入方块。"],
  ["方块替换", "展开「方块替换」，点击投影中的方块列表行可填入方块 ID 和属性。清空源属性可替换该方块的全部状态。目标属性优先于继承值，剩余属性使用目标默认值。点击「预览替换」后可对比原图。更换方块类型会移除对应的方块实体数据，请先核对数量。「另存为」保留原文件并在同一目录生成副本。"],
  ["游戏备份与日志", "在「游戏备份」中查看备份文件和大小。在「游戏日志」中选择最新日志或崩溃报告，可分页阅读。"],
  ["选项", "先选择实例，再从「选项」选择分类。修改会写入该实例的 options.txt，建议在游戏关闭时操作。"],
];

const uses: Record<string, string> = {
  react: "用户界面", "react-dom": "界面渲染", vite: "开发与构建", typescript: "类型检查",
  "@types/react": "React 类型定义", "@types/react-dom": "DOM 类型定义", "@vitejs/plugin-react": "React 构建支持",
  "@tauri-apps/api": "桌面接口", "@tauri-apps/cli": "桌面应用构建", tauri: "桌面应用框架",
  "tauri-build": "构建支持", "plugin-dialog": "文件选择", "plugin-opener": "打开外部链接",
  cubiomes_rs: "Cubiomes 种子预测", fastnbt: "NBT 解析", serde: "数据序列化", serde_json: "JSON 读写",
  flate2: "压缩与解压", png: "PNG 图像", zip: "ZIP 与 JAR 文件", toml: "TOML 解析",
  tempfile: "临时文件", sha2: "哈希计算", cesu8: "字符串编码", renamest: "文件重命名",
};

type Dependency = {
  name: string; version: string; source: string; license: string; primary: boolean;
  authors: string; url: string; docs: { label: string; id: number }[];
};
type Inventory = { packages: Dependency[]; texts: string[]; target: string };

function ExternalLink({ url, label }: { url: string; label: string }) {
  const [failed, setFailed] = useState(false);
  return <a href={url} onClick={event => {
    event.preventDefault();
    void openUrl(url).then(() => setFailed(false)).catch(() => setFailed(true));
  }}>{failed ? "打开失败，点击重试" : label}</a>;
}

function ProjectLicense() {
  const [text, setText] = useState("正在读取…");
  useEffect(() => {
    void import("../LICENSE?raw").then(module => setText(module.default))
      .catch(() => setText("无法读取许可证。"));
  }, []);
  return <pre>{text}</pre>;
}

function Dependencies() {
  const [data, setData] = useState<Inventory | null>();
  const [search, setSearch] = useState("");
  useEffect(() => {
    void fetch("/third-party.json").then(r => r.json()).then(setData).catch(() => setData(null));
  }, []);
  if (!data) return <p role="status">{data === null ? "无法读取依赖清单。" : "正在读取依赖清单…"}</p>;

  const { texts } = data;
  const query = search.trim().toLowerCase();
  const matches = data.packages.filter(pkg =>
    [pkg.name, pkg.version, pkg.license, pkg.authors].some(s => s.toLowerCase().includes(query)));
  function group(items: Dependency[]) {
    return items.map(pkg => (
      <details key={[pkg.source, pkg.name, pkg.version].join(":")}>
        <summary><strong>{pkg.name}</strong> {pkg.version}
          <small>{[uses[pkg.name] ?? uses[pkg.name.replace(/^(@tauri-apps\/|tauri-)/, "")], pkg.license].filter(Boolean).join(" | ")}</small>
        </summary>
        {pkg.authors && <p>{pkg.authors}</p>}
        <ExternalLink url={pkg.url} label="项目主页" />
        {pkg.name === "cubiomes_rs" && <> | <ExternalLink url="https://github.com/Cubitect/cubiomes" label="Cubiomes 原项目" /></>}
        {pkg.docs.map(doc => (
          <details key={doc.label}><summary>{doc.label}</summary><pre>{texts[doc.id]}</pre></details>
        ))}
        {!pkg.docs.length && <p>未附许可证原文，请查看项目主页。</p>}
      </details>
    ));
  }
  const indirect = matches.filter(p => !p.primary);
  return (
    <>
      <p>本次构建共 {data.packages.length} 项依赖，含构建工具。<small>{data.target}</small></p>
      <input type="search" placeholder="搜索名称、版本、作者或许可证" aria-label="搜索全部依赖"
        value={search} onChange={e => setSearch(e.target.value)} />
      {["npm", "Cargo"].map(source => {
        const items = matches.filter(p => p.primary && p.source === source);
        return items.length > 0 && <section key={source}>
          <h3>{source === "npm" ? "前端" : "后端"} - {source}（{items.length}）</h3>
          {group(items)}
        </section>;
      })}
      {indirect.length > 0 && <details key={query ? "search" : "all"} open={!!query}>
        <summary>间接依赖（{indirect.length}）</summary>{group(indirect)}
      </details>}
      {!matches.length && <p>没有匹配的依赖。</p>}
    </>
  );
}

export default function HelpDialog() {
  const dialog = useRef<HTMLDialogElement>(null);
  const [page, setPage] = useState<typeof pages[number]>("关于");
  const [licenseOpen, setLicenseOpen] = useState(false);
  return (
    <>
      <button className="help-button" type="button" onClick={() => dialog.current?.showModal()}>帮助</button>
      <dialog className="help-dialog" ref={dialog} aria-labelledby="help-title"
        onClose={() => { setPage("关于"); setLicenseOpen(false); }}>
        <div className="help-heading">
          <h2 id="help-title">帮助</h2>
          <button type="button" aria-label="关闭帮助" onClick={() => dialog.current?.close()}>×</button>
        </div>
        <div className="help-body">
          <nav aria-label="帮助页面">
            {pages.map(name => <button key={name} type="button" aria-pressed={name === page}
              onClick={() => setPage(name)}>{name}</button>)}
          </nav>
          <div className="panel-scroll help-content" key={page} tabIndex={0}>
            {page === "关于" ? (
              <>
                <div className="help-brand">
                  <img src="/haomcres.svg" alt="" width="64" height="64" />
                  <h3>{productName} <span>v{version}</span></h3>
                  <p>Minecraft: Java Edition 资源管理器</p>
                  <p>作者　Haohao123coding</p>
                  <ExternalLink url={repository} label="GitHub 仓库" />　<ExternalLink url={repository + "/issues"} label="反馈问题" />
                </div>
                <details open={licenseOpen} onToggle={event => setLicenseOpen(event.currentTarget.open)}>
                  <summary>软件许可证 GNU GPL v3</summary>
                  {licenseOpen && <ProjectLicense />}
                </details>
              </>
            ) : page === "使用帮助" ? guide.map(([title, text]) => (
              <details key={title}><summary>{title}</summary><p>{text}</p></details>
            )) : <Dependencies />}
          </div>
        </div>
      </dialog>
    </>
  );
}
