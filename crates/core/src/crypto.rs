//! File Encryptor (Glary: "File Encryptor").
//! Password-based file encryption: SHA-256-derived key from
//! password+salt, applied as a hash-counter keystream (a stream-cipher
//! construction), `TJCLEAN1` magic header storing the salt.
//! This is a clean-room, study-grade scheme — the README explains why
//! production use should prefer audited libs (age / XChaCha20-Poly1305).

use crate::util::SimpleRng;
use anyhow::{anyhow, Context, Result};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};

const MAGIC: &[u8] = b"TJCLEAN1\n";
const SALT_LEN: usize = 16;

fn keystream_xor(data: &mut [u8], key: &[u8; 32], salt: &[u8]) {
    let mut counter: u64 = 0;
    for chunk in data.chunks_mut(32) {
        let mut hasher = Sha256::new();
        hasher.update(key);
        hasher.update(salt);
        hasher.update(counter.to_be_bytes());
        let block = hasher.finalize();
        for (i, b) in chunk.iter_mut().enumerate() {
            *b ^= block[i];
        }
        counter += 1;
    }
}

fn derive_key(password: &str, salt: &[u8]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(password.as_bytes());
    hasher.update(salt);
    hasher.update(b"tjcleaner-file-encryptor-v1");
    // stretch a little
    let mut out = hasher.finalize();
    for _ in 0..1000 {
        let mut h = Sha256::new();
        h.update(out);
        h.update(salt);
        out = h.finalize();
    }
    let mut key = [0u8; 32];
    key.copy_from_slice(&out);
    key
}

/// Encrypt `path` -> `<path>.tjcenc`. Original is left in place
/// (caller may shred it); returns the output path.
pub fn encrypt_file(path: &Path, password: &str) -> Result<PathBuf> {
    if password.is_empty() {
        return Err(anyhow!("password must not be empty"));
    }
    let mut data = fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    let mut rng = SimpleRng::new();
    let mut salt = vec![0u8; SALT_LEN];
    rng.fill_bytes(&mut salt);
    let key = derive_key(password, &salt);
    keystream_xor(&mut data, &key, &salt);

    let out_path = {
        let mut s = path.display().to_string();
        s.push_str(".tjcenc");
        PathBuf::from(s)
    };
    let mut out = Vec::with_capacity(MAGIC.len() + SALT_LEN + 1 + data.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&salt);
    out.push(b'\n');
    out.extend_from_slice(&data);
    fs::write(&out_path, out).with_context(|| format!("writing {}", out_path.display()))?;
    Ok(out_path)
}

/// Decrypt a `.tjcenc` file. Output strips the suffix, or appends
/// `.decrypted` when the input name has no such suffix.
pub fn decrypt_file(path: &Path, password: &str) -> Result<PathBuf> {
    let raw = fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    if !raw.starts_with(MAGIC) {
        return Err(anyhow!("not a tjcleaner encrypted file (bad magic)"));
    }
    let rest = &raw[MAGIC.len()..];
    if rest.len() < SALT_LEN + 1 {
        return Err(anyhow!("truncated encrypted file"));
    }
    let salt = &rest[..SALT_LEN];
    if rest[SALT_LEN] != b'\n' {
        return Err(anyhow!("corrupt encrypted file header"));
    }
    let mut data = rest[SALT_LEN + 1..].to_vec();
    let key = derive_key(password, salt);
    keystream_xor(&mut data, &key, salt);

    let name = path.display().to_string();
    let out_path = if let Some(stripped) = name.strip_suffix(".tjcenc") {
        PathBuf::from(stripped)
    } else {
        PathBuf::from(format!("{}.decrypted", name))
    };
    fs::write(&out_path, &data).with_context(|| format!("writing {}", out_path.display()))?;
    Ok(out_path)
}
