import { describe, expect, test } from "vitest";
import { flushPromises, mount } from "@vue/test-utils";
import CardDeckEditor from "./CardDeckEditor.vue";
import { parseCardDeck, serializeCardDeck } from "../../domain/cardDeck";

const initialJson = serializeCardDeck({
  formatVersion: 1,
  cards: [
    {
      id: "c1",
      kind: "qa",
      front: "什么是 JVM 双亲委派？",
      back: "类加载请求先委派给父加载器处理。",
      detail: "Java 面试",
      rubric: ["先委派父类", "避免重复加载"],
    },
  ],
});

describe("独立卡组编辑器 CardDeckEditor", () => {
  test("支持新增填空卡、一键设为填空并序列化保存", async () => {
    const wrapper = mount(CardDeckEditor, {
      props: {
        notePath: "Java面试/高频.qdeck",
        content: initialJson,
        panelOpen: false,
      },
    });
    await flushPromises();

    expect(wrapper.text()).toContain("什么是 JVM 双亲委派？");

    // 点击左侧底部「填空卡」新增第二页
    const addClozeBtn = wrapper.findAll("button").find((b) => b.text().includes("填空卡") && b.classes().includes("ghost-btn"));
    expect(addClozeBtn).toBeDefined();
    await addClozeBtn!.trigger("click");
    await flushPromises();

    const frontArea = wrapper.findAll("textarea")[0];
    await frontArea.setValue("TCP 使用三次握手建立连接");
    (frontArea.element as HTMLTextAreaElement).setSelectionRange(6, 10);

    const wrapBtn = wrapper.findAll("button").find((b) => b.text().includes("设为填空"));
    expect(wrapBtn).toBeDefined();
    await wrapBtn!.trigger("click");
    await flushPromises();

    const saves = wrapper.emitted("save-content");
    expect(saves && saves.length > 0).toBe(true);
    const lastSaved = saves![saves!.length - 1][1] as string;
    const parsed = parseCardDeck(lastSaved);
    expect(parsed.ok).toBe(true);
    if (parsed.ok) {
      expect(parsed.document.cards).toHaveLength(2);
      expect(parsed.document.cards[1].kind).toBe("cloze");
      expect(parsed.document.cards[1].front).toBe("TCP 使用{{c1::三次握手}}建立连接");
    }
  });

  test("高版本文件触发熔断并进入只读保护，不触发保存", async () => {
    const wrapper = mount(CardDeckEditor, {
      props: {
        notePath: "future.qdeck",
        content: JSON.stringify({ formatVersion: 99, cards: [] }),
        panelOpen: false,
      },
    });
    await flushPromises();

    expect(wrapper.get('[role="alert"]').text()).toContain("更新版本");
    expect(wrapper.emitted("save-content")).toBeUndefined();
  });
});
