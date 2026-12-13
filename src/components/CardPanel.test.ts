import { beforeEach, describe, expect, test, vi } from "vitest";
import { flushPromises, mount } from "@vue/test-utils";
import * as backend from "../api/backend";
import { activeNotePath } from "../services/stores/noteStore";
import CardPanel from "./CardPanel.vue";
import type { NoteCard } from "../domain/types";

/** 构造一张用于展示的卡片；调度字段只取默认值。 */
function card(overrides: Partial<NoteCard> = {}): NoteCard {
  return {
    id: "card-1",
    notePath: "英语/核心词.qword",
    sourceRef: "",
    source: null,
    kind: "vocabulary",
    front: "短暂的",
    back: "ephemeral",
    detail: "/ˈfemərəl/",
    example: "Fame is ephemeral.",
    aliases: [],
    rubricPoints: [],
    position: 0,
    schedulerPhase: "new",
    dueAt: 0,
    intervalDays: 0,
    totalReviews: 0,
    version: 0,
    ...overrides,
  };
}

vi.mock("../api/backend", () => ({
  writeNote: vi.fn(), listHiddenCards: vi.fn(), maintainCard: vi.fn(), listNoteCards: vi.fn().mockResolvedValue([]),
  getStudyStats: vi.fn().mockResolvedValue({}), resolveErrorMessage: String,
}));

describe("笔记卡片维护", () => {
  const path = "笔记.md";
  const target = { path, cardIds: ["card-1"], expectedRevision: 7 };
  const hiddenTarget = { ...target, expectedRevision: 42 };
  const confirm = vi.fn().mockResolvedValue(true);

  /** 模拟父层传入的普通列表，隐藏卡片只通过维护接口提供。 */
  function panel(cards: NoteCard[] = []) {
    const wrapper = mount(CardPanel, { props: { cards, activeCardId: null, confirm } });
    /** 等待确认与列表刷新完成后再断言按钮状态。 */
    async function click(label: string) {
      const button = wrapper.findAll("button").find((item) => item.text() === label || item.attributes("title") === label);
      expect(button).toBeDefined();
      await button!.trigger("click");
      await flushPromises();
    }
    return { wrapper, click };
  }

  beforeEach(() => {
    vi.clearAllMocks();
    activeNotePath.value = path;
    vi.mocked(backend.maintainCard).mockResolvedValue({ revision: 8, undoId: "u1" });
    vi.mocked(backend.listHiddenCards).mockResolvedValue({ items: [], revision: 42, hasMore: false, nextOffset: null });
  });

  test("已选笔记的当前列表清空后仍可切换卡片状态", async () => {
    const { wrapper } = panel([card({ notePath: path })]);
    const labels = () => wrapper.findAll("button[aria-pressed]").map((button) => button.text());
    expect(labels()).toEqual(["当前", "归档", "回收站"]);
    await wrapper.setProps({ cards: [] });
    expect(wrapper.text()).toContain("还没有卡片");
    expect(labels()).toEqual(["当前", "归档", "回收站"]);
    wrapper.unmount();
  });

  test("取消删除不写入，确认后移入回收站并允许撤销", async () => {
    const { wrapper, click } = panel([card({ notePath: path, revision: 7 })]);
    confirm.mockResolvedValueOnce(false);
    await click("移至回收站");
    expect(backend.maintainCard).not.toHaveBeenCalled();
    await click("移至回收站");
    expect(backend.maintainCard).toHaveBeenCalledWith({ name: "delete_card", args: { ...target, mode: "trash", confirmDelete: true } });
    expect(backend.listNoteCards).toHaveBeenCalledWith(path);
    await click("撤销");
    expect(backend.maintainCard).toHaveBeenLastCalledWith({ name: "undo_card_edit", args: { path, undoId: "u1" } });
    wrapper.unmount();
  });

  test("暂停、启用和归档使用状态接口，已暂停卡不显示今日", async () => {
    const item = card({ notePath: path, revision: 7 });
    const { wrapper, click } = panel([item]);
    await click("暂停复习");
    await wrapper.setProps({ cards: [{ ...item, status: "suspended" }] });
    expect(wrapper.text()).toContain("已暂停");
    expect(wrapper.text()).not.toContain("今日");
    expect(wrapper.get("footer button").attributes("disabled")).toBeDefined();
    await click("恢复复习");
    await click("归档卡片");
    expect(vi.mocked(backend.maintainCard).mock.calls).toEqual(["suspended", "active", "archived"].map((status) => [
      { name: "set_card_status", args: { ...target, status } },
    ]));
    wrapper.unmount();
  });

  test.each(["archived", "trashed"] as const)("无普通卡片时可分页预览并恢复 %s", async (status) => {
    const { wrapper, click } = panel();
    const item = card({ notePath: path, status, revision: 7, rubricPoints: ["评分要点"] });
    vi.mocked(backend.listHiddenCards)
      .mockResolvedValueOnce({ items: [card({ ...item, id: "other", front: "第一页" })], revision: 42, hasMore: true, nextOffset: 200 })
      .mockResolvedValueOnce({ items: [item], revision: 42, hasMore: false, nextOffset: null });
    await click(status === "archived" ? "归档" : "回收站");
    expect(backend.listHiddenCards).toHaveBeenCalledWith(path, status, 200);
    expect(wrapper.findAll("li")).toHaveLength(2);
    expect(wrapper.text()).toContain("评分要点");
    expect(wrapper.find('[title="编辑卡片"]').exists()).toBe(false);
    await wrapper.findAll("li")[1].get("button").trigger("click");
    await flushPromises();
    expect(backend.maintainCard).toHaveBeenCalledWith(status === "archived"
      ? { name: "set_card_status", args: { ...hiddenTarget, status: "active" } }
      : { name: "delete_card", args: { ...hiddenTarget, mode: "restore" } });
    expect(wrapper.findAll("li")).toHaveLength(0);
    wrapper.unmount();
  });

  test("永久删除仅在回收站确认后执行，不提供撤销", async () => {
    const { wrapper, click } = panel();
    expect(wrapper.text()).not.toContain("永久删除");
    vi.mocked(backend.listHiddenCards).mockResolvedValueOnce({
      items: [card({ notePath: path, status: "trashed", revision: 7 })], revision: 42, hasMore: false, nextOffset: null,
    });
    await click("回收站");
    await click("永久删除");
    expect(confirm).toHaveBeenCalledWith(expect.objectContaining({ body: expect.stringContaining("无法撤销") }));
    expect(backend.maintainCard).toHaveBeenCalledWith({ name: "delete_card", args: { ...hiddenTarget, mode: "permanent", confirmDelete: true } });
    expect(wrapper.text()).not.toContain("撤销");
    wrapper.unmount();
  });
});

describe("单词组卡片区", () => {
  test("只读展示：隐藏编辑、删除、AI 拆卡与手动添加，保留复习本组", async () => {
    const wrapper = mount(CardPanel, { props: { cards: [card()], activeCardId: null, wordGroup: true } });
    expect(wrapper.find("header").exists()).toBe(false);
    expect(wrapper.find('[title="编辑卡片"]').exists()).toBe(false);
    expect(wrapper.find('[title="删除卡片"]').exists()).toBe(false);
    expect(wrapper.text()).not.toContain("AI 拆卡");
    expect(wrapper.text()).not.toContain("手动添加");
    expect(wrapper.get("footer").text()).toContain("复习本组");
    await wrapper.get("footer button").trigger("click");
    expect(wrapper.emitted("start-review")).toHaveLength(1);
    // 收起侧栏只由标签栏按钮负责，面板头不再重复一个。
    expect(wrapper.find('[title="收起侧栏"]').exists()).toBe(false);
    wrapper.unmount();
  });

  test("全组暂停时标明状态并禁用正式复习和打字", () => {
    const wrapper = mount(CardPanel, { props: { cards: [card({ status: "suspended" })], activeCardId: null, wordGroup: true } });
    expect(wrapper.text()).toContain("已暂停");
    expect(wrapper.text()).not.toContain("今日");
    expect(wrapper.findAll("footer button").every((button) => button.attributes("disabled") !== undefined)).toBe(true);
    wrapper.unmount();
  });

  test("空组提示还没有单词，不出现 AI 拆卡入口", () => {
    const wrapper = mount(CardPanel, { props: { cards: [], activeCardId: null, wordGroup: true } });
    expect(wrapper.text()).toContain("还没有单词");
    expect(wrapper.text()).toContain("填写单词与释义后自动生成卡片");
    expect(wrapper.text()).not.toContain("AI 拆卡");
    wrapper.unmount();
  });

  test("单词组仍可进入打字背诵：单词来自本组卡片", async () => {
    const wrapper = mount(CardPanel, { props: { cards: [card()], activeCardId: null, wordGroup: true } });
    const typing = wrapper.findAll("button").find((item) => item.text().includes("打字背诵单词"));
    expect(typing).toBeTruthy();
    expect((typing?.element as HTMLButtonElement).disabled).toBe(false);
    await typing?.trigger("click");
    expect(wrapper.emitted("start-typing")).toEqual([[]]);
    wrapper.unmount();
  });

  test("Markdown 笔记保持原有卡片操作", async () => {
    const wrapper = mount(CardPanel, { props: { cards: [card({ notePath: "英语/笔记.md" })], activeCardId: null } });
    expect(wrapper.find('[title="编辑卡片"]').exists()).toBe(true);
    expect(wrapper.text()).toContain("AI 拆卡");
    expect(wrapper.text()).toContain("手动添加");
    expect(wrapper.text()).toContain("复习这篇笔记");
    await wrapper.get('[title="编辑卡片"]').trigger("click");
    expect(wrapper.emitted("edit-card")).toEqual([["card-1"]]);
    wrapper.unmount();
  });
});

describe("卡片面板入口", () => {
  test("有单词卡时可以进入打字背诵并上抛事件", async () => {
    const wrapper = mount(CardPanel, { props: { cards: [card({ id: "c1" })], activeCardId: null } });
    const typing = wrapper.findAll("button").find((item) => item.text().includes("打字背诵单词"));
    expect(typing).toBeTruthy();
    expect((typing?.element as HTMLButtonElement).disabled).toBe(false);
    await typing?.trigger("click");
    expect(wrapper.emitted("start-typing")).toEqual([[]]);
  });

  test("只有问答卡时按钮禁用，避免进入没有可打内容的练习", () => {
    const wrapper = mount(CardPanel, { props: { cards: [card({ id: "q1", kind: "qa" })], activeCardId: null } });
    const typing = wrapper.findAll("button").find((item) => item.text().includes("打字背诵单词"));
    expect((typing?.element as HTMLButtonElement).disabled).toBe(true);
  });
});
