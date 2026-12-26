use aes_gcm::aead::Aead;
use aes_gcm::{Aes256Gcm, Key, KeyInit, Nonce};

use crate::error::{Error, Result};

pub(crate) const NONCE_LEN: usize = 12;
pub(crate) const KEY_LEN: usize = 32;

pub(crate) fn write_key_file(path: &std::path::Path, key: &[u8; KEY_LEN]) -> Result<()> {
    if path.exists() {
        return Err(Error::Config(format!(
            "refusing to overwrite existing key file at {}",
            path.display()
        )));
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(Error::Io)?;
    }
    #[cfg(unix)]
    {
        use std::io::Write as _;
        use std::os::unix::fs::OpenOptionsExt as _;
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)
            .map_err(Error::Io)?;
        f.write_all(key).map_err(Error::Io)?;
        f.sync_all().map_err(Error::Io)?;
    }
    #[cfg(not(unix))]
    {
        std::fs::write(path, key).map_err(Error::Io)?;
    }
    Ok(())
}

pub(crate) fn encrypt_bound(
    key: &[u8; KEY_LEN],
    plaintext: &[u8],
    binding: &[u8],
) -> Result<([u8; NONCE_LEN], Vec<u8>)> {
    let mut nonce = [0u8; NONCE_LEN];
    rand::fill(&mut nonce[..]);
    let ciphertext = cipher(key)
        .encrypt(
            &Nonce::from(nonce),
            aes_gcm::aead::Payload {
                msg: plaintext,
                aad: binding,
            },
        )
        .map_err(|_| Error::Config("AES-256-GCM encryption failed".into()))?;
    Ok((nonce, ciphertext))
}

pub(crate) fn decrypt_bound(
    key: &[u8; KEY_LEN],
    nonce: &[u8],
    ciphertext: &[u8],
    binding: &[u8],
) -> Result<Vec<u8>> {
    let nonce: [u8; NONCE_LEN] = nonce
        .try_into()
        .map_err(|_| Error::Config("nonce must be 12 bytes".into()))?;
    cipher(key)
        .decrypt(
            &Nonce::from(nonce),
            aes_gcm::aead::Payload {
                msg: ciphertext,
                aad: binding,
            },
        )
        .map_err(|_| Error::Config("AES-256-GCM decryption failed".into()))
}

pub(crate) fn ensure_private_dir(dir: &std::path::Path) -> Result<()> {
    std::fs::create_dir_all(dir).map_err(Error::Io)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).map_err(Error::Io)?;
    }
    Ok(())
}

pub(crate) fn stage_private(path: &std::path::Path) -> Result<std::path::PathBuf> {
    let staging = staging_path(path);
    drop(create_private(&staging)?);
    Ok(staging)
}

pub(crate) fn write_private(path: &std::path::Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write as _;
    let staging = staging_path(path);
    let mut file = create_private(&staging)?;
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    if let Err(e) = written {
        crate::log_failure(std::fs::remove_file(&staging), "remove the file");
        return Err(Error::Io(e));
    }
    publish(&staging, path)
}

pub(crate) fn publish(staging: &std::path::Path, path: &std::path::Path) -> Result<()> {
    std::fs::File::open(staging)
        .and_then(|f| f.sync_all())
        .map_err(Error::Io)?;
    std::fs::rename(staging, path).map_err(Error::Io)?;
    if let Some(parent) = path.parent() {
        crate::log_failure(
            std::fs::File::open(parent).and_then(|d| d.sync_all()),
            "flush the directory to disk",
        );
    }
    Ok(())
}

fn staging_path(path: &std::path::Path) -> std::path::PathBuf {
    let mut suffix = [0u8; 8];
    rand::fill(&mut suffix);
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "staged".to_string());
    path.with_file_name(format!(".{name}.{}.tmp", hex(&suffix)))
}

fn create_private(path: &std::path::Path) -> Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    options.open(path).map_err(Error::Io)
}

#[cfg(test)]
pub(crate) fn encrypt(key: &[u8; KEY_LEN], plaintext: &[u8]) -> Result<([u8; NONCE_LEN], Vec<u8>)> {
    let mut nonce = [0u8; NONCE_LEN];
    rand::fill(&mut nonce[..]);
    let ciphertext = cipher(key)
        .encrypt(&Nonce::from(nonce), plaintext)
        .map_err(|_| Error::Config("AES-256-GCM encryption failed".into()))?;
    Ok((nonce, ciphertext))
}

pub(crate) fn decrypt(key: &[u8; KEY_LEN], nonce: &[u8], ciphertext: &[u8]) -> Result<Vec<u8>> {
    let nonce: [u8; NONCE_LEN] = nonce
        .try_into()
        .map_err(|_| Error::Config("nonce must be 12 bytes".into()))?;
    cipher(key)
        .decrypt(&Nonce::from(nonce), ciphertext)
        .map_err(|_| Error::Config("AES-256-GCM decryption failed".into()))
}

fn cipher(key: &[u8; KEY_LEN]) -> Aes256Gcm {
    Aes256Gcm::new(&Key::<Aes256Gcm>::from(*key))
}

pub fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut out, b| {
            let _ = write!(out, "{b:02x}");
            out
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_encodes_lowercase() {
        assert_eq!(hex(&[0x00, 0x0f, 0xa5]), "000fa5");
        assert_eq!(hex(&[]), "");
    }

    #[test]
    fn encrypt_decrypt_roundtrip() {
        let key: [u8; KEY_LEN] = [7u8; KEY_LEN];
        let (nonce, ciphertext) = encrypt(&key, b"local-first support data").unwrap();
        let plaintext = decrypt(&key, &nonce, &ciphertext).unwrap();
        assert_eq!(plaintext, b"local-first support data");
    }

    #[test]
    fn wrong_password_fails_to_decrypt() {
        let key: [u8; KEY_LEN] = [9u8; KEY_LEN];
        let (nonce, ciphertext) = encrypt(&key, b"secret").unwrap();
        let other_key: [u8; KEY_LEN] = [11u8; KEY_LEN];
        assert!(decrypt(&other_key, &nonce, &ciphertext).is_err());
    }

    #[test]
    fn tampered_ciphertext_fails_to_decrypt() {
        let key: [u8; KEY_LEN] = [1u8; KEY_LEN];
        let (nonce, mut ciphertext) = encrypt(&key, b"secret").unwrap();
        ciphertext[0] ^= 0xff;
        assert!(decrypt(&key, &nonce, &ciphertext).is_err());
    }

    #[test]
    fn short_nonce_is_rejected() {
        let key: [u8; KEY_LEN] = [1u8; KEY_LEN];
        assert!(decrypt(&key, &[0u8; 8], b"x").is_err());
    }

    #[test]
    fn publish_replaces_an_existing_file_with_the_staged_content() {
        use std::io::Write as _;
        let dir = crate::testkit::TempDir::new("spp-crypto-publish");
        let target = dir.path().join("published.bin");
        write_private(&target, b"first version").expect("first write");
        let staging = stage_private(&target).expect("staging path");
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .open(&staging)
            .expect("open staging file");
        file.write_all(b"second version").expect("write");
        file.sync_all().expect("sync");
        drop(file);

        publish(&staging, &target).expect("publish");

        assert_eq!(std::fs::read(&target).expect("read"), b"second version");
        assert!(!staging.exists(), "the staged file moved into place");
    }

    #[test]
    fn a_failed_publish_leaves_the_existing_file_untouched() {
        let dir = crate::testkit::TempDir::new("spp-crypto-publish-fail");
        let target = dir.path().join("published.bin");
        write_private(&target, b"first version").expect("first write");
        let missing = dir.path().join(".published.bin.missing.tmp");

        assert!(publish(&missing, &target).is_err());

        assert_eq!(std::fs::read(&target).expect("read"), b"first version");
    }
}
