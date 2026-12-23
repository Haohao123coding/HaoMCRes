import { Fragment, useEffect, useRef, useState } from "react";
import SaveSelect from "./SaveSelect";

export type GameOption = { key: string; value: string };
const booleanChoices = [["true", "开"], ["false", "关"]] as const;
const enumChoices: Readonly<Record<string, ReadonlyArray<readonly [string, string]>>> = {
  textureFiltering: [["0", "无"], ["1", "RGSS"], ["2", "各向异性"]],
  maxAnisotropyBit: [["1", "2×"], ["2", "4×"], ["3", "8×"]],
  attackIndicator: [["0", "关"], ["1", "十字准星"], ["2", "快捷栏"]],
  particles: [["0", "全部"], ["1", "少量"], ["2", "最少"]],
  graphicsMode: [["0", "流畅"], ["1", "高品质"], ["2", "极佳！"]],
  prioritizeChunkUpdates: [["0", "线程化"], ["1", "半阻塞"], ["2", "全阻塞"]],
  fpsLimit: [["0", "最大帧率"], ["1", "平衡"], ["2", "省电"]],
  mipmapLevels: [["0", "关"], ["1", "1 级"], ["2", "2 级"], ["3", "3 级"], ["4", "4 级"]],
  ao: [["0", "关"], ["1", "最低"], ["2", "最高"]],
  narrator: [["0", "关"], ["1", "复述所有"], ["2", "复述聊天消息"], ["3", "复述系统消息"]],
  chatVisibility: [["0", "显示"], ["1", "仅命令"], ["2", "隐藏"]],
  sharePresence: [["all", "全部"], ["limited", "有限"], ["none", "不分享"]],
  mainHand: [["left", "左手"], ["right", "右手"]],
  musicFrequency: [["DEFAULT", "默认"], ["FREQUENT", "频繁"], ["CONSTANT", "持续"]],
  preferredGraphicsBackend: [["default", "默认"], ["opengl", "OpenGL"], ["vulkan", "Vulkan"]],
  graphicsPreset: [["fast", "流畅"], ["fancy", "高品质"], ["fabulous", "极佳！"], ["custom", "自定义"]],
  inactivityFpsLimit: [["afk", "无操作时"], ["minimized", "窗口最小化时"]],
  renderClouds: [["false", "关"], ["fast", "流畅"], ["true", "高品质"]],
};

export const gameOptionCategories = [
  { id: "fov", label: "视场角" },
  { id: "online", label: "在线选项" },
  { id: "skin", label: "自定义皮肤" },
  { id: "sound", label: "音乐和声音" },
  { id: "video", label: "视频设置" },
  { id: "controls", label: "按键控制" },
  { id: "language", label: "语言" },
  { id: "chat", label: "聊天设置" },
  { id: "accessibility", label: "辅助功能设置" },
  { id: "telemetry", label: "遥测数据" },
] as const;

export type GameOptionCategory = (typeof gameOptionCategories)[number]["id"];

const labels: Record<GameOptionCategory, Readonly<Record<string, string>>> = {
  fov: { fov: "视场角" },
  online: {
    realmsNotifications: "Realms 通知",
    allowServerListing: "允许列入服务器玩家列表",
    inGameNotification: "游戏内通知",
    sharePresence: "分享游戏状态",
  },
  skin: {
    modelPart_cape: "披风",
    modelPart_jacket: "外套",
    modelPart_left_sleeve: "左袖",
    modelPart_right_sleeve: "右袖",
    modelPart_left_pants_leg: "左裤腿",
    modelPart_right_pants_leg: "右裤腿",
    modelPart_hat: "帽子",
    mainHand: "主手",
  },
  sound: {
    soundCategory_master: "主音量",
    soundCategory_music: "音乐",
    soundCategory_record: "唱片机／音符盒",
    soundCategory_weather: "天气",
    soundCategory_block: "方块",
    soundCategory_hostile: "敌对生物",
    soundCategory_neutral: "友好生物",
    soundCategory_player: "玩家",
    soundCategory_ambient: "环境",
    soundCategory_voice: "语音",
    soundCategory_ui: "界面",
    music: "音乐音量",
    sound: "声音音量",
    soundDevice: "音频设备",
    directionalAudio: "定向音频",
    showSubtitles: "隐藏式字幕",
    musicFrequency: "音乐播放频率",
    showMusicToast: "音乐提示",
  },
  video: {
    graphicsPreset: "预设",
    graphicsMode: "图像品质",
    fancyGraphics: "高品质图像",
    renderDistance: "渲染距离",
    simulationDistance: "模拟距离",
    guiScale: "界面尺寸",
    maxFps: "最大帧率",
    fpsLimit: "帧率限制",
    inactivityFpsLimit: "非活跃时限制帧率",
    enableVsync: "垂直同步",
    fullscreen: "全屏",
    fullscreenResolution: "全屏分辨率",
    macFullscreenMenuVisibility: "全屏菜单栏",
    overrideWidth: "窗口宽度",
    overrideHeight: "窗口高度",
    gamma: "亮度",
    renderClouds: "云",
    cloudRange: "云渲染距离",
    weatherRadius: "天气效果半径",
    particles: "粒子效果",
    ao: "平滑光照",
    biomeBlendRadius: "生物群系混合半径",
    entityDistanceScaling: "实体渲染距离",
    entityShadows: "实体阴影",
    mipmapLevels: "Mipmap 级别",
    textureFiltering: "纹理过滤",
    maxAnisotropyBit: "各向异性过滤级别",
    improvedTransparency: "改进透明显示",
    cutoutLeaves: "树叶镂空",
    chunkSectionFadeInTime: "区块淡入时间",
    chunkUpdatePriority: "区块更新优先级",
    prioritizeChunkUpdates: "区块更新优先级",
    prioritiseChunkUpdates: "区块更新优先级",
    preferredGraphicsBackend: "首选图形后端",
    useVbo: "顶点缓冲器",
    fboEnable: "帧缓冲区",
    anaglyph3d: "红蓝立体效果",
    bobView: "视角摇晃",
    attackIndicator: "攻击指示器",
    showAutosaveIndicator: "显示自动保存指示器",
    screenEffectScale: "屏幕扭曲效果",
    fovEffectScale: "视场角效果",
    darknessEffectScale: "黑暗脉动效果",
    damageTiltStrength: "受伤抖动效果",
    glintSpeed: "附魔光效闪烁速度",
    glintStrength: "附魔光效闪烁强度",
  },
  controls: {
    mouseSensitivity: "鼠标灵敏度",
    invertXMouse: "反转鼠标 X 轴",
    invertYMouse: "反转鼠标 Y 轴",
    mouseWheelSensitivity: "滚轮灵敏度",
    discrete_mouse_scroll: "离散滚动",
    rawMouseInput: "鼠标原始输入",
    touchscreen: "触屏模式",
    autoJump: "自动跳跃",
    toggleSprint: "疾跑模式",
    toggleCrouch: "潜行模式",
    toggleAttack: "攻击模式",
    toggleUse: "使用模式",
    operatorItemsTab: "管理员用品标签页",
    allowClosingGameWithHotkey: "允许使用快捷键关闭游戏",
  },
  language: {
    lang: "游戏语言",
    forceUnicodeFont: "强制使用 Unicode 字体",
    japaneseGlyphVariants: "使用日文字形变体",
  },
  chat: {
    chatVisibility: "聊天可见性",
    chatColors: "聊天颜色",
    chatLinks: "聊天链接",
    chatLinksPrompt: "链接提示",
    chatOpacity: "聊天文本不透明度",
    textBackgroundOpacity: "文本背景不透明度",
    backgroundForChatOnly: "文本背景仅用于聊天",
    chatScale: "聊天缩放",
    chatWidth: "聊天框宽度",
    chatHeightFocused: "聊天框展开高度",
    chatHeightUnfocused: "聊天框收起高度",
    chatLineSpacing: "聊天行距",
    chatDelay: "聊天延迟",
    autoSuggestions: "命令自动补全",
    hideMatchedNames: "隐藏匹配的名称",
    onlyShowSecureChat: "仅显示安全的聊天",
    saveChatDrafts: "保留聊天草稿",
    reducedDebugInfo: "简化调试信息",
    narrator: "复述功能",
  },
  accessibility: {
    narrator: "复述功能",
    narratorHotkey: "复述功能快捷键",
    showSubtitles: "隐藏式字幕",
    highContrast: "高对比度",
    highContrastBlockOutline: "高对比度方块轮廓",
    menuBackgroundBlurriness: "菜单背景模糊程度",
    textBackgroundOpacity: "文本背景不透明度",
    backgroundForChatOnly: "文本背景仅用于聊天",
    chatOpacity: "聊天文本不透明度",
    chatLineSpacing: "聊天行距",
    chatDelay: "聊天延迟",
    notificationDisplayTime: "通知显示时长",
    bobView: "视角摇晃",
    screenEffectScale: "屏幕扭曲效果",
    fovEffectScale: "视场角效果",
    darknessEffectScale: "黑暗脉动效果",
    damageTiltStrength: "受伤抖动效果",
    glintSpeed: "附魔光效闪烁速度",
    glintStrength: "附魔光效闪烁强度",
    hideLightningFlashes: "隐藏天空闪烁效果",
    darkMojangStudiosBackground: "黑白徽标",
    panoramaScrollSpeed: "全景图滚动速度",
    hideSplashTexts: "隐藏闪烁标语",
    rotateWithMinecart: "同步矿车转动",
    autoJump: "自动跳跃",
    toggleSprint: "疾跑模式",
    toggleCrouch: "潜行模式",
  },
  telemetry: {
    telemetryOptInExtra: "发送额外遥测数据",
    snooperEnabled: "匿名信息反馈",
  },
};

function optionLabel(category: GameOptionCategory, key: string) {
  const categoryLabels = labels[category];
  if (Object.prototype.hasOwnProperty.call(categoryLabels, key)) return categoryLabels[key];

  if (category === "sound" && key.startsWith("soundCategory_")) return key;
}

function isVolumeOption(key: string) {
  return key.startsWith("soundCategory_") || key === "music" || key === "sound";
}

function displayValue({ key, value }: GameOption) {
  if (value === "") return key === "soundDevice" ? "默认设备" : "（空）";
  if (value === "true") return "开";
  if (value === "false") return "关";
  const number = Number(value);
  if (value.trim() && Number.isFinite(number)) {
    // Java stores FOV as an offset from 70°, scaled by 1/40.
    if (key === "fov") return `${Math.round(70 + 40 * number)}°`;
    if (isVolumeOption(key)) {
      return `${Math.round(100 * number)}%`;
    }
  }
  return value;
}

function OptionSlider({ option, label, number, saving, onChange }: {
  option: GameOption;
  label: string;
  number: number;
  saving: boolean;
  onChange: (key: string, expected: string, value: string) => Promise<void>;
}) {
  const { key, value } = option;
  const inputRef = useRef<HTMLInputElement>(null);
  const [preview, setPreview] = useState<number | null>(null);
  const isFov = key === "fov";
  const savedPosition = Math.round(isFov ? 70 + 40 * number : 100 * number);
  const position = preview ?? savedPosition;
  const fovLabels: Partial<Record<number, string>> = { 70: "中", 110: "广角" };
  const display = isFov ? (fovLabels[position] ?? `${position}°`) : `${position}%`;

  useEffect(() => {
    const input = inputRef.current;
    if (!input) return;

    // The native change event commits a range input after dragging or using the keyboard.
    function commit(event: Event) {
      const next = (event.currentTarget as HTMLInputElement).valueAsNumber;
      if (saving || next === savedPosition) {
        setPreview(null);
        return;
      }
      const raw = isFov ? (next - 70) / 40 : next / 100;
      void onChange(key, value, String(raw)).finally(() => setPreview(null));
    }

    input.addEventListener("change", commit);
    return () => input.removeEventListener("change", commit);
  }, [isFov, key, onChange, savedPosition, saving, value]);

  return (
    <>
      <dt title={key}>{label}</dt>
      <dd className="game-option-slider">
        <input
          ref={inputRef}
          type="range"
          min={isFov ? 30 : 0}
          max={isFov ? 110 : 100}
          step={1}
          value={position}
          aria-label={label}
          aria-valuetext={display}
          aria-disabled={saving}
          onPointerDown={(event) => { if (saving) event.preventDefault(); }}
          onKeyDown={(event) => { if (saving && event.key !== "Tab") event.preventDefault(); }}
          onChange={(event) => setPreview(event.currentTarget.valueAsNumber)}
        />
        <span aria-hidden="true">{display}</span>
      </dd>
    </>
  );
}

export default function GameOptions({ category, options, saving, onChange }: {
  category: GameOptionCategory | null;
  options: GameOption[] | "missing" | "error" | undefined;
  saving: boolean;
  onChange: (key: string, expected: string, value: string) => Promise<void>;
}) {
  if (options === undefined) return <p role="status">正在读取 options.txt…</p>;
  if (options === "missing") return <p>当前实例没有 options.txt。</p>;
  if (options === "error") return <p role="alert">无法读取当前实例的 options.txt。</p>;
  if (category === null) return <p>选择左侧分类查看选项。</p>;

  const settings = options.flatMap((option, index) => {
    const label = optionLabel(category, option.key);
    if (!label) return [];
    const number = option.value.trim() === "" ? NaN : Number(option.value);
    const isFov = option.key === "fov";
    if ((isFov || isVolumeOption(option.key)) && number >= (isFov ? -1 : 0) && number <= 1) {
      return <OptionSlider key={index} option={option} label={label} number={number} saving={saving} onChange={onChange} />;
    }
    const isBoolean = option.value === "true" || option.value === "false";
    const choices = !(option.key === "ao" && isBoolean) && Object.prototype.hasOwnProperty.call(enumChoices, option.key)
      ? enumChoices[option.key] : undefined;
    const quoted = option.value.startsWith('"') && option.value.endsWith('"');
    const rawChoices = choices?.map(([value, text]) => [quoted ? JSON.stringify(value) : value, text] as const);
    const displayChoice = rawChoices?.find(([value]) => value === option.value);
    // Applying a graphics preset in game also changes the individual video settings.
    const editableChoices = choices
      ? (option.key !== "graphicsPreset" && displayChoice ? rawChoices : undefined)
      : (isBoolean ? booleanChoices : undefined);
    if (editableChoices) {
      return (
        <SaveSelect
          key={index}
          label={label}
          value={option.value}
          options={editableChoices}
          disabled={saving}
          onChange={(value) => onChange(option.key, option.value, value)}
        />
      );
    }
    return (
      <Fragment key={index}>
        <dt title={option.key}>{label}</dt>
        <dd title={option.value}>{displayChoice?.[1] ?? displayValue(option)}</dd>
      </Fragment>
    );
  });
  if (settings.length === 0) return <p>当前实例的 options.txt 中没有此分类的设置。</p>;

  const midpoint = Math.ceil(settings.length / 2);
  return (
    <div className="save-field-columns game-option-columns">
      <dl className="save-fields">{settings.slice(0, midpoint)}</dl>
      {settings.length > 1 && <dl className="save-fields">{settings.slice(midpoint)}</dl>}
    </div>
  );
}

