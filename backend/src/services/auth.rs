use serde::Serialize;
use uuid::Uuid;

use crate::db::UserRow;
use crate::error::{bad_request, conflict, not_found, AppResult};
use crate::state::AppState;
use crate::util::now_ms;
use crate::util::password::{check_password_policy, hash_password, verify_password};

/// 用于均衡“用户不存在”与“密码错误”响应耗时的占位 Argon2id 哈希。
/// 明文为无关的固定字符串，不用于任何真实账号。
const DUMMY_PASSWORD_HASH: &str = "$argon2id$v=19$m=65536,t=3,p=1$ctJpNtGgd1P9WYxCHDYDOg$SayBc5L+lRnejPjr0ANNZUZBaslPt08QdogpwBOmW5I";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicUser {
    pub id: String,
    pub username: String,
    pub display_name: Option<String>,
    pub email: Option<String>,
    pub role: String,
    pub disabled: bool,
    pub created_at: i64,
    pub updated_at: i64,
    pub last_login_at: Option<i64>,
    /// 是否已绑定 TOTP 动态验证码（不泄露密钥本身）。
    pub totp_enabled: bool,
    /// 完成 TOTP 绑定的时间戳（毫秒）。
    pub totp_bound_at: Option<i64>,
}

pub fn is_valid_role(role: &str) -> bool {
    matches!(role, "admin" | "operator" | "viewer")
}

fn to_public(row: &UserRow) -> PublicUser {
    PublicUser {
        id: row.id.clone(),
        username: row.username.clone(),
        display_name: row.display_name.clone(),
        email: row.email.clone(),
        role: row.role.clone(),
        disabled: row.disabled,
        created_at: row.created_at,
        updated_at: row.updated_at,
        last_login_at: row.last_login_at,
        totp_enabled: row.totp_enabled,
        totp_bound_at: row.totp_bound_at,
    }
}

fn is_valid_username(username: &str) -> bool {
    let len = username.chars().count();
    if !(3..=32).contains(&len) {
        return false;
    }
    username
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

pub struct CreateUserInput {
    pub username: String,
    pub password: String,
    pub display_name: Option<String>,
    pub email: Option<String>,
    pub role: Option<String>,
    pub skip_policy_check: bool,
}

pub async fn create_user(state: &AppState, input: CreateUserInput) -> AppResult<PublicUser> {
    let username = input.username.trim().to_string();
    if !is_valid_username(&username) {
        return Err(bad_request(
            "用户名需为 3-32 位字母、数字、下划线、点或短横线",
            None,
        ));
    }
    if state.db.get_user_by_username(&username)?.is_some() {
        return Err(conflict("用户名已存在"));
    }

    if !input.skip_policy_check {
        let (ok, errors) = check_password_policy(&input.password, Some(&username));
        if !ok {
            return Err(bad_request(
                format!("密码不符合要求: {}", errors.join("；")),
                None,
            ));
        }
    }

    let role = input.role.unwrap_or_else(|| "admin".to_string());
    if !is_valid_role(&role) {
        return Err(bad_request("无效的角色", None));
    }

    let now = now_ms();
    let row = UserRow {
        id: Uuid::new_v4().to_string(),
        username,
        password_hash: hash_password(input.password).await?,
        display_name: input.display_name,
        email: input.email,
        role,
        disabled: false,
        created_at: now,
        updated_at: now,
        last_login_at: None,
        totp_secret_enc: None,
        totp_enabled: false,
        totp_last_step: 0,
        totp_bound_at: None,
    };
    state.db.insert_user(&row)?;
    Ok(to_public(&row))
}

pub async fn verify_login(
    state: &AppState,
    username: &str,
    password: &str,
) -> AppResult<Option<PublicUser>> {
    let Some(row) = state.db.get_user_by_username(username.trim())? else {
        // 对不存在的用户也执行一次同等代价的 Argon2 校验，
        // 避免响应时间差异被用于枚举用户名。
        let _ = verify_password(DUMMY_PASSWORD_HASH.to_string(), password.to_string()).await;
        return Ok(None);
    };
    if row.disabled {
        // 禁用账号也执行一次同等代价的校验，避免通过响应时间判断账号状态。
        let _ = verify_password(row.password_hash.clone(), password.to_string()).await;
        return Ok(None);
    }
    if !verify_password(row.password_hash.clone(), password.to_string()).await {
        return Ok(None);
    }
    // 注意：last_login_at 由调用方在「所有认证因素均通过」后写入，
    // 避免只通过密码、动态码失败也刷新最近登录时间。
    Ok(Some(to_public(&row)))
}

/// 认证全部通过后记录最近登录时间。
pub fn touch_last_login(state: &AppState, user: &mut PublicUser) -> AppResult<()> {
    let now = now_ms();
    state.db.update_user_last_login(&user.id, now)?;
    user.last_login_at = Some(now);
    Ok(())
}

pub async fn change_password(
    state: &AppState,
    user_id: &str,
    old_password: &str,
    new_password: &str,
) -> AppResult<()> {
    let Some(row) = state.db.get_user_by_id(user_id)? else {
        return Err(not_found("用户不存在"));
    };
    if !verify_password(row.password_hash.clone(), old_password.to_string()).await {
        return Err(bad_request("原密码错误", None));
    }
    let (ok, errors) = check_password_policy(new_password, Some(&row.username));
    if !ok {
        return Err(bad_request(
            format!("新密码不符合要求: {}", errors.join("；")),
            None,
        ));
    }
    if verify_password(row.password_hash.clone(), new_password.to_string()).await {
        return Err(bad_request("新密码不能与原密码相同", None));
    }
    let hash = hash_password(new_password.to_string()).await?;
    state.db.update_user_password(user_id, &hash, now_ms())?;
    Ok(())
}

pub async fn reset_password(state: &AppState, user_id: &str, new_password: &str) -> AppResult<()> {
    let Some(row) = state.db.get_user_by_id(user_id)? else {
        return Err(not_found("用户不存在"));
    };
    let (ok, errors) = check_password_policy(new_password, Some(&row.username));
    if !ok {
        return Err(bad_request(
            format!("密码不符合要求: {}", errors.join("；")),
            None,
        ));
    }
    let hash = hash_password(new_password.to_string()).await?;
    state.db.update_user_password(user_id, &hash, now_ms())?;
    Ok(())
}

pub struct UpdateUserInput {
    pub display_name: Option<String>,
    pub email: Option<String>,
    pub role: Option<String>,
    pub disabled: Option<bool>,
}

pub fn update_user(
    state: &AppState,
    user_id: &str,
    patch: UpdateUserInput,
) -> AppResult<PublicUser> {
    let Some(row) = state.db.get_user_by_id(user_id)? else {
        return Err(not_found("用户不存在"));
    };
    let role = patch.role.clone().unwrap_or(row.role.clone());
    if !is_valid_role(&role) {
        return Err(bad_request("无效的角色", None));
    }
    let disabled = patch.disabled.unwrap_or(row.disabled);
    // 避免把最后一个可用管理员禁用或降级，导致系统永久失去管理入口。
    let was_active_admin = row.role == "admin" && !row.disabled;
    let remains_active_admin = role == "admin" && !disabled;
    if was_active_admin && !remains_active_admin && state.db.count_active_admins()? <= 1 {
        return Err(bad_request("不能禁用或降级最后一个管理员账号", None));
    }
    let display_name = patch.display_name.or(row.display_name.clone());
    let email = patch.email.or(row.email.clone());
    state.db.update_user_profile(
        user_id,
        display_name.as_deref(),
        email.as_deref(),
        &role,
        disabled,
        now_ms(),
    )?;
    Ok(PublicUser {
        id: row.id,
        username: row.username,
        display_name,
        email,
        role,
        disabled,
        created_at: row.created_at,
        updated_at: now_ms(),
        last_login_at: row.last_login_at,
        totp_enabled: row.totp_enabled,
        totp_bound_at: row.totp_bound_at,
    })
}

pub fn get_user_by_id(state: &AppState, id: &str) -> AppResult<Option<PublicUser>> {
    Ok(state.db.get_user_by_id(id)?.as_ref().map(to_public))
}

pub fn list_users(state: &AppState) -> AppResult<Vec<PublicUser>> {
    Ok(state.db.list_users()?.iter().map(to_public).collect())
}

pub fn delete_user(state: &AppState, user_id: &str) -> AppResult<()> {
    let Some(row) = state.db.get_user_by_id(user_id)? else {
        return Err(not_found("用户不存在"));
    };
    if row.role == "admin" && !row.disabled && state.db.count_active_admins()? <= 1 {
        return Err(bad_request("不能删除最后一个管理员账号", None));
    }
    state.db.delete_user(user_id)?;
    state.db.delete_shares_by_user(user_id)?;
    Ok(())
}

/// 共享选择器使用的精简用户信息（不包含邮箱等敏感字段）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectableUser {
    pub id: String,
    pub username: String,
    pub display_name: Option<String>,
    pub role: String,
    pub disabled: bool,
}

pub fn list_selectable_users(state: &AppState) -> AppResult<Vec<SelectableUser>> {
    Ok(state
        .db
        .list_users()?
        .iter()
        .map(|row| SelectableUser {
            id: row.id.clone(),
            username: row.username.clone(),
            display_name: row.display_name.clone(),
            role: row.role.clone(),
            disabled: row.disabled,
        })
        .collect())
}
