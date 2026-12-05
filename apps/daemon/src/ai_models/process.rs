use std::path::{Path, PathBuf};

use super::{files, ModelError};

#[cfg(windows)]
#[path = "process_windows.rs"]
mod platform;

#[cfg(not(windows))]
mod platform {
    use std::path::Path;
    use std::process::{Child, Command, Stdio};

    pub(super) struct RuntimeProcess(Child);

    impl RuntimeProcess {
        pub(super) fn spawn(executable: &Path, args: &[&str]) -> std::io::Result<Self> {
            let mut command = Command::new(executable);
            command
                .args(args)
                .env_clear()
                .current_dir(executable.parent().unwrap())
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            #[cfg(target_os = "linux")]
            {
                use std::os::unix::process::CommandExt;
                let parent = std::process::id() as libc::pid_t;
                // SAFETY: this pre-exec hook uses only syscalls; the parent check covers
                // termination between fork and registration of the death signal.
                unsafe {
                    command.pre_exec(move || {
                        if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) != 0 {
                            return Err(std::io::Error::last_os_error());
                        }
                        if libc::getppid() != parent {
                            return Err(std::io::Error::from_raw_os_error(libc::ESRCH));
                        }
                        Ok(())
                    });
                }
            }
            Ok(Self(command.spawn()?))
        }

        pub(super) fn alive(&mut self) -> bool {
            matches!(self.0.try_wait(), Ok(None))
        }

        pub(super) fn owns_port(&self, port: u16) -> bool {
            let Ok(table) = std::fs::read_to_string("/proc/net/tcp") else {
                return false;
            };
            let endpoint = format!("0100007F:{port:04X}");
            let wildcard = format!("00000000:{port:04X}");
            let mut rows = table.lines().skip(1).filter_map(|line| {
                let columns: Vec<_> = line.split_ascii_whitespace().take(10).collect();
                (columns.len() == 10
                    && columns[3] == "0A"
                    && (columns[1] == endpoint || columns[1] == wildcard))
                    .then(|| (columns[1], columns[9]))
            });
            let Some((address, inode)) = rows.next() else {
                return false;
            };
            if address != endpoint || rows.next().is_some() {
                return false;
            }
            let socket = format!("socket:[{inode}]");
            std::fs::read_dir(format!("/proc/{}/fd", self.0.id())).is_ok_and(|mut entries| {
                entries.any(|entry| {
                    entry
                        .ok()
                        .and_then(|e| std::fs::read_link(e.path()).ok())
                        .is_some_and(|link| link.as_os_str() == std::ffi::OsStr::new(&socket))
                })
            })
        }
    }

    impl Drop for RuntimeProcess {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

pub(super) struct Child(platform::RuntimeProcess);

impl Child {
    pub fn spawn(
        executable: &Path,
        model: &Path,
        port: u16,
        token: &str,
    ) -> Result<Self, ModelError> {
        let model = model
            .to_str()
            .ok_or(ModelError::Invalid("model path is not representable"))?;
        let port = port.to_string();
        let args = [
            "--host",
            "127.0.0.1",
            "--port",
            &port,
            "-m",
            model,
            "--api-key",
            token,
            "-c",
            "4096",
            "--alias",
            "loom-local",
            "--parallel",
            "1",
        ];
        Ok(Self(platform::RuntimeProcess::spawn(executable, &args)?))
    }

    pub fn alive(&mut self) -> bool {
        self.0.alive()
    }

    pub fn owns_port(&self, port: u16) -> bool {
        self.0.owns_port(port)
    }
}

pub(super) const RUNTIME_EXE: &str = if cfg!(windows) {
    "llama-server.exe"
} else {
    "llama-server"
};

pub(super) fn locate(root: &Path) -> Result<PathBuf, ModelError> {
    if !cfg!(any(windows, target_os = "linux")) {
        return Err(ModelError::Unavailable(
            "managed local inference is unsupported on this platform",
        ));
    }
    match files::checked_dir(root, &["runtimes", "llama-server"], false) {
        Ok(dir) => {
            let path = dir.join(RUNTIME_EXE);
            match files::plain_file(&path) {
                Ok(_) => return Ok(path),
                Err(ModelError::Io(error)) if error.kind() == std::io::ErrorKind::NotFound => (),
                Err(error) => return Err(error),
            }
        }
        Err(ModelError::Io(error)) if error.kind() == std::io::ErrorKind::NotFound => (),
        Err(error) => return Err(error),
    }
    if let Some(parent) = std::env::current_exe()?.parent() {
        for dir in [parent.to_path_buf(), parent.join("runtime")] {
            let path = dir.join(RUNTIME_EXE);
            if files::plain_file(&path).is_ok() {
                return path.canonicalize().map_err(Into::into);
            }
        }
    }
    if let Some(path) = std::env::var_os("LOOM_LLAMA_SERVER").map(PathBuf::from) {
        if path.is_absolute() && files::plain_file(&path).is_ok() {
            return path.canonicalize().map_err(Into::into);
        }
        return Err(ModelError::Invalid(
            "LOOM_LLAMA_SERVER must name an absolute executable path",
        ));
    }
    Err(ModelError::Unavailable("llama-server is not installed"))
}
