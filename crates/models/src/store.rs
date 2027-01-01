//! Files of the models: download, fingerprint, removal.
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, RecvTimeoutError},
    thread,
    time::{Duration, Instant, UNIX_EPOCH},
};

use local_assistant_core::Stop;
use sha2::{Digest, Sha256};

use crate::catalog::ModelCard;

const PIECE: usize = 1 << 20;
/// A stop is seen at this rhythm, even when the network gives nothing.
const WATCH: Duration = Duration::from_millis(200);
const SILENCE: Duration = Duration::from_secs(60);
const CONNECT_TIME: Duration = Duration::from_secs(20);

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("file error: {0}")]
    File(#[from] io::Error),
    #[error("download error: {0}")]
    Network(#[from] ureq::Error),
    #[error("the file {0} does not have the expected fingerprint: it was deleted")]
    Fingerprint(String),
    #[error("the model {0} is not on this computer")]
    Missing(String),
    #[error("stopped")]
    Stopped,
}

#[derive(Clone, Debug)]
pub struct Store {
    folder: PathBuf,
}

/// Fingerprint of a file, in small letters.
pub fn fingerprint(file: &Path) -> io::Result<String> {
    let mut digest = Sha256::new();
    let mut file = File::open(file)?;
    let mut piece = vec![0; PIECE];
    loop {
        match file.read(&mut piece)? {
            0 => break,
            count => digest.update(&piece[..count]),
        }
    }
    Ok(hexadecimal(&digest.finalize()))
}

/// SHA-256 of a text, in hexadecimal.
pub fn digest(text: &str) -> String {
    hexadecimal(&Sha256::digest(text))
}

fn hexadecimal(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

impl Store {
    pub fn new(folder: impl Into<PathBuf>) -> Self {
        Self {
            folder: folder.into(),
        }
    }

    #[must_use]
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    fn path(&self, model: &ModelCard) -> PathBuf {
        self.folder.join(&model.file)
    }

    /// The file has the right size. The fingerprint is read before it opens.
    #[must_use]
    pub fn is_present(&self, model: &ModelCard) -> bool {
        fs::metadata(self.path(model)).is_ok_and(|file| file.len() == model.bytes)
    }

    /// Gives the file, once its fingerprint is right. The proof is kept until the file changes:
    /// reading several gigabytes at each start would be slow.
    pub fn checked(&self, model: &ModelCard) -> Result<PathBuf, StoreError> {
        let path = self.path(model);
        if !self.is_present(model) {
            return Err(StoreError::Missing(model.id.clone()));
        }
        let proof = format!("{} {}", model.sha256, changed(&path)?);
        let kept = self.folder.join(format!("{}.checked", model.file));
        if fs::read_to_string(&kept).is_ok_and(|known| known == proof) {
            return Ok(path);
        }
        if fingerprint(&path)? != model.sha256 {
            fs::remove_file(&path)?;
            return Err(StoreError::Fingerprint(model.file.clone()));
        }
        // Without this file, the next start is slower but right: the folder can be read-only.
        let _ = fs::write(kept, proof);
        Ok(path)
    }

    /// Downloads a model, or the rest of it. `progress` receives the bytes present.
    pub fn download(
        &self,
        model: &ModelCard,
        stop: &Stop,
        progress: &mut dyn FnMut(u64),
    ) -> Result<PathBuf, StoreError> {
        if self.is_present(model) {
            return self.checked(model);
        }
        fs::create_dir_all(&self.folder)?;
        let part = self.folder.join(format!("{}.part", model.file));
        let mut present = fs::metadata(&part).map_or(0, |file| file.len());
        if present > model.bytes {
            fs::remove_file(&part)?;
            present = 0;
        }
        if present < model.bytes {
            let config = ureq::Agent::config_builder()
                .https_only(model.url.starts_with("https://"))
                .timeout_connect(Some(CONNECT_TIME))
                .timeout_recv_response(Some(CONNECT_TIME))
                .build();
            let mut request = ureq::Agent::from(config).get(&model.url);
            if present > 0 {
                request = request.header("Range", format!("bytes={present}-"));
            }
            let response = request.call()?;
            // Some servers ignore the range and send the whole file again.
            let is_rest = response.status() == 206;
            if !is_rest {
                present = 0;
            }
            let mut file = OpenOptions::new()
                .create(true)
                .write(true)
                .append(is_rest)
                .truncate(!is_rest)
                .open(&part)?;
            // One byte more than expected is enough to refuse the file.
            let body = response
                .into_body()
                .into_reader()
                .take(model.bytes - present + 1);
            let pieces = pieces_of(body);
            let mut silence = Instant::now();
            loop {
                if stop.is_stopped() {
                    return Err(StoreError::Stopped);
                }
                match pieces.recv_timeout(WATCH) {
                    Ok(piece) => {
                        let piece = piece?;
                        file.write_all(&piece)?;
                        present += piece.len() as u64;
                        progress(present);
                        silence = Instant::now();
                    }
                    Err(RecvTimeoutError::Timeout) if silence.elapsed() < SILENCE => {}
                    Err(RecvTimeoutError::Timeout) => {
                        return Err(io::Error::from(io::ErrorKind::TimedOut).into());
                    }
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
            file.sync_all()?;
        }
        if present < model.bytes {
            // The link was cut: the next download takes the rest.
            return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into());
        }
        if present > model.bytes {
            fs::remove_file(&part)?;
            return Err(StoreError::Fingerprint(model.file.clone()));
        }
        // Read once: a wrong file is removed there, and no model opens without this check.
        fs::rename(&part, self.path(model))?;
        self.checked(model)
    }

    /// Removes the file of a model, its proof and its unfinished download.
    pub fn remove(&self, model: &ModelCard) -> Result<(), StoreError> {
        for end in ["", ".checked", ".part"] {
            match fs::remove_file(self.folder.join(format!("{}{end}", model.file))) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error.into()),
                _ => {}
            }
        }
        Ok(())
    }
}

/// Reads in a thread: a silent network cannot be interrupted, but it can be left.
fn pieces_of(mut body: impl Read + Send + 'static) -> Receiver<io::Result<Vec<u8>>> {
    let (sender, pieces) = mpsc::sync_channel(4);
    thread::spawn(move || {
        loop {
            let mut piece = vec![0; PIECE];
            let read = body.read(&mut piece).map(|count| {
                piece.truncate(count);
                piece
            });
            let is_end = !matches!(&read, Ok(piece) if !piece.is_empty());
            // An empty piece is the end: closing the channel says it.
            if is_end && read.is_ok() || sender.send(read).is_err() || is_end {
                return;
            }
        }
    });
    pieces
}

/// Size and date of a file: they change with its content.
fn changed(path: &Path) -> io::Result<String> {
    let file = fs::metadata(path)?;
    let date = file
        .modified()?
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    Ok(format!("{} {}", file.len(), date.as_nanos()))
}

#[cfg(test)]
mod tests {
    use std::{
        io::{BufRead, BufReader},
        net::TcpListener,
    };

    use super::*;
    use crate::catalog::{Catalog, Formats, Role};

    const CONTENT: &[u8] = b"a very small model";

    fn model(url: String) -> ModelCard {
        ModelCard {
            id: "small".into(),
            role: Role::Conversation,
            name: String::new(),
            publisher: String::new(),
            license: "MIT".into(),
            file: "small.gguf".into(),
            url,
            sha256: hexadecimal(&Sha256::digest(CONTENT)),
            bytes: CONTENT.len() as u64,
            formats: Formats::default(),
        }
    }

    /// Answers one request, and gives the range that was asked.
    fn server(content: &'static [u8], cut: usize) -> (String, mpsc::Receiver<Option<usize>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/small", listener.local_addr().unwrap());
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let (mut link, _) = listener.accept().unwrap();
            let mut start = None;
            for line in BufReader::new(link.try_clone().unwrap())
                .lines()
                .map_while(Result::ok)
            {
                if line.is_empty() {
                    break;
                }
                if let Some(range) = line.to_lowercase().strip_prefix("range: bytes=") {
                    start = range.trim_end_matches('-').parse().ok();
                }
            }
            let rest = &content[start.unwrap_or(0)..];
            let status = if start.is_some() {
                "206 Partial Content"
            } else {
                "200 OK"
            };
            let head = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\n\r\n",
                rest.len()
            );
            link.write_all(head.as_bytes()).unwrap();
            link.write_all(&rest[..rest.len().min(cut)]).unwrap();
            sender.send(start).unwrap();
        });
        (url, receiver)
    }

    fn download(store: &Store, model: &ModelCard) -> Result<PathBuf, StoreError> {
        store.download(model, &Stop::default(), &mut |_| {})
    }

    #[test]
    fn takes_the_rest_after_a_cut() {
        let folder = tempfile::tempdir().unwrap();
        let store = Store::new(folder.path());
        let (url, _) = server(CONTENT, 5);
        assert!(download(&store, &model(url)).is_err());
        let (url, asked) = server(CONTENT, usize::MAX);
        let path = download(&store, &model(url)).unwrap();
        assert_eq!(asked.recv().unwrap(), Some(5));
        assert_eq!(fs::read(path).unwrap(), CONTENT);
    }

    #[test]
    fn stops_even_when_the_network_is_silent() {
        let folder = tempfile::tempdir().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/small", listener.local_addr().unwrap());
        let link = thread::spawn(move || {
            let (mut link, _) = listener.accept().unwrap();
            link.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 18\r\n\r\nabc")
                .unwrap();
            link
        });
        let stop = Stop::default();
        let watched = stop.clone();
        let done = Store::new(folder.path()).download(&model(url), &stop, &mut |_| watched.stop());
        assert!(matches!(done, Err(StoreError::Stopped)));
        drop(link.join().unwrap());
    }

    #[test]
    fn deletes_a_file_with_another_fingerprint() {
        let folder = tempfile::tempdir().unwrap();
        let store = Store::new(folder.path());
        for wrong in [&b"a very wrong model"[..], b"a very wrong and longer model"] {
            let (url, _) = server(wrong, usize::MAX);
            let done = download(&store, &model(url));
            assert!(matches!(done, Err(StoreError::Fingerprint(_))));
            assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 0);
        }
    }

    #[test]
    fn checks_again_a_file_that_changed() {
        let folder = tempfile::tempdir().unwrap();
        let store = Store::new(folder.path());
        let model = model(String::new());
        assert!(matches!(store.checked(&model), Err(StoreError::Missing(_))));
        fs::write(store.path(&model), CONTENT).unwrap();
        store.checked(&model).unwrap();
        store.checked(&model).unwrap();
        thread::sleep(Duration::from_millis(20));
        fs::write(store.path(&model), b"a very wrong model").unwrap();
        assert!(matches!(
            store.checked(&model),
            Err(StoreError::Fingerprint(_))
        ));
        assert!(!store.is_present(&model));
        store.remove(&model).unwrap();
        assert!(Catalog::open(folder.path()).is_ok());
    }
}
