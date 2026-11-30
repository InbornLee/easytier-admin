//! TOTP 动态验证码（双因子）业务逻辑。
//!
//! 设计要点：
//! - 密钥用 `AppState.crypto`（AES-256-GCM，密钥由 APP_SECRET 派生）加密后入库，
//!   数据库泄露也无法离线推算动态码；
//! - 绑定分两步：`begin_enrollment` 生成待确认密钥（`totp_enabled = 0`），
//!   用户用认证器 App 扫码并回填一次动态码后才置为启用，避免绑错设备把自己锁在门外；
//! - 校验成功后记录时间步（`totp_last_step`），同一时间步的动态码不可复用（防重放）；
//! - 解绑需要「密码 + 当前动态码」双重确认；管理员可强制重置（用于用户丢失设备）。

use serde::Serialize;

use crate::error::{bad_request, conflict, internal, not_found, AppError, AppResult};
use crate::services::settings::is_totp_required;
use crate::state::AppState;
use crate::util::now_ms;
use crate::util::password::verify_password;
use crate::util::totp as core;

/// 认证器 App 中显示的服务名。
pub const ISSUER: &str = "EasyTier Admin";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TotpStatus {
    /// 当前用户是否已绑定。
    pub enabled: bool,
    /// 系统是否已开启「强制所有用户绑定」。
    pub required: bool,
    /// 绑定完成时间（毫秒）。
    pub bound_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Enrollment {
    /// Base32 密钥，供手动输入认证器 App。
    pub secret: String,
    /// 供前端渲染二维码的 otpauth:// URI。
    pub otpauth_url: String,
    pub digits: u32,
    pub period: u64,
    pub issuer: String,
    pub account: String,
}

fn user_row(state: &AppState, user_id: &str) -> AppResult<crate::db::UserRow> {
    state
        .db
        .get_user_by_id(user_id)?
        .ok_or_else(|| not_found("用户不存在"))
}

pub fn status(state: &AppState, user_id: &str) -> AppResult<TotpStatus> {
    let row = user_row(state, user_id)?;
    Ok(TotpStatus {
        enabled: row.totp_enabled,
        required: is_totp_required(state),
        bound_at: row.totp_bound_at,
    })
}

/// 生成新的待确认密钥并返回扫码信息。已绑定时需先解绑。
pub fn begin_enrollment(state: &AppState, user_id: &str) -> AppResult<Enrollment> {
    let row = user_row(state, user_id)?;
    if row.totp_enabled {
        return Err(conflict("该账号已绑定动态验证码，请先解绑后重新绑定"));
    }
    let secret = core::generate_secret();
    let encrypted = state.crypto.encrypt(&secret);
    state
        .db
        .set_user_totp(&row.id, Some(&encrypted), false, 0, None, now_ms())?;
    Ok(Enrollment {
        otpauth_url: core::otpauth_uri(ISSUER, &row.username, &secret),
        secret,
        digits: core::DIGITS,
        period: core::STEP_SECS,
        issuer: ISSUER.to_string(),
        account: row.username,
    })
}

/// 用待确认密钥校验一次动态码，成功后正式启用绑定。
pub fn confirm_enrollment(state: &AppState, user_id: &str, code: &str) -> AppResult<()> {
    let row = user_row(state, user_id)?;
    if row.totp_enabled {
        return Err(conflict("该账号已绑定动态验证码"));
    }
    let Some(encrypted) = row.totp_secret_enc.as_deref() else {
        return Err(bad_request("绑定已失效，请重新获取二维码", None));
    };
    let secret = decode_secret(state, encrypted)?;
    let now = now_ms();
    let Some(step) = core::verify(&secret, code, now, core::DEFAULT_WINDOW) else {
        return Err(invalid_code());
    };
    state
        .db
        .set_user_totp(&row.id, Some(encrypted), true, step as i64, Some(now), now)?;
    Ok(())
}

/// 解绑：需要密码与当前动态码同时正确。
pub async fn disable(state: &AppState, user_id: &str, password: &str, code: &str) -> AppResult<()> {
    let row = user_row(state, user_id)?;
    if !row.totp_enabled {
        return Err(bad_request("该账号尚未绑定动态验证码", None));
    }
    if !verify_password(row.password_hash.clone(), password.to_string()).await {
        return Err(bad_request("密码错误", None));
    }
    verify_login_code(state, user_id, code)?;
    state
        .db
        .set_user_totp(user_id, None, false, 0, None, now_ms())?;
    Ok(())
}

/// 管理员强制重置（用户丢失设备时使用）。
pub fn admin_reset(state: &AppState, user_id: &str) -> AppResult<()> {
    let row = user_row(state, user_id)?;
    if row.totp_enabled || row.totp_secret_enc.is_some() {
        state
            .db
            .set_user_totp(&row.id, None, false, 0, None, now_ms())?;
    }
    Ok(())
}

/// 登录第二步：校验动态码并防止同一时间步被重复使用。
pub fn verify_login_code(state: &AppState, user_id: &str, code: &str) -> AppResult<()> {
    let row = user_row(state, user_id)?;
    if !row.totp_enabled {
        return Err(bad_request("该账号尚未绑定动态验证码", None));
    }
    let Some(encrypted) = row.totp_secret_enc.as_deref() else {
        return Err(bad_request("动态验证码配置异常，请重新绑定", None));
    };
    let secret = decode_secret(state, encrypted)?;
    let Some(step) = core::verify(&secret, code, now_ms(), core::DEFAULT_WINDOW) else {
        return Err(invalid_code());
    };
    if step as i64 <= row.totp_last_step {
        return Err(AppError::new(
            401,
            "该动态验证码已被使用，请等待下一个验证码",
            "TOTP_REPLAYED",
        ));
    }
    state.db.update_user_totp_last_step(&row.id, step as i64)?;
    Ok(())
}

/// 校验失败统一返回 401 + 固定文案，避免泄露内部状态。
fn invalid_code() -> AppError {
    AppError::new(401, "动态验证码不正确或已过期", "TOTP_INVALID")
}

fn decode_secret(state: &AppState, encrypted: &str) -> AppResult<Vec<u8>> {
    let plain = state
        .crypto
        .decrypt(encrypted)
        .map_err(|_| internal("动态验证码密钥解密失败，请重新绑定"))?;
    core::base32_decode(&plain).ok_or_else(|| internal("动态验证码密钥格式错误，请重新绑定"))
}
