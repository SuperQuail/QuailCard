<script setup lang="ts">
/**
 * 设置分段选择：选项少而固定时替代下拉框，全部选项一眼可见、点一下即生效。
 * 契约：内部用原生单选框，键盘方向键与读屏行为交给浏览器；新值通过 update:modelValue 上抛。
 */
defineProps<{
  modelValue: string;
  options: Array<{ id: string; label: string }>;
  /** 单选框组名：同一页面内不能重复，否则两组会互相串值。 */
  name: string;
  /** 读屏用的组标签。 */
  label: string;
}>();

const emit = defineEmits<{
  "update:modelValue": [value: string];
}>();

/** 原生单选框只在选中时触发 change，直接把它的值上抛。 */
function select(event: Event): void {
  emit("update:modelValue", (event.target as HTMLInputElement).value);
}
</script>

<template>
  <div class="setting-segmented" role="radiogroup" :aria-label="label">
    <label v-for="option in options" :key="option.id" class="setting-segmented-item">
      <input
        type="radio"
        class="sr-only"
        :name="name"
        :value="option.id"
        :checked="modelValue === option.id"
        @change="select"
      />
      <span>{{ option.label }}</span>
    </label>
  </div>
</template>
