//! 供 fail2ban 采集的鉴权失败日志。
//!
//! 为什么单独写文件而不只依赖 stdout：容器化部署时 fail2ban 运行在宿主机，
//! 直接 tail 容器日志需要 additional 配置且重启后路径易变，而把事件写入宿主机
//! 挂载目录（默认 `<DATA_DIR>/logs/auth.log`）后，宿主机 fail2ban 只需监听该文件。
//!
//! 行格式固定、便于正则匹配（见 `deploy/fail2ban/filter.d/easytier-admin.conf`）：
//!
//! ```text
//! 2026-01-02T03:04:05.678Z level=WARN event=login_failed ip=203.0.113.7 user=admin reason=bad_password ua="curl/8.0"
//! ```
//!
//! 注意：`ip` 必须是真实客户端 IP。若部署在反向代理之后，需要设置 `TRUST_PROXY=true`，
//! 否则 fail2ban 看到的是代理地址，会误封代理。

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::state::AppState;

/// 日志超过该体积后轮转为 `<name>.1`（fail2ban 会跟随 rename 后重新打开文件）。
const MAX_LOG_BYTES: u64 = 8 * 1024 * 1024;

static LOG_LOCK: Mutex<()> = Mutex::new(());

/// 事件名，与 fail2ban filter 中的 `event=(...)` 保持一致。
pub const EVENT_LOGIN_FAILED: &str = "login_failed";
pub const EVENT_TOTP_FAILED: &str = "totp_failed";

/// 启动时创建日志文件，保证 fail2ban 的 `logpath` 始终存在。
pub fn init(path: &Path) {
    let _guard = LOG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if !path.exists() {
        let _ = OpenOptions::new().create(true).append(true).open(path);
    }
}

/// 记录一次鉴权失败事件（同时输出到 stdout，便于 `docker logs` 排查）。
pub fn record(
    state: &AppState,
    event: &str,
    ip: &str,
    username: &str,
    reason: &str,
    user_agent: Option<&str>,
) {
    tracing::warn!(
        event,
        ip = %ip,
        user = %username,
        reason = %reason,
        "鉴权失败"
    );
    if !state.config.auth_log_enabled {
        return;
    }
    let line = format!(
        "{} level=WARN event={} ip={} user={} reason={} ua={}\n",
        utc_timestamp_ms(),
        event,
        sanitize_token(ip),
        sanitize_token(username),
        sanitize_token(reason),
        quote(user_agent)
    );
    append_line(&state.config.auth_log_path, &line);
}

fn append_line(path: &Path, line: &str) {
    let _guard = LOG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    rotate_if_needed(path);
    match OpenOptions::new().create(true).append(true).open(path) {
        Ok(mut file) => {
            if let Err(err) = file.write_all(line.as_bytes()) {
                tracing::warn!(error = %err, path = %path.display(), "写入鉴权日志失败");
            }
        }
        Err(err) => tracing::warn!(error = %err, path = %path.display(), "打开鉴权日志失败"),
    }
}

fn rotate_if_needed(path: &Path) {
    let Ok(meta) = fs::metadata(path) else {
        return;
    };
    if meta.len() < MAX_LOG_BYTES {
        return;
    }
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "auth.log".to_string());
    let rotated: PathBuf = path.with_file_name(format!("{file_name}.1"));
    let _ = fs::rename(path, &rotated);
}

/// 把可能含空白/换行的字段压成单个 token，避免日志注入伪造 fail2ban 行。
fn sanitize_token(value: &str) -> String {
    let cleaned: String = value
        .trim()
        .chars()
        .map(|c| {
            if c.is_whitespace() || c == '"' {
                '_'
            } else {
                c
            }
        })
        .collect();
    if cleaned.is_empty() {
        "-".to_string()
    } else {
        cleaned
    }
}

fn quote(value: Option<&str>) -> String {
    let raw = value.unwrap_or("-");
    let escaped: String = raw
        .chars()
        .map(|c| {
            if c == '"' || c == '\n' || c == '\r' {
                '_'
            } else {
                c
            }
        })
        .collect();
    format!("\"{}\"", escaped.chars().take(200).collect::<String>())
}

/// ISO8601 UTC 时间戳（毫秒精度），不引入额外时间库。
fn utc_timestamp_ms() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let secs = now.as_secs() as i64;
    let millis = now.subsec_millis();
    let (year, month, day) = civil_from_days(secs.div_euclid(86_400));
    let rem = secs.rem_euclid(86_400);
    let (hour, minute, second) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{millis:03}Z")
}

/// Howard Hinnant 的 days → (y, m, d) 算法（公历）。
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamp_is_iso8601_like() {
        let ts = utc_timestamp_ms();
        assert_eq!(ts.len(), 24, "unexpected timestamp: {ts}");
        assert!(ts.ends_with('Z'));
        assert_eq!(&ts[4..5], "-");
        assert_eq!(&ts[10..11], "T");
    }

    #[test]
    fn civil_from_days_matches_known_dates() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        // 2026-01-02 = 20455 天
        assert_eq!(civil_from_days(20_455), (2026, 1, 2));
    }

    #[test]
    fn tokens_are_sanitized() {
        assert_eq!(sanitize_token("1.2.3.4"), "1.2.3.4");
        assert_eq!(sanitize_token("1.2.3.4\n注入"), "1.2.3.4_注入");
        assert_eq!(sanitize_token("  "), "-");
        assert_eq!(quote(Some("a\"b")), "\"a_b\"");
        assert_eq!(quote(None), "\"-\"");
    }
}
