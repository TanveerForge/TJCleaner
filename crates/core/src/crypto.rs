//! File Encryptor (Glary: "File Encryptor").
//! Password-based file encryption: SHA-256-derived key from
//! password+salt, applied as a hash-counter keystream.
//!
//! Format v2 (`TJCLEAN2`): magic + salt + SHA-256(plaintext) check value.
//! The check value lets decryption *detect* a wrong password or corrupt
//! data and refuse to write garbage output (v1 files, magic `TJCLEAN1`,
//! are still readable but have no check value).
//! This remains a study-grade construction — production secrets should
//! use an audited AEAD library (age / XChaCha20-Poly1305).

use anyhow::{anyhow, Context, Result};
use sha2::{Digest, Sha256};
use std::fs;
#[cfg(unix)]
use std::io::Read;
use std::path::{Path, PathBuf};

const MAGIC_V2: &[u8] = b"TJCLEAN2\n";
const MAGIC_V1: &[u8] = b"TJCLEAN1\n";
const SALT_LEN: usize = 16;
const CHECK_LEN: usize = 32;

/// Cryptographically random bytes from the OS (never a time-seeded PRNG:
/// salts must be unpredictable even if the creation time is known).
fn random_bytes(buf: &mut [u8]) -> Result<()> {
    #[cfg(unix)]
    {
        let mut f = fs::File::open("/dev/urandom").context("opening /dev/urandom")?;
        f.read_exact(buf).context("reading /dev/urandom")?;
        return Ok(());
    }
    #[cfg(windows)]
    {
        extern "system" {
            fn BCryptGenRandom(
                alg: *mut std::ffi::c_void,
                buffer: *mut u8,
                count: u32,
                flags: u32,
            ) -> i32;
        }
        const BCRYPT_USE_SYSTEM_PREFERRED_RNG: u32 = 0x0000_0002;
        let ok = unsafe {
            BCryptGenRandom(
                std::ptr::null_mut(),
                buf.as_mut_ptr(),
                buf.len() as u32,
                BCRYPT_USE_SYSTEM_PREFERRED_RNG,
            )
        };
        if ok == 0 {
            return Ok(());
        }
        anyhow::bail!("BCryptGenRandom failed ({})", ok)
    }
    #[cfg(not(any(unix, windows)))]
    {
        use crate::util::SimpleRng;
        SimpleRng::new().fill_bytes(buf);
        Ok(())
    }
}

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

fn derive_key(password: &str, salt: &[u8], version: u8) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(password.as_bytes());
    hasher.update(salt);
    // v1 files used the v1 domain string; keep them decryptable.
    hasher.update(if version == 2 { &b"tjcleaner-file-encryptor-v2"[..] } else { &b"tjcleaner-file-encryptor-v1"[..] });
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

/// Encrypt `path` -> `<path>.tjcenc` (format v2, with check value).
/// Original is left in place; returns the output path.
pub fn encrypt_file(path: &Path, password: &str) -> Result<PathBuf> {
    if password.is_empty() {
        return Err(anyhow!("password must not be empty"));
    }
    let plaintext = fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    let check = Sha256::digest(&plaintext);
    let mut salt = vec![0u8; SALT_LEN];
    random_bytes(&mut salt)?;
    let key = derive_key(password, &salt, 2);
    let mut data = plaintext;
    keystream_xor(&mut data, &key, &salt);

    let out_path = {
        let mut s = path.display().to_string();
        s.push_str(".tjcenc");
        PathBuf::from(s)
    };
    let mut out = Vec::with_capacity(MAGIC_V2.len() + SALT_LEN + 1 + CHECK_LEN + 1 + data.len());
    out.extend_from_slice(MAGIC_V2);
    out.extend_from_slice(&salt);
    out.push(b'\n');
    out.extend_from_slice(&check);
    out.push(b'\n');
    out.extend_from_slice(&data);
    fs::write(&out_path, out).with_context(|| format!("writing {}", out_path.display()))?;
    Ok(out_path)
}

/// Decrypt a `.tjcenc` file (v2 verified, v1 legacy). On a v2 check
/// mismatch (wrong password / corruption) returns Err and writes nothing.
pub fn decrypt_file(path: &Path, password: &str) -> Result<PathBuf> {
    let raw = fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    let (salt, check, mut data, version) = if let Some(rest) = raw.strip_prefix(MAGIC_V2) {
        let need = SALT_LEN + 1 + CHECK_LEN + 1;
        if rest.len() < need {
            return Err(anyhow!("truncated encrypted file"));
        }
        let salt = &rest[..SALT_LEN];
        if rest[SALT_LEN] != b'\n' || rest[SALT_LEN + 1 + CHECK_LEN] != b'\n' {
            return Err(anyhow!("corrupt encrypted file header"));
        }
        let check = &rest[SALT_LEN + 1..SALT_LEN + 1 + CHECK_LEN];
        (salt.to_vec(), Some(check.to_vec()), rest[need..].to_vec(), 2u8)
    } else if let Some(rest) = raw.strip_prefix(MAGIC_V1) {
        if rest.len() < SALT_LEN + 1 || rest[SALT_LEN] != b'\n' {
            return Err(anyhow!("corrupt encrypted file header"));
        }
        (rest[..SALT_LEN].to_vec(), None, rest[SALT_LEN + 1..].to_vec(), 1u8)
    } else {
        return Err(anyhow!("not a tjcleaner encrypted file (bad magic)"));
    };

    let key = derive_key(password, &salt, version);
    keystream_xor(&mut data, &key, &salt);

    if let Some(expected) = &check {
        let actual = Sha256::digest(&data);
        if actual.as_slice() != expected.as_slice() {
            return Err(anyhow!(
                "wrong password or corrupted file (check value mismatch) — nothing was written"
            ));
        }
    }

    let name = path.display().to_string();
    let out_path = if let Some(stripped) = name.strip_suffix(".tjcenc") {
        PathBuf::from(stripped)
    } else {
        PathBuf::from(format!("{}.decrypted", name))
    };
    fs::write(&out_path, &data).with_context(|| format!("writing {}", out_path.display()))?;
    Ok(out_path)
}
