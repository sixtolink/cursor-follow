//! Only the public keys are embedded. No downloadable key or command line is trusted.
#[cfg(windows)]
mod native {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Security::Cryptography::*;

    pub fn sha256(data: &[u8]) -> Option<[u8; 32]> {
        let mut hash = [0; 32];
        let len = u32::try_from(data.len()).ok()?;
        // Windows 10+ pseudo handles do not need closing.
        let status = unsafe {
            BCryptHash(
                BCRYPT_SHA256_ALG_HANDLE,
                null(),
                0,
                data.as_ptr(),
                len,
                hash.as_mut_ptr(),
                32,
            )
        };
        (status == 0).then_some(hash)
    }

    pub fn signed(data: &[u8], signature: &[u8; 384]) -> bool {
        let Some(hash) = sha256(data) else {
            return false;
        };
        let blob = include_bytes!("public.blob");
        let mut key = null_mut();
        let pad = BCRYPT_PKCS1_PADDING_INFO {
            pszAlgId: BCRYPT_SHA256_ALGORITHM,
        };
        unsafe {
            if BCryptImportKeyPair(
                BCRYPT_RSA_ALG_HANDLE,
                null_mut(),
                BCRYPT_RSAPUBLIC_BLOB,
                &mut key,
                blob.as_ptr(),
                blob.len() as u32,
                0,
            ) != 0
            {
                return false;
            }
            let status = BCryptVerifySignature(
                key,
                (&pad as *const BCRYPT_PKCS1_PADDING_INFO).cast(),
                hash.as_ptr(),
                32,
                signature.as_ptr(),
                signature.len() as u32,
                BCRYPT_PAD_PKCS1,
            );
            BCryptDestroyKey(key);
            status == 0
        }
    }
}

#[cfg(not(windows))]
mod native {
    use super::super::Scratch;
    use std::{
        fs,
        io::Write,
        process::{Command, Stdio},
    };

    fn digest(cmd: &mut Command, data: &[u8]) -> Option<Vec<u8>> {
        let mut child = cmd
            .env_remove("OPENSSL_CONF")
            .env_remove("OPENSSL_MODULES")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let wrote = child.stdin.take()?.write_all(data);
        let result = child.wait_with_output().ok()?;
        (wrote.is_ok() && result.status.success()).then_some(result.stdout)
    }

    pub fn sha256(data: &[u8]) -> Option<[u8; 32]> {
        digest(
            Command::new("/usr/bin/openssl").args(["dgst", "-sha256", "-binary"]),
            data,
        )?
        .try_into()
        .ok()
    }

    pub fn signed(data: &[u8], signature: &[u8; 384]) -> bool {
        let Ok(dir) = Scratch::create(&std::env::temp_dir()) else {
            return false;
        };
        let public = dir.0.join("public.pem");
        let sig = dir.0.join("signature");
        if fs::write(&public, include_bytes!("public.pem")).is_err()
            || fs::write(&sig, signature).is_err()
        {
            return false;
        }
        digest(
            Command::new("/usr/bin/openssl")
                .args(["dgst", "-sha256", "-verify"])
                .arg(public)
                .arg("-signature")
                .arg(sig),
            data,
        )
        .is_some()
    }
}

pub use native::{sha256, signed};
