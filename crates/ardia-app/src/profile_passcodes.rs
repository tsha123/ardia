use std::sync::Arc;

use ardia_state::ProfileId;
use pbkdf2::pbkdf2_hmac;
use sha2::Sha256;
use zeroize::Zeroizing;

use crate::secrets::{SecretRead, SecretStore};

const ACCOUNT_PREFIX: &str = "profile-passcode:";
const VERSION: &str = "v1";
const ITERATIONS: u32 = 310_000;
const SALT_LEN: usize = 16;
const VERIFIER_LEN: usize = 32;
const MIN_PASSCODE_LEN: usize = 4;
const MAX_PASSCODE_LEN: usize = 128;

#[derive(Clone)]
pub struct ProfilePasscodes {
    secrets: Arc<SecretStore>,
}

impl ProfilePasscodes {
    pub fn for_launch() -> Self {
        Self::new(SecretStore::for_launch())
    }

    pub fn new(secrets: SecretStore) -> Self {
        ProfilePasscodes {
            secrets: Arc::new(secrets),
        }
    }

    pub fn set(&self, profile: &ProfileId, passcode: &str) -> Result<(), String> {
        validate_passcode(passcode)?;
        let salt = *uuid::Uuid::new_v4().as_bytes();
        let verifier = verifier(passcode, &salt);
        let stored = format!(
            "{}${}${}${}",
            VERSION,
            ITERATIONS,
            hex(&salt),
            hex(&verifier[..])
        );
        if self.secrets.set(&account(profile), &stored) {
            Ok(())
        } else {
            Err("The profile passcode couldn't be saved to secure storage.".to_owned())
        }
    }

    pub fn verify(&self, profile: &ProfileId, passcode: &str) -> Result<bool, String> {
        validate_passcode(passcode)?;
        let stored = match self.secrets.read(&account(profile)) {
            SecretRead::Found(value) => Zeroizing::new(value),
            SecretRead::Missing => {
                return Err("The profile passcode verifier is missing.".to_owned());
            }
            SecretRead::Error => {
                return Err("The profile passcode verifier couldn't be read.".to_owned());
            }
        };
        let (salt, expected) = parse(&stored)?;
        let actual = verifier(passcode, &salt);
        Ok(constant_time_equal(&actual[..], &expected))
    }

    pub fn remove(&self, profile: &ProfileId) -> Result<(), String> {
        if self.secrets.delete(&account(profile)) {
            Ok(())
        } else {
            Err("The profile passcode couldn't be removed from secure storage.".to_owned())
        }
    }

    pub fn backup(&self, profile: &ProfileId) -> Result<Zeroizing<String>, String> {
        match self.secrets.read(&account(profile)) {
            SecretRead::Found(value) => Ok(Zeroizing::new(value)),
            SecretRead::Missing => Err("The profile passcode verifier is missing.".to_owned()),
            SecretRead::Error => Err("The profile passcode verifier couldn't be read.".to_owned()),
        }
    }

    pub fn restore(&self, profile: &ProfileId, verifier: &str) -> Result<(), String> {
        if self.secrets.set(&account(profile), verifier) {
            Ok(())
        } else {
            Err("The profile passcode verifier couldn't be restored.".to_owned())
        }
    }
}

fn account(profile: &ProfileId) -> String {
    format!("{ACCOUNT_PREFIX}{profile}")
}

fn validate_passcode(passcode: &str) -> Result<(), String> {
    if !(MIN_PASSCODE_LEN..=MAX_PASSCODE_LEN).contains(&passcode.chars().count()) {
        return Err(format!(
            "Passcodes must contain between {MIN_PASSCODE_LEN} and {MAX_PASSCODE_LEN} characters."
        ));
    }
    Ok(())
}

fn verifier(passcode: &str, salt: &[u8; SALT_LEN]) -> Zeroizing<[u8; VERIFIER_LEN]> {
    let mut output = Zeroizing::new([0; VERIFIER_LEN]);
    pbkdf2_hmac::<Sha256>(passcode.as_bytes(), salt, ITERATIONS, &mut *output);
    output
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn parse(stored: &str) -> Result<([u8; SALT_LEN], [u8; VERIFIER_LEN]), String> {
    let mut fields = stored.split('$');
    let valid_header = fields.next() == Some(VERSION)
        && fields.next().and_then(|value| value.parse::<u32>().ok()) == Some(ITERATIONS);
    let salt = fields.next().and_then(decode_hex::<SALT_LEN>);
    let verifier = fields.next().and_then(decode_hex::<VERIFIER_LEN>);
    if !valid_header || fields.next().is_some() {
        return Err("The saved profile passcode verifier is invalid.".to_owned());
    }
    Ok((
        salt.ok_or_else(|| "The saved profile passcode verifier is invalid.".to_owned())?,
        verifier.ok_or_else(|| "The saved profile passcode verifier is invalid.".to_owned())?,
    ))
}

fn decode_hex<const N: usize>(value: &str) -> Option<[u8; N]> {
    if value.len() != N * 2 {
        return None;
    }
    let bytes = value.as_bytes();
    let mut decoded = [0; N];
    for (index, byte) in decoded.iter_mut().enumerate() {
        let high = decode_hex_digit(bytes[index * 2])?;
        let low = decode_hex_digit(bytes[index * 2 + 1])?;
        *byte = high << 4 | low;
    }
    Some(decoded)
}

fn decode_hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn constant_time_equal(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    left.iter()
        .zip(right)
        .fold(0, |diff, (left, right)| diff | (left ^ right))
        == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passcodes_store_only_a_salted_verifier_and_verify_exact_input() {
        let dir = tempfile::tempdir().unwrap();
        let store = ProfilePasscodes::new(SecretStore::isolated(dir.path().to_path_buf()));
        let profile = ProfileId::new("work");

        store.set(&profile, "correct horse").unwrap();

        assert!(store.verify(&profile, "correct horse").unwrap());
        assert!(!store.verify(&profile, "wrong horse").unwrap());
        let SecretRead::Found(stored) = store.secrets.read(&account(&profile)) else {
            panic!("passcode verifier was not stored");
        };
        assert!(!stored.contains("correct horse"));
        assert!(stored.starts_with("v1$310000$"));
    }

    #[test]
    fn passcode_storage_rejects_bad_lengths_and_reports_missing_or_invalid_verifiers() {
        let dir = tempfile::tempdir().unwrap();
        let store = ProfilePasscodes::new(SecretStore::isolated(dir.path().to_path_buf()));
        let profile = ProfileId::new("work");

        assert!(store.set(&profile, "123").is_err());
        assert!(store.verify(&profile, "1234").is_err());
        assert!(store.set(&profile, "1234").is_ok());
        let verifier = store.backup(&profile).unwrap();
        assert!(store.remove(&profile).is_ok());
        assert!(store.verify(&profile, "1234").is_err());
        store.restore(&profile, &verifier).unwrap();
        assert!(store.verify(&profile, "1234").unwrap());
        assert!(store.remove(&profile).is_ok());
    }
}
