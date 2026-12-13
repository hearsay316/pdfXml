//! 命令行程序 `pdfxml` 的入口。
//!
//! 它自己不解析 XFDF，也不读写 PDF，这些都在库 `pdfxml` 里。这里只有三件事：
//!
//! - `args.rs` 有哪些参数
//! - `run.rs` 按参数走哪条流程，先做什么、再做什么
//! - `report.rs` 打印给用户看的文字：日志里的提示，和最后的导出摘要
//!
//! 排查问题时可以照这个分：参数、路径、输出文字的问题看这里；
//! XFDF 和 PDF 真正怎么处理，看库的 `src/`。

mod args;
mod report;
mod run;

use anyhow::Result;
use args::Args;
use clap::Parser;

fn main() -> Result<()> {
    enable_utf8_console();
    let args = Args::parse();
    run::run(&args)
}

#[cfg(windows)]
fn enable_utf8_console() {
    unsafe {
        windows_sys::Win32::System::Console::SetConsoleCP(65001);
        windows_sys::Win32::System::Console::SetConsoleOutputCP(65001);
    }
}

#[cfg(not(windows))]
fn enable_utf8_console() {}
