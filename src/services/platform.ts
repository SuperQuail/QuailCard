import { computed, ref } from "vue";
import type { AppPlatform } from "../domain/types";

/**
 * 运行平台状态：启动数据下发后由 appState 写入，组件只读这里，不自行判断 UA。
 * 默认按 desktop 处理，避免启动数据到达前提前禁用桌面功能。
 */
export const platform = ref<AppPlatform>("desktop");

/** 是否为 Android：Android 暂不支持的入口统一用它禁用或说明。 */
export const isAndroid = computed(() => platform.value === "android");

/** 写入启动数据下发的平台标识；缺失或未知值一律按 desktop 处理。 */
export function setPlatform(value: AppPlatform | undefined | null): void {
  platform.value = value === "android" ? "android" : "desktop";
}

/** 计算实际生效的永久删除开关：Android 没有回收站，始终永久删除。 */
export function effectivePermanentDelete(requested: boolean): boolean {
  return requested || isAndroid.value;
}
