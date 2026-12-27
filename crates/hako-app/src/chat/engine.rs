//! Runs a model in a process of its own: this same program, started with [`FLAG`]. A crash in
//! llama.cpp then can't take unsaved notes with it, and ending the process frees the memory.
//!
//! Both sides talk in lines of JSON over the child's standard input and output.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde::{Deserialize, Serialize};

use super::models::Family;
use super::prompt::{Prompt, Talk};

/// Makes the program run a model instead of the app: `hako --chat-engine <file> <context>`.
pub const FLAG: &str = "--chat-engine";

/// Models can run on this platform (see `Cargo.toml`).
pub const AVAILABLE: bool = cfg!(not(all(windows, target_arch = "aarch64")));

#[derive(Debug, Serialize, Deserialize)]
enum Request {
    Generate(Prompt),
    Cancel,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Reply {
    /// The model's file is being read; 0 to 1.
    Loading(f32),
    Ready,
    /// Going through the prompt; 0 to 1.
    Reading(f32),
    /// The next bit of the answer.
    Text(String),
    /// The answer has ended; `cut` when that's only because it got too long.
    End {
        cut: bool,
    },
    Failed(String),
}

/// Something that continues a conversation.
pub trait Generate {
    /// Passes on what happens until the answer ends. `on` returns false to stop early.
    fn generate(&mut self, talk: &Talk, on: &mut dyn FnMut(&Reply) -> bool) -> Result<(), String>;
}

/// The app's end of a running engine.
pub struct Engine {
    pub model: PathBuf,
    family: Family,
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}

impl Engine {
    /// Starts the process and waits until the model is loaded.
    pub fn start(
        model: &Path,
        family: Family,
        context: u32,
        on: &mut dyn FnMut(f32),
    ) -> Result<Engine, String> {
        let exe = match std::env::var_os("HAKO_ENGINE") {
            // Tests aren't the app themselves.
            Some(p) if cfg!(test) => PathBuf::from(p),
            _ => std::env::current_exe().map_err(|e| e.to_string())?,
        };
        let mut command = Command::new(exe);
        command
            .arg(FLAG)
            .arg(model)
            .arg(context.to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = command
            .spawn()
            .map_err(|e| format!("Couldn't start the model: {e}"))?;
        let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
            return Err("Couldn't start the model".to_owned());
        };
        let mut engine = Engine {
            model: model.to_path_buf(),
            family,
            child,
            input,
            output: BufReader::new(output),
        };
        loop {
            match engine.reply()? {
                Reply::Loading(f) => on(f),
                Reply::Ready => return Ok(engine),
                Reply::Failed(e) => return Err(e),
                _ => {}
            }
        }
    }

    fn send(&mut self, request: &Request) -> Result<(), String> {
        let line = serde_json::to_string(request).map_err(|e| e.to_string())?;
        writeln!(self.input, "{line}").map_err(|_| STOPPED.to_owned())
    }

    fn reply(&mut self) -> Result<Reply, String> {
        let mut line = String::new();
        match self.output.read_line(&mut line) {
            Ok(n) if n > 0 => serde_json::from_str(&line).map_err(|e| e.to_string()),
            _ => Err(STOPPED.to_owned()),
        }
    }

    /// The process is still there.
    pub fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
}

const STOPPED: &str = "The model stopped unexpectedly. This computer may not have enough free \
                       memory for it; try a smaller one.";

impl Generate for Engine {
    fn generate(&mut self, talk: &Talk, on: &mut dyn FnMut(&Reply) -> bool) -> Result<(), String> {
        let prompt = self.family.prompt(&talk.system, &talk.turns, talk.max);
        self.send(&Request::Generate(prompt))?;
        let mut stopping = false;
        loop {
            let reply = self.reply()?;
            match reply {
                Reply::End { .. } => {
                    on(&reply);
                    return Ok(());
                }
                Reply::Failed(e) => return Err(e),
                // Replies come at least once per batch, so a stop is noticed soon.
                _ if !stopping && !on(&reply) => {
                    stopping = true;
                    self.send(&Request::Cancel)?;
                }
                _ => {}
            }
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Ends the process at once. A normal exit would run llama.cpp's own cleanup, which aborts (and
/// leaves a crash report) while a model is loaded.
fn leave(code: i32) -> ! {
    unsafe extern "C" {
        fn _exit(code: i32) -> !;
    }
    // SAFETY: `_exit` only ends the process. Every reply was flushed when it was written.
    unsafe { _exit(code) }
}

/// Runs the engine if the program was started as one, and never returns then.
pub fn run_if_asked() {
    let mut args = std::env::args_os().skip(1);
    if args.next().is_none_or(|a| a != FLAG) {
        return;
    }
    let model = args.next().map(PathBuf::from);
    let context = args.next().and_then(|c| c.to_str()?.parse().ok());
    let (Some(model), Some(context)) = (model, context) else {
        leave(2);
    };
    if let Err(e) = serve::run(&model, context) {
        serve::tell(&Reply::Failed(e));
        leave(1);
    }
    leave(0);
}

#[cfg(all(windows, target_arch = "aarch64"))]
mod serve {
    use super::*;

    pub fn tell(_: &Reply) {}

    pub fn run(_: &Path, _: u32) -> Result<(), String> {
        Err("Models can't run on this platform".to_owned())
    }
}

/// The child's end.
#[cfg(not(all(windows, target_arch = "aarch64")))]
mod serve {
    use std::num::NonZeroU32;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc;

    use llama_cpp_2::context::LlamaContext;
    use llama_cpp_2::context::params::LlamaContextParams;
    use llama_cpp_2::llama_backend::LlamaBackend;
    use llama_cpp_2::llama_batch::LlamaBatch;
    use llama_cpp_2::model::LlamaModel;
    use llama_cpp_2::model::params::LlamaModelParams;
    use llama_cpp_2::sampling::LlamaSampler;
    use llama_cpp_2::token::LlamaToken;
    use llama_cpp_2::vocab::LlamaVocab;

    use super::super::prompt::Piece;
    use super::*;

    /// Tokens read at once.
    const BATCH: usize = 512;

    pub fn tell(reply: &Reply) {
        let mut out = std::io::stdout().lock();
        let line = serde_json::to_string(reply).unwrap_or_default();
        // Nobody is listening any more: the app is gone.
        if writeln!(out, "{line}").and_then(|()| out.flush()).is_err() {
            leave(0);
        }
    }

    fn load(backend: &LlamaBackend, path: &Path, gpu: bool) -> Result<LlamaModel, String> {
        // Everything on the GPU, if there is one.
        let layers = if gpu { 999 } else { 0 };
        let mut told = -1.0;
        let params = LlamaModelParams::default()
            .with_n_gpu_layers(layers)
            .with_progress_callback(move |f| {
                if f - told >= 0.02 {
                    told = f;
                    tell(&Reply::Loading(f));
                }
                true
            });
        LlamaModel::load_from_file(backend, path, &params).map_err(|_| {
            "Couldn't load the model. This computer may not have enough free memory for it."
                .to_owned()
        })
    }

    fn context<'a>(
        backend: &LlamaBackend,
        model: &'a LlamaModel,
        size: u32,
    ) -> Result<LlamaContext<'a>, String> {
        // Threads beyond the real cores only get in each other's way.
        let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
        let threads = (cores / 2).clamp(2, 16) as i32;
        let params = LlamaContextParams::default()
            .with_n_ctx(NonZeroU32::new(size))
            .with_n_batch(BATCH as u32)
            .with_n_threads(threads)
            .with_n_threads_batch(threads);
        model
            .new_context(backend, params)
            .map_err(|_| "There isn't enough free memory to run the model.".to_owned())
    }

    pub fn run(path: &Path, size: u32) -> Result<(), String> {
        // Requests are read on a thread of their own, so a cancel is seen while the model works.
        // The end of the input means the app has gone.
        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, requests) = mpsc::channel();
        let flag = cancel.clone();
        std::thread::spawn(move || {
            for line in std::io::stdin().lines().map_while(Result::ok) {
                match serde_json::from_str(&line) {
                    Ok(Request::Generate(p)) => {
                        let _ = tx.send(p);
                    }
                    Ok(Request::Cancel) => flag.store(true, Ordering::Relaxed),
                    Err(_) => {}
                }
            }
            leave(0);
        });

        let mut backend = LlamaBackend::init().map_err(|e| e.to_string())?;
        backend.void_logs();
        let on_gpu = backend.supports_gpu_offload();
        let first = load(&backend, path, on_gpu);
        // A GPU with too little memory: the processor is slower, but works.
        let model = if on_gpu { first.or_else(|_| load(&backend, path, false))? } else { first? };
        let mut session = Session {
            context: context(&backend, &model, size)?,
            vocab: model.vocab(),
            seen: Vec::new(),
        };
        tell(&Reply::Ready);
        for prompt in requests {
            match session.generate(&prompt, &cancel) {
                Ok(cut) => tell(&Reply::End { cut }),
                Err(e) => tell(&Reply::Failed(e)),
            }
            // A cancel belongs to the answer it came in for.
            cancel.store(false, Ordering::Relaxed);
        }
        Ok(())
    }

    struct Session<'a> {
        context: LlamaContext<'a>,
        vocab: LlamaVocab<'a>,
        /// The tokens the context holds, so a longer conversation only has to read what's new.
        seen: Vec<LlamaToken>,
    }

    impl Session<'_> {
        fn tokens(&self, pieces: &[Piece]) -> Vec<LlamaToken> {
            let piece = |p: &Piece| match p {
                Piece::Marker(s) => self.vocab.tokenize(s.as_bytes(), false, true),
                Piece::Text(s) => self.vocab.tokenize(s.as_bytes(), false, false),
            };
            pieces.iter().flat_map(piece).collect()
        }

        /// The prompt's tokens, without the oldest turns when there are too many.
        fn fit(&self, prompt: &Prompt) -> Result<Vec<LlamaToken>, String> {
            let mut out = Vec::new();
            if self.vocab.should_add_bos() {
                out.push(self.vocab.bos());
            }
            out.extend(self.tokens(&prompt.head));
            let room = (self.context.n_ctx() as usize).saturating_sub(prompt.max + out.len());
            let turns: Vec<_> = prompt.turns.iter().map(|t| self.tokens(t)).collect();
            let from = first_that_fits(&turns.iter().map(Vec::len).collect::<Vec<_>>(), room)
                .ok_or("That's too long for this model. Try a shorter question.")?;
            out.extend(turns.into_iter().skip(from).flatten());
            Ok(out)
        }

        fn decode(&mut self, tokens: &[LlamaToken]) -> Result<(), String> {
            let mut batch = LlamaBatch::new(tokens.len(), 1);
            for (i, t) in tokens.iter().enumerate() {
                let at = (self.seen.len() + i) as i32;
                batch
                    .add(*t, at, &[0], i + 1 == tokens.len())
                    .map_err(|e| e.to_string())?;
            }
            if let Err(e) = self.context.decode(&mut batch) {
                self.forget();
                return Err(format!("The model failed: {e}"));
            }
            self.seen.extend_from_slice(tokens);
            Ok(())
        }

        fn forget(&mut self) {
            self.context.clear_kv_cache();
            self.seen.clear();
        }

        /// Drops what the context holds beyond its first `keep` tokens. Some models can't take
        /// back single tokens; those start over.
        fn rewind(&mut self, keep: usize) {
            if keep == self.seen.len() {
                return;
            }
            let from = Some(keep as u32);
            if keep > 0
                && matches!(
                    self.context.clear_kv_cache_seq(Some(0), from, None),
                    Ok(true)
                )
            {
                self.seen.truncate(keep);
            } else {
                self.forget();
            }
        }

        /// Whether the answer was cut off for being too long.
        fn generate(&mut self, prompt: &Prompt, cancel: &AtomicBool) -> Result<bool, String> {
            let tokens = self.fit(prompt)?;
            let same = self.seen.iter().zip(&tokens).take_while(|(a, b)| a == b);
            // The last token is always read again: the answer starts from its result.
            self.rewind(same.count().min(tokens.len().saturating_sub(1)));
            let start = self.seen.len();
            for part in tokens[start..].chunks(BATCH) {
                if cancel.load(Ordering::Relaxed) {
                    return Ok(false);
                }
                let done = self.seen.len() - start;
                tell(&Reply::Reading(
                    done as f32 / (tokens.len() - start).max(1) as f32,
                ));
                self.decode(part)?;
            }
            // Answers about notes should stick to them, so not much is left to chance.
            let mut sampler = LlamaSampler::chain_simple([
                LlamaSampler::top_k(40),
                LlamaSampler::top_p(0.9, 1),
                LlamaSampler::temp(0.3),
                LlamaSampler::dist(7),
            ]);
            let mut pending = Vec::new();
            for _ in 0..prompt.max {
                if cancel.load(Ordering::Relaxed) {
                    return Ok(false);
                }
                // Accepts the token too.
                let token = sampler.sample(&self.context, -1);
                if self.vocab.is_eog(token) {
                    return Ok(false);
                }
                pending.extend(self.vocab.token_to_piece(token, true, None));
                let text = take_text(&mut pending);
                if !text.is_empty() {
                    tell(&Reply::Text(text));
                }
                self.decode(&[token])?;
            }
            Ok(true)
        }
    }

    /// The first of the turns to keep so that they fit in `room`; `None` when not even the last does.
    pub(super) fn first_that_fits(lengths: &[usize], room: usize) -> Option<usize> {
        let mut total = 0;
        let mut from = lengths.len();
        while from > 0 && total + lengths[from - 1] <= room {
            from -= 1;
            total += lengths[from];
        }
        (from < lengths.len()).then_some(from)
    }

    /// Takes the complete characters out of `bytes`: a token can end in the middle of one.
    pub(super) fn take_text(bytes: &mut Vec<u8>) -> String {
        let end = match std::str::from_utf8(bytes) {
            Ok(_) => bytes.len(),
            // Cut off at the end: the rest comes with the next token.
            Err(e) if e.error_len().is_none() => e.valid_up_to(),
            Err(_) => bytes.len(),
        };
        let rest = bytes.split_off(end);
        String::from_utf8_lossy(&std::mem::replace(bytes, rest)).into_owned()
    }
}

#[cfg(all(test, not(all(windows, target_arch = "aarch64"))))]
mod tests {
    use super::serve::{first_that_fits, take_text};
    use super::*;

    #[test]
    fn the_oldest_turns_are_left_out() {
        assert_eq!(first_that_fits(&[5, 5, 5], 20), Some(0));
        assert_eq!(first_that_fits(&[5, 5, 5], 11), Some(1));
        assert_eq!(first_that_fits(&[1, 9, 5], 6), Some(2));
        assert_eq!(first_that_fits(&[5, 50], 20), None);
        assert_eq!(first_that_fits(&[], 20), None);
    }

    #[test]
    fn characters_split_over_tokens_are_put_together() {
        let bytes = "aé🎉".as_bytes();
        let mut pending = Vec::new();
        let mut out = String::new();
        for b in bytes {
            pending.push(*b);
            out += &take_text(&mut pending);
            assert!(!out.contains('\u{fffd}'));
        }
        assert_eq!(out, "aé🎉");
        assert_eq!(take_text(&mut vec![b'a', 0xff, b'b']), "a\u{fffd}b");
    }

    #[test]
    fn messages_survive_the_pipe() {
        let r = Reply::Text("a\n\"b\"".into());
        let line = serde_json::to_string(&r).unwrap();
        assert!(!line.contains('\n'), "one message per line");
        assert_eq!(serde_json::from_str::<Reply>(&line).unwrap(), r);
    }
}
