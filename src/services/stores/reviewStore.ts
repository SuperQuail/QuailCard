import { ref } from "vue";
import * as backend from "../../api/backend";
import type {
  AiEvaluationResult,
  DictationResult,
  ReviewCard,
  ReviewLimits,
  ReviewProgress,
  ReviewQueueFilter,
  ReviewRating,
  StudyDashboard,
  StudyStats,
  VocabReviewMode,
  VoiceSettings,
} from "../../domain/types";

/**
 * 复习域 store：学习统计、复习队列、听写判定、AI 评分、单词复习模式、每日上限、语音面试与看板。
 * 自成一体，不依赖其他 store；note/card 域在数据变化后会调用 refreshStats 同步统计。
 */
export const studyStats = ref<StudyStats>({ dueCount: 0, totalCards: 0, weeklyCompletionRate: null, weeklyCompletedCount: 0 });
/** 问答卡是否启用 AI 评分（全局设置，随启动数据下发）。 */
export const aiGradingEnabled = ref(false);
/** 单词卡默认复习模式（全局设置，随启动数据下发，复习顶栏可随时切换）。 */
export const vocabReviewMode = ref<VocabReviewMode>("dictation");
/** 每日复习上限偏好（0 表示不限，随启动数据下发）。 */
export const reviewLimits = ref<ReviewLimits>({ dailyNewLimit: 25, dailyReviewLimit: 150 });
/** 语音口述与模拟面试设置（随启动数据下发）。 */
export const voiceSettings = ref<VoiceSettings>({
  asrEngine: "deepseek",
  asrProviderId: null,
  autoSubmitAfterVoice: false,
  ttsEnabled: false,
});

/** 只刷新统计，避免整页闪烁。 */
export async function refreshStats(): Promise<void> {
  studyStats.value = await backend.getStudyStats();
}

/** 读取复习队列。 */
export function getReviewQueue(notePath: string | null, includeAll: boolean): Promise<ReviewCard[]> {
  return backend.getReviewQueue(notePath, includeAll);
}

/** 按目录/标签/题型/模式拉取组卷复习队列。 */
export function getFilteredReviewQueue(filter: ReviewQueueFilter): Promise<ReviewCard[]> {
  const tzOffsetMinutes = filter.tzOffsetMinutes ?? -new Date().getTimezoneOffset();
  return backend.getFilteredReviewQueue({ ...filter, tzOffsetMinutes });
}

/** 读取学习看板与近 12 周热力图（自动携带本地时区偏移）。 */
export function getStudyDashboard(): Promise<StudyDashboard> {
  return backend.getStudyDashboard(-new Date().getTimezoneOffset());
}

/** 设置每日复习上限偏好。 */
export async function setReviewLimits(limits: ReviewLimits): Promise<void> {
  reviewLimits.value = await backend.setReviewLimits(limits);
}

/** 保存语音识别与模拟面试偏好。 */
export async function setVoiceSettings(settings: VoiceSettings): Promise<void> {
  voiceSettings.value = await backend.setVoiceSettings(settings);
}

/** 后端听写判定。 */
export function checkDictation(cardId: string, answer: string): Promise<DictationResult> {
  return backend.checkDictation(cardId, answer);
}

/** 提交评分：会话 ID 由前端生成，保证重试幂等。 */
export async function submitReview(cardId: string, rating: ReviewRating, expectedVersion: number, expectedRevision: number): Promise<ReviewProgress> {
  return backend.submitReview(cardId, rating, expectedVersion, crypto.randomUUID(), undefined, undefined, expectedRevision);
}

/** AI 判定回答。 */
export async function evaluateAnswer(cardId: string, userAnswer: string, expectedVersion: number, operationId = crypto.randomUUID(), expectedRevision?: number): Promise<AiEvaluationResult> {
  return backend.evaluateAnswer(cardId, userAnswer, expectedVersion, operationId, false, undefined, expectedRevision);
}

/** 合成单词发音（失败时返回空串由前端回退浏览器 TTS）。 */
export function synthesizeSpeech(text: string): Promise<string> {
  return backend.synthesizeSpeech(text);
}

/** 设置"使用问答时启用AI评分"。 */
export async function setAiGradingEnabled(enabled: boolean): Promise<void> {
  aiGradingEnabled.value = await backend.setAiGradingEnabled(enabled);
}

/** 设置单词卡复习模式（听写 / 认词），失败时保留原值。 */
export async function setVocabReviewMode(mode: VocabReviewMode): Promise<void> {
  vocabReviewMode.value = await backend.setVocabReviewMode(mode);
}
