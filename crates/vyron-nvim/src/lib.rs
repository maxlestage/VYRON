//! Neovim inside VYRON.
//!
//! VYRON runs a real Neovim (`nvim --embed`) and draws its screen, the way
//! Neovide does: the configuration (`init.lua`, `init.vim`), the plugins,
//! the colorschemes and the mappings of the user are those of their own
//! Neovim, shared with Neovide and the terminal, with nothing to convert.
//! `$NVIM_APPNAME` picks another configuration, as in Neovim.
//!
//! - [`rpc`]: MessagePack-RPC over the pipes of the process.
//! - [`screen`]: the screen, from the `ext_linegrid` redraw events.
//! - [`locate`]: where `nvim` is, and what Neovide's `config.toml` says.
//!
//! Configurations written for Neovide work as they are: VYRON sets
//! `g:neovide` (when asked) and `g:vyron` before the configuration is read,
//! and follows the `g:neovide_*` variables it knows.

pub mod locate;
pub mod rpc;
pub mod screen;

use rmpv::Value;
use rpc::{Answer, Client, Incoming};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::Receiver;

pub use locate::{NeovideConfig, find_program, neovide_config_file};
pub use screen::{CursorShape, Mode, Rgb, Screen, Style, Underline};

/// How to start Neovim.
#[derive(Debug, Clone, Default)]
pub struct Config {
    /// The program; see [`find_program`].
    pub program: PathBuf,
    /// Arguments added after `--embed`.
    pub args: Vec<String>,
    /// The working folder: the project.
    pub cwd: Option<PathBuf>,
    /// Files to open.
    pub files: Vec<PathBuf>,
    /// Sets `g:neovide`, for configurations written for Neovide.
    pub neovide: bool,
    /// The first size of the screen: columns and rows.
    pub size: (usize, usize),
}

/// Why Neovim could not start.
#[derive(Debug)]
pub enum StartError {
    /// No Neovim was found.
    NotFound,
    /// The program could not be run.
    Spawn(PathBuf, std::io::Error),
}

impl std::fmt::Display for StartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StartError::NotFound => f.write_str("nvim was not found"),
            StartError::Spawn(p, e) => write!(f, "{}: {e}", p.display()),
        }
    }
}

impl std::error::Error for StartError {}

/// Follows the `g:neovide_*` variables of the configuration: all of them once
/// it is read (and at each colorscheme or option change), then each change
/// (a watcher does not see `vim.g` assignments in every version).
const WATCH: &str = r#"
local src = [[
function! VyronWatch(dict, key, change) abort
  call rpcnotify(0, 'vyron_var', a:key, get(a:change, 'new', v:null))
endfunction
call dictwatcheradd(g:, 'neovide_*', 'VyronWatch')
function! VyronVars() abort
  call rpcnotify(0, 'vyron_vars', filter(copy(g:), 'v:key =~# "^neovide_"'))
endfunction
augroup vyron
  autocmd!
  autocmd VimEnter,ColorScheme,OptionSet * call VyronVars()
  autocmd BufEnter * call rpcnotify(0, 'vyron_buf', &buftype ==# '' ? expand('<afile>:p') : '')
augroup END
]]
if vim.api.nvim_exec2 then vim.api.nvim_exec2(src, {}) else vim.api.nvim_exec(src, false) end
"#;

/// A mouse button, for [`Neovim::mouse`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseButton {
    /// The left button.
    Left,
    /// The right button.
    Right,
    /// The middle button.
    Middle,
    /// The wheel.
    Wheel,
}

/// A running Neovim.
pub struct Neovim {
    child: Child,
    client: Client,
    incoming: Receiver<Incoming>,
    screen: Screen,
    vars: HashMap<String, Value>,
    program: PathBuf,
    version: Option<String>,
    asked_version: Option<Receiver<Answer>>,
    attached: Option<Receiver<Answer>>,
    error: Option<String>,
    current: Option<PathBuf>,
    exited: bool,
    size: (usize, usize),
}

impl std::fmt::Debug for Neovim {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Neovim")
            .field("program", &self.program)
            .field("version", &self.version)
            .field("exited", &self.exited)
            .finish_non_exhaustive()
    }
}

impl Neovim {
    /// Starts Neovim and attaches to its screen. `wake` is called, from
    /// another thread, when there is something new to draw.
    pub fn start(config: Config, wake: impl Fn() + Send + 'static) -> Result<Neovim, StartError> {
        let mut command = Command::new(&config.program);
        command
            .arg("--embed")
            .args(&config.args)
            .args(&config.files)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        if let Some(cwd) = &config.cwd {
            command.current_dir(cwd);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // No console window.
            command.creation_flags(0x0800_0000);
        }
        let mut child = command
            .spawn()
            .map_err(|e| StartError::Spawn(config.program.clone(), e))?;
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            let _ = child.kill();
            return Err(StartError::Spawn(
                config.program,
                std::io::Error::other("no pipes"),
            ));
        };
        let (client, incoming) = Client::connect(stdout, stdin, wake);
        let version = Value::Map(vec![
            ("major".into(), 0.into()),
            ("minor".into(), 1.into()),
            ("patch".into(), 0.into()),
        ]);
        client.notify(
            "nvim_set_client_info",
            vec![
                "vyron".into(),
                version,
                "ui".into(),
                Value::Map(vec![]),
                Value::Map(vec![(
                    "website".into(),
                    "https://maxlestage.github.io/VYRON/".into(),
                )]),
            ],
        );
        // Before the configuration is read: Neovim waits for the screen to
        // be attached before it reads its startup files.
        client.notify("nvim_set_var", vec!["vyron".into(), true.into()]);
        if config.neovide {
            client.notify("nvim_set_var", vec!["neovide".into(), true.into()]);
        }
        // Before 0.11, `rpcnotify(0, …)` only reaches the channels that subscribed.
        for event in ["vyron_var", "vyron_vars", "vyron_buf"] {
            client.notify("nvim_subscribe", vec![event.into()]);
        }
        client.notify("nvim_exec_lua", vec![WATCH.into(), Value::Array(vec![])]);
        let (cols, rows) = (config.size.0.max(10), config.size.1.max(3));
        let attached = client.request(
            "nvim_ui_attach",
            vec![
                (cols as u64).into(),
                (rows as u64).into(),
                Value::Map(vec![
                    ("rgb".into(), true.into()),
                    ("ext_linegrid".into(), true.into()),
                ]),
            ],
        );
        let asked_version = client.request(
            "nvim_exec_lua",
            vec![
                "local v = vim.version() return v.major .. '.' .. v.minor .. '.' .. v.patch".into(),
                Value::Array(vec![]),
            ],
        );
        Ok(Neovim {
            child,
            client,
            incoming,
            screen: Screen::default(),
            vars: HashMap::new(),
            program: config.program,
            version: None,
            asked_version: Some(asked_version),
            attached: Some(attached),
            error: None,
            current: None,
            exited: false,
            size: (cols, rows),
        })
    }

    /// Takes what Neovim sent. Returns whether the screen changed.
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        while let Ok(incoming) = self.incoming.try_recv() {
            match incoming {
                Incoming::Redraw(events) => {
                    self.screen.apply(&events);
                    changed = true;
                }
                Incoming::Notification(method, args) => {
                    if method == "vyron_var"
                        && let Some(name) = args.first().and_then(Value::as_str)
                    {
                        match args.get(1) {
                            Some(Value::Nil) | None => self.vars.remove(name),
                            Some(v) => self.vars.insert(name.to_owned(), v.clone()),
                        };
                        changed = true;
                    } else if method == "vyron_buf" {
                        self.current = args
                            .first()
                            .and_then(Value::as_str)
                            .filter(|p| !p.is_empty())
                            .map(PathBuf::from);
                        changed = true;
                    } else if method == "vyron_vars"
                        && let Some(map) = args.first().and_then(Value::as_map)
                    {
                        self.vars = map
                            .iter()
                            .filter_map(|(k, v)| Some((k.as_str()?.to_owned(), v.clone())))
                            .collect();
                        changed = true;
                    }
                }
                Incoming::Closed => {
                    self.exited = true;
                    changed = true;
                }
            }
        }
        if let Some(rx) = &self.attached
            && let Ok(answer) = rx.try_recv()
        {
            if let Err(e) = answer {
                self.error = Some(describe(&e));
            }
            self.attached = None;
        }
        if let Some(rx) = &self.asked_version
            && let Ok(answer) = rx.try_recv()
        {
            self.version = answer.ok().and_then(|v| v.as_str().map(String::from));
            self.asked_version = None;
            changed = true;
        }
        changed
    }

    /// The screen, as of the last flush.
    pub fn screen(&self) -> &Screen {
        &self.screen
    }

    /// The program that runs.
    pub fn program(&self) -> &Path {
        &self.program
    }

    /// The version of Neovim, `0.11.2`, once known.
    pub fn version(&self) -> Option<&str> {
        self.version.as_deref()
    }

    /// A problem Neovim reported when the screen was attached.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Whether Neovim has exited (`:qa`).
    pub fn exited(&mut self) -> bool {
        if !self.exited && matches!(self.child.try_wait(), Ok(Some(_))) {
            self.poll();
            self.exited = true;
        }
        self.exited
    }

    /// The file of the current buffer, if it is a file.
    pub fn current_file(&self) -> Option<&Path> {
        self.current.as_deref()
    }

    /// A `g:neovide_*` variable of the configuration.
    pub fn var(&self, name: &str) -> Option<&Value> {
        self.vars.get(name)
    }

    /// A `g:neovide_*` variable, as a number.
    pub fn var_f32(&self, name: &str) -> Option<f32> {
        let v = self.vars.get(name)?;
        v.as_f64()
            .or_else(|| v.as_i64().map(|i| i as f64))
            .map(|f| f as f32)
    }

    /// A `g:neovide_*` variable, as a yes or no (`v:true`, `1`).
    pub fn var_bool(&self, name: &str) -> Option<bool> {
        let v = self.vars.get(name)?;
        v.as_bool().or_else(|| v.as_i64().map(|i| i != 0))
    }

    /// Types keys, in Neovim's notation: `ihello<Esc>`, `<C-w>v`.
    pub fn input(&self, keys: &str) {
        if !keys.is_empty() {
            self.client.notify("nvim_input", vec![keys.into()]);
        }
    }

    /// Pastes text, as a whole (`:help nvim_paste`).
    pub fn paste(&self, text: &str) {
        self.client
            .notify("nvim_paste", vec![text.into(), true.into(), (-1).into()]);
    }

    /// A mouse event: `action` is `press`, `drag` or `release` for a
    /// button, `up`, `down`, `left` or `right` for the wheel; `modifiers`
    /// is like `"C"`, `"S"`, `"A"` or `"CS"`.
    pub fn mouse(
        &self,
        button: MouseButton,
        action: &str,
        modifiers: &str,
        row: usize,
        col: usize,
    ) {
        let button = match button {
            MouseButton::Left => "left",
            MouseButton::Right => "right",
            MouseButton::Middle => "middle",
            MouseButton::Wheel => "wheel",
        };
        self.client.notify(
            "nvim_input_mouse",
            vec![
                button.into(),
                action.into(),
                modifiers.into(),
                0.into(),
                (row as u64).into(),
                (col as u64).into(),
            ],
        );
    }

    /// Asks for another size of the screen, in columns and rows.
    pub fn resize(&mut self, cols: usize, rows: usize) {
        let (cols, rows) = (cols.max(10), rows.max(3));
        if (cols, rows) != self.size {
            self.size = (cols, rows);
            self.client.notify(
                "nvim_ui_try_resize",
                vec![(cols as u64).into(), (rows as u64).into()],
            );
        }
    }

    /// The size asked for.
    pub fn size(&self) -> (usize, usize) {
        self.size
    }

    /// Opens a file in the current window, as `:edit` does.
    pub fn open(&self, path: &Path) {
        let lua = "vim.cmd.edit(vim.fn.fnameescape(...))";
        self.client.notify(
            "nvim_exec_lua",
            vec![
                lua.into(),
                Value::Array(vec![path.to_string_lossy().as_ref().into()]),
            ],
        );
    }

    /// Changes the working folder, as `:cd` does.
    pub fn cd(&self, dir: &Path) {
        let lua = "vim.cmd.cd(vim.fn.fnameescape(...))";
        self.client.notify(
            "nvim_exec_lua",
            vec![
                lua.into(),
                Value::Array(vec![dir.to_string_lossy().as_ref().into()]),
            ],
        );
    }

    /// Runs Lua and waits for its result, a second at most (for tests).
    pub fn lua(&self, code: &str) -> Answer {
        self.client
            .request("nvim_exec_lua", vec![code.into(), Value::Array(vec![])])
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap_or_else(|_| Err("no answer".into()))
    }

    /// Asks Neovim to quit, as closing Neovide's window does: Neovim asks
    /// what to do with the buffers that are not saved.
    pub fn quit(&self) {
        self.input("<C-\\><C-n>:confirm qa<CR>");
    }
}

impl Drop for Neovim {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            self.client.notify("nvim_command", vec!["qa!".into()]);
            std::thread::sleep(std::time::Duration::from_millis(50));
            let _ = self.child.kill();
        }
        let _ = self.child.wait();
    }
}

fn describe(e: &Value) -> String {
    match e {
        Value::Array(a) => a
            .get(1)
            .and_then(Value::as_str)
            .unwrap_or("error")
            .to_owned(),
        Value::String(s) => s.as_str().unwrap_or("error").to_owned(),
        other => other.to_string(),
    }
}
