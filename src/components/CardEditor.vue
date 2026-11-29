<script setup lang="ts">
import { BookOpen, Braces, Type, X } from "@lucide/vue";
import { computed, nextTick, onMounted, ref, watch } from "vue";
import { hasClozeBlank, parseClozeSegments, wrapSelectionAsCloze } from "../domain/cloze";
import type { CardKind } from "../domain/types";

const props = defineProps<{
  kind: CardKind;
  editingId: string | null;
  front: string;
  back: string;
  detail: string;
  example: string;
  rubric: string;
  busy?: boolean;
  hasSource?: boolean;
}>();

const emit = defineEmits<{
  close: [];
  "reselect-source": [{ kind: CardKind; front: string; back: string; detail: string; example: string; rubric: string }];
  save: [{ kind: CardKind; front: string; back: string; detail: string; example: string; rubric: string }];
}>();

const localKind = ref<CardKind>(props.kind);
const front = ref(props.front);
const back = ref(props.back);
const detail = ref(props.detail);
const example = ref(props.example);
const rubric = ref(props.rubric);
const questionInput = ref<HTMLTextAreaElement | null>(null);
/** 动态弹窗挂载后聚焦问题输入，不依赖浏览器处理 autofocus。 */
onMounted(() => questionInput.value?.focus());

/** 打开时同步外部初始内容。 */
watch(
  () => [props.kind, props.front, props.back, props.detail, props.example, props.rubric],
  () => {
    localKind.value = props.kind;
    front.value = props.front;
    back.value = props.back;
    detail.value = props.detail;
    example.value = props.example;
    rubric.value = props.rubric;
  },
  { immediate: true },
);

/** 三种卡型选项表：新增卡型只需扩展此配置，不改模板结构。 */
const kindOptions: Array<{ id: CardKind; label: string; icon: typeof Type }> = [
  { id: "vocabulary", label: "单词", icon: Type },
  { id: "qa", label: "问答", icon: BookOpen },
  { id: "cloze", label: "填空", icon: Braces },
];

/** 当前填空卡已识别出的填空数量。 */
const clozeBlankCount = computed(() => (
  localKind.value === "cloze"
    ? parseClozeSegments(front.value).filter((seg) => seg.kind === "blank").length
    : 0
));

/** 填空格式引导文案（放进计算属性避免模板插值误切分双花括号）。 */
const clozeStatusHint = computed(() => (
  clozeBlankCount.value > 0
    ? `已识别 ${clozeBlankCount.value} 处填空`
    : "请使用 {{c1::关键词}} 或选中文字点击「设为填空」"
));

/** 当前表单是否满足提交契约（填空卡允许解析留空，但题干必须至少含一处填空）。 */
const canSubmit = computed(() => {
  if (props.busy || !front.value.trim()) return false;
  if (localKind.value === "cloze") return hasClozeBlank(front.value);
  return back.value.trim().length > 0;
});

/** 返回当前类型的正面标签。 */
function frontLabel(): string {
  if (localKind.value === "vocabulary") return "释义";
  if (localKind.value === "cloze") return "填空题干";
  return "问题";
}

/** 返回当前类型的正面占位符。 */
function frontPlaceholder(): string {
  if (localKind.value === "vocabulary") return "输入释义，例如：短暂的；转瞬即逝的";
  if (localKind.value === "cloze") return "例如：TCP 通过 {{c1::三次握手}} 建立连接";
  return "输入问题";
}

/** 返回当前类型的背面标签。 */
function backLabel(): string {
  if (localKind.value === "vocabulary") return "单词";
  if (localKind.value === "cloze") return "补充解析（可选）";
  return "参考答案";
}

/** 返回当前类型的背面占位符。 */
function backPlaceholder(): string {
  if (localKind.value === "vocabulary") return "输入单词";
  if (localKind.value === "cloze") return "可选：全部揭晓后展示的补充说明或公式";
  return "输入参考答案";
}

/** 将题干输入框中选中的文字一键包裹为填空标记并恢复光标。 */
async function wrapSelectedCloze(): Promise<void> {
  const el = questionInput.value;
  const from = el?.selectionStart ?? front.value.length;
  const to = el?.selectionEnd ?? front.value.length;
  const result = wrapSelectionAsCloze(front.value, from, to);
  front.value = result.text;
  await nextTick();
  el?.focus();
  el?.setSelectionRange(result.selectionStart, result.selectionEnd);
}

/** 提交保存并关闭。 */
function submit(): void {
  if (!canSubmit.value) {
    return;
  }
  emit("save", {
    kind: localKind.value,
    front: front.value.trim(),
    back: back.value.trim(),
    detail: detail.value.trim(),
    example: example.value.trim(),
    rubric: rubric.value.trim(),
  });
}
</script>

<template>
  <div class="overlay-backdrop flex items-start justify-center pt-24" @click.self="!busy && emit('close')">
    <div class="modal-panel w-full max-w-[440px] p-5">
      <header class="mb-4 flex items-center justify-between">
        <h2 class="text-[14px] font-semibold">{{ editingId ? "编辑卡片" : "拆成卡片" }}</h2>
        <button type="button" class="icon-btn" aria-label="关闭" :disabled="busy" @click="emit('close')">
          <X :size="15" />
        </button>
      </header>

      <!-- 卡片类型切换 -->
      <div class="mb-4 grid grid-cols-3 gap-1 rounded-lg bg-bg-side p-1">
        <button
          v-for="option in kindOptions"
          :key="option.id"
          type="button"
          class="flex items-center justify-center gap-1 rounded-md py-1.5 text-[11px] font-medium transition"
          :class="localKind === option.id ? 'bg-bg-paper text-accent-strong shadow-sm' : 'text-ink-3 hover:text-ink-2'"
          @click="localKind = option.id"
        >
          <component :is="option.icon" :size="12" />{{ option.label }}
        </button>
      </div>

      <label class="mb-3 block">
        <span class="mb-1 flex items-center justify-between gap-2 text-[11px] font-medium text-ink-2">
          <span>{{ frontLabel() }}</span>
          <button
            v-if="localKind === 'cloze'"
            type="button"
            class="inline-flex items-center gap-1 rounded border border-hairline bg-bg-side px-2 py-0.5 text-[10px] font-medium text-accent-strong transition hover:border-accent"
            @mousedown.prevent
            @click="void wrapSelectedCloze()"
          >
            <Braces :size="11" />设为填空
          </button>
        </span>
        <textarea ref="questionInput" v-model="front" class="field-textarea" :rows="localKind === 'cloze' ? 3 : 2" :placeholder="frontPlaceholder()" autofocus />
        <p v-if="localKind === 'cloze'" class="mt-1 text-[10px]" :class="clozeBlankCount > 0 ? 'text-ink-3' : 'text-warning'">
          {{ clozeStatusHint }}
        </p>
      </label>

      <label class="mb-3 block">
        <span class="mb-1 block text-[11px] font-medium text-ink-2">{{ backLabel() }}</span>
        <textarea v-model="back" class="field-textarea" :rows="2" :placeholder="backPlaceholder()" />
      </label>

      <label v-if="localKind === 'vocabulary'" class="mb-3 block">
        <span class="mb-1 block text-[11px] font-medium text-ink-2">音标</span>
        <input v-model="detail" class="field-input" placeholder="/ˈwɜːrd/" />
      </label>

      <label v-if="localKind === 'vocabulary'" class="mb-3 block">
        <span class="mb-1 block text-[11px] font-medium text-ink-2">例句</span>
        <textarea v-model="example" class="field-textarea" :rows="2" placeholder="写一个自然语境中的例句" />
      </label>

      <template v-else>
        <label v-if="localKind === 'qa'" class="mb-3 block">
          <span class="mb-1 block text-[11px] font-medium text-ink-2">采分点（可选）</span>
          <textarea v-model="rubric" class="field-textarea" :rows="2" placeholder="用顿号或换行分隔关键得分点，用于 AI 判定核对" />
        </label>
        <label class="mb-3 block">
          <span class="mb-1 block text-[11px] font-medium text-ink-2">来源说明</span>
          <input v-model="detail" class="field-input" placeholder="例如：来源章节或页码" />
        </label>
      </template>

      <footer class="flex justify-end gap-2">
        <button v-if="hasSource && !editingId" type="button" class="ghost-btn mr-auto" :disabled="busy" @click="emit('reselect-source', { kind: localKind, front, back, detail, example, rubric })">重新选择来源</button>
        <button type="button" class="ghost-btn" :disabled="busy" @click="emit('close')">取消</button>
        <button type="button" class="primary-btn" :disabled="!canSubmit" @click="submit">
          {{ editingId ? "保存修改" : "创建卡片" }}
        </button>
      </footer>
    </div>
  </div>
</template>
