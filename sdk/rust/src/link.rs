//! JSON-RPC on the input and output of the program, one message per line.
use std::{
    collections::HashMap,
    sync::{Mutex, MutexGuard, PoisonError},
};

use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tokio::{
    io::AsyncWriteExt,
    process::ChildStdin,
    sync::{mpsc, oneshot},
};

use crate::Error;

/// A request that waits for its answer.
struct Waiting {
    sender: oneshot::Sender<Result<Value, Error>>,
    /// Runs before the answer is given, even if nobody waits for it any more.
    ended: Box<dyn FnOnce() + Send>,
}

impl Waiting {
    fn end(self, answer: Result<Value, Error>) {
        (self.ended)();
        let _ = self.sender.send(answer);
    }
}

pub(crate) fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `None` as soon as the link is cut: a new request then fails at once.
struct Open {
    out: mpsc::UnboundedSender<String>,
    waiting: HashMap<u64, Waiting>,
    count: u64,
}

pub(crate) struct Link(Mutex<Option<Open>>);

impl Link {
    pub(crate) fn new(mut input: ChildStdin) -> Self {
        let (out, mut lines) = mpsc::unbounded_channel::<String>();
        tokio::spawn(async move {
            while let Some(line) = lines.recv().await {
                if input.write_all(line.as_bytes()).await.is_err() || input.flush().await.is_err() {
                    break;
                }
            }
        });
        Self(Mutex::new(Some(Open {
            out,
            waiting: HashMap::new(),
            count: 0,
        })))
    }

    /// Closes the input of the program, and refuses the requests that wait.
    pub(crate) fn cut(&self) {
        // The lock is free again when the requests end.
        let open = lock(&self.0).take();
        for (_, request) in open.into_iter().flat_map(|open| open.waiting) {
            request.end(Err(Error::Closed));
        }
    }

    fn send(&self, message: &Value) {
        if let Some(open) = lock(&self.0).as_ref() {
            // A program that stopped: the requests that wait fail when its output ends.
            let _ = open.out.send(format!("{message}\n"));
        }
    }

    pub(crate) fn notify(&self, method: &str, params: Value) {
        self.send(&json!({ "jsonrpc": "2.0", "method": method, "params": params }));
    }

    pub(crate) fn answer(&self, id: Value, result: Value) {
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "result": result }));
    }

    pub(crate) fn refuse(&self, id: Value, code: i64, message: &str) {
        let error = json!({ "code": code, "message": message });
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "error": error }));
    }

    /// Sends now, and gives the answer later: a stop sent just after cannot arrive first.
    pub(crate) fn request<T: DeserializeOwned>(
        &self,
        method: &str,
        params: Value,
    ) -> impl Future<Output = Result<T, Error>> + Send + use<T> {
        self.request_then(method, params, Box::new(|| ()))
    }

    /// The same, with a function to run before the answer is given.
    pub(crate) fn request_then<T: DeserializeOwned>(
        &self,
        method: &str,
        params: Value,
        ended: Box<dyn FnOnce() + Send>,
    ) -> impl Future<Output = Result<T, Error>> + Send + use<T> {
        let (sender, answer) = oneshot::channel();
        let mut request = Some(Waiting { sender, ended });
        if let Some(open) = lock(&self.0).as_mut()
            && let Some(request) = request.take()
        {
            let id = open.count;
            open.count += 1;
            open.waiting.insert(id, request);
            let message = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
            let _ = open.out.send(format!("{message}\n"));
        }
        // Still here: there is no link any more.
        if let Some(request) = request {
            request.end(Err(Error::Closed));
        }
        async {
            let result = answer.await.map_err(|_| Error::Closed)??;
            serde_json::from_value(result).map_err(|error| Error::Program(error.to_string()))
        }
    }

    /// Gives the answer of the program to the request that waits for it.
    pub(crate) fn receive(&self, message: &mut Value) {
        let request = message
            .get("id")
            .and_then(Value::as_u64)
            .and_then(|id| lock(&self.0).as_mut()?.waiting.remove(&id));
        if let Some(request) = request {
            request.end(match message.get("error") {
                Some(error) => Err(Error::from_program(error)),
                None => Ok(crate::take(message, "result")),
            });
        }
    }
}
