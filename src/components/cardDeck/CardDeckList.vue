<script setup lang="ts">
import { computed, ref } from "vue";
import { BookOpen, Braces, ListFilter, Plus, Search } from "@lucide/vue";
import { isDeckEntryComplete, type DeckCardEntry, type DeckCardKind } from "../../domain/cardDeck";

/**
 * 独立卡组左侧列表：组内卡片导航、完整度指示、搜索过滤与按卡型新增入口。
 * 只负责展示与上抛意图，不持有文档数据或序列化。
 */
const props = defineProps<{
  pages: DeckCardEntry[];
  current: number;
  canAdd?: boolean;
}>();

const emit = defineEmits<{ select: [index: number]; add: [kind: DeckCardKind] }>();

const query = ref("");
/** 卡片多时可只筛选尚未填写完整的草稿页。 */
const incompleteOnly = ref(false);

/** 过滤保留原始页下标，选中时回传真实下标。 */
const visible = computed(() => props.pages
  .map((page, index) => ({ page, index }))
  .filter(({ page }) => {
    if (incompleteOnly.value && isDeckEntryComplete(page)) return false;
    const keyword = query.value.trim().toLowerCase();
    if (!keyword) return true;
    return `${page.front} ${page.back} ${page.detail}`.toLowerCase().includes(keyword);
  }));
</script>

<template>
  <div class="card-deck-list flex h-full min-h-0 flex-col">
    <div class="flex shrink-0 items-center gap-1 border-b border-hairline px-2 py-2">
      <label class="flex min-w-0 flex-1 items-center gap-1.5 rounded-md px-1.5 hover:bg-bg-hover focus-within:bg-bg-hover">
        <Search :size="12" class="shrink-0 text-ink-3" />
        <input
          v-model="query"
          class="min-w-0 flex-1 border-0 bg-transparent py-1 text-[11px] text-ink placeholder:text-ink-3 focus-visible:!outline-none"
          :placeholder="`搜索 ${pages.length} 张卡片`"
          aria-label="搜索卡片"
          autocomplete="off"
          spellcheck="false"
        />
      </label>
      <button
        type="button"
        class="icon-btn !size-6"
        :class="{ active: incompleteOnly }"
        aria-label="只看草稿"
        :aria-pressed="incompleteOnly"
        :title="incompleteOnly ? '显示全部' : '只看未完成草稿'"
        @click="incompleteOnly = !incompleteOnly"
      >
        <ListFilter :size="13" />
      </button>
    </div>

    <ul class="soft-scrollbar min-h-0 flex-1 overflow-y-auto p-1.5">
      <li v-for="{ page, index } in visible" :key="page.id">
        <button
          type="button"
          class="flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left transition"
          :class="index === current ? 'bg-bg-active/60' : 'hover:bg-bg-hover'"
          :aria-current="index === current ? 'true' : undefined"
          :aria-label="`第 ${index + 1} 张卡片`"
          @click="emit('select', index)"
        >
          <span class="w-5 shrink-0 text-right text-[10px] tabular-nums text-ink-3">{{ index + 1 }}</span>
          <span class="min-w-0 flex-1">
            <span class="flex items-center gap-1 text-[12px]" :class="page.front.trim() ? 'text-ink' : 'text-ink-3'">
              <Braces v-if="page.kind === 'cloze'" :size="11" class="shrink-0 text-accent-strong" aria-label="填空卡" />
              <BookOpen v-else :size="11" class="shrink-0 text-ink-3" aria-label="问答卡" />
              <span class="truncate">{{ page.front.trim() || "未填写题干" }}</span>
            </span>
            <span v-if="page.back.trim()" class="mt-0.5 block truncate text-[10px] text-ink-3">{{ page.back }}</span>
          </span>
          <span
            class="size-1.5 shrink-0 rounded-full"
            :class="isDeckEntryComplete(page) ? 'bg-accent' : 'bg-ink-3/40'"
            :title="isDeckEntryComplete(page) ? '已完整' : '草稿：填完必填内容后生成复习卡'"
          />
        </button>
      </li>
      <li v-if="!visible.length" class="px-3 py-6 text-center text-[11px] text-ink-3">
        {{ pages.length === 0 ? "还没有卡片" : "没有匹配的卡片" }}
      </li>
    </ul>

    <div class="grid shrink-0 grid-cols-2 gap-1 border-t border-hairline p-1.5">
      <button type="button" class="ghost-btn justify-center !px-2 text-[11px]" :disabled="!canAdd" @click="emit('add', 'qa')">
        <Plus :size="12" />问答卡
      </button>
      <button type="button" class="ghost-btn justify-center !px-2 text-[11px]" :disabled="!canAdd" @click="emit('add', 'cloze')">
        <Plus :size="12" />填空卡
      </button>
    </div>
  </div>
</template>
