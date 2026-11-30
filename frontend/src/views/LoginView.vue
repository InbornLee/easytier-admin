<script setup lang="ts">
import { onUnmounted, reactive, ref } from "vue";
import { useRoute, useRouter } from "vue-router";
import { useI18n } from "vue-i18n";
import axios from "axios";
import type { FormInst } from "naive-ui";
import { GitNetworkOutline } from "@vicons/ionicons5";
import LanguageSwitcher from "@/components/LanguageSwitcher.vue";
import { useAuthStore } from "@/stores/auth";
import { message } from "@/utils/feedback";
import { extractError } from "@/api/client";

const router = useRouter();
const route = useRoute();
const auth = useAuthStore();
const { t } = useI18n();
const formRef = ref<FormInst | null>(null);
const loading = ref(false);
const model = reactive({ username: "", password: "", totpCode: "" });
// 已绑定 TOTP 的账号需要第二步：密码通过后展示动态码输入框
const needTotp = ref(false);

// 失败锁定倒计时：后端返回 429 + details.retryAfter 时禁用按钮并显示剩余时间
const lockRemaining = ref(0);
let lockTimer: ReturnType<typeof setInterval> | null = null;

function stopLockTimer(): void {
  if (lockTimer !== null) {
    clearInterval(lockTimer);
    lockTimer = null;
  }
}

function startLockout(seconds: number): void {
  stopLockTimer();
  lockRemaining.value = Math.max(1, Math.ceil(seconds));
  lockTimer = setInterval(() => {
    lockRemaining.value -= 1;
    if (lockRemaining.value <= 0) {
      lockRemaining.value = 0;
      stopLockTimer();
    }
  }, 1000);
}

function lockoutSeconds(error: unknown): number {
  if (axios.isAxiosError(error)) {
    const details = (
      error.response?.data as { details?: { retryAfter?: number } } | undefined
    )?.details;
    const seconds = Number(details?.retryAfter);
    if (Number.isFinite(seconds) && seconds > 0) return seconds;
  }
  return 0;
}

onUnmounted(stopLockTimer);

/** 后端用 401 + code 提示需要补充动态验证码（而不是密码错误）。 */
function totpChallenge(error: unknown): "required" | "invalid" | null {
  if (!axios.isAxiosError(error)) return null;
  const code = (error.response?.data as { code?: string } | undefined)?.code;
  if (code === "TOTP_REQUIRED") return "required";
  if (code === "TOTP_INVALID" || code === "TOTP_REPLAYED") return "invalid";
  return null;
}

function backToCredentials() {
  needTotp.value = false;
  model.totpCode = "";
}

async function submit() {
  if (loading.value || lockRemaining.value > 0) return;
  if (!model.username || !model.password) {
    message.warning(t("auth.needCredentials"));
    return;
  }
  if (needTotp.value && model.totpCode.trim().length !== 6) {
    message.warning(t("auth.totpNeeded"));
    return;
  }
  loading.value = true;
  try {
    await auth.login(
      model.username,
      model.password,
      needTotp.value ? model.totpCode.trim() : undefined,
    );
    // 提交后立即清空密码，避免浏览器密码管理器/表单历史保留凭据
    model.password = "";
    model.totpCode = "";
    needTotp.value = false;
    message.success(t("auth.loginSuccess"));
    const redirect = (route.query.redirect as string) || "/";
    router.push(redirect);
  } catch (err) {
    const challenge = totpChallenge(err);
    if (challenge) {
      needTotp.value = true;
      model.totpCode = "";
      if (challenge === "required") {
        message.info(t("auth.totpPrompt"));
      } else {
        message.error(extractError(err));
      }
      return;
    }
    const seconds = lockoutSeconds(err);
    if (seconds > 0) {
      startLockout(seconds);
      message.warning(t("auth.lockedRetry", { seconds: Math.ceil(seconds) }));
    } else {
      message.error(extractError(err));
    }
  } finally {
    loading.value = false;
  }
}
</script>

<template>
  <div class="auth-page">
    <LanguageSwitcher class="lang-corner" />
    <n-card class="auth-card" :bordered="false">
      <div class="auth-head">
        <div class="auth-logo">
          <n-icon :component="GitNetworkOutline" :size="28" />
        </div>
        <h1>{{ t("auth.loginTitle") }}</h1>
        <p>{{ t("auth.loginSubtitle") }}</p>
      </div>
      <n-form
        ref="formRef"
        :model="model"
        size="large"
        autocomplete="off"
        @keydown.enter.prevent="submit"
      >
        <n-form-item :label="t('auth.username')">
          <n-input
            v-model:value="model.username"
            :placeholder="t('auth.usernamePlaceholder')"
            :input-props="{
              autocomplete: 'off',
              name: 'et-admin-username',
              spellcheck: false,
            }"
          />
        </n-form-item>
        <n-form-item :label="t('auth.password')">
          <n-input
            v-model:value="model.password"
            type="password"
            show-password-on="click"
            :disabled="needTotp"
            :placeholder="t('auth.passwordPlaceholder')"
            :input-props="{
              autocomplete: 'new-password',
              name: 'et-admin-password',
              spellcheck: false,
            }"
          />
        </n-form-item>
        <n-form-item v-if="needTotp" :label="t('auth.totpLabel')">
          <n-input
            v-model:value="model.totpCode"
            :autofocus="true"
            :maxlength="6"
            :placeholder="t('auth.totpPlaceholder')"
            :input-props="{
              autocomplete: 'one-time-code',
              inputmode: 'numeric',
              name: 'et-admin-totp',
              spellcheck: false,
            }"
          />
          <template #feedback>
            <span class="totp-hint">{{ t("auth.totpHint") }}</span>
          </template>
        </n-form-item>
        <n-button
          type="primary"
          block
          size="large"
          :loading="loading"
          :disabled="lockRemaining > 0"
          @click="submit"
        >
          {{
            lockRemaining > 0
              ? t("auth.lockedRetry", { seconds: lockRemaining })
              : t("auth.login")
          }}
        </n-button>
        <n-button
          v-if="needTotp"
          quaternary
          block
          style="margin-top: 8px"
          @click="backToCredentials"
        >
          {{ t("auth.backToCredentials") }}
        </n-button>
      </n-form>
      <div class="auth-foot">{{ t("app.footer") }}</div>
    </n-card>
  </div>
</template>

<style scoped>
.auth-page {
  min-height: 100vh;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 24px;
  background: radial-gradient(circle at 20% 20%, rgba(37, 99, 235, 0.16), transparent 45%),
    radial-gradient(circle at 80% 70%, rgba(13, 148, 136, 0.16), transparent 45%),
    var(--et-bg);
}
.lang-corner {
  position: fixed;
  top: 16px;
  right: 16px;
}
:global(.dark) .auth-page {
  background: radial-gradient(circle at 20% 20%, rgba(37, 99, 235, 0.22), transparent 45%),
    radial-gradient(circle at 80% 70%, rgba(13, 148, 136, 0.2), transparent 45%), #101014;
}
.auth-card {
  width: 100%;
  max-width: 420px;
  border-radius: 16px;
  box-shadow: 0 18px 50px rgba(0, 0, 0, 0.14);
}
.auth-head {
  text-align: center;
  margin-bottom: 22px;
}
.auth-logo {
  width: 58px;
  height: 58px;
  border-radius: 16px;
  background: linear-gradient(135deg, #2563eb, #0d9488);
  color: #fff;
  display: flex;
  align-items: center;
  justify-content: center;
  margin: 0 auto 12px;
}
.auth-head h1 {
  font-size: 21px;
  margin: 0 0 6px;
}
.auth-head p {
  font-size: 13px;
  opacity: 0.65;
  margin: 0;
}
.auth-foot {
  text-align: center;
  font-size: 12px;
  opacity: 0.5;
  margin-top: 18px;
}
.totp-hint {
  font-size: 12px;
  opacity: 0.65;
}
</style>
