//! Miniaturas de lo que está en pantalla. Se decodifican en segundo plano y las últimas quedan en memoria.
use crate::photo::Photo;
use crate::pixels;
use egui::{ColorImage, Context, TextureHandle, TextureOptions};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};

const KEEP: usize = 320;
type Key = (u64, u32, u32);
struct Task {
    key: Key,
    data: Option<Arc<[u8]>>,
    path: Option<PathBuf>,
}
#[derive(Default)]
struct Queue {
    tasks: Vec<Task>,
    closed: bool,
}
enum State {
    Ready(TextureHandle, u64),
    Failed,
}
pub struct Thumbs {
    queue: Arc<(Mutex<Queue>, Condvar)>,
    wanted: Vec<Task>,
    rx: Receiver<(Key, Option<ColorImage>)>,
    working: Arc<Mutex<Vec<Key>>>,
    map: HashMap<Key, State>,
    frame: u64,
}

pub fn to_color(im: &image::RgbImage) -> ColorImage {
    ColorImage::from_rgb([im.width() as usize, im.height() as usize], im.as_raw())
}

impl Thumbs {
    pub fn new(ctx: &Context) -> Thumbs {
        let (tx, rx): (Sender<(Key, Option<ColorImage>)>, _) = channel();
        let queue = Arc::new((Mutex::new(Queue::default()), Condvar::new()));
        let working = Arc::new(Mutex::new(vec![]));
        for _ in 0..3 {
            let (tx, queue, working, ctx) = (tx.clone(), queue.clone(), working.clone(), ctx.clone());
            std::thread::spawn(move || loop {
                let task = {
                    let (lock, wake) = &*queue;
                    let mut q = lock.lock().unwrap_or_else(|p| p.into_inner());
                    loop {
                        if q.closed {
                            return;
                        }
                        if let Some(t) = q.tasks.pop() {
                            working.lock().unwrap_or_else(|p| p.into_inner()).push(t.key);
                            break t;
                        }
                        q = wake.wait(q).unwrap_or_else(|p| p.into_inner());
                    }
                };
                let im = match (&task.data, &task.path) {
                    (Some(b), _) => pixels::full(b),
                    (_, Some(p)) => pixels::full_file(p),
                    _ => None,
                };
                let im = im.map(|im| to_color(&pixels::reduce(im, task.key.1, task.key.2, true)));
                let sent = tx.send((task.key, im));
                working.lock().unwrap_or_else(|p| p.into_inner()).retain(|k| *k != task.key);
                ctx.request_repaint();
                if sent.is_err() {
                    return;
                }
            });
        }
        Thumbs { queue, wanted: vec![], rx, working, map: HashMap::new(), frame: 0 }
    }
    /// La miniatura, si ya está, para una celda de `w`×`h` píxeles.
    pub fn get(&mut self, photo: &Photo, w: f32, h: f32) -> Option<&TextureHandle> {
        if photo.preview.is_none() && (photo.path.is_none() || !photo.image()) {
            return None;
        }
        // Por tramos, para no repetir el trabajo con cada cambio de tamaño de la ventana.
        let step = |v: f32| (v / 48.0).ceil().max(1.0) as u32 * 48;
        let key = (photo.uid, step(w), step(h));
        match self.map.get_mut(&key) {
            Some(State::Ready(_, used)) => *used = self.frame,
            Some(State::Failed) => return None,
            None => {
                self.wanted.push(Task { key, data: photo.preview.clone(), path: photo.path.clone() });
                // Mientras llega, vale la de otro tamaño.
                let near = self.map.keys().find(|k| k.0 == photo.uid).copied()?;
                return match self.map.get_mut(&near) {
                    Some(State::Ready(t, used)) => {
                        *used = self.frame;
                        Some(t)
                    }
                    _ => None,
                };
            }
        }
        match self.map.get(&key) {
            Some(State::Ready(t, _)) => Some(t),
            _ => None,
        }
    }
    /// Una vez por fotograma: recoge lo terminado y pide solo lo que sigue a la vista.
    pub fn update(&mut self, ctx: &Context) {
        self.frame += 1;
        for (key, im) in self.rx.try_iter().take(24) {
            let state = match im {
                Some(im) => State::Ready(ctx.load_texture("thumb", im, TextureOptions::LINEAR), self.frame),
                None => State::Failed,
            };
            self.map.insert(key, state);
            ctx.request_repaint();
        }
        if self.map.len() > KEEP + 80 {
            let mut used: Vec<(u64, Key)> = self
                .map
                .iter()
                .filter_map(|(k, s)| if let State::Ready(_, u) = s { Some((*u, *k)) } else { None })
                .collect();
            used.sort_unstable();
            for (_, k) in used.iter().take(used.len().saturating_sub(KEEP)) {
                self.map.remove(k);
            }
        }
        let mut wanted = std::mem::take(&mut self.wanted);
        {
            let busy = self.working.lock().unwrap_or_else(|p| p.into_inner());
            wanted.retain(|t| !busy.contains(&t.key) && !self.map.contains_key(&t.key));
        }
        // Se atienden desde el final: primero las de arriba.
        wanted.reverse();
        let (lock, wake) = &*self.queue;
        let some = !wanted.is_empty();
        lock.lock().unwrap_or_else(|p| p.into_inner()).tasks = wanted;
        if some {
            wake.notify_all();
        }
    }
    pub fn clear(&mut self) {
        self.map.clear();
        self.wanted.clear();
    }
    /// Si queda algo por decodificar. Lo usan las pruebas.
    pub fn idle(&self) -> bool {
        self.queue.0.lock().unwrap_or_else(|p| p.into_inner()).tasks.is_empty()
            && self.working.lock().unwrap_or_else(|p| p.into_inner()).is_empty()
    }
}
impl Drop for Thumbs {
    fn drop(&mut self) {
        self.queue.0.lock().unwrap_or_else(|p| p.into_inner()).closed = true;
        self.queue.1.notify_all();
    }
}
