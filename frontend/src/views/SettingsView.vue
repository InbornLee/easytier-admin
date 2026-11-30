<script setup lang="ts">
import { computed, h, onMounted, reactive, ref, watch } from "vue";
import { useRoute } from "vue-router";
import { useI18n } from "vue-i18n";
import QRCode from "qrcode";
import type { DataTableColumns, FormInst } from "naive-ui";
import { NButton, NIcon, NTag } from "naive-ui";
import {
  RefreshOutline,
  SaveOutline,
  TrashOutline,
  KeyOutline,
  AddOutline,
  ShieldCheckmarkOutline,
} from "@vicons/ionicons5";
import CopyText from "@/components/CopyText.vue";
import { authApi, systemApi, userApi } from "@/api";
import { extractError } from "@/api/client";
import { message, dialog } from "@/utils/feedback";
import { formatTime, secondsToUptime } from "@/utils/format";
import { useAuthStore } from "@/stores/auth";
import type { SystemBinaries, SystemInfo, TotpEnrollment, TotpStatus, User } from "@/types";

const route = useRoute();
const { t } = useI18n();
const auth = useAuthStore();
const isAdmin = computed(() => auth.user?.role === "admin");
const activeTab = ref((route.query.tab as string) || "security");

watch(
  () => route.query.tab,
  (t) => {
    if (t) activeTab.value = t as string;
  },
);

// ---------------- 账号安全 ----------------
const pwFormRef = ref<FormInst | null>(null);
const pwModel = reactive({ oldPassword: "", newPassword: "", confirm: "" });
const pwLoading = ref(false);

async function changePassword() {
  if (pwModel.newPassword.length < 12) {
    message.warning(t("settings.newPasswordMin"));
    return;
  }
  if (pwModel.newPassword !== pwModel.confirm) {
    message.warning(t("settings.passwordMismatch"));
    return;
  }
  pwLoading.value = true;
  try {
    await authApi.changePassword({
      oldPassword: pwModel.oldPassword,
      newPassword: pwModel.newPassword,
    });
    message.success(t("settings.passwordChanged"));
    pwModel.oldPassword = pwModel.newPassword = pwModel.confirm = "";
  } catch (err) {
    message.error(extractError(err));
  } finally {
    pwLoading.value = false;
  }
}

// ---------------- 动态验证码（TOTP） ----------------
const totpStatus = ref<TotpStatus | null>(null);
const totpPolicy = ref<"optional" | "required">("optional");
const showTotpBindModal = ref(false);
const totpBindLoading = ref(false);
const totpSubmitting = ref(false);
const totpEnrollment = ref<TotpEnrollment | null>(null);
const totpQrCode = ref("");
const totpCodeValue = ref("");
const showTotpUnbindModal = ref(false);
const totpUnbindSubmitting = ref(false);
const totpUnbindModel = reactive({ password: "", code: "" });

/** 管理员已强制绑定、但当前账号尚未绑定：此时其它功能被后端拒绝。 */
const needsTotpSetup = computed(
  () => !!auth.user?.totpRequired && !auth.user?.totpEnabled,
);

async function loadTotpStatus() {
  try {
    const status = await authApi.totpStatus();
    totpStatus.value = status;
    totpPolicy.value = status.required ? "required" : "optional";
  } catch {
    /* 未登录或接口暂时不可用时保持默认展示 */
  }
}

async function openTotpBind() {
  totpCodeValue.value = "";
  totpEnrollment.value = null;
  totpQrCode.value = "";
  showTotpBindModal.value = true;
  totpBindLoading.value = true;
  try {
    const enrollment = await authApi.totpSetup();
    totpEnrollment.value = enrollment;
    totpQrCode.value = await QRCode.toDataURL(enrollment.otpauthUrl, {
      margin: 1,
      width: 208,
      errorCorrectionLevel: "M",
    });
  } catch (err) {
    message.error(extractError(err));
    showTotpBindModal.value = false;
  } finally {
    totpBindLoading.value = false;
  }
}

async function submitTotpBind() {
  const code = totpCodeValue.value.trim();
  if (!/^\d{6}$/.test(code)) {
    message.warning(t("settings.totpCodeInvalid"));
    return;
  }
  totpSubmitting.value = true;
  try {
    await authApi.totpEnable(code);
    message.success(t("settings.totpBindSuccess"));
    showTotpBindModal.value = false;
    auth.patchTotp(true);
    await loadTotpStatus();
    await loadUsers();
  } catch (err) {
    message.error(extractError(err));
  } finally {
    totpSubmitting.value = false;
  }
}

function openTotpUnbind() {
  totpUnbindModel.password = "";
  totpUnbindModel.code = "";
  showTotpUnbindModal.value = true;
}

async function submitTotpUnbind() {
  const code = totpUnbindModel.code.trim();
  if (!totpUnbindModel.password || !/^\d{6}$/.test(code)) {
    message.warning(t("settings.totpCodeInvalid"));
    return;
  }
  totpUnbindSubmitting.value = true;
  try {
    await authApi.totpDisable({ password: totpUnbindModel.password, code });
    message.success(t("settings.totpUnbindSuccess"));
    showTotpUnbindModal.value = false;
    totpUnbindModel.password = "";
    totpUnbindModel.code = "";
    auth.patchTotp(false);
    await loadTotpStatus();
    await loadUsers();
  } catch (err) {
    message.error(extractError(err));
  } finally {
    totpUnbindSubmitting.value = false;
  }
}

async function saveTotpPolicy(value: "optional" | "required") {
  try {
    await systemApi.updateSettings({ "security.totpMode": value });
    totpPolicy.value = value;
    message.success(t("settings.totpPolicySaved"));
    await auth.refresh();
    await loadTotpStatus();
    await loadSettings();
  } catch (err) {
    message.error(extractError(err));
    await loadTotpStatus();
  }
}

function confirmResetTotp(user: User) {
  dialog.warning({
    title: t("settings.totpResetTitle"),
    content: t("settings.totpResetConfirm", { username: user.username }),
    positiveText: t("settings.totpReset"),
    negativeText: t("common.cancel"),
    onPositiveClick: async () => {
      try {
        await userApi.resetTotp(user.id);
        message.success(t("settings.totpResetSuccess"));
        if (user.id === auth.user?.id) {
          auth.patchTotp(false);
          await loadTotpStatus();
        }
        await loadUsers();
      } catch (err) {
        message.error(extractError(err));
      }
    },
  });
}

// ---------------- 用户管理 ----------------
const users = ref<User[]>([]);
const usersLoading = ref(false);
const showUserModal = ref(false);
const userSubmitting = ref(false);
const showResetModal = ref(false);
const resetTarget = ref<User | null>(null);
const resetValue = ref("");
const resetSubmitting = ref(false);
const userModel = reactive({
  username: "",
  password: "",
  displayName: "",
  email: "",
  role: "operator",
});

async function loadUsers() {
  if (!isAdmin.value) return;
  usersLoading.value = true;
  try {
    users.value = await userApi.list();
  } catch (err) {
    message.error(extractError(err));
  } finally {
    usersLoading.value = false;
  }
}

async function createUser() {
  if (!userModel.username || userModel.password.length < 12) {
    message.warning(t("settings.userValidation"));
    return;
  }
  userSubmitting.value = true;
  try {
    await userApi.create({ ...userModel });
    message.success(t("settings.userCreated"));
    showUserModal.value = false;
    Object.assign(userModel, {
      username: "",
      password: "",
      displayName: "",
      email: "",
      role: "operator",
    });
    await loadUsers();
  } catch (err) {
    message.error(extractError(err));
  } finally {
    userSubmitting.value = false;
  }
}

async function toggleDisabled(user: User) {
  try {
    await userApi.update(user.id, { disabled: !user.disabled });
    await loadUsers();
  } catch (err) {
    message.error(extractError(err));
  }
}

function resetPassword(user: User) {
  resetTarget.value = user;
  resetValue.value = "";
  showResetModal.value = true;
}

async function submitReset() {
  if (!resetTarget.value) return;
  if (resetValue.value.length < 12) {
    message.warning(t("settings.passwordMin"));
    return;
  }
  resetSubmitting.value = true;
  try {
    await userApi.resetPassword(resetTarget.value.id, resetValue.value);
    message.success(t("settings.passwordReset"));
    showResetModal.value = false;
  } catch (err) {
    message.error(extractError(err));
  } finally {
    resetSubmitting.value = false;
  }
}

function removeUser(user: User) {
  dialog.error({
    title: t("settings.deleteUserTitle"),
    content: t("settings.deleteUserConfirm", { username: user.username }),
    positiveText: t("common.delete"),
    negativeText: t("common.cancel"),
    onPositiveClick: async () => {
      try {
        await userApi.remove(user.id);
        message.success(t("settings.userDeleted"));
        await loadUsers();
      } catch (err) {
        message.error(extractError(err));
      }
    },
  });
}

const roleOptions = computed(() => [
  { label: t("role.admin"), value: "admin" },
  { label: t("role.operator"), value: "operator" },
  { label: t("role.viewer"), value: "viewer" },
]);

const userColumns = computed<DataTableColumns<User>>(() => [
  { title: t("settings.username"), key: "username" },
  { title: t("settings.displayName"), key: "displayName", render: (u) => u.displayName ?? "-" },
  {
    title: t("common.role"),
    key: "role",
    width: 100,
    render: (u) =>
      ({ admin: t("role.admin"), operator: t("role.operator"), viewer: t("role.viewer") })[
        u.role
      ] ?? u.role,
  },
  {
    title: t("common.status"),
    key: "disabled",
    width: 90,
    render: (u) => (u.disabled ? t("common.disabled") : t("common.enabled")),
  },
  {
    title: t("settings.colTotp"),
    key: "totpEnabled",
    width: 110,
    render: (u) =>
      h(
        NTag,
        {
          size: "small",
          bordered: false,
          type: u.totpEnabled ? "success" : "default",
        },
        {
          default: () =>
            u.totpEnabled ? t("settings.totpEnabled") : t("settings.totpDisabled"),
        },
      ),
  },
  {
    title: t("settings.colLastLogin"),
    key: "lastLoginAt",
    width: 170,
    render: (u) => formatTime(u.lastLoginAt),
  },
  {
    title: t("common.actions"),
    key: "actions",
    width: 330,
    render: (u) =>
      h("div", { class: "row-actions" }, [
        h(
          NButton,
          { size: "tiny", quaternary: true, onClick: () => toggleDisabled(u) },
          { default: () => (u.disabled ? t("common.enabled") : t("common.disabled")) },
        ),
        h(
          NButton,
          { size: "tiny", quaternary: true, onClick: () => resetPassword(u) },
          { default: () => t("settings.resetPassword") },
        ),
        h(
          NButton,
          {
            size: "tiny",
            quaternary: true,
            disabled: !u.totpEnabled,
            onClick: () => confirmResetTotp(u),
          },
          { default: () => t("settings.totpReset") },
        ),
        h(
          NButton,
          {
            size: "tiny",
            quaternary: true,
            type: "error",
            disabled: u.id === auth.user?.id,
            onClick: () => removeUser(u),
          },
          { icon: () => h(NIcon, { component: TrashOutline }) },
        ),
      ]),
  },
]);

// ---------------- 系统设置 ----------------
const settings = reactive({
  "easytier.corePath": "",
  "easytier.cliPath": "",
  "easytier.defaultExternalNode": "",
  "easytier.rpcPortStart": 15888,
  "easytier.listenPortStart": 11010,
  "log.retentionDays": 30,
  "security.totpMode": "optional",
});
const settingsLoading = ref(false);
const binaries = ref<SystemBinaries | null>(null);
const checkingBinaries = ref(false);

async function loadSettings() {
  if (!isAdmin.value) return;
  settingsLoading.value = true;
  try {
    const res = await systemApi.settings();
    Object.assign(settings, res.effective);
  } catch (err) {
    message.error(extractError(err));
  } finally {
    settingsLoading.value = false;
  }
}

async function saveSettings() {
  try {
    await systemApi.updateSettings({ ...settings });
    message.success(t("settings.saved"));
  } catch (err) {
    message.error(extractError(err));
  }
}

async function checkBinaries() {
  checkingBinaries.value = true;
  try {
    binaries.value = await systemApi.binaries();
  } catch (err) {
    message.error(extractError(err));
  } finally {
    checkingBinaries.value = false;
  }
}

// ---------------- 关于 ----------------
const info = ref<SystemInfo | null>(null);
async function loadInfo() {
  try {
    info.value = await systemApi.info();
  } catch {
    /* ignore */
  }
}

onMounted(async () => {
  await loadTotpStatus();
  if (needsTotpSetup.value) {
    // 强制绑定期间其它接口都会被后端拒绝，只加载账号安全相关内容。
    activeTab.value = "security";
    message.warning(t("settings.totpRequiredAlert"));
    return;
  }
  await Promise.all([loadInfo(), loadUsers(), loadSettings(), checkBinaries()]);
});
</script>

<template>
  <div class="page">
    <div class="page-header">
      <div>
        <h1 class="page-title">{{ t("nav.settings") }}</h1>
        <div class="page-subtitle">{{ t("settings.subtitle") }}</div>
      </div>
    </div>

    <n-card size="small">
      <n-tabs v-model:value="activeTab" type="line" animated>
        <!-- 账号安全 -->
        <n-tab-pane name="security" :tab="t('settings.tabSecurity')">
          <n-form
            ref="pwFormRef"
            :model="pwModel"
            label-placement="left"
            label-width="100"
            style="max-width: 480px"
          >
            <n-form-item :label="t('settings.oldPassword')">
              <n-input
                v-model:value="pwModel.oldPassword"
                type="password"
                show-password-on="click"
              />
            </n-form-item>
            <n-form-item :label="t('settings.newPassword')">
              <n-input
                v-model:value="pwModel.newPassword"
                type="password"
                show-password-on="click"
                :placeholder="t('settings.passwordPlaceholder')"
              />
            </n-form-item>
            <n-form-item :label="t('settings.confirmPassword')">
              <n-input
                v-model:value="pwModel.confirm"
                type="password"
                show-password-on="click"
              />
            </n-form-item>
            <n-form-item>
              <n-button type="primary" :loading="pwLoading" @click="changePassword">
                <template #icon><n-icon :component="KeyOutline" /></template>
                {{ t("nav.changePassword") }}
              </n-button>
            </n-form-item>
          </n-form>

          <n-divider />

          <n-card size="small" :title="t('settings.totpTitle')">
            <div class="totp-row">
              <div>
                <div class="totp-line">
                  <n-tag
                    :type="totpStatus?.enabled ? 'success' : 'default'"
                    size="small"
                    :bordered="false"
                  >
                    {{
                      totpStatus?.enabled
                        ? t("settings.totpEnabled")
                        : t("settings.totpDisabled")
                    }}
                  </n-tag>
                  <span v-if="totpStatus?.enabled && totpStatus.boundAt" class="hint">
                    {{ t("settings.totpBoundAt") }}：{{ formatTime(totpStatus.boundAt) }}
                  </span>
                </div>
                <div class="hint totp-desc">{{ t("settings.totpSubtitle") }}</div>
              </div>
              <div class="totp-actions">
                <n-button
                  v-if="!totpStatus?.enabled"
                  type="primary"
                  size="small"
                  @click="openTotpBind"
                >
                  <template #icon>
                    <n-icon :component="ShieldCheckmarkOutline" />
                  </template>
                  {{ t("settings.totpBind") }}
                </n-button>
                <n-button
                  v-else
                  size="small"
                  type="error"
                  quaternary
                  @click="openTotpUnbind"
                >
                  {{ t("settings.totpUnbind") }}
                </n-button>
              </div>
            </div>

            <n-alert
              v-if="needsTotpSetup"
              type="warning"
              :show-icon="true"
              style="margin-top: 12px"
            >
              {{ t("settings.totpRequiredAlert") }}
            </n-alert>

            <template v-if="isAdmin">
              <n-divider title-placement="left" style="margin: 14px 0 10px">
                {{ t("settings.totpRequiredLabel") }}
              </n-divider>
              <div class="totp-policy">
                <n-switch
                  :value="totpPolicy === 'required'"
                  @update:value="(v: boolean) => saveTotpPolicy(v ? 'required' : 'optional')"
                />
                <span class="hint">{{ t("settings.totpRequiredHint") }}</span>
              </div>
            </template>
          </n-card>
        </n-tab-pane>

        <!-- 用户管理 -->
        <n-tab-pane name="users" :tab="t('settings.tabUsers')" :disabled="!isAdmin">
          <div class="toolbar">
            <n-button size="small" type="primary" @click="showUserModal = true">
              <template #icon><n-icon :component="AddOutline" /></template>
              {{ t("settings.createUser") }}
            </n-button>
            <n-button size="small" @click="loadUsers">
              <template #icon><n-icon :component="RefreshOutline" /></template>
              {{ t("common.refresh") }}
            </n-button>
          </div>
          <n-data-table
            :columns="userColumns"
            :data="users"
            :loading="usersLoading"
            size="small"
            :row-key="(u: User) => u.id"
          />
        </n-tab-pane>

        <!-- 系统设置 -->
        <n-tab-pane name="system" :tab="t('settings.tabSystem')" :disabled="!isAdmin">
          <n-grid :cols="24" :x-gap="16">
            <n-gi :span="14">
              <n-form label-placement="top">
                <n-form-item :label="t('settings.corePath')">
                  <n-input
                    v-model:value="settings['easytier.corePath']"
                    :placeholder="t('settings.corePathPlaceholder')"
                  />
                </n-form-item>
                <n-form-item :label="t('settings.cliPath')">
                  <n-input
                    v-model:value="settings['easytier.cliPath']"
                    :placeholder="t('settings.cliPathPlaceholder')"
                  />
                </n-form-item>
                <n-form-item :label="t('settings.defaultExternalNode')">
                  <n-input
                    v-model:value="settings['easytier.defaultExternalNode']"
                    placeholder="tcp://public.easytier.cn:11010"
                  />
                </n-form-item>
                <n-grid :cols="2" :x-gap="14">
                  <n-form-item-gi :label="t('settings.rpcPortStart')">
                    <n-input-number
                      v-model:value="settings['easytier.rpcPortStart']"
                      :min="1"
                      :max="65535"
                      style="width: 100%"
                    />
                  </n-form-item-gi>
                  <n-form-item-gi :label="t('settings.listenPortStart')">
                    <n-input-number
                      v-model:value="settings['easytier.listenPortStart']"
                      :min="1"
                      :max="65535"
                      style="width: 100%"
                    />
                  </n-form-item-gi>
                </n-grid>
                <n-divider title-placement="left" style="margin: 4px 0 12px">
                  {{ t("settings.logs") }}
                </n-divider>
                <n-form-item :label="t('settings.retentionDays')">
                  <n-input-number
                    v-model:value="settings['log.retentionDays']"
                    :min="0"
                    :max="3650"
                    style="width: 220px"
                  />
                  <span class="hint">
                    {{ t("settings.retentionHint") }}
                  </span>
                </n-form-item>
                <n-button type="primary" :loading="settingsLoading" @click="saveSettings">
                  <template #icon><n-icon :component="SaveOutline" /></template>
                  {{ t("settings.save") }}
                </n-button>
              </n-form>
            </n-gi>
            <n-gi :span="10">
              <n-card :title="t('settings.binariesTitle')" size="small">
                <div class="bin-row">
                  <span>easytier-core</span>
                  <n-tag
                    :type="binaries?.core.available ? 'success' : 'error'"
                    size="small"
                    :bordered="false"
                  >
                    {{ binaries?.core.available ? binaries?.core.version ?? t("settings.available") : t("settings.unavailable") }}
                  </n-tag>
                </div>
                <div class="bin-row">
                  <span>easytier-cli</span>
                  <n-tag
                    :type="binaries?.cli.available ? 'success' : 'error'"
                    size="small"
                    :bordered="false"
                  >
                    {{ binaries?.cli.available ? binaries?.cli.version ?? t("settings.available") : t("settings.unavailable") }}
                  </n-tag>
                </div>
                <n-alert
                  v-if="binaries && (!binaries.core.available || !binaries.cli.available)"
                  type="warning"
                  :show-icon="true"
                  style="margin-top: 12px; font-size: 12px"
                >
                  {{ binaries.core.error || binaries.cli.error }}
                </n-alert>
                <n-button
                  size="small"
                  style="margin-top: 12px"
                  :loading="checkingBinaries"
                  @click="checkBinaries"
                >
                  <template #icon><n-icon :component="RefreshOutline" /></template>
                  {{ t("settings.recheck") }}
                </n-button>
              </n-card>
            </n-gi>
          </n-grid>
        </n-tab-pane>

        <!-- 关于 -->
        <n-tab-pane name="about" :tab="t('settings.tabAbout')">
          <n-descriptions :column="1" size="small" bordered style="max-width: 720px">
            <n-descriptions-item :label="t('settings.consoleVersion')">v{{ info?.version ?? "1.0.2" }}</n-descriptions-item>
            <n-descriptions-item :label="t('settings.backendRuntime')">{{ info?.node ?? "-" }}</n-descriptions-item>
            <n-descriptions-item :label="t('settings.platform')">{{ info?.platform ?? "-" }}</n-descriptions-item>
            <n-descriptions-item :label="t('settings.uptime')">
              {{ info ? secondsToUptime(info.uptime) : "-" }}
            </n-descriptions-item>
            <n-descriptions-item :label="t('settings.dataDir')">
              <CopyText :text="info?.dataDir ?? ''" />
            </n-descriptions-item>
            <n-descriptions-item :label="t('settings.techStack')">
              <div class="tech-stack">
                <div><strong>{{ t("settings.techFrontend") }}</strong>Vue 3 · Vite · TypeScript · Naive UI · Pinia · Vue Router · Vue Flow · ECharts</div>
                <div><strong>{{ t("settings.techBackend") }}</strong>Rust · Axum · tokio · rusqlite (SQLite) · AES-256-GCM · Argon2id · JSON Web Token</div>
                <div><strong>{{ t("settings.techRuntime") }}</strong>{{ t("settings.techRuntimeValue") }}</div>
              </div>
            </n-descriptions-item>
            <n-descriptions-item :label="t('settings.projectDescription')">
              {{ t("settings.projectDescriptionText") }}
            </n-descriptions-item>
            <n-descriptions-item :label="t('settings.author')">Inborn Lee（李颖博）</n-descriptions-item>
          </n-descriptions>
        </n-tab-pane>
      </n-tabs>
    </n-card>

    <n-modal
      v-model:show="showUserModal"
      preset="card"
      :title="t('settings.createUser')"
      style="width: 520px; max-width: 94vw"
    >
      <n-form :model="userModel" label-placement="top">
        <n-grid :cols="2" :x-gap="14">
          <n-form-item-gi :label="t('settings.username')">
            <n-input v-model:value="userModel.username" />
          </n-form-item-gi>
          <n-form-item-gi :label="t('settings.displayName')">
            <n-input v-model:value="userModel.displayName" />
          </n-form-item-gi>
          <n-form-item-gi :label="t('common.role')">
            <n-select v-model:value="userModel.role" :options="roleOptions" />
          </n-form-item-gi>
          <n-form-item-gi :label="t('settings.email')">
            <n-input v-model:value="userModel.email" />
          </n-form-item-gi>
        </n-grid>
        <n-form-item :label="t('settings.initialPassword')">
          <n-input
            v-model:value="userModel.password"
            type="password"
            show-password-on="click"
            :placeholder="t('settings.passwordPlaceholder')"
          />
        </n-form-item>
      </n-form>
      <template #footer>
        <div class="modal-footer">
          <n-button @click="showUserModal = false">{{ t("common.cancel") }}</n-button>
          <n-button type="primary" :loading="userSubmitting" @click="createUser">{{ t("common.create") }}</n-button>
        </div>
      </template>
    </n-modal>

    <n-modal
      v-model:show="showResetModal"
      preset="card"
      :title="t('settings.resetPasswordTitle', { username: resetTarget?.username ?? '' })"
      style="width: 460px; max-width: 94vw"
    >
      <n-form label-placement="top">
        <n-form-item :label="t('settings.newPassword')">
          <n-input
            v-model:value="resetValue"
            type="password"
            show-password-on="click"
            :placeholder="t('settings.passwordPlaceholder')"
          />
        </n-form-item>
      </n-form>
      <template #footer>
        <div class="modal-footer">
          <n-button @click="showResetModal = false">{{ t("common.cancel") }}</n-button>
          <n-button type="primary" :loading="resetSubmitting" @click="submitReset">
            {{ t("settings.reset") }}
          </n-button>
        </div>
      </template>
    </n-modal>

    <!-- 绑定动态验证码：扫码 + 输入一次动态码确认 -->
    <n-modal
      v-model:show="showTotpBindModal"
      preset="card"
      :title="t('settings.totpBind')"
      style="width: 480px; max-width: 94vw"
    >
      <n-spin :show="totpBindLoading">
        <div class="totp-bind">
          <p class="hint totp-desc">{{ t("settings.totpBindHint") }}</p>
          <div v-if="totpQrCode" class="totp-qr">
            <img :src="totpQrCode" :alt="t('settings.totpBind')" />
          </div>
          <div v-if="totpEnrollment" class="totp-secret">
            <span class="hint">{{ t("settings.totpSecret") }}</span>
            <CopyText :text="totpEnrollment.secret" />
          </div>
          <n-form-item :label="t('settings.totpCode')" style="margin-top: 12px">
            <n-input
              v-model:value="totpCodeValue"
              :maxlength="6"
              :placeholder="t('settings.totpCodePlaceholder')"
              :input-props="{
                inputmode: 'numeric',
                autocomplete: 'one-time-code',
                spellcheck: false,
              }"
            />
          </n-form-item>
        </div>
      </n-spin>
      <template #footer>
        <div class="modal-footer">
          <n-button @click="showTotpBindModal = false">{{ t("common.cancel") }}</n-button>
          <n-button
            type="primary"
            :loading="totpSubmitting"
            :disabled="totpBindLoading"
            @click="submitTotpBind"
          >
            {{ t("settings.totpBind") }}
          </n-button>
        </div>
      </template>
    </n-modal>

    <!-- 解绑动态验证码：密码 + 当前动态码 -->
    <n-modal
      v-model:show="showTotpUnbindModal"
      preset="card"
      :title="t('settings.totpUnbindTitle')"
      style="width: 460px; max-width: 94vw"
    >
      <n-alert type="warning" :show-icon="true" class="totp-alert">
        {{ t("settings.totpUnbindHint") }}
      </n-alert>
      <n-form label-placement="top">
        <n-form-item :label="t('settings.oldPassword')">
          <n-input
            v-model:value="totpUnbindModel.password"
            type="password"
            show-password-on="click"
          />
        </n-form-item>
        <n-form-item :label="t('settings.totpCode')">
          <n-input
            v-model:value="totpUnbindModel.code"
            :maxlength="6"
            :placeholder="t('settings.totpCodePlaceholder')"
            :input-props="{
              inputmode: 'numeric',
              autocomplete: 'one-time-code',
              spellcheck: false,
            }"
          />
        </n-form-item>
      </n-form>
      <template #footer>
        <div class="modal-footer">
          <n-button @click="showTotpUnbindModal = false">{{ t("common.cancel") }}</n-button>
          <n-button
            type="error"
            :loading="totpUnbindSubmitting"
            @click="submitTotpUnbind"
          >
            {{ t("settings.totpUnbind") }}
          </n-button>
        </div>
      </template>
    </n-modal>
  </div>
</template>

<style scoped>
.toolbar {
  display: flex;
  gap: 10px;
  margin-bottom: 12px;
}
.row-actions {
  display: flex;
  gap: 4px;
}
.bin-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 8px 0;
  border-bottom: 1px dashed rgba(128, 128, 128, 0.2);
}
.modal-footer {
  display: flex;
  justify-content: flex-end;
  gap: 10px;
}
.hint {
  margin-left: 10px;
  font-size: 12px;
  opacity: 0.6;
}
.tech-stack {
  display: flex;
  flex-direction: column;
  gap: 4px;
  line-height: 1.6;
}
.totp-row {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 16px;
}
.totp-line {
  display: flex;
  align-items: center;
  gap: 10px;
}
.totp-desc {
  margin: 8px 0 0;
  font-size: 12px;
  opacity: 0.7;
  max-width: 560px;
  line-height: 1.6;
}
.totp-actions {
  flex-shrink: 0;
}
.totp-policy {
  display: flex;
  align-items: center;
  gap: 12px;
}
.totp-policy .hint {
  font-size: 12px;
  opacity: 0.7;
  line-height: 1.6;
}
.totp-bind {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 10px;
}
.totp-qr img {
  width: 208px;
  height: 208px;
  border-radius: 8px;
  background: #fff;
  padding: 6px;
}
.totp-secret {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 12px;
}
.totp-alert {
  margin-bottom: 12px;
  font-size: 12px;
}
</style>
