use crate::play;
use anyhow::{Context, Result};
use std::{
    env,
    io::{self, IsTerminal},
    path::{Path, PathBuf},
};

pub fn start() -> Result<()> {
    let executable = env::current_exe().context("无法读取程序路径")?;
    let directory = save_directory(&executable)?;
    play::launch(&directory, open_browser)
}

fn save_directory(executable: &Path) -> Result<PathBuf> {
    let containing = executable.parent().context("无法定位程序目录")?;
    // Development binaries live under target/<profile>. Keep player saves
    // beside the repository, outside the disposable build directory.
    let root = containing
        .parent()
        .filter(|p| p.file_name().is_some_and(|n| n == "target"))
        .and_then(Path::parent)
        .filter(|p| p.join("engine/Cargo.toml").is_file())
        .unwrap_or(containing);
    Ok(root.join("saves"))
}

pub fn report_failure(error: &anyhow::Error) {
    eprintln!("无法启动无尽演化：{error:#}");
    if io::stdin().is_terminal() {
        eprintln!("按 Enter 关闭窗口。");
        let _ = io::stdin().read_line(&mut String::new());
    }
}

fn open_browser(url: &str) {
    // Batch runs and the browser test use the printed URL directly.
    if env::var_os("EE_NO_BROWSER").is_some_and(|flag| flag == "1") {
        return;
    }
    #[cfg(windows)]
    if !browser_status(url).is_ok_and(|status| status.success()) {
        eprintln!("无法自动打开游戏页面，请在浏览器中打开 {url}");
    }
    #[cfg(not(windows))]
    let _ = url;
}

#[cfg(windows)]
fn browser_status(url: &str) -> io::Result<std::process::ExitStatus> {
    // Windows START delegates the fixed loopback URL to its registered handler.
    let system_root = env::var_os("SystemRoot")
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "SystemRoot is unavailable"))?;
    std::process::Command::new(PathBuf::from(system_root).join("System32/cmd.exe"))
        .args(["/D", "/C", "start", "", url])
        .status()
}
