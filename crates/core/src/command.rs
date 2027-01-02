//! Running other programs to ask them something.

use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Apps started from a desktop often get a shorter search path than a terminal does.
pub fn find(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let usual = ["/usr/local/bin", "/opt/homebrew/bin", "/usr/bin"].map(PathBuf::from);
    std::env::split_paths(&path)
        .chain(usual)
        .map(|folder| folder.join(format!("{name}{}", std::env::consts::EXE_SUFFIX)))
        .find(|file| file.is_file() && !offers_to_install(file))
}

/// Without Apple's developer tools, `/usr/bin/git` on a Mac only opens an install window.
fn offers_to_install(file: &std::path::Path) -> bool {
    cfg!(target_os = "macos")
        && file.starts_with("/usr/bin")
        && ![
            "/Library/Developer/CommandLineTools",
            "/Applications/Xcode.app",
        ]
        .iter()
        .any(|tools| std::path::Path::new(tools).exists())
}

/// Run a command that only reads, and give up if it hangs. Fails with what it printed.
pub fn run(mut command: Command, patience: Duration) -> Result<String, String> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if std::env::var_os("APPIMAGE").is_some() {
        // Libraries packed in the AppImage are for Traybelt only.
        command.env_remove("LD_LIBRARY_PATH");
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // no console window
    }
    let mut child = command.spawn().map_err(|e| e.to_string())?;
    let (out, err) = (collect(child.stdout.take()), collect(child.stderr.take()));
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break status;
        }
        if start.elapsed() > patience {
            let _ = child.kill();
            let _ = child.wait();
            return Err("it didn't answer".into());
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let text = if status.success() { out } else { err };
    let text = text.join().unwrap_or_default();
    if status.success() {
        Ok(text)
    } else {
        Err(text)
    }
}

fn collect(pipe: Option<impl Read + Send + 'static>) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut pipe) = pipe {
            let _ = pipe.read_to_end(&mut bytes);
        }
        String::from_utf8_lossy(&bytes).into_owned()
    })
}
