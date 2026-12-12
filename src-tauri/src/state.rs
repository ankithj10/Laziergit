use gt_core::{AppError, AppResult};
use gt_git::runner::CommandLog;
use gt_git::{Askpass, Git, Repo};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, OnceLock};

/// One open repository. `op_lock` serializes mutating commands so they never race on
/// `index.lock`; this is the minimal form of the per-repo actor (ADR 6).
pub struct RepoHandle {
    pub repo: Repo,
    pub op_lock: Mutex<()>,
    _watcher: crate::watcher::RepoWatcher,
}

pub struct AppState {
    pub log: CommandLog,
    /// The portable data folder: settings files live here (see `portable`).
    pub data_dir: PathBuf,
    git: Mutex<Option<Git>>,
    repos: Mutex<HashMap<String, Arc<RepoHandle>>>,
    /// Set once at startup, before any command can run.
    askpass: OnceLock<Askpass>,
    /// Cancel flag of the network operation currently running per repository root.
    ops: Mutex<HashMap<String, Arc<AtomicBool>>>,
    /// Credential prompts waiting for the user, by id. `None` means the user cancelled.
    prompts: Mutex<HashMap<u32, Sender<Option<String>>>>,
}

impl AppState {
    pub fn new(data_dir: PathBuf) -> Self {
        AppState {
            log: CommandLog::default(),
            data_dir,
            git: Mutex::new(None),
            repos: Mutex::new(HashMap::new()),
            askpass: OnceLock::new(),
            ops: Mutex::new(HashMap::new()),
            prompts: Mutex::new(HashMap::new()),
        }
    }

    fn git(&self) -> AppResult<Git> {
        let mut slot = self.git.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(g) = slot.as_ref() {
            return Ok(g.clone());
        }
        let mut g = Git::new(None, self.log.clone())?;
        if let Some(a) = self.askpass.get() {
            g.set_askpass(a.clone());
        }
        *slot = Some(g.clone());
        Ok(g)
    }

    pub fn open(&self, app: &tauri::AppHandle, path: &Path) -> AppResult<Arc<RepoHandle>> {
        let repo = Repo::open(self.git()?, path)?;
        self.register(app, repo)
    }

    /// `git init` in `path`, then open it like any other repository.
    pub fn init(&self, app: &tauri::AppHandle, path: &Path) -> AppResult<Arc<RepoHandle>> {
        let repo = Repo::init(self.git()?, path)?;
        self.register(app, repo)
    }

    fn register(&self, app: &tauri::AppHandle, repo: Repo) -> AppResult<Arc<RepoHandle>> {
        let key = repo.root().display().to_string();
        let mut repos = self.repos.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(h) = repos.get(&key) {
            return Ok(h.clone());
        }
        let watcher = crate::watcher::RepoWatcher::start(app.clone(), key.clone(), repo.root(), &self.data_dir)?;
        let handle = Arc::new(RepoHandle {
            repo,
            op_lock: Mutex::new(()),
            _watcher: watcher,
        });
        repos.insert(key, handle.clone());
        Ok(handle)
    }

    /// Only repositories the user opened through `open_repo` are addressable by the frontend.
    pub fn get(&self, root: &str) -> AppResult<Arc<RepoHandle>> {
        self.repos
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(root)
            .cloned()
            .ok_or_else(|| AppError::InvalidArgument(format!("repository is not open: {root}")))
    }

    pub fn set_askpass(&self, a: Askpass) {
        let _ = self.askpass.set(a);
    }

    /// Register a cancellable operation for `root`; any earlier flag for it is replaced.
    pub fn begin_op(&self, root: &str) -> Arc<AtomicBool> {
        let flag = Arc::new(AtomicBool::new(false));
        self.ops
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(root.to_string(), flag.clone());
        flag
    }

    pub fn end_op(&self, root: &str) {
        self.ops.lock().unwrap_or_else(|e| e.into_inner()).remove(root);
    }

    pub fn cancel_op(&self, root: &str) {
        if let Some(f) = self.ops.lock().unwrap_or_else(|e| e.into_inner()).get(root) {
            f.store(true, std::sync::atomic::Ordering::SeqCst);
        }
    }

    pub fn add_prompt(&self, id: u32, tx: Sender<Option<String>>) {
        self.prompts.lock().unwrap_or_else(|e| e.into_inner()).insert(id, tx);
    }

    /// Deliver the user's answer. Unknown ids (already timed out or answered) are ignored.
    pub fn answer_prompt(&self, id: u32, answer: Option<String>) {
        if let Some(tx) = self.prompts.lock().unwrap_or_else(|e| e.into_inner()).remove(&id) {
            let _ = tx.send(answer);
        }
    }

    pub fn close(&self, root: &str) {
        self.repos.lock().unwrap_or_else(|e| e.into_inner()).remove(root);
    }
}
