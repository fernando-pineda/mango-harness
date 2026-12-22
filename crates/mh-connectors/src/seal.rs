use aws_lc_rs::aead::{AES_256_GCM, Aad, NONCE_LEN, Nonce, RandomizedNonceKey};
use aws_lc_rs::rand;
use base64::prelude::{BASE64_URL_SAFE_NO_PAD as BASE64, Engine};

const KEY_LEN: usize = 32;

pub fn new_key() -> String {
    let mut key = [0; KEY_LEN];
    rand::fill(&mut key).expect("the system gives random bytes");
    BASE64.encode(key)
}

pub fn close(key: &str, secret: &str) -> Option<String> {
    let mut sealed = secret.as_bytes().to_vec();
    let nonce = cipher(key)?
        .seal_in_place_append_tag(Aad::empty(), &mut sealed)
        .ok()?;
    Some(BASE64.encode([nonce.as_ref(), sealed.as_slice()].concat()))
}

pub fn open(key: &str, sealed: &str) -> Option<String> {
    let mut sealed = BASE64.decode(sealed).ok()?;
    let (nonce, secret) = sealed.split_at_mut_checked(NONCE_LEN)?;
    let nonce = Nonce::try_assume_unique_for_key(nonce).ok()?;
    let secret = cipher(key)?.open_in_place(nonce, Aad::empty(), secret);
    String::from_utf8(secret.ok()?.to_vec()).ok()
}

fn cipher(key: &str) -> Option<RandomizedNonceKey> {
    RandomizedNonceKey::new(&AES_256_GCM, &BASE64.decode(key).ok()?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_same_key_opens_a_sealed_secret() {
        let (key, other) = (new_key(), new_key());
        let sealed = close(&key, "token").unwrap();
        assert_eq!(open(&key, &sealed).as_deref(), Some("token"));
        assert_ne!(close(&key, "token").unwrap(), sealed);
        assert_eq!(open(&other, &sealed), None);
        for damaged in ["", "token", &sealed[1..], &BASE64.encode([0; 40])] {
            assert_eq!(open(&key, damaged), None, "{damaged}");
        }
        assert_eq!(close("", "token"), None);
    }
}
