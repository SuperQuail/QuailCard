<script setup lang="ts">
/**
 * 设置小节：标题（带一条发丝线）+ 行容器，标题右侧可放一个小节级动作。
 * 契约：只负责分组与留白，行内容全部走默认插槽；行间不画线。
 */
defineProps<{
  title: string;
}>();
</script>

<template>
  <section class="setting-section">
    <div class="setting-section-head">
      <p class="setting-section-title">{{ title }}</p>
      <slot name="action" />
    </div>
    <div class="setting-rows"><slot /></div>
  </section>
</template>
