//! Windows 自带压缩 API 只在构建时打包，不改变生成器的 SWA2 原文件。
use std::{env, fs, path::PathBuf, ptr::{null, null_mut}};
use windows_sys::Win32::Storage::Compression::{
    CloseCompressor, Compress, CreateCompressor, COMPRESS_ALGORITHM_XPRESS_HUFF,
};

fn main() {
    println!("cargo:rerun-if-changed=sprites/sprites.bin");
    let raw = fs::read("sprites/sprites.bin").unwrap();
    let mut len = 0;
    let mut compressor = 0;
    let packed = unsafe {
        assert_ne!(CreateCompressor(COMPRESS_ALGORITHM_XPRESS_HUFF, null(), &mut compressor), 0);
        Compress(compressor, raw.as_ptr().cast(), raw.len(), null_mut(), 0, &mut len);
        assert!(len > 0);
        let mut bytes = vec![0u8; len];
        let ok = Compress(compressor, raw.as_ptr().cast(), raw.len(), bytes.as_mut_ptr().cast(),
                          bytes.len(), &mut len);
        CloseCompressor(compressor);
        assert_ne!(ok, 0);
        bytes.truncate(len);
        bytes
    };
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::write(out.join("cat.xpress"), packed).unwrap();
}
