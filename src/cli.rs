//! Consola e interfaz JSON de la aplicación de escritorio.
use crate::archive::{self, Opts, Profile, Res};
use crate::exif;
use crate::job::{Event, Job};
use crate::lang::{self, translate};
use crate::{mini, requant};
use serde::Deserialize;
use serde_json::json;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Escribe una línea en el idioma en uso.
macro_rules! say {
    ($($t:tt)*) => { println!("{}", translate(&format!($($t)*))) };
}
fn help() -> String {
    use crate::messages::{COMMANDS, EXIT, OPTIONS, TAGLINE};
    let i = lang::index();
    let mut s = format!("Photo Cold Storage {} · {}\n\n", env!("CARGO_PKG_VERSION"), TAGLINE[i]);
    for u in COMMANDS {
        s += &format!("  pcs-cli {:28} {}\n", u.0, u.1[i]);
    }
    s.push('\n');
    for u in OPTIONS {
        s += &format!("  {:34}   {}\n", u.0, u.1[i]);
    }
    s + "\n" + EXIT[i]
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Request {
    op: String,
    archive: PathBuf,
    destination: PathBuf,
    inputs: Vec<PathBuf>,
    files: Vec<(PathBuf, String)>,
    profile: Profile,
    threads: Option<usize>,
    mini: Option<usize>,
    batch: Option<usize>,
    only: Option<HashSet<usize>>,
    embed: Option<bool>,
    q95: bool,
    force: bool,
    resume: bool,
    verify: bool,
    previews: bool,
    /// Entregar las miniaturas en JPEG, para un Windows que no lea WebP.
    jpeg: bool,
    /// Nombre de los ficheros de cada lote.
    label: Option<String>,
    /// Idioma de los mensajes y de la galería. Sin indicarlo, español.
    lang: Option<String>,
    password: Option<String>,
}
/// Las órdenes en español siguen valiendo.
fn operation(name: &str) -> String {
    match name {
        "lotes" => "batches",
        "medir" => "measure",
        "comparar" => "compare",
        name => name,
    }
    .to_owned()
}
fn parse(args: &[String]) -> Res<Request> {
    let mut r = Request { op: operation(&args[0]), ..Default::default() };
    let mut it = args[1..].iter();
    let mut p = vec![];
    while let Some(a) = it.next() {
        let mut next = || it.next().ok_or_else(|| format!("Falta el valor para {a}"));
        match a.as_str() {
            "-t" => r.threads = Some(next()?.parse().map_err(|_| "Número de hilos incorrecto")?),
            "--mini" => r.mini = Some(next()?.parse().map_err(|_| "Tamaño incorrecto")?),
            "--batch" => r.batch = Some(next()?.parse().map_err(|_| "Tamaño de lote incorrecto")?),
            "-f" => r.force = true,
            "--resume" => r.resume = true,
            "--embed" => r.embed = Some(true),
            "--profile" => r.profile = serde_json::from_value(json!(next()?)).map_err(|_| "Perfil no válido")?,
            "--q95" => r.q95 = true,
            "--json" => (),
            // Ya se ha aplicado antes de leer lo demás.
            "--lang" => _ = next()?,
            "--password-stdin" => {
                if std::io::IsTerminal::is_terminal(&std::io::stdin()) {
                    return Err("Usa una tubería para evitar mostrar la contraseña en pantalla".into());
                }
                let mut password = String::new();
                std::io::stdin().read_line(&mut password).map_err(|e| e.to_string())?;
                if password.ends_with('\n') {
                    password.pop();
                    if password.ends_with('\r') {
                        password.pop();
                    }
                }
                r.password = Some(password);
            }
            "--verify" => r.verify = true,
            "--only" => {
                r.only = Some(
                    next()?
                        .split(',')
                        .map(|s| s.parse::<usize>().ok().and_then(|v| v.checked_sub(1)).ok_or("Índice no válido"))
                        .collect::<Result<_, _>>()?,
                )
            }
            x if x.starts_with('-') => return Err(format!("Opción desconocida · {x}")),
            _ => p.push(PathBuf::from(a)),
        }
    }
    let mut p = p.into_iter();
    if r.op == "recalidad" {
        if p.next() != Some("95".into()) {
            return Err("El único valor admitido es 95".into());
        }
        r.op = "q95".into();
    } else if r.op == "recode" {
        r.op = "q95".into();
    }
    if !matches!(r.op.as_str(), "q95" | "measure") {
        r.archive = p.next().ok_or_else(help)?;
    }
    if matches!(r.op.as_str(), "x" | "p" | "q95" | "compare") {
        r.destination = p.next().ok_or("Falta el destino")?;
    }
    r.inputs = p.collect();
    if !matches!(r.op.as_str(), "a" | "q95" | "measure" | "batches") && !r.inputs.is_empty() {
        return Err(help());
    }
    Ok(r)
}

fn run(mut r: Request, json: bool, bridge: bool) -> Res<()> {
    let start = Instant::now();
    r.op = operation(&r.op);
    if let Some(p) = &r.password {
        if p.trim().is_empty() || p.contains(['\n', '\r']) || p.len() > 4096 {
            return Err("Contraseña vacía, demasiado larga o con saltos de línea".into());
        }
        if matches!(r.op.as_str(), "sample" | "q95" | "measure") {
            return Err("La contraseña solo se usa con archivos .pcs".into());
        }
    }
    if matches!(r.op.as_str(), "a" | "x" | "p" | "l" | "c" | "t" | "compare" | "photo")
        && !r.archive.extension().is_some_and(|s| s.eq_ignore_ascii_case("pcs"))
    {
        return Err("Se necesita un archivo de Photo Cold Storage con extensión .pcs".into());
    }
    if r.resume && (r.force || !matches!(r.op.as_str(), "x" | "q95" | "batches")) {
        return Err("Usa --resume solo con x, recode o batches, sin -f".into());
    }
    if r.batch.is_some() && r.op != "batches" {
        return Err("Usa --batch solo con la orden batches".into());
    }
    if r.op == "batches" && (r.force || r.only.is_some()) {
        return Err("La orden batches no admite -f ni --only".into());
    }
    let mut o =
        Opts { profile: r.profile, q95: r.q95, force: r.force, resume: r.resume, embed: r.embed, ..Default::default() };
    if let Some(t) = r.threads {
        o.threads = t
    }
    if let Some(n) = r.mini {
        o.mini = n
    }
    if !(1..=64).contains(&o.threads) || o.mini > 4096 {
        return Err("Hilos (1-64) o miniatura (0-4096) fuera de rango".into());
    }
    if bridge && r.op == "sample" {
        use std::io::Read;
        let file = std::fs::File::open(&r.archive).map_err(|e| e.to_string())?;
        let mut b = vec![];
        file.take((192 << 20) + 1).read_to_end(&mut b).map_err(|e| e.to_string())?;
        if b.len() > 192 << 20 {
            return Err("Archivo demasiado grande para previsualizar".into());
        }
        // Las copias de Rápida reparten el error de otra forma.
        let convert = if o.profile == Profile::Rapid { requant::convert_thrifty } else { requant::convert };
        let result = convert(&b).filter(|x| x.len() < b.len());
        // Enviar únicamente la copia de prueba por la tubería local, sin temporales.
        if let Some(ref data) = result {
            for chunk in data.chunks(48 * 1024) {
                println!("{}", json!({"event":"slice","jpeg":mini::base64(chunk)}));
            }
        }
        println!("{}", json!({"event":"done","size":b.len(),"packed":result.as_ref().map_or(b.len(),Vec::len)}));
        return Ok(());
    }
    if r.op == "l" {
        let a = archive::open_with_password(&r.archive, false, r.password.as_deref())?;
        let mut thumbs = if r.previews && a.has_minis() {
            match a.minis() {
                Ok(v) => v,
                Err(e) => {
                    if json {
                        println!("{}", json!({"event":"warning","message":translate(&e)}))
                    }
                    vec![]
                }
            }
        } else {
            vec![]
        };
        if r.jpeg {
            mini::all_to_jpeg(&mut thumbs, o.threads)
        }
        let raw: u64 = a.ent.iter().map(|e| e.source.map_or(e.size, |p| p.0)).sum();
        let size: u64 = a.ent.iter().map(|e| e.size).sum();
        let converted = a.ent.iter().filter(|e| e.source.is_some()).count();
        if json {
            println!(
                "{}",
                json!({"event":"index","files":a.ent.len(),"profile":a.profile,"packed":a.total,"size":size,"raw":raw,"converted":converted,"embedded":a.self_contained(),
                    "part":a.batch.map(|v|v.part),"batches":a.batch.map(|v|v.total)})
            )
        }
        for (i, e) in a.ent.iter().enumerate() {
            if json {
                // El puente de escritorio mantiene el índice anterior en orden.
                // En consola cada línea sigue siendo autónoma.
                let reuse = match e.kind {
                    archive::Kind::Duplicate(j) if bridge && r.previews && j < i => Some(j),
                    _ => None,
                };
                let thumb = if reuse.is_some() {
                    None
                } else {
                    thumbs.get(i).and_then(|x| x.as_ref()).map(|b| mini::base64(b))
                };
                let metadata =
                    if r.previews { e.exif.clone().or_else(|| e.header().map(|b| exif::read(&b))) } else { None };
                println!(
                    "{}",
                    json!({"event":"item","id":i,"name":e.path,"size":e.size,"packed":e.len,"mtime":e.mtime,"codec":e.codec(),"hash":blake3::Hash::from_bytes(e.hash).to_hex().as_str(),"source":e.source.map(|s|s.0),"thumb":thumb,"thumbOf":reuse,"meta":metadata})
                );
            } else {
                println!(
                    "{:5} {:12} {:12} {:12} {:3} {}",
                    i + 1,
                    e.size,
                    e.len,
                    translate(e.codec()),
                    if e.source.is_some() { "rec" } else { "" },
                    e.path
                )
            }
        }
        if !json {
            say!(
                "{} archivos · {raw} bytes de origen · {size} recuperables · {} en disco · {converted} recodificados",
                a.ent.len(),
                a.total
            )
        }
        return Ok(());
    }
    if r.op == "p" {
        if r.destination == r.archive {
            return Err("Elige otro destino para la galería".into());
        }
        let n = archive::preview_with_password(&r.archive, &r.destination, &o, r.password.as_deref())?;
        if json {
            println!("{}", json!({"event":"done","files":n}))
        } else {
            say!("{n} miniaturas")
        }
        return Ok(());
    }
    let mut job = Job::new(move |e| {
        let v = match e {
            Event::Batch { part, total, phase } => {
                if !json {
                    let label = match phase {
                        "sources" => "Comprobando los originales",
                        "blocks" => "Comprobando los bloques",
                        "verify" => "Verificación completa",
                        _ => "Creando archivo",
                    };
                    say!("Lote {part} de {total} · {label}");
                }
                json!({"event":"batch","part":part,"total":total,"phase":phase})
            }
            Event::Scan { files } => json!({"event":"scan","files":files}),
            Event::Work { jpeg, groups, other } => {
                json!({"event":"work","files":jpeg+other,"groups":groups,"jpeg":jpeg})
            }
            Event::Closing => json!({"event":"closing"}),
            Event::File { name, size, packed, error } => {
                if !json {
                    println!("{name}  {size} → {packed}  {}", translate(error.unwrap_or("")));
                    return;
                }
                json!({"event":"file","name":name,"size":size,"packed":packed,"error":error.map(translate)})
            }
        };
        if json {
            println!("{v}")
        }
    });
    job.password = r.password.take().map(zeroize::Zeroizing::new);
    let job = Arc::new(job);
    if bridge {
        let j = job.clone();
        std::thread::spawn(move || loop {
            let mut s = String::new();
            match std::io::stdin().read_line(&mut s) {
                Ok(0) | Err(_) => {
                    j.cancel();
                    break;
                }
                _ => match s.trim() {
                    "pause" => j.pause(true),
                    "resume" => j.pause(false),
                    _ => {
                        j.cancel();
                        break;
                    }
                },
            }
        });
        let j = Arc::downgrade(&job);
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_millis(250));
            let Some(j) = j.upgrade() else { break };
            println!("{}", json!({"event":"progress","fraction":j.fraction()}));
        });
    }
    if r.op == "compare" {
        let report = archive::compare(&r.archive, &r.destination, r.only.as_ref(), o.threads, &job)?;
        for item in &report.differences {
            if json {
                println!(
                    "{}",
                    json!({"event":"difference","id":item.id,"name":item.name,"status":item.status,
                    "label":translate(item.status.label()),"detail":translate(&item.detail)})
                );
            } else {
                let extra =
                    if item.detail.is_empty() { String::new() } else { format!(" · {}", translate(&item.detail)) };
                println!("{}  ·  {}{extra}", translate(item.status.label()), item.name);
            }
        }
        if json {
            println!(
                "{}",
                json!({"event":"done","files":report.files,"identical":report.identical,
                "dates":report.dates,"copies":report.copies,"changed":report.changed,
                "missing":report.missing,"unreadable":report.unreadable,"seconds":start.elapsed().as_secs_f64()})
            );
        } else {
            say!("{} de {} con el contenido original · {} con otra fecha · {} copias recodificadas · {} distintos · {} ausentes · {} sin leer",
                report.identical+report.dates,report.files,report.dates,report.copies,report.changed,report.missing,report.unreadable);
        }
        if !bridge && !report.differences.is_empty() {
            std::process::exit(2);
        }
        return Ok(());
    }
    let files = if r.files.is_empty() { archive::inputs(&r.inputs)? } else { r.files };
    let mut result = match r.op.as_str() {
        "measure" => archive::measure(files, &o, &job)?,
        "a" => archive::create(&r.archive, files, &o, &job)?,
        "batches" => {
            let label = r.label.as_deref().unwrap_or(archive::BATCH_NAMES[lang::index()]);
            archive::batch_create(&r.archive, files, &o, r.batch.unwrap_or(256), label, r.verify, &job)?
        }
        "q95" => archive::export95(&r.destination, files, &o, &job)?,
        "x" | "t" => {
            archive::extract(&r.archive, (r.op == "x").then_some(r.destination.as_path()), r.only.as_ref(), &o, &job)?
        }
        "photo" if bridge => {
            let selected = r.only.as_ref().filter(|v| v.len() == 1).ok_or("Elige una sola foto")?;
            archive::view(&r.archive, *selected.iter().next().unwrap(), &o, &job, &|chunk| {
                println!("{}", json!({"event":"slice","jpeg":mini::base64(chunk)}));
            })?
        }
        "c" => archive::check(&r.archive, &job)?,
        _ => return Err(help()),
    };
    if r.verify && r.op == "a" {
        if json {
            println!("{}", json!({"event":"verify"}))
        }
        result.errors = archive::extract(&r.archive, None, None, &o, &job)?.errors;
    } else if bridge && r.op == "a" {
        // En escritorio, comprobar el archivo ya cerrado antes de anunciar el éxito.
        // Conservamos el resumen de creación, incluidos los datos de recodificación.
        println!("{}", json!({"event":"blocks"}));
        archive::check(&r.archive, &job)?;
    }
    if !result.errors.is_empty() {
        let (p, e) = &result.errors[0];
        return Err(match result.errors.len() {
            1 => format!("1 error. {p} · {e}"),
            n => format!("{n} errores. {p} · {e}"),
        });
    }
    let elapsed = start.elapsed().as_secs_f64();
    if json {
        println!(
            "{}",
            json!({"event":"done","files":result.files,"size":result.size,"packed":result.packed,"converted":result.converted,"existing":result.existing,"restored":result.restored,"seconds":elapsed,"parts":result.parts})
        )
    } else {
        match r.op.as_str() {
            "x" if result.existing > 0 => say!(
                "{} extraídos · {} ya estaban y coinciden · {elapsed:.2} s",
                result.files - result.existing,
                result.existing
            ),
            "x" | "t" => {
                say!("{} archivos · {} bytes reconstruidos y comprobados · {elapsed:.2} s", result.files, result.size)
            }
            "c" => {
                say!("{} archivos · {} bytes de archivo comprobados · {elapsed:.2} s", result.files, result.packed)
            }
            _ => say!(
                "{} archivos · {} → {} bytes · {:.2} % del tamaño original · {elapsed:.2} s",
                result.files,
                result.size,
                result.packed,
                result.packed as f64 * 100. / result.size.max(1) as f64
            ),
        }
        if r.q95 || r.op == "q95" {
            let label = if result.converted == 1 { "recodificado" } else { "recodificados" };
            say!("{} JPEG {label}. Los demás se conservan sin cambios.", result.converted)
        }
        if r.op == "batches" {
            say!(
                "{} lotes · {} archivos en lotes ya existentes",
                result.files.div_ceil(r.batch.unwrap_or(256)),
                result.existing
            );
        }
        if r.op == "q95" && result.existing > 0 {
            say!("{} copias ya estaban y coinciden.", result.existing)
        }
    }
    Ok(())
}

/// Punto de entrada común de `pcs-cli` y del proceso de trabajo de la aplicación (`--bridge`).
pub fn main() {
    let a: Vec<_> = std::env::args().collect();
    let bridge = a.get(1).is_some_and(|op| op == "--bridge");
    if !bridge {
        let asked = a.iter().position(|a| a == "--lang").and_then(|i| a.get(i + 1).cloned());
        let asked = asked.or_else(|| std::env::var("PCS_LANG").ok());
        lang::set(asked.and_then(|l| lang::parse(&l)).unwrap_or_else(lang::system));
    }
    match a.get(1).map_or("", String::as_str) {
        "" | "--help" | "-h" => println!("{}", help()),
        _ => {
            let json = bridge || a.iter().any(|a| a == "--json");
            let r = if bridge {
                let mut s = zeroize::Zeroizing::new(String::new());
                std::io::stdin()
                    .read_line(&mut s)
                    .map_err(|e| e.to_string())
                    .and_then(|_| serde_json::from_str::<Request>(&s).map_err(|e| e.to_string()))
            } else {
                parse(&a[1..])
            };
            if let Ok(l) = r.as_ref().map(|r| r.lang.as_deref().and_then(lang::parse)) {
                l.into_iter().for_each(lang::set);
            }
            if let Err(e) = r.and_then(|r| run(r, json, bridge)) {
                if json {
                    let code = match e.as_str() {
                        archive::PASSWORD_REQUIRED => "password_required",
                        archive::PASSWORD_INVALID => "password_invalid",
                        _ => "error",
                    };
                    println!("{}", json!({"event":"error","message":translate(&e),"code":code}))
                } else {
                    eprintln!("{}", translate(&e))
                }
                std::process::exit(1);
            }
        }
    }
}
