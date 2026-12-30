//! Integración opcional con el Explorador de Windows, en el perfil del usuario. No cambia la aplicación
//! predeterminada de los JPEG, de los .pcs ni de ninguna otra extensión.
//! En los demás sistemas estas funciones no hacen nada.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Modern {
    /// No es Windows 11 de 64 bits o falta el paquete en esta compilación.
    Unsupported,
    Absent,
    Old,
    Ready,
}
/// El icono de los .pcs se puede activar.
pub const AVAILABLE: bool = cfg!(windows);
/// La compilación incluye la extensión para varias fotos.
pub const EXTENSION: bool = cfg!(all(windows, explorer_extension));

#[cfg(windows)]
pub use win::{has_icon, install_modern, installed, modern, selection, set_icon, set_menu, upgrade};

#[cfg(not(windows))]
mod none {
    use super::Modern;
    use std::path::PathBuf;
    pub fn has_icon() -> bool {
        false
    }
    pub fn installed() -> bool {
        false
    }
    pub fn set_icon(_: bool) -> Result<(), String> {
        Ok(())
    }
    pub fn set_menu(_: bool) -> Result<(), String> {
        Ok(())
    }
    pub fn upgrade() -> Result<(), String> {
        Ok(())
    }
    pub fn modern() -> Modern {
        Modern::Unsupported
    }
    pub fn install_modern() -> Result<(), String> {
        Ok(())
    }
    pub fn selection(_: &str, _: &str) -> Result<Vec<PathBuf>, String> {
        Ok(vec![])
    }
}
#[cfg(not(windows))]
pub use none::*;

#[cfg(windows)]
mod win {
    use super::Modern;
    use crate::i18n::*;
    use std::ffi::c_void;
    use std::path::PathBuf;
    use std::sync::OnceLock;
    use windows::core::{w, HSTRING, PCWSTR, PWSTR};
    use windows::Win32::Foundation::{
        CloseHandle, ERROR_CANCELLED, ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS, HANDLE, WAIT_OBJECT_0,
    };
    use windows::Win32::Storage::Packaging::Appx::GetPackagesByPackageFamily;
    use windows::Win32::System::Memory::{MapViewOfFile, UnmapViewOfFile, FILE_MAP_READ};
    use windows::Win32::System::Registry::*;
    use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE};
    use windows::Win32::UI::Shell::{
        SHChangeNotify, ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHELLEXECUTEINFOW,
    };
    use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

    type Res<T> = Result<T, String>;
    const VERB: &str = r"shell\PhotoColdStorage.Desktop";
    const TYPES: [&str; 4] =
        ["Directory", r"SystemFileAssociations\.jpg", r"SystemFileAssociations\.jpeg", r"SystemFileAssociations\.pcs"];
    const HANDLER: &str = "{A6EC0B33-D006-48B6-B203-D6D0DC324DED}";
    /// Ejecutable que creó la entrada. Distingue las nuestras de las de otros.
    const OWNER: &str = "PhotoColdStoragePath";
    const ICON_KEY: &str = r".pcs\DefaultIcon";
    /// Tipo de archivo que registra el instalador para abrir los .pcs con doble clic.
    const KIND: &str = "PhotoColdStorage.Archive";
    const ICON: &[u8] = include_bytes!("../assets/images/archive.ico");
    // Windows guarda los iconos por ruta: un dibujo distinto necesita otro nombre.
    const ICON_NAME: &str = "PCS-A3-Paisaje.ico";
    #[cfg(explorer_extension)]
    const DLL: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/ExplorerCommand.dll"));
    #[cfg(explorer_extension)]
    const PACKAGE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/PhotoColdStorage.Explorer.msix"));
    #[cfg(not(explorer_extension))]
    const DLL: &[u8] = &[];
    #[cfg(not(explorer_extension))]
    const PACKAGE: &[u8] = &[];

    /// Las pruebas trabajan en una clave propia que borran al terminar.
    static ROOT: OnceLock<String> = OnceLock::new();
    fn class(path: &str) -> String {
        format!(r"{}\{path}", ROOT.get().map_or(r"Software\Classes", |s| s))
    }
    fn code(e: windows::Win32::Foundation::WIN32_ERROR) -> Res<()> {
        if e == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(windows::core::Error::from(e.to_hresult()).message())
        }
    }
    fn get_from(root: HKEY, key: &str, name: &str) -> Option<String> {
        let (key, name) = (HSTRING::from(key), HSTRING::from(name));
        let mut size = 0;
        unsafe {
            code(RegGetValueW(root, &key, &name, RRF_RT_REG_SZ, None, None, Some(&mut size))).ok()?;
            let mut b = vec![0u16; size as usize / 2 + 1];
            size = b.len() as u32 * 2;
            code(RegGetValueW(
                root,
                &key,
                &name,
                RRF_RT_REG_SZ,
                None,
                Some(b.as_mut_ptr() as *mut c_void),
                Some(&mut size),
            ))
            .ok()?;
            let n = b.iter().position(|c| *c == 0).unwrap_or(b.len());
            Some(String::from_utf16_lossy(&b[..n]))
        }
    }
    fn get(path: &str, name: &str) -> Option<String> {
        get_from(HKEY_CURRENT_USER, &class(path), name)
    }
    fn exists(path: &str) -> bool {
        let mut k = HKEY::default();
        unsafe {
            let ok =
                RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(class(path)), None, KEY_READ, &mut k) == ERROR_SUCCESS;
            if ok {
                let _ = RegCloseKey(k);
            }
            ok
        }
    }
    fn set(path: &str, name: &str, value: &str) -> Res<()> {
        let mut k = HKEY::default();
        let data: Vec<u8> = value.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
        unsafe {
            let key = HSTRING::from(class(path));
            code(RegCreateKeyExW(
                HKEY_CURRENT_USER,
                &key,
                None,
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_WRITE,
                None,
                &mut k,
                None,
            ))?;
            let r = code(RegSetValueExW(k, &HSTRING::from(name), None, REG_SZ, Some(&data)));
            let _ = RegCloseKey(k);
            r
        }
    }
    fn erase(path: &str) {
        unsafe {
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(class(path)));
        }
    }
    fn notify() {
        if ROOT.get().is_none() {
            unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
        }
    }
    fn folder() -> Res<PathBuf> {
        if let Some(r) = ROOT.get() {
            return Ok(std::env::temp_dir().join(r.rsplit('\\').next().unwrap_or("pcs")));
        }
        crate::prefs::data_dir().ok_or_else(|| REG_NOT_CONFIRMED.into())
    }
    fn exe() -> Res<String> {
        std::env::current_exe().map(|p| p.display().to_string()).map_err(|e| e.to_string())
    }
    fn same(a: Option<String>, b: &str) -> bool {
        a.is_some_and(|a| a.to_lowercase() == b.to_lowercase())
    }
    /// Deja el fichero con ese contenido exacto y nunca pisa otro distinto.
    fn place(path: &std::path::Path, data: &[u8]) -> Res<()> {
        let error = |e: std::io::Error| e.to_string();
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d).map_err(error)?;
        }
        if !path.exists() {
            std::fs::write(path, data).map_err(error)?;
        }
        if std::fs::read(path).map_err(error)? == data {
            Ok(())
        } else {
            Err(format!("{} · {}", path.display(), REG_NOT_CONFIRMED.s()))
        }
    }

    // ------------------------------------------------------------ icono de los .pcs
    fn icon_value() -> Res<String> {
        // Windows necesita una ruta estable, aunque se mueva el ejecutable.
        Ok(format!("\"{}\",0", folder()?.join(ICON_NAME).display()))
    }
    /// Con el tipo registrado, Windows toma el icono de él y no de la extensión.
    fn registered() -> bool {
        ROOT.get().is_none() && same(get_from(HKEY_CLASSES_ROOT, ".pcs", ""), KIND)
    }
    fn icon_key() -> String {
        if registered() {
            format!(r"{KIND}\DefaultIcon")
        } else {
            ICON_KEY.into()
        }
    }
    pub fn has_icon() -> bool {
        icon_value().is_ok_and(|v| same(get(&icon_key(), ""), &v))
    }
    pub fn set_icon(on: bool) -> Res<()> {
        let value = icon_value()?;
        if on {
            if ROOT.get().is_none() && !registered() {
                let taken = get_from(HKEY_CLASSES_ROOT, ".pcs", "").is_some_and(|s| !s.is_empty());
                let other = get_from(HKEY_CLASSES_ROOT, ICON_KEY, "");
                if taken || other.is_some() && !same(other, &value) {
                    return Err(REG_TAKEN_ICON.into());
                }
            }
            place(&folder()?.join(ICON_NAME), ICON)?;
            set(&icon_key(), "", &value)?;
        } else if has_icon() && registered() {
            // El documento en blanco. Sin ningún valor saldría el icono del programa.
            let system = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
            set(&icon_key(), "", &format!(r"{system}\System32\shell32.dll,0"))?;
        } else if has_icon() {
            erase(ICON_KEY);
        }
        notify();
        Ok(())
    }

    // ------------------------------------------------------------ menú contextual
    fn key(kind: &str) -> String {
        format!(r"{kind}\{VERB}")
    }
    fn photo(kind: &str) -> bool {
        kind.ends_with(".jpg") || kind.ends_with(".jpeg")
    }
    fn label(kind: &str) -> &'static str {
        if kind.ends_with(".pcs") { SHELL_OPEN } else { SHELL_COMPRESS }.s()
    }
    fn server_key() -> String {
        format!(r"CLSID\{HANDLER}")
    }
    fn digest(b: &[u8]) -> String {
        use sha2::Digest;
        sha2::Sha256::digest(b).iter().map(|b| format!("{b:02X}")).collect()
    }
    fn server() -> Res<PathBuf> {
        let hash = digest(DLL);
        Ok(folder()?.join("Explorer").join(format!("PCS-{}.dll", &hash[..16])))
    }
    fn mine(path: &str) -> bool {
        exe().is_ok_and(|e| same(get(path, OWNER), &e))
    }
    fn has_handler() -> bool {
        let Ok(dll) = server() else { return false };
        mine(&server_key())
            && same(get(&format!(r"{}\InprocServer32", server_key()), ""), &dll.display().to_string())
            && dll.is_file()
    }
    fn has_verb(kind: &str) -> bool {
        let k = key(kind);
        if !mine(&k) || get(&k, "MUIVerb").as_deref() != Some(label(kind)) {
            return false;
        }
        if photo(kind) {
            return get(&k, "ExplorerCommandHandler").as_deref() == Some(HANDLER)
                && get(&k, "MultiSelectModel").as_deref() == Some("Player");
        }
        exe().is_ok_and(|e| same(get(&format!(r"{k}\command"), ""), &format!("\"{e}\" \"%1\"")))
    }
    pub fn installed() -> bool {
        super::EXTENSION && TYPES.iter().all(|t| has_verb(t)) && has_handler()
    }
    /// Pone al día una integración que el usuario ya activó para esta misma copia.
    pub fn upgrade() -> Res<()> {
        if super::EXTENSION && TYPES.iter().all(|t| mine(&key(t))) && !installed() {
            set_menu(true)?;
        }
        Ok(())
    }
    pub fn set_menu(on: bool) -> Res<()> {
        // Buscar conflictos antes de escribir la primera entrada.
        let foreign = |path: &str| exists(path) && get(path, OWNER).is_none();
        if TYPES.iter().any(|t| foreign(&key(t))) || foreign(&server_key()) {
            return Err(REG_TAKEN_MENU.into());
        }
        if !on {
            TYPES.iter().for_each(|t| erase(&key(t)));
            erase(&server_key());
            notify();
            return Ok(());
        }
        let (exe, dll) = (exe()?, server()?);
        place(&dll, DLL)?;
        let s = server_key();
        set(&s, OWNER, &exe)?;
        set(&s, "", "Photo Cold Storage · JPEG")?;
        set(&format!(r"{s}\InprocServer32"), "", &dll.display().to_string())?;
        set(&format!(r"{s}\InprocServer32"), "ThreadingModel", "Apartment")?;
        for t in TYPES {
            let k = key(t);
            set(&k, OWNER, &exe)?;
            set(&k, "MUIVerb", label(t))?;
            set(&k, "Icon", &format!("\"{exe}\",0"))?;
            if photo(t) {
                set(&k, "MultiSelectModel", "Player")?;
                set(&k, "ExplorerCommandHandler", HANDLER)?;
                erase(&format!(r"{k}\command"));
            } else {
                set(&k, "MultiSelectModel", "Single")?;
                set(&format!(r"{k}\command"), "", &format!("\"{exe}\" \"%1\""))?;
            }
        }
        notify();
        Ok(())
    }

    // ------------------------------------------------------------ menú principal de Windows 11
    const FAMILY: PCWSTR = w!("PhotoColdStorage.Explorer_fqvaj7pg6jx3m");
    const NEEDED: [u32; 4] = [1, 0, 2, 0];
    fn windows_11() -> bool {
        let build = get_from(HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuildNumber");
        cfg!(target_arch = "x86_64")
            && build.and_then(|b| b.parse::<u32>().ok()).is_some_and(|b| b >= 22000)
            && !std::env::var("PROCESSOR_ARCHITEW6432").is_ok_and(|a| a == "ARM64")
    }
    pub fn modern() -> Modern {
        if !super::EXTENSION || !windows_11() {
            return Modern::Unsupported;
        }
        let (mut count, mut len) = (0u32, 0u32);
        unsafe {
            if GetPackagesByPackageFamily(FAMILY, &mut count, None, &mut len, None) != ERROR_INSUFFICIENT_BUFFER
                || count == 0
            {
                return Modern::Absent;
            }
            let mut names = vec![PWSTR::null(); count as usize];
            let mut text = vec![0u16; len as usize];
            let r = GetPackagesByPackageFamily(
                FAMILY,
                &mut count,
                Some(names.as_mut_ptr()),
                &mut len,
                Some(PWSTR(text.as_mut_ptr())),
            );
            if r != ERROR_SUCCESS {
                return Modern::Absent;
            }
            let recent = |n: &PWSTR| {
                let name = n.to_string().unwrap_or_default();
                let v: Vec<u32> =
                    name.split('_').nth(1).unwrap_or("").split('.').filter_map(|x| x.parse().ok()).collect();
                v.as_slice() >= &NEEDED[..]
            };
            if names.iter().any(recent) {
                Modern::Ready
            } else {
                Modern::Old
            }
        }
    }
    /// Solo se pide elevación al pulsar el botón, y para un único comando.
    pub fn install_modern() -> Res<()> {
        use base64::Engine;
        let error = |e: std::io::Error| e.to_string();
        let dir = std::env::temp_dir().join(format!("PCS-Menu-{}", std::process::id()));
        std::fs::create_dir_all(&dir).map_err(error)?;
        let file = dir.join("PhotoColdStorage.Explorer.msix");
        std::fs::write(&file, PACKAGE).map_err(error)?;
        // El proceso elevado comprueba otra vez el paquete antes de registrarlo. La ruta viaja como
        // datos, nunca como texto de un comando.
        let wide: Vec<u8> = file.display().to_string().encode_utf16().flat_map(u16::to_le_bytes).collect();
        let path = base64::engine::general_purpose::STANDARD.encode(wide);
        let digest = self::digest(PACKAGE);
        let script = format!(
            "$ErrorActionPreference='Stop'
$file=[Text.Encoding]::Unicode.GetString([Convert]::FromBase64String('{path}'))
$stream=[IO.File]::Open($file,'Open','Read','Read')
try {{
    $sha=[Security.Cryptography.SHA256]::Create()
    if ([BitConverter]::ToString($sha.ComputeHash($stream)).Replace('-','') -ne '{digest}') {{exit 2}}
    Add-AppxPackage -Path $file -AllowUnsigned
}} finally {{ $stream.Dispose() }}"
        );
        let script: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let args = format!(
            "-NoLogo -NoProfile -NonInteractive -EncodedCommand {}",
            base64::engine::general_purpose::STANDARD.encode(script)
        );
        let system = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        let shell = HSTRING::from(format!(r"{system}\System32\WindowsPowerShell\v1.0\powershell.exe"));
        let (args, start) = (HSTRING::from(args), HSTRING::from(format!(r"{system}\System32")));
        let mut info = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS,
            lpVerb: w!("runas"),
            lpFile: PCWSTR(shell.as_ptr()),
            lpParameters: PCWSTR(args.as_ptr()),
            lpDirectory: PCWSTR(start.as_ptr()),
            nShow: SW_HIDE.0,
            ..Default::default()
        };
        let mut exit = 1u32;
        let result = unsafe {
            match ShellExecuteExW(&mut info) {
                Err(e) if e.code() == ERROR_CANCELLED.to_hresult() => Err(WIN11_DECLINED.into()),
                Err(e) => Err(e.message()),
                Ok(()) => {
                    let done = WaitForSingleObject(info.hProcess, INFINITE) == WAIT_OBJECT_0;
                    let read = GetExitCodeProcess(info.hProcess, &mut exit).is_ok();
                    let _ = CloseHandle(info.hProcess);
                    if done && read && exit == 0 && modern() == Modern::Ready {
                        Ok(())
                    } else {
                        Err(WIN11_FAILED.into())
                    }
                }
            }
        };
        let _ = std::fs::remove_file(&file);
        let _ = std::fs::remove_dir(&dir);
        result
    }

    /// Las fotos que entrega la extensión en memoria compartida, sin límite de longitud de comando.
    pub fn selection(handle: &str, chars: &str) -> Res<Vec<PathBuf>> {
        let bad = || -> String { SELECTION_BAD.into() };
        let handle: isize = handle.parse().ok().filter(|h| *h > 0).ok_or_else(bad)?;
        let chars: usize = chars.parse().ok().filter(|n| (1..=32 << 20).contains(n)).ok_or_else(bad)?;
        let text = unsafe {
            let handle = HANDLE(handle as *mut c_void);
            let view = MapViewOfFile(handle, FILE_MAP_READ, 0, 0, chars * 2);
            if view.Value.is_null() {
                return Err(bad());
            }
            let text = std::slice::from_raw_parts(view.Value as *const u16, chars).to_vec();
            let _ = UnmapViewOfFile(view);
            let _ = CloseHandle(handle);
            text
        };
        split(&text).ok_or_else(bad)
    }
    fn split(text: &[u16]) -> Option<Vec<PathBuf>> {
        use std::os::windows::ffi::OsStringExt;
        let v: Vec<PathBuf> =
            text.strip_suffix(&[0])?.split(|c| *c == 0).map(|p| std::ffi::OsString::from_wide(p).into()).collect();
        let jpeg = |p: &PathBuf| {
            p.extension().is_some_and(|e| e.eq_ignore_ascii_case("jpg") || e.eq_ignore_ascii_case("jpeg"))
        };
        (v.len() > 1 && v.iter().all(|p| p.is_absolute() && jpeg(p))).then_some(v)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn entradas_del_explorador() {
            let _one = crate::test_lock();
            let root = format!(r"Software\PhotoColdStorage-MenuTest-{}", std::process::id());
            ROOT.set(root.clone()).unwrap();
            set_icon(true).unwrap();
            assert!(has_icon());
            set_icon(false).unwrap();
            assert!(!has_icon());
            if super::super::EXTENSION {
                assert!(!installed());
                set_menu(true).unwrap();
                assert!(installed());
                // Otro idioma cambia los textos sin intervención.
                set_lang(Lang::Fr);
                assert!(!installed());
                upgrade().unwrap();
                assert!(installed());
                assert_eq!(get(&key("Directory"), "MUIVerb").unwrap(), label("Directory"));
                set_menu(false).unwrap();
                assert!(!installed() && !exists(&key("Directory")) && !exists(&server_key()));
                // Una entrada ajena con el mismo nombre no se toca.
                super::set(&key("Directory"), "MUIVerb", "otro").unwrap();
                assert_eq!(set_menu(true).err().unwrap(), REG_TAKEN_MENU.s());
            }
            unsafe {
                let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(root));
            }
            let _ = std::fs::remove_dir_all(folder().unwrap());
        }
        fn set_lang(l: Lang) {
            crate::i18n::set(l);
        }

        #[test]
        fn seleccion_de_varias_fotos() {
            let wide = |s: &str| s.encode_utf16().collect::<Vec<_>>();
            assert_eq!(split(&wide("C:\\a.jpg\0C:\\ñ.JPEG\0")).unwrap().len(), 2);
            for s in ["C:\\a.jpg\0", "C:\\a.jpg\0C:\\b.png\0", "a.jpg\0b.jpg\0", "C:\\a.jpg\0C:\\b.jpg", ""] {
                assert!(split(&wide(s)).is_none(), "{s}");
            }
        }
    }
}
