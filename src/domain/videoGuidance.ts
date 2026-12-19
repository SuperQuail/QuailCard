/** Agent 视频工具缺少登录或转写配置时的引导信息；只按后端公开错误码判定。 */
export type VideoGuidanceKind = "login" | "settings";

/** 一条引导弹窗所需的全部文案；code 保留触发它的公开错误码，便于去重与排查。 */
export interface VideoGuidance {
  kind: VideoGuidanceKind;
  code: string;
  title: string;
  body: string;
  confirmLabel: string;
}

/** 不含错误码的文案模板：同一类错误的多个公开码共用一套措辞。 */
type GuidanceTemplate = Omit<VideoGuidance, "code">;

/** 缺少 B 站账号凭据：引导去登录，未登录时清晰度受限但不影响其它功能。 */
const LOGIN: GuidanceTemplate = {
  kind: "login",
  title: "需要先登录 B 站",
  body: "这个视频要用 B 站账号凭据才能解析。未登录时清晰度上限通常为 480P。登录后可以重新发起这次转换。",
  confirmLabel: "去登录",
};

/** 本地 whisper-cli 或语音模型缺失：需要用户在设置里指定路径并下载模型。 */
const COMPONENT: GuidanceTemplate = {
  kind: "settings",
  title: "缺少本地转写组件",
  body: "未找到 whisper-cli，或语音模型尚未下载。请在「设置 → 工具」里指定组件路径、下载模型后重新检测。",
  confirmLabel: "打开设置",
};

/** 视频没有字幕且语音识别供应商未配好：引导配置在线识别或改用本地 Whisper。 */
const ASR_CONFIG: GuidanceTemplate = {
  kind: "settings",
  title: "缺少语音识别配置",
  body: "这个视频没有可用字幕，需要用语音识别转写。请在「设置 → 工具」里选择 DeepSeek 在线识别并绑定带 API Key 的供应商，或改用本地 Whisper。",
  confirmLabel: "打开设置",
};

/** 公开错误码到文案模板的唯一映射；用 Map 避免原型键被当成有效错误码。 */
const TEMPLATES = new Map<string, GuidanceTemplate>([
  ["VIDEO_LOGIN_REQUIRED", LOGIN],
  ["VIDEO_CREDENTIAL_INVALID", LOGIN],
  ["VIDEO_COMPONENT_MISSING", COMPONENT],
  ["VIDEO_ASR_MODEL_MISSING", COMPONENT],
  ["VIDEO_NO_SUBTITLE", ASR_CONFIG],
  ["VIDEO_ASR_UNAVAILABLE", ASR_CONFIG],
  ["ASR_PROVIDER_NOT_CONFIGURED", ASR_CONFIG],
  ["ASR_PROVIDER_NOT_FOUND", ASR_CONFIG],
  ["PROVIDER_CREDENTIAL_MISSING", ASR_CONFIG],
  ["ASR_AUTH_FAILED", ASR_CONFIG],
]);

/** 按公开错误码返回引导文案；未知码返回 null，不从自然语言推断失败原因。 */
export function videoGuidanceFor(code: string): VideoGuidance | null {
  const template = TEMPLATES.get(code);
  return template ? { ...template, code } : null;
}
