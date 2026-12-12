/** 最近一次请求或手动压缩后的预计输入。缓存命中已包含在 inputTokens 内。 */
export interface AgentContextUsage {
  providerId: string;
  model: string;
  contextWindow: number | null;
  reservedOutputTokens: number;
  inputTokens: number;
  estimated: boolean;
  /** 各组成部分均为本地估算，合计可能与供应商实测不同。 */
  systemTokens: number;
  historyTokens: number;
  toolTokens: number;
  memoryTokens: number;
  /** 本次请求统计，null 表示供应商未报告或尚未发送。 */
  cacheReadTokens: number | null;
  cacheWriteTokens: number | null;
  /** 会话内已统计的请求总量，不含手动预估。 */
  totalInputTokens: number;
  totalOutputTokens: number;
  totalEstimated: boolean;
  /** 最近一次压缩在相同口径下重算的输入估值。 */
  compression: { beforeTokens: number; afterTokens: number; manual: boolean } | null;
}
