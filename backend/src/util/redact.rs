//! 日志脱敏。
//!
//! EasyTier core 在部分日志里会打印完整配置（TOML / JSON）或启动命令行，
//! 其中包含 `network_secret`、`local_private_key` 等敏感值。这些日志会进入
//! 数据库、SSE 实时流与前端日志中心，一旦按「网络可见性」暴露给只读用户，
//! 等于把网络接入密钥和节点私钥交出去。因此在日志采集的唯一入口做脱敏。
//!
//! 只处理「键名 + 分隔符 + 值」这种结构，普通文本里的 secret 单词不会被误伤。

use std::borrow::Cow;

/// 需要脱敏的键名，覆盖 TOML / JSON / 命令行三种写法。
const SECRET_KEYS: [&str; 7] = [
    "network_secret",
    "network-secret",
    "networkSecret",
    "local_private_key",
    "local-private-key",
    "private_key",
    "credential_secret",
];

/// 显式赋值（`key = value` / `"key":"value"`）的值长度阈值。
const MIN_SECRET_LEN: usize = 6;
/// 隐式形式（命令行 `--network-secret VALUE`）的值长度阈值，设得更长以降低误伤。
const MIN_IMPLICIT_SECRET_LEN: usize = 12;

/// 值里遇到这些字符即认为值结束（空白、引号、结构化分隔符）。
fn is_value_terminator(byte: u8) -> bool {
    matches!(
        byte,
        b' ' | b'\t' | b'\n' | b'\r' | b'"' | b'\'' | b',' | b'}' | b']' | b';'
    )
}

/// 把日志文本中的敏感值替换为 `***`；没有任何命中时零拷贝返回。
pub fn redact_secrets(text: &str) -> Cow<'_, str> {
    if !SECRET_KEYS.iter().any(|key| text.contains(key)) {
        return Cow::Borrowed(text);
    }
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut copied = 0usize;
    let mut search = 0usize;
    while search < bytes.len() {
        let Some((offset, key_len)) = find_key(&text[search..]) else {
            break;
        };
        let key_start = search + offset;
        let key_end = key_start + key_len;
        let Some(span) = locate_value(bytes, key_end) else {
            search = key_end;
            continue;
        };
        let (value_start, value_end) = (span.start, span.end);
        let value = &text[value_start..value_end];
        let long_enough = if span.explicit {
            value.len() >= MIN_SECRET_LEN
        } else {
            // 隐式形式无法确认结构，要求长度更长且全为 ASCII（密钥/路径字符），
            // 避免把「字段 network_secret 必填」这类说明文字误替换。
            value.len() >= MIN_IMPLICIT_SECRET_LEN
                && value.bytes().all(|b| (0x21..=0x7e).contains(&b))
        };
        if !long_enough || !text.is_char_boundary(value_start) || !text.is_char_boundary(value_end)
        {
            search = key_end;
            continue;
        }
        out.push_str(&text[copied..value_start]);
        out.push_str("***");
        copied = value_end;
        search = value_end;
    }
    if copied == 0 {
        return Cow::Borrowed(text);
    }
    out.push_str(&text[copied..]);
    Cow::Owned(out)
}

/// 在切片中查找最早的敏感键名，返回（偏移, 键长）。
fn find_key(haystack: &str) -> Option<(usize, usize)> {
    let mut best: Option<(usize, usize)> = None;
    for key in SECRET_KEYS {
        if let Some(pos) = haystack.find(key) {
            if best.map(|(p, _)| pos < p).unwrap_or(true) {
                best = Some((pos, key.len()));
            }
        }
    }
    best
}

/// 命中值区间的描述。
struct ValueSpan {
    start: usize,
    end: usize,
    /// 是否有明确的 `=` / `:` / 引号包裹（TOML、JSON、`key=value`）。
    /// 命令行 `--network-secret VALUE` 形式为 false。
    explicit: bool,
}

/// 从键名结尾开始定位值的区间：跳过（可选结束引号）空白、`=`/`:`、空白、可选起始引号。
fn locate_value(bytes: &[u8], mut index: usize) -> Option<ValueSpan> {
    let mut explicit = false;
    // `"network_secret":` 这类 JSON 写法，键名后紧跟结束引号
    if matches!(bytes.get(index).copied(), Some(b'"') | Some(b'\'')) {
        index += 1;
        explicit = true;
    }
    while matches!(bytes.get(index).copied(), Some(b' ') | Some(b'\t')) {
        index += 1;
    }
    match bytes.get(index).copied() {
        Some(b'=') | Some(b':') => {
            index += 1;
            explicit = true;
        }
        // `--network-secret VALUE` 形式：键名后就是空白，直接按命令行 token 解析
        _ => {}
    }
    while matches!(bytes.get(index).copied(), Some(b' ') | Some(b'\t')) {
        index += 1;
    }
    if matches!(bytes.get(index).copied(), Some(b'"') | Some(b'\'')) {
        index += 1;
        explicit = true;
    }
    let start = index;
    while let Some(byte) = bytes.get(index).copied() {
        if is_value_terminator(byte) {
            break;
        }
        index += 1;
    }
    if index == start {
        return None;
    }
    Some(ValueSpan {
        start,
        end: index,
        explicit,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn redact(text: &str) -> String {
        redact_secrets(text).into_owned()
    }

    #[test]
    fn redacts_toml_style() {
        assert_eq!(
            redact(r#"network_secret = "AbCdEfGh123456""#),
            r#"network_secret = "***""#
        );
        assert_eq!(
            redact(r#"local_private_key = "AbCdEfGh1234567890abcdef""#),
            r#"local_private_key = "***""#
        );
    }

    #[test]
    fn redacts_json_style() {
        assert_eq!(
            redact(r#"{"network_secret":"AbCdEfGh123456","name":"office"}"#),
            r#"{"network_secret":"***","name":"office"}"#
        );
        assert_eq!(
            redact(r#"{"networkSecret": "AbCdEfGh123456"}"#),
            r#"{"networkSecret": "***"}"#
        );
    }

    #[test]
    fn redacts_command_line_style() {
        assert_eq!(
            redact(
                "easytier-core -c cfg.toml --network-secret AbCdEfGh123456 --network-name office"
            ),
            "easytier-core -c cfg.toml --network-secret *** --network-name office"
        );
    }

    #[test]
    fn keeps_short_values_and_plain_text() {
        // 空值 / 占位值不处理
        assert_eq!(redact(r#"network_secret = """#), r#"network_secret = """#);
        assert_eq!(redact("network_secret = 123"), "network_secret = 123");
        // 普通文本
        assert_eq!(
            redact("network created, secret rotated by admin"),
            "network created, secret rotated by admin"
        );
        // 键名后接中文说明（不构成赋值结构）
        assert_eq!(
            redact("字段 network_secret 必填，请勿泄露"),
            "字段 network_secret 必填，请勿泄露"
        );
    }

    #[test]
    fn redacts_multiple_occurrences() {
        let text = "network_secret = \"AAAAAAAAAAAA\" private_key = \"BBBBBBBBBBBB\"";
        assert_eq!(
            redact(text),
            "network_secret = \"***\" private_key = \"***\""
        );
    }

    #[test]
    fn borrows_when_nothing_to_redact() {
        assert!(matches!(redact_secrets("plain log line"), Cow::Borrowed(_)));
    }
}
