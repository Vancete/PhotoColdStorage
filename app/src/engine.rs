//! El motor se ejecuta en un proceso aparte: el propio programa con `--bridge`. Recibe una petición JSON
//! por su entrada y responde con un evento JSON por línea. Así, cancelar o cerrar libera toda su memoria
//! y la ventana sigue respondiendo.
use crate::i18n;
use serde_json::Value;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex, OnceLock};

pub enum Msg {
    Event(Value),
    /// El motor devolvió un error con su código.
    Error {
        code: String,
        message: String,
    },
    Finished,
}

static PROGRAM: OnceLock<PathBuf> = OnceLock::new();
/// Las pruebas indican aquí el ejecutable, porque no son la propia aplicación.
pub fn set_program(p: PathBuf) {
    let _ = PROGRAM.set(p);
}
fn program() -> std::io::Result<PathBuf> {
    PROGRAM.get().cloned().map_or_else(std::env::current_exe, Ok)
}

struct Pipe {
    stdin: Option<ChildStdin>,
    /// Mientras se envía la petición no se mezcla ninguna orden con ella. Cancelar tiene prioridad.
    busy: bool,
    deferred: Option<&'static str>,
}
pub struct Engine {
    pub rx: Receiver<Msg>,
    pipe: Arc<Mutex<Pipe>>,
}

fn command() -> std::io::Result<Command> {
    #[allow(unused_mut)]
    let mut c;
    #[cfg(unix)]
    {
        // Ceder el paso al resto del equipo.
        c = Command::new("nice");
        c.arg("-n").arg("5").arg(program()?);
    }
    #[cfg(not(unix))]
    {
        c = Command::new(program()?);
    }
    c.arg("--bridge").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x4000;
        c.creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS);
    }
    Ok(c)
}

impl Engine {
    /// Lanza la petición. `wake` se llama con cada evento para que la ventana lo recoja.
    pub fn run(request: Value, wake: impl Fn() + Send + 'static) -> Engine {
        let (tx, rx) = channel();
        let pipe = Arc::new(Mutex::new(Pipe { stdin: None, busy: true, deferred: None }));
        let shared = pipe.clone();
        std::thread::spawn(move || {
            let fail = |m: String| {
                let _ = tx.send(Msg::Error { code: "engine".into(), message: m });
            };
            match command().and_then(|mut c| c.spawn()) {
                Err(e) => fail(i18n::ENGINE_START.f(&[&e.to_string()])),
                Ok(child) => {
                    if let Err(e) = talk(child, request, &shared, |m| {
                        let _ = tx.send(m);
                        wake();
                    }) {
                        fail(i18n::ENGINE_STOPPED.f(&[&e]));
                    }
                }
            }
            shared.lock().unwrap_or_else(|p| p.into_inner()).stdin = None;
            let _ = tx.send(Msg::Finished);
            wake();
        });
        Engine { rx, pipe }
    }
    fn send(&self, order: &'static str) {
        let mut p = self.pipe.lock().unwrap_or_else(|p| p.into_inner());
        if p.busy {
            if p.deferred != Some("cancel") {
                p.deferred = Some(order);
            }
        } else if let Some(s) = &mut p.stdin {
            let _ = writeln!(s, "{order}").and_then(|_| s.flush());
        }
    }
    pub fn cancel(&self) {
        self.send("cancel");
    }
    pub fn pause(&self, on: bool) {
        self.send(if on { "pause" } else { "resume" });
    }
}
impl Drop for Engine {
    fn drop(&mut self) {
        self.cancel();
    }
}

fn talk(mut child: Child, mut request: Value, pipe: &Mutex<Pipe>, emit: impl Fn(Msg)) -> Result<(), String> {
    let error = |e: std::io::Error| e.to_string();
    let mut stdin = child.stdin.take().ok_or("stdin")?;
    let stdout = child.stdout.take().ok_or("stdout")?;
    let mut stderr = child.stderr.take().ok_or("stderr")?;
    let noise = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = stderr.by_ref().take(4096).read_to_string(&mut s);
        // Vaciar el resto para que el motor nunca se quede esperando.
        let _ = std::io::copy(&mut stderr, &mut std::io::sink());
        s
    });
    let mut line = zeroize::Zeroizing::new(serde_json::to_vec(&request).map_err(|e| e.to_string())?);
    line.push(b'\n');
    if let Some(Value::String(s)) = request.get_mut("password") {
        zeroize::Zeroize::zeroize(s);
    }
    drop(request);
    let sent = stdin.write_all(&line).and_then(|_| stdin.flush());
    drop(line);
    {
        let mut p = pipe.lock().unwrap_or_else(|p| p.into_inner());
        p.busy = false;
        if let Some(order) = p.deferred.take() {
            let _ = writeln!(stdin, "{order}").and_then(|_| stdin.flush());
        }
        p.stdin = Some(stdin);
    }
    let mut failed = false;
    for line in BufReader::new(stdout).lines() {
        let line = line.map_err(error)?;
        let v: Value = serde_json::from_str(&line).map_err(|e| e.to_string())?;
        if v["event"] == "error" {
            failed = true;
            let get = |k: &str| v[k].as_str().unwrap_or("").to_owned();
            emit(Msg::Error { code: get("code"), message: get("message") });
        } else {
            emit(Msg::Event(v));
        }
    }
    let status = child.wait().map_err(error)?;
    let text = noise.join().unwrap_or_default();
    if !failed && (sent.is_err() || !status.success()) {
        return Err(text.chars().take(300).collect());
    }
    Ok(())
}
