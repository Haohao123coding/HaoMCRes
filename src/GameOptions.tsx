import { Fragment } from "react";

export type GameOption = { key: string; value: string };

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
    "key_key.forward": "前进",
    "key_key.left": "向左移动",
    "key_key.back": "后退",
    "key_key.right": "向右移动",
    "key_key.jump": "跳跃",
    "key_key.sneak": "潜行",
    "key_key.sprint": "疾跑",
    "key_key.inventory": "打开物品栏",
    "key_key.swapOffhand": "交换主手与副手物品",
    "key_key.drop": "丢弃物品",
    "key_key.use": "使用物品／放置方块",
    "key_key.attack": "攻击／摧毁",
    "key_key.pickItem": "选取方块",
    "key_key.chat": "打开聊天栏",
    "key_key.command": "打开命令栏",
    "key_key.playerlist": "列出玩家",
    "key_key.socialInteractions": "社交屏幕",
    "key_key.screenshot": "截图",
    "key_key.togglePerspective": "切换视角",
    "key_key.smoothCamera": "平滑视角",
    "key_key.fullscreen": "切换全屏",
    "key_key.spectatorOutlines": "突出旁观玩家",
    "key_key.advancements": "打开进度",
    "key_key.saveToolbarActivator": "保存快捷栏",
    "key_key.loadToolbarActivator": "加载快捷栏",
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

  if (category === "controls" && key.startsWith("key_")) {
    const hotbarSlot = /^key_key\.hotbar\.([1-9])$/.exec(key);
    return hotbarSlot ? `快捷栏第 ${hotbarSlot[1]} 格` : key;
  }
  if (category === "sound" && key.startsWith("soundCategory_")) return key;
}

function displayValue({ key, value }: GameOption) {
  if (value === "") return key === "soundDevice" ? "默认设备" : "（空）";
  if (value === "true") return "开";
  if (value === "false") return "关";
  const number = Number(value);
  if (value.trim() && Number.isFinite(number)) {
    // Java stores FOV as an offset from 70°, scaled by 1/40.
    if (key === "fov") return `${Math.round(70 + 40 * number)}°`;
    if (key.startsWith("soundCategory_") || key === "music" || key === "sound") {
      return `${Math.round(100 * number)}%`;
    }
  }
  return value;
}

export default function GameOptions({ category, options }: {
  category: GameOptionCategory | null;
  options: GameOption[] | "missing" | "error" | undefined;
}) {
  if (options === undefined) return <p role="status">正在读取 options.txt…</p>;
  if (options === "missing") return <p>当前实例没有 options.txt。</p>;
  if (options === "error") return <p role="alert">无法读取当前实例的 options.txt。</p>;
  if (category === null) return <p>选择左侧分类查看选项。</p>;

  const settings = options.flatMap((option, index) => {
    const label = optionLabel(category, option.key);
    return label ? (
      <Fragment key={index}>
        <dt title={option.key}>{label}</dt>
        <dd title={option.value}>{displayValue(option)}</dd>
      </Fragment>
    ) : [];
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

