import type { BootstrapData, InterviewFollowUpInput, McpSettings, McpStatus, PracticeSettings, ReviewLimits, ReviewQueueFilter, VoiceSettings } from "../../domain/types";
import * as cardsDomain from "./cards";
import * as attachmentsDomain from "./attachments";
import * as notesDomain from "./notes";
import * as providersDomain from "./providers";
import { generationCommands } from "./generation";
import {
  aiGradingEnabled,
  editorFontFamily,
  editorLineWidth,
  ensureSeeded,
  fontSize,
  mcpRunning,
  mcpSettings,
  mockActiveProviderId,
  mockProviders,
  notes,
  permanentDelete,
  recentVaults,
  updateLinksOnRename,
  practiceSettings,
  reviewLimits,
  setAiGradingEnabled,
  setEditorFontFamily,
  setEditorLineWidth,
  setVocabReviewMode,
  setFontSize,
  setMcpRunning,
  setMcpSettings,
  setPermanentDelete,
  setPracticeSettings,
  setReviewLimits,
  setUpdateLinksOnRename,
  setVaultLocked,
  setVaultPath,
  setVaultProtection,
  setVoiceSettings,
  vaultLocked,
  vaultPath,
  vaultProtection,
  vocabReviewMode,
  voiceSettings,
} from "./state";

/**
 * 浏览器演示后端的命令分发入口。
 *
 * 契约：实现与后端 Tauri invoke 相同形状的 `call<T>(command, args)`，
 * 使 src/api/backend.ts 在无 Tauri 环境下可无缝回退到本模块。
 *
 * 重要：这里只做参数解析与委派，不写业务规则；各域逻辑见同目录
 * notes.ts / cards.ts / providers.ts / scheduling.ts，且皆为演示级简化。
 */
export async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  ensureSeeded();
  const generationCommand = generationCommands[command];
  if (generationCommand) return generationCommand(args) as T;
  const now = Math.floor(Date.now() / 1000);
  switch (command) {
    case "get_bootstrap_data": {
      const data: BootstrapData = {
        notes: notesDomain.noteSummaries(),
        providers: [...mockProviders],
        activeProviderId: mockActiveProviderId,
        studyStats: cardsDomain.getStudyStats(now),
        fontSize: fontSize as BootstrapData["fontSize"],
        editorLineWidth,
        editorFontFamily,
        vaultPath,
        recentVaults: [...recentVaults],
        aiGradingEnabled,
        vocabReviewMode,
        permanentDelete,
        updateLinksOnRename,
        practiceSettings: { ...practiceSettings },
        reviewLimits: { ...reviewLimits },
        voiceSettings: { ...voiceSettings },
        mcpSettings: { ...mcpSettings },
        platform: "desktop",
      };
      return data as T;
    }
    case "open_vault": {
      const openedPath = String(args?.path ?? "");
      setVaultPath(openedPath);
      if (mcpSettings.autoStart) {
        setMcpRunning(true);
      }
      const index = recentVaults.indexOf(openedPath);
      if (index >= 0) {
        recentVaults.splice(index, 1);
      }
      recentVaults.unshift(openedPath);
      return openedPath as T;
    }
    case "close_vault": {
      setMcpRunning(false);
      setVaultPath(null);
      return undefined as T;
    }
    case "get_recent_vaults":
      return [...recentVaults] as T;
    case "get_vault_path":
      return vaultPath as T;
    // Android 归档相关命令在浏览器演示环境没有原生文件系统：返回空状态/取消，保证接口形状一致。
    case "get_android_vault_state":
      return { hasVault: false } as T;
    case "create_android_vault":
    case "open_android_vault":
      setVaultPath("android-vault");
      return "android-vault" as T;
    case "prepare_android_vault_import":
    case "export_android_vault_zip":
      return null as T;
    case "confirm_android_vault_import":
      return "android-vault" as T;
    case "cancel_android_vault_import":
      return undefined as T;
    case "get_vault_config":
      return attachmentsDomain.getVaultConfig() as T;
    case "set_attachment_folder":
      return attachmentsDomain.setAttachmentFolder(String(args?.attachmentFolder ?? "")) as T;
    case "import_note_attachment":
      return attachmentsDomain.importNoteAttachment(args?.input as Parameters<typeof attachmentsDomain.importNoteAttachment>[0]) as T;
    case "pick_and_import_note_image":
      // 浏览器演示环境无原生文件对话框，返回 null 模拟取消。
      return null as T;
    case "read_note_attachment": {
      const input = args?.input as { notePath: string; source: string };
      return attachmentsDomain.readNoteAttachment(input.notePath, input.source) as T;
    }
    case "copy_note_attachment_image":
      // 演示环境不写系统剪贴板，只确认引用能解析到图片，与真机失败路径保持一致。
      attachmentsDomain.copyNoteAttachmentImage(String(args?.notePath ?? ""), String(args?.source ?? ""));
      return undefined as T;
    case "save_note_attachment_as":
      // 浏览器无法弹出原生保存对话框，返回仿真路径；返回值形状与后端一致。
      return attachmentsDomain.saveNoteAttachmentAs(String(args?.notePath ?? ""), String(args?.source ?? "")) as T;
    case "reveal_note_attachment":
      // 演示环境没有系统文件管理器，确认图片存在后静默成功。
      attachmentsDomain.revealNoteAttachment(String(args?.notePath ?? ""), String(args?.source ?? ""));
      return undefined as T;
    case "list_notes":
      return notesDomain.noteSummaries() as T;
    case "read_note":
      return notesDomain.readNote(String(args?.path ?? "")) as T;
    case "write_note": {
      const input = args?.input as { path: string; content: string };
      return notesDomain.writeNote(input.path, input.content) as T;
    }
    case "create_note_file":
      return notesDomain.createNoteFile(String(args?.folder ?? ""), String(args?.title ?? "")) as T;
    case "create_word_group":
      return notesDomain.createWordGroup(String(args?.folder ?? ""), String(args?.title ?? "")) as T;
    case "create_card_deck":
      return notesDomain.createCardDeck(String(args?.folder ?? ""), String(args?.title ?? "")) as T;
    case "import_word_list":
      return notesDomain.importWordList(String(args?.folder ?? "")) as T;
    case "append_word_group_entry": {
      const input = args?.input as Parameters<typeof notesDomain.appendWordGroupEntry>[0];
      return notesDomain.appendWordGroupEntry(input) as T;
    }
    case "lookup_dictionary_word":
      return notesDomain.lookupDictionaryWord(String(args?.word ?? "")) as T;
    case "create_folder":
      // 演示环境不维护空文件夹：创建文件夹本身无副作用，返回 undefined。
      return undefined as T;
    case "rename_note_file":
      return notesDomain.renameNoteFile(String(args?.oldPath ?? ""), String(args?.newPath ?? "")) as T;
    case "delete_note_file":
      // 演示环境没有系统回收站：接收 permanent 但行为一致，不复刻后端策略。
      notesDomain.deleteNoteFile(String(args?.path ?? ""));
      return undefined as T;
    case "rename_folder":
      return notesDomain.renameFolder(String(args?.oldPath ?? ""), String(args?.newPath ?? "")) as T;
    case "delete_folder":
      // 与单篇删除相同：permanent 仅作为契约参数被接收。
      notesDomain.deleteFolder(String(args?.path ?? ""));
      return undefined as T;
    case "save_card": {
      const input = args?.input as Parameters<typeof cardsDomain.saveCard>[0];
      return cardsDomain.saveCard(input) as T;
    }
    case "delete_card":
      cardsDomain.deleteCard(String(args?.cardId ?? ""));
      return undefined as T;
    case "card_maintenance":
      return cardsDomain.cardMaintenance(args as Parameters<typeof cardsDomain.cardMaintenance>[0]) as T;
    case "list_note_cards":
      return cardsDomain.listNoteCards(String(args?.notePath ?? "")) as T;
    case "search":
      return notesDomain.search(String(args?.query ?? "")) as T;
    case "get_review_queue":
      return cardsDomain.getReviewQueue(
        (args?.notePath as string | null) ?? null,
        Boolean(args?.includeAll),
        now,
      ) as T;
    case "get_filtered_review_queue":
      return cardsDomain.getFilteredReviewQueue(args?.filter as ReviewQueueFilter, now) as T;
    case "get_study_dashboard":
      return cardsDomain.getStudyDashboard(now) as T;
    case "check_dictation": {
      const input = args?.input as { cardId: string; answer: string };
      return cardsDomain.checkDictation(input.cardId, input.answer) as T;
    }
    case "submit_review": {
      const input = args?.input as { cardId: string; rating: string };
      return cardsDomain.submitReview(input.cardId, input.rating) as T;
    }
    case "undo_last_review": {
      const input = args?.input as { cardId: string };
      return cardsDomain.undoLastReview(input.cardId) as T;
    }
    case "override_last_review_rating": {
      const input = args?.input as { cardId: string; rating: string };
      return cardsDomain.overrideLastReviewRating(input.cardId, input.rating) as T;
    }
    case "evaluate_answer": {
      const input = args?.input as { cardId: string; userAnswer: string; practice?: boolean };
      return cardsDomain.evaluateAnswerCommand(input.cardId, input.userAnswer, Boolean(input.practice)) as T;
    }
    case "transcribe_voice":
      return {
        text: "演示环境语音转写示例：MVCC 通过 ReadView 与 Undo Log 版本链实现非阻塞快照读。",
        durationMs: 3200,
        engine: voiceSettings.asrEngine,
      } as T;
    case "synthesize_interview_speech":
    case "synthesize_text_speech":
      return providersDomain.synthesizeSpeech() as T;
    case "open_external_url": {
      const url = String(args?.url ?? "");
      if (typeof window !== "undefined" && /^https?:|^mailto:/i.test(url)) {
        window.open(url, "_blank", "noopener,noreferrer");
      }
      return undefined as T;
    }
    case "interview_follow_up": {
      const input = args?.input as InterviewFollowUpInput;
      if (input.followUpAnswer) {
        return {
          mode: "feedback",
          followUpQuestion: "",
          focusPoint: "",
          feedback: "演示环境点评：抓住了核心机制，如果补充边界场景会更完整。",
          isSolid: true,
          suggestedAnswer: "补充说明隔离级别与并发冲突时的处理策略即可完整作答。",
        } as T;
      }
      return {
        mode: "question",
        followUpQuestion: "如果高并发下出现热点行更新，你刚才提到的机制会产生什么性能瓶颈？如何缓解？",
        focusPoint: "边界与调优",
        feedback: "",
        isSolid: null,
        suggestedAnswer: "",
      } as T;
    }
    case "set_voice_settings": {
      const input = args?.input as VoiceSettings;
      setVoiceSettings({ ...input });
      return { ...voiceSettings } as T;
    }
    case "get_study_stats":
      return cardsDomain.getStudyStats(now) as T;
    case "set_font_size":
      // 演示环境允许就地改字号并回显，未持久化。
      setFontSize(String(args?.fontSize ?? "comfortable") as "compact" | "standard" | "comfortable" | "large");
      return fontSize as T;
    case "set_editor_line_width":
      setEditorLineWidth(args?.width === "wide" ? "wide" : "comfortable");
      return editorLineWidth as T;
    case "set_editor_font_family":
      setEditorFontFamily(args?.family === "sans" ? "sans" : "serif");
      return editorFontFamily as T;
    case "set_ai_grading_enabled":
      setAiGradingEnabled(Boolean(args?.enabled));
      return aiGradingEnabled as T;
    case "set_vocab_review_mode":
      setVocabReviewMode(args?.mode === "recognition" ? "recognition" : "dictation");
      return vocabReviewMode as T;
    case "set_permanent_delete":
      // 演示环境就地保存开关并回显，未持久化。
      setPermanentDelete(Boolean(args?.enabled));
      return permanentDelete as T;
    case "set_update_links_on_rename":
      setUpdateLinksOnRename(Boolean(args?.enabled));
      return updateLinksOnRename as T;
    case "set_practice_settings": {
      // 演示环境只回显，不做范围校验；范围规则属于后端。
      const input = args?.input as PracticeSettings;
      setPracticeSettings({ repeatsPerWord: input.repeatsPerWord, wordsPerPage: input.wordsPerPage });
      return { ...practiceSettings } as T;
    }
    case "set_review_limits": {
      const input = args?.input as ReviewLimits;
      setReviewLimits({ dailyNewLimit: input.dailyNewLimit, dailyReviewLimit: input.dailyReviewLimit });
      return { ...reviewLimits } as T;
    }
    case "get_backlinks":
      return notesDomain.backlinks(String(args?.path ?? "")) as T;
    case "list_providers":
      return providersDomain.listProviders() as T;
    case "set_active_provider":
      providersDomain.setActiveProvider(String(args?.providerId ?? ""));
      return undefined as T;
    case "get_vault_status":
      return { protectionMode: vaultProtection, locked: vaultLocked } as T;
    case "set_vault_password":
      // 仅演示：就地标记为已设置密码并解锁，绝不能存储真实密码。
      setVaultProtection("password");
      setVaultLocked(false);
      return { protectionMode: vaultProtection, locked: false } as T;
    case "sync_note_index":
      return Math.floor(Date.now() / 1000) as T;
    case "rescan_vault":
      return notes.size as T;
    case "save_provider": {
      const input = args?.input as Parameters<typeof providersDomain.saveProvider>[0];
      return providersDomain.saveProvider(input) as T;
    }
    case "delete_provider":
      providersDomain.deleteProvider(String(args?.providerId ?? ""));
      return undefined as T;
    case "test_provider": {
      const input = args?.input as Parameters<typeof providersDomain.testProvider>[0];
      return providersDomain.testProvider(input) as T;
    }
    case "start_openai_login":
      return providersDomain.startOpenAiLogin() as T;
    case "get_openai_login_status":
      return providersDomain.getOpenAiLoginStatus() as T;
    case "cancel_openai_login":
      return providersDomain.cancelOpenAiLogin() as T;
    case "logout_openai":
      return providersDomain.logoutOpenAi() as T;
    case "synthesize_speech":
      return providersDomain.synthesizeSpeech() as T;
    case "get_data_locations":
      // 演示环境无真实文件系统，返回与后端同形的占位路径。
      return {
        cardsDir: vaultPath ? `${vaultPath}/.quailcard` : null,
        configDir: "C:\\Users\\demo\\AppData\\Roaming\\QuailCard",
      } as T;
    case "reveal_data_folder":
      // 浏览器演示无法打开本地文件夹，静默成功即可。
      return undefined as T;
    case "get_mcp_status": {
      const status: McpStatus = {
        running: mcpRunning,
        endpoint: mcpRunning ? `http://127.0.0.1:${mcpSettings.port}/mcp` : null,
        boundVault: vaultPath,
        authEnabled: mcpSettings.requireAuth,
        error: null,
      };
      return status as T;
    }
    case "set_mcp_settings": {
      const input = args?.input as McpSettings;
      setMcpSettings({ ...input });
      return { ...mcpSettings } as T;
    }
    case "start_mcp_server": {
      setMcpRunning(true);
      const status: McpStatus = {
        running: true,
        endpoint: `http://127.0.0.1:${mcpSettings.port}/mcp`,
        boundVault: vaultPath,
        authEnabled: mcpSettings.requireAuth,
        error: null,
      };
      return status as T;
    }
    case "stop_mcp_server": {
      setMcpRunning(false);
      const status: McpStatus = {
        running: false,
        endpoint: null,
        boundVault: vaultPath,
        authEnabled: mcpSettings.requireAuth,
        error: null,
      };
      return status as T;
    }
    case "regenerate_mcp_token":
    case "copy_mcp_client_config":
      return undefined as T;
    default:
      throw new Error(`演示环境不支持命令：${command}`);
  }
}
