<script setup lang="ts">
import { LogIn, LogOut, UserRound } from "@lucide/vue";
import { onMounted } from "vue";
import {
  videoState, loadVideoToolState, saveSettings, downloadModel, cancelModel,
  refreshComponents, openLogin, closeLogin, logout,
} from "../../services/stores/videoStore";
import BilibiliLoginDialog from "../video/BilibiliLoginDialog.vue";
import ComponentPanel from "../video/ComponentPanel.vue";

/** 进入工具配置页就补读设置、组件模型与登录态，不依赖旧视频工作区是否打开。 */
onMounted(() => { void loadVideoToolState(); });
</script>

<template>
  <h2 class="text-[16px] font-semibold">视频转笔记</h2>

  <p v-if="videoState.error" role="alert" class="mt-4 rounded-xl border border-hairline bg-bg-side px-3 py-2 text-[12px] text-danger">
    {{ videoState.error }}
  </p>

  <section class="mt-6">
    <p class="text-[11px] font-semibold tracking-wide text-ink-3 uppercase">B 站账号</p>

    <div v-if="videoState.login?.loggedIn" class="setting-row items-start">
      <div class="flex min-w-0 flex-1 items-center gap-2">
        <img v-if="videoState.avatar" :src="videoState.avatar" alt="" class="size-8 shrink-0 rounded-full object-cover" />
        <span v-else class="grid size-8 shrink-0 place-items-center rounded-full bg-bg-side">
          <UserRound :size="16" :stroke-width="1.8" />
        </span>
        <p class="min-w-0 truncate text-[12px] font-medium">{{ videoState.login?.name || "已登录" }}</p>
      </div>
      <button
        type="button"
        class="ghost-btn shrink-0 border border-hairline"
        aria-label="退出 B 站登录"
        @click="logout"
      >
        <LogOut :size="12" />退出登录
      </button>
    </div>

    <div v-else class="setting-row items-start">
      <p class="min-w-0 flex-1 text-[12px] font-medium">未登录</p>
      <button
        type="button"
        class="primary-btn shrink-0"
        aria-label="扫码登录 B 站"
        @click="openLogin"
      >
        <LogIn :size="12" />扫码登录
      </button>
    </div>

    <p v-if="videoState.loading" class="mt-2 text-[11px] text-ink-3">正在读取配置…</p>
  </section>

  <div class="mt-6">
    <ComponentPanel
      v-if="videoState.settings"
      :settings="videoState.settings"
      :components="videoState.components"
      :models="videoState.models"
      :downloading="videoState.downloadingModel"
      :download-status="videoState.downloadStatus"
      @save="saveSettings"
      @download="downloadModel"
      @cancel-download="cancelModel"
      @refresh="refreshComponents"
    />
    <p v-else-if="!videoState.loading" class="text-[12px] text-ink-3">正在读取视频设置…</p>
  </div>

  <BilibiliLoginDialog
    v-if="videoState.loginOpen"
    :login="videoState.login"
    @close="closeLogin"
    @retry="openLogin"
  />
</template>
