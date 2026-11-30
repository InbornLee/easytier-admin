import { defineStore } from "pinia";
import { ref } from "vue";
import { authApi } from "@/api";
import type { Role } from "@/types";

export interface SessionUser {
  id: string;
  username: string;
  role: Role;
  /** 是否已绑定 TOTP 动态验证码 */
  totpEnabled?: boolean;
  /** 管理员是否开启了强制绑定 */
  totpRequired?: boolean;
}

export const useAuthStore = defineStore("auth", () => {
  const user = ref<SessionUser | null>(null);
  const initialized = ref<boolean | null>(null);
  const setupTokenRequired = ref(false);
  const ready = ref(false);

  async function bootstrap(): Promise<void> {
    try {
      const status = await authApi.status();
      initialized.value = status.initialized;
      setupTokenRequired.value = status.setupTokenRequired ?? false;
      if (status.initialized) {
        try {
          const { user: me } = await authApi.me();
          user.value = me as SessionUser;
        } catch {
          user.value = null;
        }
      }
    } catch {
      initialized.value = true;
    } finally {
      ready.value = true;
    }
  }

  async function login(
    username: string,
    password: string,
    totpCode?: string,
  ): Promise<SessionUser> {
    const { user: me, totpRequired } = await authApi.login({ username, password, totpCode });
    user.value = {
      id: me.id,
      username: me.username,
      role: me.role,
      totpEnabled: me.totpEnabled ?? false,
      totpRequired: totpRequired ?? false,
    };
    initialized.value = true;
    return user.value;
  }

  async function setup(payload: {
    username: string;
    password: string;
    displayName?: string;
    email?: string;
    setupToken?: string;
  }): Promise<SessionUser> {
    const { user: me } = await authApi.setup(payload);
    user.value = { id: me.id, username: me.username, role: me.role };
    initialized.value = true;
    return user.value;
  }

  async function logout(): Promise<void> {
    try {
      await authApi.logout();
    } finally {
      user.value = null;
    }
  }

  /** 绑定/解绑动态验证码后同步本地会话状态。 */
  function patchTotp(enabled: boolean): void {
    if (user.value) user.value = { ...user.value, totpEnabled: enabled };
  }

  /** 重新拉取当前账号信息（用于刷新强制绑定标记）。 */
  async function refresh(): Promise<void> {
    try {
      const { user: me } = await authApi.me();
      user.value = me as SessionUser;
    } catch {
      /* 忽略：401 由 axios 拦截器处理 */
    }
  }

  function clear(): void {
    user.value = null;
  }

  return {
    user,
    initialized,
    setupTokenRequired,
    ready,
    bootstrap,
    login,
    setup,
    logout,
    refresh,
    patchTotp,
    clear,
  };
});
