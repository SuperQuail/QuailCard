<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, watch } from "vue";
import { AtSign, Check, Copy, FileText, GitBranch, MoreHorizontal, RotateCw, Trash2 } from "@lucide/vue";
import { markdownToPlainText } from "../../markdown/plainText";

const props = withDefaults(defineProps<{
  text?: string;
  canCopy?: boolean;
  canRegenerate?: boolean;
  confirmRegenerate?: boolean;
  regenerateDisabled?: boolean;
  canQuote?: boolean;
  canBranch?: boolean;
  canDelete?: boolean;
  busy?: boolean;
  align?: "left" | "right";
}>(), {
  text: "",
  canCopy: false,
  canRegenerate: false,
  confirmRegenerate: false,
  regenerateDisabled: false,
  canQuote: false,
  canBranch: false,
  canDelete: false,
  busy: false,
  align: "left",
});

const emit = defineEmits<{
  regenerate: [];
  quote: [];
  branch: [];
  delete: [];
}>();

const trigger = ref<HTMLButtonElement | null>(null);
const regenerateTrigger = ref<HTMLButtonElement | null>(null);
const menu = ref<HTMLElement | null>(null);
const regeneratePopover = ref<HTMLElement | null>(null);
const open = ref(false);
const regenerateOpen = ref(false);
const confirmingDelete = ref(false);
const feedback = ref("");
const position = ref({ left: "0px", top: "0px" });
const regeneratePosition = ref({ left: "0px", top: "0px" });
let feedbackTimer: ReturnType<typeof setTimeout> | undefined;

const hasCopyActions = computed(() => props.canCopy && !!props.text);
const hasTopGroup = computed(() => hasCopyActions.value || props.canQuote);
const hasMenuItems = computed(() => hasTopGroup.value || props.canBranch || props.canDelete);
const isRegenerateDisabled = computed(() => props.busy || props.regenerateDisabled);
const anyPopoverOpen = computed(() => open.value || regenerateOpen.value);

/** 写入剪贴板并给出短暂反馈；优先异步剪贴板，不可用时回退临时文本框。 */
async function copyContent(value: string, label: string): Promise<void> {
  try {
    if (navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(value);
    } else {
      const area = document.createElement("textarea");
      area.value = value;
      area.style.position = "fixed";
      area.style.opacity = "0";
      document.body.appendChild(area);
      area.select();
      document.execCommand("copy");
      area.remove();
    }
    feedback.value = label;
  } catch {
    feedback.value = "未能复制，请手动选择文字";
  }
  clearTimeout(feedbackTimer);
  feedbackTimer = setTimeout(() => { feedback.value = ""; }, 1800);
}

/** 复制原始 Markdown 正文，保留语法与结构。 */
function copyMarkdown(): void {
  close();
  void copyContent(props.text, "已复制");
}

/** 转为干净纯文本后复制，方便直接粘贴到外部文档或表格。 */
function copyPlainText(): void {
  close();
  const plain = markdownToPlainText(props.text) || props.text;
  void copyContent(plain, "已复制纯文本");
}

/** 把浮层定位到指定触发按钮附近并夹在视口内，防止被裁切。 */
function placeElement(anchorEl: HTMLElement | null, panelEl: HTMLElement | null, fallbackWidth: number, fallbackHeight: number): { left: string; top: string } {
  const anchor = anchorEl?.getBoundingClientRect();
  if (!anchor) return { left: "0px", top: "0px" };
  const width = panelEl?.offsetWidth || fallbackWidth;
  const height = panelEl?.offsetHeight || fallbackHeight;
  const margin = 10;
  const preferredLeft = props.align === "right" ? anchor.right - width : anchor.left;
  const left = Math.min(Math.max(margin, preferredLeft), Math.max(margin, window.innerWidth - width - margin));
  const below = anchor.bottom + 6;
  const top = below + height <= window.innerHeight - margin
    ? below
    : Math.max(margin, anchor.top - height - 6);
  return { left: `${Math.round(left)}px`, top: `${Math.round(top)}px` };
}

/** 重新校准当前打开浮层的位置。 */
function place(): void {
  if (open.value) position.value = placeElement(trigger.value, menu.value, 184, 220);
  if (regenerateOpen.value) regeneratePosition.value = placeElement(regenerateTrigger.value, regeneratePopover.value, 220, 104);
}

/** 关闭菜单并复位二次确认状态；键盘关闭时恢复触发按钮焦点。 */
function close(restoreFocus = false): void {
  const wasRegenerate = regenerateOpen.value && !open.value;
  open.value = false;
  regenerateOpen.value = false;
  confirmingDelete.value = false;
  if (restoreFocus) (wasRegenerate ? regenerateTrigger.value : trigger.value)?.focus();
}

/** 切换更多菜单开关，展开后按真实尺寸校准位置。 */
function toggleMenu(): void {
  if (open.value) {
    close();
    return;
  }
  regenerateOpen.value = false;
  confirmingDelete.value = false;
  open.value = true;
  void nextTick(place);
}

/** 快捷重新生成：最新一轮直接触发，历史轮次先轻量确认避免误删后续对话。 */
function handleRegenerateClick(): void {
  if (isRegenerateDisabled.value) return;
  open.value = false;
  confirmingDelete.value = false;
  if (!props.confirmRegenerate) {
    emit("regenerate");
    return;
  }
  if (regenerateOpen.value) {
    regenerateOpen.value = false;
    return;
  }
  regenerateOpen.value = true;
  void nextTick(place);
}

/** 确认倒回并重新生成历史轮次。 */
function confirmRegenerateAction(): void {
  if (isRegenerateDisabled.value) return;
  close();
  emit("regenerate");
}

/** 点击菜单和触发按钮以外区域时收起浮层。 */
function handleOutside(event: Event): void {
  const target = event.target as Node;
  if (menu.value?.contains(target) || trigger.value?.contains(target)
    || regeneratePopover.value?.contains(target) || regenerateTrigger.value?.contains(target)) return;
  close();
}

/** Esc 优先关闭当前菜单，不穿透触发外层面板或草稿决策取消。 */
function handleEscape(event: KeyboardEvent): void {
  if (event.key !== "Escape" || event.isComposing) return;
  event.preventDefault();
  event.stopPropagation();
  close(true);
}

/** 仅在菜单展开时绑定全局监听，避免每条消息长期占用事件处理器。 */
function detach(): void {
  window.removeEventListener("resize", place);
  window.removeEventListener("scroll", place, true);
  window.removeEventListener("pointerdown", handleOutside, true);
  window.removeEventListener("keydown", handleEscape, true);
}

/** 触发引用：关闭菜单并通知工作区填充输入框引用条。 */
function quoteMessage(): void {
  close();
  emit("quote");
}

/** 触发创建分支：忙碌态下忽略重复点击。 */
function branchFromHere(): void {
  if (props.busy) return;
  close();
  emit("branch");
}

/** 确认删除单条消息：关闭菜单后交给工作区调用后端。 */
function confirmDelete(): void {
  if (props.busy) return;
  close();
  emit("delete");
}

watch(anyPopoverOpen, (visible) => {
  if (!visible) {
    detach();
    return;
  }
  window.addEventListener("resize", place);
  window.addEventListener("scroll", place, true);
  window.addEventListener("pointerdown", handleOutside, true);
  window.addEventListener("keydown", handleEscape, true);
});
watch(confirmingDelete, () => {
  if (open.value) void nextTick(place);
});
watch(isRegenerateDisabled, (disabled) => {
  if (disabled && regenerateOpen.value) regenerateOpen.value = false;
});
watch(() => props.busy, (busy) => {
  if (busy && confirmingDelete.value) confirmingDelete.value = false;
});
onBeforeUnmount(() => {
  clearTimeout(feedbackTimer);
  detach();
});
</script>

<template>
  <div v-if="hasCopyActions || canRegenerate || hasMenuItems" class="msg-actions" :class="align === 'right' ? 'justify-end' : 'justify-start'">
    <button
      v-if="hasCopyActions"
      type="button"
      class="action-btn"
      aria-label="复制为 Markdown"
      title="复制为 Markdown"
      @click="copyMarkdown"
    >
      <Check v-if="feedback.startsWith('已复制')" :size="14" />
      <Copy v-else :size="14" />
      <span v-if="feedback" class="text-[11px]" aria-live="polite">{{ feedback }}</span>
    </button>
    <button
      v-if="canRegenerate"
      ref="regenerateTrigger"
      type="button"
      class="action-btn"
      aria-label="重新生成"
      title="重新生成"
      :aria-expanded="confirmRegenerate ? regenerateOpen : undefined"
      :disabled="isRegenerateDisabled"
      @click="handleRegenerateClick"
    >
      <RotateCw :size="14" />
    </button>
    <button
      v-if="hasMenuItems"
      ref="trigger"
      type="button"
      class="action-btn"
      aria-label="更多消息操作"
      title="更多操作"
      aria-haspopup="menu"
      :aria-expanded="open"
      @click="toggleMenu"
    >
      <MoreHorizontal :size="15" />
    </button>
    <Teleport to="body">
      <div
        v-if="regenerateOpen"
        ref="regeneratePopover"
        class="action-menu delete-confirm"
        :style="regeneratePosition"
        role="dialog"
        aria-label="确认重新生成"
      >
        <p class="text-[12px] leading-5 text-ink-2">重新生成此回复？其后的对话将被移除。</p>
        <div class="mt-2 flex justify-end gap-1.5">
          <button type="button" class="confirm-btn" @click="close(true)">取消</button>
          <button type="button" class="confirm-btn confirm-accent" :disabled="isRegenerateDisabled" @click="confirmRegenerateAction">确认重新生成</button>
        </div>
      </div>
      <div
        v-if="open"
        ref="menu"
        class="action-menu"
        :style="position"
        role="menu"
        aria-label="消息操作"
      >
        <template v-if="hasCopyActions">
          <button type="button" class="menu-item" role="menuitem" @click="copyMarkdown">
            <Copy :size="14" class="shrink-0 text-ink-2" />
            <span>复制为 Markdown</span>
          </button>
          <button type="button" class="menu-item" role="menuitem" @click="copyPlainText">
            <FileText :size="14" class="shrink-0 text-ink-2" />
            <span>复制为纯文本</span>
          </button>
        </template>
        <button v-if="canQuote" type="button" class="menu-item" role="menuitem" @click="quoteMessage">
          <AtSign :size="14" class="shrink-0 text-ink-2" />
          <span>引用这条消息</span>
        </button>
        <div v-if="hasTopGroup && (canBranch || canDelete)" class="menu-divider" role="separator" />
        <button
          v-if="canBranch"
          type="button"
          class="menu-item"
          role="menuitem"
          :disabled="busy"
          @click="branchFromHere"
        >
          <GitBranch :size="14" class="shrink-0 text-ink-2" />
          <span>创建分支</span>
        </button>
        <div v-if="canBranch && canDelete" class="menu-divider" role="separator" />
        <template v-if="canDelete">
          <button
            v-if="!confirmingDelete"
            type="button"
            class="menu-item menu-danger"
            role="menuitem"
            :disabled="busy"
            @click="confirmingDelete = true"
          >
            <Trash2 :size="14" class="shrink-0" />
            <span>删除消息</span>
          </button>
          <div v-else class="delete-confirm" role="group" aria-label="确认删除消息">
            <p class="text-[12px] leading-5 text-ink-2">删除这条消息？已生成的笔记和卡片会保留。</p>
            <div class="mt-2 flex justify-end gap-1.5">
              <button type="button" class="confirm-btn" @click="confirmingDelete = false">取消</button>
              <button type="button" class="confirm-btn confirm-danger" :disabled="busy" @click="confirmDelete">确认删除</button>
            </div>
          </div>
        </template>
      </div>
    </Teleport>
  </div>
</template>

<style scoped>
.msg-actions {
  display: flex;
  align-items: center;
  gap: 2px;
  margin-top: 4px;
}
.action-btn {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  border-radius: 8px;
  padding: 5px 6px;
  font-size: 12px;
  color: var(--qc-ink-3);
  transition: background-color 120ms, color 120ms;
}
.action-btn:hover:not(:disabled),
.action-btn[aria-expanded="true"] {
  background: var(--qc-bg-hover);
  color: var(--qc-ink);
}
.action-btn:disabled {
  opacity: 0.4;
  cursor: default;
}
.action-menu {
  position: fixed;
  z-index: 80;
  min-width: 176px;
  max-width: min(240px, calc(100vw - 20px));
  padding: 5px;
  border: 1px solid var(--qc-hairline);
  border-radius: 14px;
  background: var(--qc-bg-paper);
  box-shadow: 0 8px 28px rgb(0 0 0 / 12%);
}
.menu-item {
  display: flex;
  width: 100%;
  align-items: center;
  gap: 9px;
  border-radius: 9px;
  padding: 7px 10px;
  font-size: 13px;
  line-height: 1.35;
  color: var(--qc-ink);
  text-align: left;
  transition: background-color 120ms;
}
.menu-item:hover:not(:disabled) {
  background: var(--qc-bg-hover);
}
.menu-item:disabled {
  opacity: 0.45;
  cursor: default;
}
.menu-danger {
  color: var(--qc-danger);
}
.menu-divider {
  margin: 4px 6px;
  border-top: 1px solid var(--qc-hairline);
}
.delete-confirm {
  padding: 6px 8px;
}
.confirm-btn {
  border-radius: 7px;
  padding: 4px 9px;
  font-size: 12px;
  color: var(--qc-ink-2);
  transition: background-color 120ms, color 120ms;
}
.confirm-btn:hover:not(:disabled) {
  background: var(--qc-bg-hover);
  color: var(--qc-ink);
}
.confirm-danger {
  color: var(--qc-danger);
}
.confirm-danger:hover:not(:disabled) {
  background: color-mix(in srgb, var(--qc-danger) 12%, transparent);
  color: var(--qc-danger);
}
.confirm-accent {
  color: var(--qc-accent-strong);
}
.confirm-accent:hover:not(:disabled) {
  background: var(--qc-accent-soft);
  color: var(--qc-accent-strong);
}
</style>
