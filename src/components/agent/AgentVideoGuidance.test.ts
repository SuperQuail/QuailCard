import { mount } from "@vue/test-utils";
import { expect, test } from "vitest";
import type { VideoGuidance } from "../../domain/videoGuidance";
import AgentVideoGuidance from "./AgentVideoGuidance.vue";

/** 登录类引导：文案由 domain 层给出，组件只负责渲染并把按钮转发成事件。 */
const login: VideoGuidance = {
  kind: "login",
  code: "VIDEO_LOGIN_REQUIRED",
  title: "需要先登录 B 站",
  body: "这个视频要用 B 站账号凭据才能解析。未登录时清晰度上限通常为 480P。登录后可以重新发起这次转换。",
  confirmLabel: "去登录",
};

/** 配置类引导：与登录共用同一个弹窗，只替换标题、正文与主按钮文案。 */
const settings: VideoGuidance = {
  kind: "settings",
  code: "VIDEO_NO_SUBTITLE",
  title: "缺少语音识别配置",
  body: "这个视频没有可用字幕，需要用语音识别转写。请在「设置 → 工具」里选择 DeepSeek 在线识别并绑定带 API Key 的供应商，或改用本地 Whisper。",
  confirmLabel: "打开设置",
};

test("没有引导时不渲染任何对话框", () => {
  const wrapper = mount(AgentVideoGuidance, { props: { guidance: null } });
  expect(wrapper.find('[role="dialog"]').exists()).toBe(false);
  expect(wrapper.text()).toBe("");
  wrapper.unmount();
});

test("登录引导渲染文案，主按钮确认、次按钮仅关闭", async () => {
  const wrapper = mount(AgentVideoGuidance, { props: { guidance: login } });
  expect(wrapper.get('[role="dialog"]').text()).toContain(login.title);
  expect(wrapper.text()).toContain(login.body);
  const labels = wrapper.findAll("button").map((button) => button.text());
  expect(labels).toEqual(["稍后再说", "去登录"]);
  await wrapper.findAll("button")[1].trigger("click");
  expect(wrapper.emitted("confirm")).toHaveLength(1);
  expect(wrapper.emitted("dismiss")).toBeUndefined();
  await wrapper.findAll("button")[0].trigger("click");
  expect(wrapper.emitted("dismiss")).toHaveLength(1);
  expect(wrapper.emitted("confirm")).toHaveLength(1);
  wrapper.unmount();
});

test("配置引导使用「打开设置」而不是登录措辞", async () => {
  const wrapper = mount(AgentVideoGuidance, { props: { guidance: settings } });
  expect(wrapper.get('[role="dialog"]').text()).toContain("缺少语音识别配置");
  expect(wrapper.text()).toContain(settings.body);
  expect(wrapper.findAll("button").map((button) => button.text())).toEqual(["稍后再说", "打开设置"]);
  expect(wrapper.text()).not.toContain("去登录");
  await wrapper.findAll("button")[1].trigger("click");
  expect(wrapper.emitted("confirm")).toHaveLength(1);
  wrapper.unmount();
});
