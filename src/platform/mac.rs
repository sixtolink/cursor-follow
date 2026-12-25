//! macOS 平台层占位（卡 A）：非 Windows 平台先给一个能编译的实现，desktop() 返回不支持，main 打印后以退出码 1 结束；
//! mac/ubuntu CI 由此从「编译失败」变成「编译通过、测试通过」。真正的实现按 docs/架构/平台抽象层.md §4 在卡 B 落地。
use super::{Desktop, InitError, PcmSink};

pub struct InstanceGuard;
pub fn single_instance() -> Option<InstanceGuard> { Some(InstanceGuard) }
pub fn desktop() -> Result<Box<dyn Desktop>, InitError> {
    Err(InitError::Unsupported("macOS 平台层尚未实现 / macOS platform layer not implemented yet (docs/架构/平台抽象层.md §4)"))
}
pub fn pcm_sink() -> Option<Box<dyn PcmSink>> { None }
pub fn alert(text: &str) { eprintln!("{text}"); }
pub fn confirm(_text: &str) -> bool { false }
pub fn open_url(_url: &str) {}
pub fn wake() {}
