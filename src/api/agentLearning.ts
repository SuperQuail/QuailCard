import { invoke } from "@tauri-apps/api/core";
import { isTauri } from "./backend";
import type { LearningRecord, LearningSettings, LearningState, LearningWord } from "../domain/agentLearning";

/** 浏览器演示不持久化学习数据。 */
export async function learningState(selectedPaths: string[] = []): Promise<LearningState> {
  if (!isTauri()) return { enabled: false, trackWords: false, records: [], recentTopics: [], summary: "" };
  return invoke("agent_learning_state", { selectedPaths });
}
/** 设置仅应用于当前库。 */
export function saveLearningSettings({ enabled, trackWords }: LearningSettings): Promise<void> {
  return invoke("agent_save_learning_settings", { enabled, trackWords });
}
/** 仅允许改观察内容，来源和成绩由后端维护。 */
export function updateLearningRecord(record: LearningRecord): Promise<void> {
  return invoke("agent_update_learning_record", { record });
}
/** 删除学习视图中的条目，保留原始成绩。 */
export function deleteLearningRecord(id: string): Promise<void> {
  return invoke("agent_delete_learning_record", { id });
}
/** 下次查询按事实重建摘要。 */
export function clearLearningCache(): Promise<void> { return invoke("agent_clear_learning_cache"); }
/** groupPath 表示已收录，省略时仅记录查询。 */
export function recordLearningWord(input: LearningWord): Promise<void> {
  return invoke("agent_record_learning_word", { input });
}
