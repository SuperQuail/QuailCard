<script setup lang="ts">
import { computed } from "vue";
import { Download, PackageCheck, RefreshCw, TriangleAlert } from "@lucide/vue";
import type { VideoComponentStatus, VideoDownloadStatus, VideoModelStatus, VideoSettings } from "../../domain/video";
import { formatBytes } from "../../domain/video";
import { isAndroid } from "../../services/platform";
import SettingsSection from "../settings/SettingsSection.vue";

const props = defineProps<{
  settings: VideoSettings | null;
  components: VideoComponentStatus[];
  models: VideoModelStatus[];
  downloading: string;
  downloadStatus?: VideoDownloadStatus | null;
}>();
const emit = defineEmits<{
  save: [patch: Partial<VideoSettings>];
  download: [id: string];
  "cancel-download": [];
  refresh: [];
}>();

/** 设置尚未加载完成时不渲染表单。 */
const ready = computed(() => Boolean(props.settings));
/** 缺失组件时给出提示条。 */
const missing = computed(() => props.components.filter(item => !item.available));

/** 组件名只显示程序名：后端名字里的括号说明太长，完整名字留给 title 与缺失提示。 */
function componentLabel(name: string): string {
  return name.replace(/（[^）]*）|\([^)]*\)/g, "").trim() || name;
}

/** 已定位组件的真实路径；输入框留空时用它替代示例占位符，让界面显示当前实际使用的程序。 */
function resolvedPath(id: string): string {
  const item = props.components.find(component => component.id === id);
  return item?.available && item.path ? item.path : "";
}

/** 就绪与选用是独立状态，未知状态不能冒充未下载或已安装。 */
function modelStatusLabel(model: VideoModelStatus): string {
  const labels: Record<string, string> = { ready: "已就绪", missing: "未下载", invalid: "损坏，需重新下载" };
  return Object.prototype.hasOwnProperty.call(labels, model.status) ? labels[model.status]! : "状态未知";
}

/** 文本类设置只在失焦或回车时保存，避免每次击键写盘。 */
function saveText(key: keyof VideoSettings, event: Event): void {
  const value = (event.target as HTMLInputElement).value.trim();
  emit("save", { [key]: value } as Partial<VideoSettings>);
}

/** 数字设置做下限保护。 */
function saveNumber(key: keyof VideoSettings, event: Event, minimum: number): void {
  const value = Number((event.target as HTMLInputElement).value);
  emit("save", { [key]: Number.isFinite(value) ? Math.max(minimum, Math.trunc(value)) : minimum } as Partial<VideoSettings>);
}
</script>

<template>
  <div v-if="ready && settings">
    <SettingsSection title="组件">
      <template #action>
        <button class="ghost-btn border border-hairline" @click="emit('refresh')">
          <RefreshCw :size="14" :stroke-width="1.8" />重新检测
        </button>
      </template>

      <p v-if="missing.length" class="setting-block flex items-start gap-2 text-[12px] text-ink-2">
        <TriangleAlert :size="14" class="mt-0.5 shrink-0 text-warning" />
        <span v-if="isAndroid">音频解码组件不可用：{{ missing.map(item => componentLabel(item.name)).join("、") }}。请升级系统或更换设备后重试。</span>
        <span v-else>缺少组件：{{ missing.map(item => componentLabel(item.name)).join("、") }}。可指定路径，或安装到系统 PATH 后重新检测。</span>
      </p>

      <div v-for="item in components" :key="item.id" class="setting-row">
        <div class="flex min-w-0 flex-1 items-start gap-2">
          <PackageCheck :size="14" class="mt-0.5 shrink-0" :class="item.available ? 'text-accent-strong' : 'text-ink-3'" />
          <div class="min-w-0 flex-1">
            <p class="truncate text-[12px] font-medium" :title="item.name">{{ componentLabel(item.name) }}</p>
            <p v-if="item.available && item.path" class="mt-0.5 truncate text-[11px] text-ink-3" :title="item.path">{{ item.path }}</p>
            <p v-if="!item.available && item.detail" class="mt-0.5 break-words text-[11px] text-ink-3">{{ item.detail }}</p>
          </div>
        </div>
        <span class="shrink-0 text-[11px] text-ink-3">{{ item.available ? item.source : "未找到" }}</span>
      </div>

      <div v-if="!isAndroid" class="setting-row setting-row--stack">
        <div class="min-w-0 flex-1">
          <label for="video-ffmpeg-path" class="block text-[12px] font-medium">ffmpeg 路径</label>
          <p class="mt-0.5 text-[11px] text-ink-3">留空自动查找</p>
          <input
            id="video-ffmpeg-path"
            class="field-input setting-field-wide mt-2"
            :value="settings.ffmpegPath"
            :placeholder="resolvedPath('ffmpeg') || 'D:/tools/ffmpeg.exe'"
            :title="resolvedPath('ffmpeg')"
            @change="saveText('ffmpegPath', $event)"
          />
        </div>
      </div>
      <div v-if="!isAndroid && settings.asrEngine !== 'deepseek'" class="setting-row setting-row--stack">
        <div class="min-w-0 flex-1">
          <label for="video-whisper-path" class="block text-[12px] font-medium">whisper-cli 路径</label>
          <p class="mt-0.5 text-[11px] text-ink-3">留空自动查找</p>
          <input
            id="video-whisper-path"
            class="field-input setting-field-wide mt-2"
            :value="settings.whisperPath"
            :placeholder="resolvedPath('whisper') || 'D:/tools/whisper-cli.exe'"
            :title="resolvedPath('whisper')"
            @change="saveText('whisperPath', $event)"
          />
        </div>
      </div>
    </SettingsSection>

    <SettingsSection title="转写与截图">
      <div class="setting-row">
        <p class="text-[12px] font-medium">无字幕时自动转写</p>
        <label class="toggle-switch" :class="{ 'is-on': settings.asrEnabled }">
          <input
            id="video-asr-enabled"
            type="checkbox"
            class="sr-only"
            aria-label="无字幕时自动转写"
            :checked="settings.asrEnabled"
            @change="emit('save', { asrEnabled: ($event.target as HTMLInputElement).checked })"
          />
        </label>
      </div>
      <div class="setting-row">
        <p class="text-[12px] font-medium">默认生成关键画面截图<span v-if="isAndroid" class="ml-1 text-ink-3">（Android 暂不支持）</span></p>
        <label class="toggle-switch" :class="{ 'is-on': settings.screenshotsEnabled }">
          <input
            id="video-screenshots-enabled"
            type="checkbox"
            class="sr-only"
            aria-label="默认生成关键画面截图"
            :checked="settings.screenshotsEnabled"
            :disabled="isAndroid"
            @change="emit('save', { screenshotsEnabled: ($event.target as HTMLInputElement).checked })"
          />
        </label>
      </div>
      <div v-if="settings.asrEnabled" class="setting-row">
        <p class="text-[12px] font-medium">转写引擎</p>
        <select
          class="field-input setting-field"
          :value="settings.asrEngine"
          aria-label="视频转写引擎"
          @change="emit('save', { asrEngine: ($event.target as HTMLSelectElement).value })"
        >
          <option value="local_whisper" :disabled="isAndroid">{{ isAndroid ? "本地 Whisper（离线，Android 暂不支持）" : "本地 Whisper（离线）" }}</option>
          <option value="deepseek">DeepSeek 在线识别</option>
        </select>
      </div>

      <div v-if="settings.asrEngine !== 'deepseek' || downloading" class="setting-block">
        <div class="flex items-start justify-between gap-2">
          <div class="min-w-0">
            <p class="text-[12px] font-medium">语音模型</p>
            <p class="mt-0.5 text-[11px] text-ink-3">首次使用需下载，存放在应用数据目录</p>
          </div>
          <button v-if="downloading" class="ghost-btn shrink-0 border border-hairline" @click="emit('cancel-download')">取消下载</button>
        </div>
        <p v-if="downloading && downloadStatus && downloadStatus.modelId === downloading" class="mt-1 text-[11px] text-ink-3" role="status">
          已下载 {{ formatBytes(downloadStatus.downloadedBytes) }} /
          {{ downloadStatus.totalBytes && downloadStatus.totalBytes > 0 ? formatBytes(downloadStatus.totalBytes) : "总大小未知" }}
          · {{ formatBytes(downloadStatus.bytesPerSecond) }}/s
        </p>
        <ul class="mt-1">
          <li v-for="model in models" :key="model.id" class="setting-row">
            <span class="min-w-0 flex-1 truncate text-[12px]">{{ model.label }}</span>
            <span class="shrink-0 text-[11px] text-ink-3 tabular-nums">{{ modelStatusLabel(model) }} · {{ formatBytes(model.bytes) }}</span>
            <span class="flex w-[92px] shrink-0 justify-end">
              <button
                v-if="model.status !== 'ready'"
                class="ghost-btn border border-hairline"
                :disabled="Boolean(downloading)"
                @click="emit('download', model.id)"
              >
                <Download :size="13" :stroke-width="1.8" />{{ downloading === model.id ? "下载中…" : "下载" }}
              </button>
              <button
                v-if="model.status === 'ready'"
                class="ghost-btn"
                :class="{ 'border border-hairline': settings.asrModel !== model.id }"
                @click="emit('save', { asrModel: model.id })"
              >
                {{ settings.asrModel === model.id ? "已选择" : "选用" }}
              </button>
            </span>
          </li>
        </ul>
      </div>
    </SettingsSection>

    <SettingsSection title="笔记与下载">
      <div class="setting-row setting-row--stack">
        <div class="min-w-0 flex-1">
          <label for="video-note-folder" class="block text-[12px] font-medium">笔记目录</label>
          <input id="video-note-folder" class="field-input setting-field-wide mt-2" :value="settings.noteFolder" placeholder="视频笔记" @change="saveText('noteFolder', $event)" />
        </div>
      </div>
      <div class="setting-row">
        <p class="text-[12px] font-medium">默认清晰度</p>
        <select class="field-input setting-field" :value="settings.videoQuality" aria-label="默认清晰度" @change="emit('save', { videoQuality: ($event.target as HTMLSelectElement).value })">
          <option value="auto">自动（480P，不可用则降档）</option>
          <option value="80">1080P</option>
          <option value="64">720P</option>
          <option value="32">480P</option>
          <option value="16">360P</option>
        </select>
      </div>
      <div class="setting-row">
        <p class="text-[12px] font-medium">截图数量上限</p>
        <div class="setting-number">
          <input class="field-input" type="number" min="0" aria-label="截图数量上限" :value="settings.maxShots" @change="saveNumber('maxShots', $event, 0)" />
        </div>
      </div>
      <div class="setting-row">
        <p class="text-[12px] font-medium">远端取帧阈值</p>
        <div class="setting-number">
          <input class="field-input" type="number" min="50" aria-label="远端取帧阈值（MB）" title="超过该体积（MB）后改用远端取帧" :value="settings.videoMaxDownloadMb" @change="saveNumber('videoMaxDownloadMb', $event, 50)" />
          <span class="setting-number-unit">MB</span>
        </div>
      </div>
      <div class="setting-row">
        <p class="text-[12px] font-medium">临时媒体保留</p>
        <div class="setting-number">
          <input class="field-input" type="number" min="0" aria-label="临时媒体保留天数" :value="settings.keepMediaDays" @change="saveNumber('keepMediaDays', $event, 0)" />
          <span class="setting-number-unit">天</span>
        </div>
      </div>
      <div class="setting-row setting-row--stack">
        <div class="min-w-0 flex-1">
          <label for="video-model-mirror" class="block text-[12px] font-medium">模型下载镜像</label>
          <p class="mt-0.5 text-[11px] text-ink-3">留空用 HuggingFace</p>
          <input id="video-model-mirror" class="field-input setting-field-wide mt-2" :value="settings.modelMirror" placeholder="https://hf-mirror.com" @change="saveText('modelMirror', $event)" />
        </div>
      </div>
    </SettingsSection>
  </div>
</template>
