use std::str::FromStr;

use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};

use crate::{UpdateError, hex};

const KEY_HEX: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicKey(VerifyingKey);

pub struct SecretKey(SigningKey);

impl FromStr for PublicKey {
    type Err = UpdateError;

    fn from_str(text: &str) -> Result<Self, UpdateError> {
        hex::decode(text.trim())
            .and_then(|bytes| VerifyingKey::from_bytes(&bytes).ok())
            .map(Self)
            .ok_or(UpdateError::Key { expected: KEY_HEX })
    }
}

impl PublicKey {
    pub fn verify(&self, message: &[u8], signature: &str) -> Result<(), UpdateError> {
        let bytes = hex::decode(signature).ok_or(UpdateError::Signature)?;
        self.0
            .verify_strict(message, &Signature::from_bytes(&bytes))
            .map_err(|_| UpdateError::Signature)
    }
}

impl std::fmt::Display for PublicKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&hex::encode(self.0.as_bytes()))
    }
}

impl FromStr for SecretKey {
    type Err = UpdateError;

    fn from_str(text: &str) -> Result<Self, UpdateError> {
        hex::decode(text.trim())
            .map(|bytes| Self(SigningKey::from_bytes(&bytes)))
            .ok_or(UpdateError::Key { expected: KEY_HEX })
    }
}

impl SecretKey {
    pub fn generate() -> Result<Self, getrandom::Error> {
        let mut seed = [0; 32];
        getrandom::fill(&mut seed)?;
        Ok(Self(SigningKey::from_bytes(&seed)))
    }

    pub fn public(&self) -> PublicKey {
        PublicKey(self.0.verifying_key())
    }

    pub fn sign(&self, message: &[u8]) -> String {
        hex::encode(&self.0.sign(message).to_bytes())
    }

    pub fn to_hex(&self) -> String {
        hex::encode(self.0.as_bytes())
    }
}
