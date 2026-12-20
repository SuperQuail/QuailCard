import { mount } from "@vue/test-utils";
import { nextTick } from "vue";
import { describe, expect, test, vi } from "vitest";
import CommandPalette from "./CommandPalette.vue";

/** 搜索接口只验证命令派发；全文搜索结果不在命令面板的测试范围内。 */
const mocks = vi.hoisted(() => ({ search: vi.fn().mockResolvedValue({ notes: [], cards: [] }) }));
vi.mock("../services/appState", () => ({ useAppState: () => ({ search: mocks.search }) }));

/** 挂载命令面板并桩化滚动条。 */
function mountPalette() {
  return mount(CommandPalette, { props: { notes: [] }, global: { stubs: { VirtualScrollbar: true } } });
}

describe("CommandPalette 导出命令", () => {
  test("输入导出可筛选到 ZIP 命令，执行后派发 export-vault-zip", async () => {
    const wrapper = mountPalette();
    await wrapper.get("#palette-input").setValue("导出");
    await nextTick();

    const items = wrapper.findAll("li");
    expect(items.map((item) => item.text())).toEqual(["导出当前笔记库为 ZIP"]);
    await items[0].trigger("click");

    expect(wrapper.emitted("run-action")).toEqual([["export-vault-zip"]]);
    expect(wrapper.emitted("close")).toHaveLength(1);
    wrapper.unmount();
  });
});
