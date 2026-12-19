import { expect, test } from "vitest";
import { videoGuidanceFor } from "./videoGuidance";

test("登录类错误码引导去登录，并原样保留错误码", () => {
  expect(videoGuidanceFor("VIDEO_LOGIN_REQUIRED")).toEqual({
    kind: "login",
    code: "VIDEO_LOGIN_REQUIRED",
    title: "需要先登录 B 站",
    body: "这个视频要用 B 站账号凭据才能解析。未登录时清晰度上限通常为 480P。登录后可以重新发起这次转换。",
    confirmLabel: "去登录",
  });
  expect(videoGuidanceFor("VIDEO_CREDENTIAL_INVALID")).toEqual({
    kind: "login",
    code: "VIDEO_CREDENTIAL_INVALID",
    title: "需要先登录 B 站",
    body: "这个视频要用 B 站账号凭据才能解析。未登录时清晰度上限通常为 480P。登录后可以重新发起这次转换。",
    confirmLabel: "去登录",
  });
});

test("本地组件缺失引导去设置指定路径并下载模型", () => {
  for (const code of ["VIDEO_COMPONENT_MISSING", "VIDEO_ASR_MODEL_MISSING"]) {
    expect(videoGuidanceFor(code)).toEqual({
      kind: "settings",
      code,
      title: "缺少本地转写组件",
      body: "未找到 whisper-cli，或语音模型尚未下载。请在「设置 → 工具」里指定组件路径、下载模型后重新检测。",
      confirmLabel: "打开设置",
    });
  }
});

test("语音识别配置缺失引导去设置绑定供应商", () => {
  for (const code of ["VIDEO_NO_SUBTITLE", "VIDEO_ASR_UNAVAILABLE", "ASR_PROVIDER_NOT_CONFIGURED",
    "ASR_PROVIDER_NOT_FOUND", "PROVIDER_CREDENTIAL_MISSING", "ASR_AUTH_FAILED"]) {
    expect(videoGuidanceFor(code)).toEqual({
      kind: "settings",
      code,
      title: "缺少语音识别配置",
      body: "这个视频没有可用字幕，需要用语音识别转写。请在「设置 → 工具」里选择 DeepSeek 在线识别并绑定带 API Key 的供应商，或改用本地 Whisper。",
      confirmLabel: "打开设置",
    });
  }
});

test("其它错误码不弹引导，原型键也不会被误判", () => {
  for (const code of ["", "VIDEO_CANCELLED", "AGENT_CANCELLED", "TOOL_FAILED", "VIDEO_LOGIN_REQUIRED ",
    "video_login_required", "constructor", "toString", "__proto__"]) {
    expect(videoGuidanceFor(code)).toBeNull();
  }
});

test("返回对象携带传入的错误码而不是模板中的固定值", () => {
  const guidance = videoGuidanceFor("PROVIDER_CREDENTIAL_MISSING");
  expect(guidance?.code).toBe("PROVIDER_CREDENTIAL_MISSING");
  expect(guidance?.kind).toBe("settings");
});
