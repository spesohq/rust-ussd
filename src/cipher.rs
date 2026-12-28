use crate::Result;

/// Encrypts what [`Record::set_encrypted`](crate::Record::set_encrypted) saves.
pub trait Cipher: Send + Sync + 'static {
    /// # Errors
    ///
    /// Returns an error when the text can't be encrypted.
    fn encrypt(&self, plain: &str) -> Result<String>;

    /// # Errors
    ///
    /// Returns an error when the text was changed, or encrypted with another key.
    fn decrypt(&self, encrypted: &str) -> Result<String>;
}

#[cfg(feature = "encryption")]
pub use aes::AesCipher;

#[cfg(feature = "encryption")]
mod aes {
    use aes_gcm::aead::Aead;
    use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;
    use sha2::{Digest, Sha256};

    use super::Cipher;
    use crate::{Error, Result};

    const NONCE_SIZE: usize = 12;

    /// AES-256-GCM. The key is hashed to 256 bits, so use a long random one of any length.
    pub struct AesCipher(Aes256Gcm);

    impl std::fmt::Debug for AesCipher {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("AesCipher")
        }
    }

    impl AesCipher {
        #[must_use]
        pub fn new(key: impl AsRef<[u8]>) -> Self {
            Self(Aes256Gcm::new(&Sha256::digest(key.as_ref())))
        }
    }

    impl Cipher for AesCipher {
        fn encrypt(&self, plain: &str) -> Result<String> {
            let mut nonce = [0u8; NONCE_SIZE];
            getrandom::fill(&mut nonce).map_err(|error| Error::from(error.to_string()))?;

            let sealed = self
                .0
                .encrypt(Nonce::from_slice(&nonce), plain.as_bytes())
                .map_err(|_| Error::from("the value could not be encrypted"))?;

            Ok(STANDARD.encode([nonce.as_slice(), &sealed].concat()))
        }

        fn decrypt(&self, encrypted: &str) -> Result<String> {
            let bytes = STANDARD.decode(encrypted)?;
            let (nonce, sealed) = bytes.split_at_checked(NONCE_SIZE).ok_or("the encrypted value is too short")?;

            let plain = self
                .0
                .decrypt(Nonce::from_slice(nonce), sealed)
                .map_err(|_| Error::from("the value could not be decrypted"))?;

            Ok(String::from_utf8(plain)?)
        }
    }
}
