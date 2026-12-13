use base64::{
    Engine, alphabet,
    engine::{GeneralPurpose, GeneralPurposeConfig},
};
use pbkdf2::pbkdf2_hmac;
use sha2::Sha256;
use subtle::ConstantTimeEq;

const GO_BASE64: GeneralPurpose = GeneralPurpose::new(
    &alphabet::STANDARD,
    GeneralPurposeConfig::new().with_decode_allow_trailing_bits(true),
);

fn iterations(value: &str) -> u32 {
    let value = value
        .trim_start()
        .strip_prefix('+')
        .unwrap_or(value.trim_start());
    let end = value
        .find(|ch: char| !ch.is_ascii_digit())
        .unwrap_or(value.len());
    value[..end].parse::<u32>().unwrap_or(1).max(1)
}

pub fn check(stored: &str, pw: &str) -> Result<bool, String> {
    let mut fields = stored.split('$');
    let (Some("pbkdf2"), Some(rounds), Some(salt), Some(digest), None) = (
        fields.next(),
        fields.next(),
        fields.next(),
        fields.next(),
        fields.next(),
    ) else {
        return Ok(false);
    };
    let Ok(salt) = hex::decode(salt) else {
        return Ok(false);
    };
    let Ok(expected) = GO_BASE64.decode(digest.replace(['\r', '\n'], "")) else {
        return Ok(false);
    };
    if expected.is_empty() {
        return Err("pbkdf2: keyLength must be larger than 0".into());
    }
    let mut actual = vec![0; expected.len()];
    pbkdf2_hmac::<Sha256>(pw.as_bytes(), &salt, iterations(rounds), &mut actual);
    Ok(actual.ct_eq(&expected).into())
}
