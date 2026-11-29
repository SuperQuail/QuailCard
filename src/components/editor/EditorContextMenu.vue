<script setup lang="ts">
import { onBeforeUnmount, onMounted } from "vue";

/** 正文右键菜单请求载荷：坐标由调用方钳制进视口，动作权限由编辑器状态决定。 */
export interface EditorContextMenuRequest {
  x: number;
  y: number;
  hasSelection: boolean;
  lookupWord: string | null;
  readOnly: boolean;
  reading: boolean;
  speaking: boolean;
}

/** 快捷行内格式化动作类型。 */
export type EditorFormatAction = "bold" | "italic" | "highlight" | "code" | "strike" | "link";

/** 块级插入动作类型。 */
export type EditorInsertAction = "image" | "table" | "codeblock" | "math" | "callout" | "task" | "hr";

/**
 * 编辑器正文右键菜单：纯展示组件，与文件树菜单、图片右键菜单视觉规范完全一致。
 *
 * 契约：
 * - 不直接操作 CodeMirror 或调用后端，全部动作通过 emit 上抛；
 * - 选中文本时在编辑态与阅读态均提供「朗读选中文本（DeepSeek）」与「复制」；
 * - 无选区且可编辑时提供粘贴与常用 Markdown 块插入入口。
 */
defineProps<{ request: EditorContextMenuRequest }>();

const emit = defineEmits<{
  speak: [];
  "stop-speak": [];
  copy: [];
  cut: [];
  paste: [];
  "paste-plain": [];
  "create-card": [];
  "lookup-word": [];
  format: [action: EditorFormatAction];
  insert: [action: EditorInsertAction];
  close: [];
}>();

/** 菜单项统一样式：对齐 FileTreeMenu 与 ImageContextMenu。 */
const MENU_ITEM = "flex w-full items-center justify-between rounded-md px-2.5 py-1.5 text-left text-[12px] text-ink-2 hover:bg-bg-hover disabled:cursor-not-allowed disabled:opacity-50";
const MENU_SEP = "my-1 border-t border-hairline";

/** Esc 关闭菜单：Teleport 后监听挂在 window 上。 */
function handleKeydown(event: KeyboardEvent): void {
  if (event.key === "Escape") {
    event.preventDefault();
    emit("close");
  }
}

onMounted(() => window.addEventListener("keydown", handleKeydown));
onBeforeUnmount(() => window.removeEventListener("keydown", handleKeydown));
</script>

<template>
  <Teleport to="body">
    <div
      class="modal-panel fixed z-80 w-[188px] p-1"
      role="menu"
      aria-label="编辑器操作"
      :style="{ left: `${request.x}px`, top: `${request.y}px` }"
    >
      <!-- 朗读：有选区时提供 DeepSeek 朗读；朗读进行中可随时停止。 -->
      <button
        v-if="request.hasSelection"
        type="button"
        role="menuitem"
        :class="MENU_ITEM"
        @click="emit('speak')"
      >
        <span>朗读选中文本</span>
        <span class="text-[10px] text-ink-3">DeepSeek</span>
      </button>
      <button
        v-if="request.speaking"
        type="button"
        role="menuitem"
        :class="MENU_ITEM"
        @click="emit('stop-speak')"
      >
        <span>停止朗读</span>
      </button>

      <!-- 学习核心操作：拆卡与查词。 -->
      <template v-if="request.hasSelection && (!request.readOnly || request.lookupWord)">
        <div :class="MENU_SEP" />
        <button
          v-if="!request.readOnly && !request.reading"
          type="button"
          role="menuitem"
          :class="MENU_ITEM"
          @click="emit('create-card')"
        >
          <span>拆成卡片</span>
        </button>
        <button
          v-if="request.lookupWord"
          type="button"
          role="menuitem"
          :class="MENU_ITEM"
          @click="emit('lookup-word')"
        >
          <span>查询词典</span>
        </button>
      </template>

      <!-- 剪贴板动作 -->
      <div v-if="request.hasSelection || request.speaking" :class="MENU_SEP" />
      <button
        v-if="request.hasSelection"
        type="button"
        role="menuitem"
        :class="MENU_ITEM"
        @click="emit('copy')"
      >
        <span>复制</span>
        <span class="text-[10px] text-ink-3">Ctrl+C</span>
      </button>
      <button
        v-if="request.hasSelection && !request.readOnly && !request.reading"
        type="button"
        role="menuitem"
        :class="MENU_ITEM"
        @click="emit('cut')"
      >
        <span>剪切</span>
        <span class="text-[10px] text-ink-3">Ctrl+X</span>
      </button>
      <template v-if="!request.readOnly && !request.reading">
        <button type="button" role="menuitem" :class="MENU_ITEM" @click="emit('paste')">
          <span>粘贴</span>
          <span class="text-[10px] text-ink-3">Ctrl+V</span>
        </button>
        <button type="button" role="menuitem" :class="MENU_ITEM" @click="emit('paste-plain')">
          <span>粘贴为纯文本</span>
        </button>
      </template>

      <!-- 行内格式化（选中文本且编辑态） -->
      <template v-if="request.hasSelection && !request.readOnly && !request.reading">
        <div :class="MENU_SEP" />
        <button type="button" role="menuitem" :class="MENU_ITEM" @click="emit('format', 'bold')">
          <span>加粗</span>
          <span class="text-[10px] text-ink-3">Ctrl+B</span>
        </button>
        <button type="button" role="menuitem" :class="MENU_ITEM" @click="emit('format', 'italic')">
          <span>斜体</span>
          <span class="text-[10px] text-ink-3">Ctrl+I</span>
        </button>
        <button type="button" role="menuitem" :class="MENU_ITEM" @click="emit('format', 'highlight')">
          <span>荧光高亮</span>
          <span class="text-[10px] text-ink-3">Ctrl+Shift+H</span>
        </button>
        <button type="button" role="menuitem" :class="MENU_ITEM" @click="emit('format', 'code')">
          <span>行内代码</span>
          <span class="text-[10px] text-ink-3">Ctrl+E</span>
        </button>
        <button type="button" role="menuitem" :class="MENU_ITEM" @click="emit('format', 'strike')">
          <span>删除线</span>
        </button>
      </template>

      <!-- 块级插入（无选区且编辑态） -->
      <template v-if="!request.hasSelection && !request.readOnly && !request.reading">
        <div :class="MENU_SEP" />
        <button type="button" role="menuitem" :class="MENU_ITEM" @click="emit('insert', 'image')">
          <span>插入图片…</span>
        </button>
        <button type="button" role="menuitem" :class="MENU_ITEM" @click="emit('insert', 'table')">
          <span>插入表格</span>
        </button>
        <button type="button" role="menuitem" :class="MENU_ITEM" @click="emit('insert', 'codeblock')">
          <span>插入代码块</span>
        </button>
        <button type="button" role="menuitem" :class="MENU_ITEM" @click="emit('insert', 'math')">
          <span>插入公式块</span>
        </button>
        <button type="button" role="menuitem" :class="MENU_ITEM" @click="emit('insert', 'callout')">
          <span>插入提示块</span>
        </button>
        <button type="button" role="menuitem" :class="MENU_ITEM" @click="emit('insert', 'task')">
          <span>插入待办项</span>
        </button>
      </template>
    </div>
    <div class="fixed inset-0 z-70" @mousedown="emit('close')" @contextmenu.prevent="emit('close')" />
  </Teleport>
</template>
