//! TOTP（RFC 6238）实现：HMAC-SHA1、6 位、30 秒步长。
//!
//! 只实现认证器 App（Google Authenticator / Microsoft Authenticator / 1Password 等）
//! 的通用用法，不引入额外三方依赖，便于审计。

use hmac::{Hmac, Mac};
use rand::RngCore;
use sha1::Sha1;

/// 动态码位数。
pub const DIGITS: u32 = 6;
/// 时间步长（秒）。
pub const STEP_SECS: u64 = 30;
/// 随机密钥字节数（160 bit，RFC 4226 推荐）。
pub const SECRET_LEN: usize = 20;
/// 默认校验容差（前后各允许一个时间步，抵消时钟漂移）。
pub const DEFAULT_WINDOW: u32 = 1;

const ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

/// 生成 Base32（无填充）编码的随机密钥。
pub fn generate_secret() -> String {
    let mut bytes = [0u8; SECRET_LEN];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    base32_encode(&bytes)
}

/// RFC 4648 Base32 编码（不带 `=` 填充，认证器 App 通用形式）。
pub fn base32_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity((data.len() * 8).div_ceil(5));
    let mut buffer: u32 = 0;
    let mut bits: u32 = 0;
    for byte in data {
        buffer = (buffer << 8) | *byte as u32;
        bits += 8;
        while bits >= 5 {
            let index = ((buffer >> (bits - 5)) & 0x1f) as usize;
            out.push(ALPHABET[index] as char);
            bits -= 5;
        }
    }
    if bits > 0 {
        let index = ((buffer << (5 - bits)) & 0x1f) as usize;
        out.push(ALPHABET[index] as char);
    }
    out
}

/// RFC 4648 Base32 解码；忽略空格、短横线与填充符，大小写不敏感。
pub fn base32_decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 5 / 8);
    let mut buffer: u32 = 0;
    let mut bits: u32 = 0;
    for ch in text.chars() {
        if matches!(ch, ' ' | '-' | '=' | '\t') {
            continue;
        }
        let upper = ch.to_ascii_uppercase();
        let value = ALPHABET.iter().position(|c| *c as char == upper)? as u32;
        buffer = (buffer << 5) | value;
        bits += 5;
        if bits >= 8 {
            out.push((buffer >> (bits - 8)) as u8);
            bits -= 8;
        }
    }
    // 剩余不足一字节的位必须为 0，否则视为非法密钥
    if bits > 0 && (buffer & ((1 << bits) - 1)) != 0 {
        return None;
    }
    Some(out)
}

/// HOTP（RFC 4226）：动态截断返回 `DIGITS` 位数值。
pub fn hotp(secret: &[u8], counter: u64) -> u32 {
    let mut mac = Hmac::<Sha1>::new_from_slice(secret).expect("HMAC 支持任意长度密钥");
    mac.update(&counter.to_be_bytes());
    let digest = mac.finalize().into_bytes();
    let offset = (digest[19] & 0x0f) as usize;
    let binary = ((digest[offset] as u32 & 0x7f) << 24)
        | ((digest[offset + 1] as u32) << 16)
        | ((digest[offset + 2] as u32) << 8)
        | (digest[offset + 3] as u32);
    binary % 10u32.pow(DIGITS)
}

/// 指定时间步的 6 位动态码字符串。
pub fn code_for_step(secret: &[u8], step: u64) -> String {
    format!("{:0width$}", hotp(secret, step), width = DIGITS as usize)
}

/// Unix 毫秒时间戳对应的时间步序号。
pub fn time_step(at_ms: i64) -> u64 {
    (at_ms.max(0) as u64) / 1000 / STEP_SECS
}

/// 校验动态码，返回命中的时间步（用于防重放）；校验失败返回 None。
///
/// 只接受纯数字的 `DIGITS` 位输入；容差窗口内按「离当前时间步最近」优先匹配。
pub fn verify(secret: &[u8], code: &str, at_ms: i64, window: u32) -> Option<u64> {
    let code = normalize_code(code);
    if code.len() != DIGITS as usize {
        return None;
    }
    let current = time_step(at_ms) as i64;
    for offset in step_offsets(window) {
        let step = current + offset;
        if step < 0 {
            continue;
        }
        let expected = code_for_step(secret, step as u64);
        if constant_time_eq(expected.as_bytes(), code.as_bytes()) {
            return Some(step as u64);
        }
    }
    None
}

/// 去掉用户输入中的空格与短横线，便于手输 / 粘贴。
pub fn normalize_code(code: &str) -> String {
    code.chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .collect()
}

/// 按离当前时间步由近到远的偏移序列：0, -1, +1, -2, +2 …
fn step_offsets(window: u32) -> Vec<i64> {
    let mut offsets = Vec::with_capacity(window as usize * 2 + 1);
    offsets.push(0);
    for i in 1..=window as i64 {
        offsets.push(-i);
        offsets.push(i);
    }
    offsets
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// 生成认证器 App 识别的 `otpauth://` URI（前端据此渲染二维码）。
pub fn otpauth_uri(issuer: &str, account: &str, secret: &str) -> String {
    format!(
        "otpauth://totp/{}:{}?secret={}&issuer={}&algorithm=SHA1&digits={}&period={}",
        percent_encode(issuer),
        percent_encode(account),
        secret,
        percent_encode(issuer),
        DIGITS,
        STEP_SECS
    )
}

/// RFC 3986 百分号编码（保留 unreserved 字符）。
fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(*byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RFC 6238 附录 B 的 SHA1 测试密钥（ASCII "12345678901234567890"）。
    fn rfc_secret() -> Vec<u8> {
        b"12345678901234567890".to_vec()
    }

    #[test]
    fn base32_roundtrip() {
        let data = b"12345678901234567890";
        let encoded = base32_encode(data);
        assert_eq!(encoded, "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ");
        assert_eq!(base32_decode(&encoded).unwrap(), data);
        // 小写、空格与填充符都应被接受
        assert_eq!(
            base32_decode("gezd gnbv-gy3t qojq gezd gnbv gy3t qojq=====").unwrap(),
            data
        );
    }

    #[test]
    fn hotp_matches_rfc4226_vectors() {
        let secret = rfc_secret();
        assert_eq!(hotp(&secret, 0), 755224);
        assert_eq!(hotp(&secret, 1), 287082);
        assert_eq!(hotp(&secret, 2), 359152);
        assert_eq!(hotp(&secret, 9), 520489);
    }

    #[test]
    fn totp_matches_rfc6238_vectors() {
        let secret = rfc_secret();
        // RFC 6238 的 8 位结果取后 6 位即为 6 位动态码
        let cases = [
            (59i64, "287082"),
            (1111111109, "081804"),
            (1111111111, "050471"),
            (1234567890, "005924"),
            (2000000000, "279037"),
            (20000000000, "353130"),
        ];
        for (secs, expected) in cases {
            let step = time_step(secs * 1000);
            assert_eq!(code_for_step(&secret, step), expected, "T={secs}");
        }
    }

    #[test]
    fn verify_accepts_window_and_rejects_others() {
        let secret = rfc_secret();
        let at = 59_000i64; // step 1
        assert_eq!(verify(&secret, "287082", at, 1), Some(1));
        // 前后一个时间步的码也接受
        assert_eq!(verify(&secret, "755224", at, 1), Some(0));
        assert_eq!(verify(&secret, "359152", at, 1), Some(2));
        // 超出窗口
        assert_eq!(verify(&secret, "520489", at, 1), None);
        // 格式非法
        assert_eq!(verify(&secret, "28708", at, 1), None);
        assert_eq!(verify(&secret, "abcdef", at, 1), None);
        // 允许中间带空格/短横线
        assert_eq!(verify(&secret, "287 082", at, 1), Some(1));
    }

    #[test]
    fn otpauth_uri_is_well_formed() {
        let uri = otpauth_uri("EasyTier Admin", "admin@example.com", "ABC234");
        assert!(uri.starts_with("otpauth://totp/EasyTier%20Admin:admin%40example.com?"));
        assert!(uri.contains("secret=ABC234"));
        assert!(uri.contains("digits=6"));
        assert!(uri.contains("period=30"));
    }

    #[test]
    fn generated_secret_is_decodable() {
        let secret = generate_secret();
        assert_eq!(secret.len(), 32);
        assert_eq!(base32_decode(&secret).unwrap().len(), SECRET_LEN);
    }
}
