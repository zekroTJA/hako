//! Downloads a model's file in the background. An interrupted download goes on where it stopped,
//! and the file only gets its real name after its checksum was compared.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use rune::Waker;
use rune_update::model::Checksum;
use rune_update::transport::{
    DigestProvider, HttpRequest, ShaDigestProvider, Transport, UreqTransport,
};

use super::models::Model;

/// Asked for at once. A dead connection costs no more than one part's time limit; what a slow one
/// has brought by then is kept.
const PART: u64 = 64 * 1024 * 1024;
const PART_TIMEOUT: Duration = Duration::from_secs(45);
/// How often in a row a part may fail before giving up.
const RETRIES: u32 = 4;

#[derive(Clone, Debug, PartialEq)]
pub enum Progress {
    /// Bytes on disk so far.
    Loaded(u64),
    Verifying,
    Done,
    Failed(String),
}

pub struct Download {
    pub model: &'static Model,
    pub state: Progress,
    events: Receiver<Progress>,
    cancel: Arc<AtomicBool>,
}

impl Download {
    pub fn start(model: &'static Model, waker: Option<Waker>) -> Result<Download, String> {
        let path = model.path().ok_or("There's no folder to keep models in")?;
        let (tx, events) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        std::thread::Builder::new()
            .name("hako-download".into())
            .spawn(move || {
                let mut tell = |p: Progress| {
                    let _ = tx.send(p);
                    if let Some(w) = &waker {
                        w();
                    }
                };
                let end = match fetch(model, &path, &UreqTransport::new(), &stop, &mut tell) {
                    Ok(()) => Progress::Done,
                    Err(e) => Progress::Failed(e),
                };
                tell(end);
            })
            .map_err(|e| e.to_string())?;
        Ok(Download {
            model,
            state: Progress::Loaded(0),
            events,
            cancel,
        })
    }

    /// Takes in what happened since the last call; true when something did.
    pub fn poll(&mut self) -> bool {
        match self.events.try_iter().last() {
            Some(p) => {
                self.state = p;
                true
            }
            None => false,
        }
    }

    /// 0 to 1.
    pub fn fraction(&self) -> f32 {
        match self.state {
            Progress::Loaded(n) => (n as f64 / self.model.size as f64) as f32,
            Progress::Verifying | Progress::Done => 1.0,
            Progress::Failed(_) => 0.0,
        }
    }
}

impl Drop for Download {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

fn fetch(
    model: &Model,
    path: &Path,
    net: &dyn Transport,
    cancel: &AtomicBool,
    tell: &mut dyn FnMut(Progress),
) -> Result<(), String> {
    let io = |e: io::Error| format!("Couldn't write the model: {e}");
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(io)?;
    }
    let part = path.with_extension("gguf.part");
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&part)
        .map_err(io)?;
    let mut have = file.metadata().map_err(io)?.len();
    if have > model.size {
        file.set_len(0).map_err(io)?;
        have = 0;
    }
    tell(Progress::Loaded(have));
    let mut told = Instant::now();
    let mut failures = 0;
    let mut buf = vec![0; 256 * 1024];
    while have < model.size {
        let before = have;
        let mut why = String::from("the connection was closed");
        match request(model, have, net) {
            Ok(mut body) => loop {
                let got = body.read(&mut buf);
                // Checked after waiting for data: another download may be writing the file by now.
                if cancel.load(Ordering::Relaxed) {
                    return Err("Cancelled".to_owned());
                }
                match got {
                    Ok(0) => break,
                    Ok(n) => {
                        let n = n.min((model.size - have) as usize);
                        // A full disk is not worth another try.
                        file.write_all(&buf[..n]).map_err(io)?;
                        have += n as u64;
                        if told.elapsed() > Duration::from_millis(200) {
                            told = Instant::now();
                            tell(Progress::Loaded(have));
                        }
                    }
                    Err(e) => {
                        why = e.to_string();
                        break;
                    }
                }
            },
            Err(e) => why = e,
        }
        if have > before {
            failures = 0;
            continue;
        }
        failures += 1;
        if failures > RETRIES {
            return Err(format!("Couldn't download the model: {why}"));
        }
        for _ in 0..failures * 10 {
            if cancel.load(Ordering::Relaxed) {
                return Err("Cancelled".to_owned());
            }
            std::thread::sleep(Duration::from_millis(if cfg!(test) { 1 } else { 200 }));
        }
    }
    file.sync_all().map_err(io)?;
    drop(file);
    tell(Progress::Verifying);
    if checksum(&part, cancel)? != Checksum::from_hex_sha256(model.sha256).ok() {
        let _ = fs::remove_file(&part);
        return Err("The downloaded model was damaged. Try again.".to_owned());
    }
    fs::rename(&part, path).map_err(io)
}

/// The next part of the file, from byte `have` on.
fn request(model: &Model, have: u64, net: &dyn Transport) -> Result<Box<dyn Read + Send>, String> {
    let end = (have + PART).min(model.size) - 1;
    let answer = net
        .get(&HttpRequest {
            url: model.url(),
            headers: vec![
                ("Range".to_owned(), format!("bytes={have}-{end}")),
                ("User-Agent".to_owned(), "model-download".to_owned()),
            ],
            timeout: Some(PART_TIMEOUT),
        })
        .map_err(|e| e.to_string())?;
    match answer.status {
        206 => Ok(answer.body),
        // The whole file instead of the part asked for, which is only of use at its start.
        200 if have == 0 => Ok(answer.body),
        s => Err(format!("the server answered with status {s}")),
    }
}

/// The file's checksum; `None` can't be compared, so it never matches.
fn checksum(path: &Path, cancel: &AtomicBool) -> Result<Option<Checksum>, String> {
    let fail = |e: String| format!("Couldn't check the model: {e}");
    let mut file = File::open(path).map_err(|e| fail(e.to_string()))?;
    let mut hash = ShaDigestProvider
        .sha256()
        .map_err(|e| fail(e.to_string()))?;
    let mut buf = vec![0; 1024 * 1024];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("Cancelled".to_owned());
        }
        match file.read(&mut buf).map_err(|e| fail(e.to_string()))? {
            0 => break,
            n => hash.update(&buf[..n]),
        }
    }
    let sum = hash.finalize().map_err(|e| fail(e.to_string()))?;
    Ok(Some(sum))
}

/// Removes a model's file, and what's left of an unfinished download of it.
pub fn remove(model: &Model) -> io::Result<()> {
    let Some(path) = model.path() else {
        return Ok(());
    };
    let _ = fs::remove_file(path.with_extension("gguf.part"));
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::models::{Family, Model};
    use rune_update::transport::{HttpResponse, TransportError};
    use std::sync::Mutex;

    const DATA: &[u8] = b"hello";

    fn model() -> Model {
        Model {
            id: "t",
            name: "T",
            detail: "",
            repo: "r",
            revision: "v",
            file: "t.gguf",
            size: DATA.len() as u64,
            sha256: "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824",
            memory: 1,
            context: 1,
            family: Family::Qwen,
        }
    }

    /// Gives at most two bytes per request, and fails every other one.
    #[derive(Default)]
    struct Flaky {
        asked: Mutex<Vec<String>>,
        dead: bool,
    }

    impl Transport for Flaky {
        fn get(&self, r: &HttpRequest) -> Result<HttpResponse, TransportError> {
            let range = r.headers[0].1.clone();
            let mut asked = self.asked.lock().unwrap();
            asked.push(range.clone());
            if self.dead || asked.len().is_multiple_of(2) {
                return Err(TransportError::Network("gone".into()));
            }
            let from = range[6..].split('-').next().unwrap().parse().unwrap();
            let part = DATA.iter().skip(from).take(2).copied().collect::<Vec<u8>>();
            Ok(HttpResponse {
                status: 206,
                headers: vec![],
                body: Box::new(io::Cursor::new(part)),
            })
        }
    }

    fn get(net: &Flaky, start: &[u8], cancel: bool) -> (Result<(), String>, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("models/t.gguf");
        if !start.is_empty() {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(dir.path().join("models/t.gguf.part"), start).unwrap();
        }
        let stop = AtomicBool::new(cancel);
        (fetch(&model(), &path, net, &stop, &mut |_| {}), dir)
    }

    #[test]
    fn an_interrupted_download_goes_on() {
        let net = Flaky::default();
        let (r, dir) = get(&net, b"he", false);
        assert_eq!(r, Ok(()));
        assert_eq!(net.asked.lock().unwrap()[0], "bytes=2-4");
        assert_eq!(fs::read(dir.path().join("models/t.gguf")).unwrap(), DATA);
        assert!(!dir.path().join("models/t.gguf.part").exists());
    }

    #[test]
    fn a_damaged_file_is_not_used() {
        let (r, dir) = get(&Flaky::default(), b"XX", false);
        assert!(r.unwrap_err().contains("damaged"));
        assert_eq!(fs::read_dir(dir.path().join("models")).unwrap().count(), 0);
    }

    #[test]
    fn giving_up_and_cancelling_keep_what_was_loaded() {
        let dead = Flaky {
            dead: true,
            ..Flaky::default()
        };
        for (net, cancel, why) in [
            (&dead, false, "gone"),
            (&Flaky::default(), true, "Cancelled"),
        ] {
            let (r, dir) = get(net, b"he", cancel);
            assert!(r.unwrap_err().contains(why));
            assert!(!dir.path().join("models/t.gguf").exists());
            assert_eq!(
                fs::read(dir.path().join("models/t.gguf.part")).unwrap(),
                b"he"
            );
        }
    }
}
