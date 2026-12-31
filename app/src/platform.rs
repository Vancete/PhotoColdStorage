//! Lo que cambia de un sistema a otro: progreso en la barra de tareas, suspensión, espacio y explorador.
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Bar {
    None,
    Busy,
    Normal(f64),
    Paused(f64),
}
#[derive(Debug, PartialEq)]
pub struct Volume {
    pub free: u64,
    /// No admite ficheros de 4 GiB o más.
    pub fat: bool,
}

/// Enseña un fichero en su carpeta, o abre la carpeta.
pub fn reveal(path: &Path) -> std::io::Result<()> {
    use std::process::Command;
    #[cfg(windows)]
    let mut c = {
        use std::os::windows::process::CommandExt;
        let mut c = Command::new("explorer.exe");
        if path.is_file() {
            let mut arg = std::ffi::OsString::from("/select,\"");
            arg.push(path);
            arg.push("\"");
            c.raw_arg(arg);
        } else {
            c.arg(path);
        }
        c
    };
    #[cfg(target_os = "macos")]
    let mut c = {
        let mut c = Command::new("open");
        if path.is_file() {
            c.arg("-R");
        }
        c.arg(path);
        c
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut c = {
        let mut c = Command::new("xdg-open");
        c.arg(if path.is_file() { path.parent().unwrap_or(path) } else { path });
        c
    };
    let mut child = c.spawn()?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// Abre una página en el navegador del usuario.
pub fn browse(url: &str) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        use windows::core::{w, HSTRING};
        use windows::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
        let r = unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(url), None, None, SW_SHOWNORMAL) };
        // Hasta 32 son errores.
        if r.0 as usize > 32 {
            Ok(())
        } else {
            Err(std::io::Error::last_os_error())
        }
    }
    #[cfg(unix)]
    {
        let program = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
        let mut child = std::process::Command::new(program).arg(url).spawn()?;
        std::thread::spawn(move || child.wait());
        Ok(())
    }
}

/// La carpeta existente más próxima, porque el destino puede no estar creado.
fn nearest(path: &Path) -> Option<PathBuf> {
    path.ancestors().find(|p| p.is_dir()).map(Path::to_owned)
}

#[cfg(windows)]
mod system {
    use super::*;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetVolumeInformationW};
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
    use windows::Win32::System::Power::{SetThreadExecutionState, ES_CONTINUOUS, ES_SYSTEM_REQUIRED};
    use windows::Win32::UI::Shell::{
        ITaskbarList3, TaskbarList, TBPF_INDETERMINATE, TBPF_NOPROGRESS, TBPF_NORMAL, TBPF_PAUSED,
    };

    pub fn volume(path: &Path) -> Option<Volume> {
        // Solo unidades locales. En red el espacio libre no siempre es fiable.
        let text = std::path::absolute(path).ok()?.to_string_lossy().into_owned();
        let root = text.get(..3).filter(|r| r.as_bytes()[1] == b':')?;
        let root: Vec<u16> = root.encode_utf16().chain([0]).collect();
        let root = PCWSTR(root.as_ptr());
        let folder: Vec<u16> = nearest(path)?.as_os_str().encode_wide().chain([0]).collect();
        let (mut free, mut name) = (0u64, [0u16; 32]);
        unsafe {
            // 2 extraíble, 3 fija.
            if !matches!(GetDriveTypeW(root), 2 | 3) {
                return None;
            }
            GetDiskFreeSpaceExW(PCWSTR(folder.as_ptr()), Some(&mut free), None, None).ok()?;
            GetVolumeInformationW(root, None, None, None, None, Some(&mut name)).ok()?;
        }
        Some(Volume { free, fat: String::from_utf16_lossy(&name).trim_end_matches('\0') == "FAT32" })
    }
    pub struct System {
        window: HWND,
        list: Option<ITaskbarList3>,
    }
    impl System {
        pub fn new(window: Option<isize>) -> System {
            let window = HWND(window.unwrap_or(0) as *mut _);
            let list = unsafe { CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER) }.ok();
            System { window, list: if window.is_invalid() { None } else { list } }
        }
        pub fn bar(&self, b: Bar) {
            let Some(l) = &self.list else { return };
            let (flag, value) = match b {
                Bar::None => (TBPF_NOPROGRESS, None),
                Bar::Busy => (TBPF_INDETERMINATE, None),
                Bar::Normal(v) => (TBPF_NORMAL, Some(v)),
                Bar::Paused(v) => (TBPF_PAUSED, Some(v)),
            };
            unsafe {
                let _ = l.SetProgressState(self.window, flag);
                if let Some(v) = value {
                    let _ = l.SetProgressValue(self.window, (v.clamp(0.0, 1.0) * 1000.0) as u64, 1000);
                }
            }
        }
        pub fn awake(&mut self, on: bool) {
            unsafe { SetThreadExecutionState(if on { ES_CONTINUOUS | ES_SYSTEM_REQUIRED } else { ES_CONTINUOUS }) };
        }
    }
}

#[cfg(unix)]
mod system {
    use super::*;
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;

    pub fn volume(path: &Path) -> Option<Volume> {
        let c = CString::new(nearest(path)?.as_os_str().as_bytes()).ok()?;
        #[cfg(target_os = "macos")]
        unsafe {
            let mut s: libc::statfs = std::mem::zeroed();
            if libc::statfs(c.as_ptr(), &mut s) != 0 {
                return None;
            }
            let kind = std::ffi::CStr::from_ptr(s.f_fstypename.as_ptr()).to_string_lossy().into_owned();
            let local = s.f_flags & libc::MNT_LOCAL as u32 != 0;
            local.then_some(Volume { free: s.f_bavail * s.f_bsize as u64, fat: kind == "msdos" })
        }
        #[cfg(not(target_os = "macos"))]
        unsafe {
            let mut s: libc::statvfs = std::mem::zeroed();
            (libc::statvfs(c.as_ptr(), &mut s) == 0)
                .then_some(Volume { free: s.f_bavail as u64 * s.f_frsize as u64, fat: false })
        }
    }
    #[derive(Default)]
    pub struct System {
        awake: Option<std::process::Child>,
    }
    impl System {
        pub fn new(_: Option<isize>) -> System {
            System::default()
        }
        pub fn bar(&self, _: Bar) {}
        /// `caffeinate` evita la suspensión mientras siga en marcha y vigila este proceso.
        pub fn awake(&mut self, on: bool) {
            if let Some(mut c) = self.awake.take() {
                let _ = c.kill();
                let _ = c.wait();
            }
            if on && cfg!(target_os = "macos") {
                let id = std::process::id().to_string();
                self.awake = std::process::Command::new("/usr/bin/caffeinate").args(["-i", "-w", &id]).spawn().ok();
            }
        }
    }
    impl Drop for System {
        fn drop(&mut self) {
            self.awake(false);
        }
    }
}
pub use system::{volume, System};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn espacio_de_una_carpeta_por_crear() {
        let d = std::env::temp_dir();
        let v = volume(&d.join("no-existe-todavia/otra")).unwrap();
        assert!(v.free > 0 && !v.fat, "{v:?}");
    }
}
