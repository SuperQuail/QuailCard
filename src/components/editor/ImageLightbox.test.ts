import { mount } from "@vue/test-utils";
import { describe, expect, it } from "vitest";
import ImageLightbox from "./ImageLightbox.vue";

describe("ImageLightbox", () => {
  it("渲染大图并支持缩放与 Esc 关闭", async () => {
    const wrapper = mount(ImageLightbox, {
      props: {
        image: {
          dataUrl: "data:image/png;base64,abc",
          alt: "架构图",
          source: "attachments/arch.png",
        },
      },
      global: { stubs: { Teleport: true } },
    });

    expect(wrapper.find("img").attributes("alt")).toBe("架构图");
    expect(wrapper.text()).toContain("100%");

    await wrapper.find('button[aria-label="放大"]').trigger("click");
    expect(wrapper.text()).toContain("125%");

    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
    expect(wrapper.emitted("close")).toHaveLength(1);
    wrapper.unmount();
  });
});
