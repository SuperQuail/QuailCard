/** 时间使用与 Agent 会话相同的 Unix 秒。 */
export interface LearningSettings { enabled: boolean; trackWords: boolean }
export type LearningStatus = "exposed" | "learning" | "needsPractice" | "proficient" | "consolidated" | "unverified";
export interface LearningRecord {
  id: string;
  kind: "observation" | "review" | "word" | "cards" | "session";
  sessionId: string;
  sourceMessageIds: string[];
  subject: string;
  topic: string;
  status: LearningStatus;
  covered: string[];
  difficulties: string[];
  corrections: string[];
  evidence: string[];
  nextSteps: string[];
  relatedNotes: string[];
  generatedNote: string | null;
  createdAt: number;
  updatedAt: number;
  reviewResults: { total: number; remembered: number; hard: number; forgot: number; remaining: number } | null;
}
export interface LearningState extends LearningSettings {
  records: LearningRecord[];
  recentTopics: LearningRecord[];
  summary: string;
}
export interface LearningWord { word: string; sourcePath?: string; groupPath?: string; sessionId?: string; messageId?: string }
