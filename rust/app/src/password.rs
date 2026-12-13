//! 与 EasyTier 私有控制台兼容的密码记录。

use base64::{Engine, engine::general_purpose::STANDARD};
use pbkdf2::pbkdf2_hmac_array;
use sha2::Sha256;

mod port;

const ROUNDS: u32 = 120_000;
const SALT_BYTES: usize = 16;
const KEY_BYTES: usize = 32;

/// 使用操作系统随机盐创建 Go 控制台格式的记录。
///
/// # Errors
/// 操作系统无法提供随机数据时返回错误。
pub fn hash(password: &str) -> Result<String, getrandom::Error> {
    let mut salt = [0; SALT_BYTES];
    getrandom::fill(&mut salt)?;
    let key = pbkdf2_hmac_array::<Sha256, KEY_BYTES>(password.as_bytes(), &salt, ROUNDS);
    Ok(format!(
        "pbkdf2${ROUNDS}${}${}",
        hex::encode(salt),
        STANDARD.encode(key)
    ))
}

/// 仅接受 Go Hash 写出的固定工作量、盐长度与摘要长度。
pub fn verify(stored: &str, password: &str) -> bool {
    let mut parts = stored.split('$');
    let (Some("pbkdf2"), Some(rounds), Some(salt), Some(digest), None) = (
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
    ) else {
        return false;
    };
    rounds == ROUNDS.to_string()
        && salt.len() == SALT_BYTES * 2
        && digest.len() == KEY_BYTES.div_ceil(3) * 4
        && digest.ends_with('=')
        && !digest.ends_with("==")
        && !digest.contains(['\r', '\n'])
        && port::check(stored, password).is_ok_and(|matched| matched)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replay_go_check() {
        let cases = include_str!("../tests/fixtures/hashutil/cases.jsonl");
        assert_eq!(cases.lines().count(), 246);
        for (index, line) in cases.lines().enumerate() {
            let case: serde_json::Value = serde_json::from_str(line).expect("valid recorded JSON");
            let stored = case["args"][0].as_str().expect("stored record");
            let password = case["args"][1].as_str().expect("password");
            let expected = match case["panic"].as_str() {
                Some(message) => Err(message.to_owned()),
                None => Ok(case["ok"].as_bool().expect("recorded boolean")),
            };
            assert_eq!(
                port::check(stored, password),
                expected,
                "case {}",
                index + 1
            );
        }
    }

    #[test]
    fn reads_go_records_without_normalizing_passwords() {
        let stored = "pbkdf2$120000$c64daa5cbb271fcb27f4883e35d94907$lmT3d++vg+kf9yGfWLSWL+A/JdxTx1fqRJECXsOzPY0=";
        assert!(verify(stored, " hello "));
        assert!(!verify(stored, "hello"));
    }

    #[test]
    fn random_salts_and_unicode_round_trip() -> Result<(), getrandom::Error> {
        let password = "海岛\0MingHub".repeat(20);
        let first = hash(&password)?;
        let second = hash(&password)?;
        assert_ne!(first, second);
        assert!(verify(&first, &password));
        assert!(verify(&second, &password));
        assert!(!verify(&first, "海岛"));
        Ok(())
    }

    #[test]
    fn rejects_corrupt_records_before_derivation() {
        let salt = "ab".repeat(16);
        let digest = STANDARD.encode([0; 32]);
        for stored in [
            String::new(),
            format!("pbkdf2$120000${salt}$"),
            format!("pbkdf2$120000${salt}$AA=="),
            format!("pbkdf2$4294967295${salt}${digest}"),
            format!("pbkdf2$120000${salt}${digest}$extra"),
            format!("pbkdf2$120000${}${digest}", "zz".repeat(16)),
        ] {
            assert!(!verify(&stored, "test"));
        }
    }
}
