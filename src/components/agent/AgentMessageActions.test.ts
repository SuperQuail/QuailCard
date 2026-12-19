import { afterEach, describe, expect, test, vi } from "vitest";
import { mount } from "@vue/test-utils";
import AgentMessageActions from "./AgentMessageActions.vue";

const writeText = vi.fn();

afterEach(() => {
  writeText.mockReset();
  document.body.innerHTML = "";
});

function stubClipboard(): void {
  Object.defineProperty(navigator, "clipboard", {
    configurable: true,
    value: { writeText: writeText.mockResolvedValue(undefined) },
  });
}

describe("AgentMessageActions", () => {
  test("提供 Markdown 复制、纯文本复制、引用、创建分支和两步确认删除，且不包含 Trace", async () => {
    stubClipboard();
    const wrapper = mount(AgentMessageActions, {
      props: {
        text: "## 标题\n\n包含 **加粗** 与 `code`",
        canCopy: true,
        canQuote: true,
        canBranch: true,
        canDelete: true,
      },
      attachTo: document.body,
    });

    await wrapper.get('button[aria-label="更多消息操作"]').trigger("click");
    const menu = document.body.querySelector('[role="menu"]')!;
    expect(menu.textContent).toContain("复制为 Markdown");
    expect(menu.textContent).toContain("复制为纯文本");
    expect(menu.textContent).toContain("引用这条消息");
    expect(menu.textContent).toContain("创建分支");
    expect(menu.textContent).toContain("删除消息");
    expect(menu.textContent).not.toContain("Trace");
    expect(menu.textContent).not.toContain("轨迹");

    // 复制为纯文本：去除 Markdown 标记
    const plainBtn = Array.from(menu.querySelectorAll("button")).find(b => b.textContent?.includes("复制为纯文本"))!;
    plainBtn.click();
    await wrapper.vm.$nextTick();
    expect(writeText).toHaveBeenCalledWith("标题\n\n包含 加粗 与 code");

    // 复制为 Markdown：保留原始语法
    await wrapper.get('button[aria-label="复制为 Markdown"]').trigger("click");
    expect(writeText).toHaveBeenLastCalledWith("## 标题\n\n包含 **加粗** 与 `code`");

    // 引用消息
    await wrapper.get('button[aria-label="更多消息操作"]').trigger("click");
    Array.from(document.body.querySelectorAll<HTMLButtonElement>('[role="menu"] button'))
      .find(b => b.textContent?.includes("引用这条消息"))!.click();
    await wrapper.vm.$nextTick();
    expect(wrapper.emitted("quote")).toHaveLength(1);

    // 创建分支
    await wrapper.get('button[aria-label="更多消息操作"]').trigger("click");
    Array.from(document.body.querySelectorAll<HTMLButtonElement>('[role="menu"] button'))
      .find(b => b.textContent?.includes("创建分支"))!.click();
    await wrapper.vm.$nextTick();
    expect(wrapper.emitted("branch")).toHaveLength(1);

    // 删除需二次确认
    await wrapper.get('button[aria-label="更多消息操作"]').trigger("click");
    Array.from(document.body.querySelectorAll<HTMLButtonElement>('[role="menu"] button'))
      .find(b => b.textContent?.includes("删除消息"))!.click();
    await wrapper.vm.$nextTick();
    expect(wrapper.emitted("delete")).toBeUndefined();
    expect(document.body.textContent).toContain("已生成的笔记和卡片会保留");
    Array.from(document.body.querySelectorAll<HTMLButtonElement>('[role="menu"] button'))
      .find(b => b.textContent?.includes("确认删除"))!.click();
    await wrapper.vm.$nextTick();
    expect(wrapper.emitted("delete")).toHaveLength(1);
    wrapper.unmount();
  });

  test("忙碌态禁止创建分支与删除，Esc 可收起菜单", async () => {
    const wrapper = mount(AgentMessageActions, {
      props: {
        text: "回复",
        canCopy: true,
        canQuote: true,
        canBranch: true,
        canDelete: true,
        busy: true,
      },
      attachTo: document.body,
    });
    await wrapper.get('button[aria-label="更多消息操作"]').trigger("click");
    const buttons = Array.from(document.body.querySelectorAll('[role="menu"] button'));
    const branchBtn = buttons.find(b => b.textContent?.includes("创建分支")) as HTMLButtonElement;
    const deleteBtn = buttons.find(b => b.textContent?.includes("删除消息")) as HTMLButtonElement;
    expect(branchBtn.disabled).toBe(true);
    expect(deleteBtn.disabled).toBe(true);

    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
    await wrapper.vm.$nextTick();
    expect(document.body.querySelector('[role="menu"]')).toBeNull();
    wrapper.unmount();
  });

  test("重新生成直接显示在行内操作栏而非菜单内，历史轮次需确认后触发", async () => {
    const latest = mount(AgentMessageActions, {
      props: { text: "最新回复", canCopy: true, canRegenerate: true, confirmRegenerate: false, canDelete: true },
      attachTo: document.body,
    });
    await latest.get('button[aria-label="更多消息操作"]').trigger("click");
    expect(document.body.querySelector('[role="menu"]')?.textContent).not.toContain("重新生成");
    await latest.get('button[aria-label="重新生成"]').trigger("click");
    expect(latest.emitted("regenerate")).toHaveLength(1);
    latest.unmount();

    const earlier = mount(AgentMessageActions, {
      props: { text: "早期回复", canCopy: true, canRegenerate: true, confirmRegenerate: true },
      attachTo: document.body,
    });
    await earlier.get('button[aria-label="重新生成"]').trigger("click");
    expect(earlier.emitted("regenerate")).toBeUndefined();
    const dialog = document.body.querySelector('[aria-label="确认重新生成"]')!;
    expect(dialog.textContent).toContain("其后的对话将被移除");
    Array.from(dialog.querySelectorAll<HTMLButtonElement>("button"))
      .find(b => b.textContent?.includes("确认重新生成"))!.click();
    await earlier.vm.$nextTick();
    expect(earlier.emitted("regenerate")).toHaveLength(1);
    earlier.unmount();
  });
});
