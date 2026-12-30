//! Archivos que abre el Finder: doble clic en un .pcs o arrastrarlo al icono del Dock.
//!
//! winit registra su propio delegado y no ofrece este aviso, así que se le añade el método.
use egui::Context;
use objc2::ffi::class_addMethod;
use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
use objc2::{class, msg_send, sel};
use std::ffi::{c_char, CStr, OsStr};
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

static OPENED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
static WINDOW: OnceLock<Context> = OnceLock::new();

/// Lo que ha llegado desde la última vez.
pub fn take() -> Vec<PathBuf> {
    std::mem::take(&mut *OPENED.lock().unwrap_or_else(|p| p.into_inner()))
}
/// La ventana que se despierta al llegar algo.
pub fn wake(ctx: &Context) {
    let _ = WINDOW.set(ctx.clone());
}

/// Hay que llamarla en el hilo principal, después de crear el bucle de eventos.
pub fn listen() {
    // El delegado vive hasta el final del programa y las firmas son las de AppKit.
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let delegate: *mut AnyObject = msg_send![app, delegate];
        let Some(object) = delegate.as_ref() else { return };
        let class: *const AnyClass = object.class();
        let f: unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, *mut AnyObject) = open_files;
        let f = std::mem::transmute::<
            unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, *mut AnyObject),
            Imp,
        >(f);
        class_addMethod(class.cast_mut(), sel!(application:openFiles:), f, c"v@:@@".as_ptr());
        // AppKit recuerda a qué responde el delegado cuando se le asigna.
        let none: *mut AnyObject = std::ptr::null_mut();
        let _: () = msg_send![app, setDelegate: none];
        let _: () = msg_send![app, setDelegate: delegate];
    }
}

unsafe extern "C-unwind" fn open_files(_: *mut AnyObject, _: Sel, app: *mut AnyObject, files: *mut AnyObject) {
    let n: usize = msg_send![files, count];
    let mut paths = vec![];
    for i in 0..n {
        let name: *mut AnyObject = msg_send![files, objectAtIndex: i];
        let bytes: *const c_char = msg_send![name, fileSystemRepresentation];
        if !bytes.is_null() {
            paths.push(PathBuf::from(OsStr::from_bytes(CStr::from_ptr(bytes).to_bytes())));
        }
    }
    OPENED.lock().unwrap_or_else(|p| p.into_inner()).extend(paths);
    if let Some(ctx) = WINDOW.get() {
        ctx.request_repaint();
    }
    let done: usize = 0;
    let _: () = msg_send![app, replyToOpenOrPrint: done];
}
