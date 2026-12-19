import { afterEach, describe, expect, test } from "vitest";
import { effectivePermanentDelete, isAndroid, platform, setPlatform } from "./platform";

afterEach(() => setPlatform("desktop"));

describe("运行平台 helper", () => {
  test("缺省按桌面处理，Android 标识才开启 isAndroid", () => {
    setPlatform(undefined);
    expect(platform.value).toBe("desktop");
    expect(isAndroid.value).toBe(false);
    setPlatform("android");
    expect(platform.value).toBe("android");
    expect(isAndroid.value).toBe(true);
    setPlatform("desktop");
    expect(isAndroid.value).toBe(false);
  });

  test("effectivePermanentDelete 在 Android 上始终为 true", () => {
    setPlatform("desktop");
    expect(effectivePermanentDelete(false)).toBe(false);
    expect(effectivePermanentDelete(true)).toBe(true);
    setPlatform("android");
    expect(effectivePermanentDelete(false)).toBe(true);
    expect(effectivePermanentDelete(true)).toBe(true);
  });
});
