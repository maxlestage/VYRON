//! Neovim inside VYRON.
//!
//! VYRON runs a real Neovim (`nvim --embed`) and draws its screen, the way
//! Neovide does: the configuration (`init.lua`, `init.vim`), the plugins,
//! the colorschemes and the mappings of the user are those of their own
//! Neovim, shared with Neovide and the terminal, with nothing to convert.
//! `$NVIM_APPNAME` picks another configuration, as in Neovim.
//!
//! - [`rpc`]: MessagePack-RPC over the pipes of the process.
//! - [`screen`]: the screen, window by window (`ext_multigrid`), so that
//!   each window scrolls smoothly and floating windows come above, with a
//!   shadow, as in Neovide.
//! - [`locate`]: where `nvim` is, and what Neovide's `config.toml` says.
//!
//! Configurations written for Neovide work as they are: VYRON sets
//! `g:neovide` (when asked) and `g:vyron` before the configuration is read,
//! and follows the `g:neovide_*` variables it knows. The plugins get a
//! clipboard (`"+y`, `unnamedplus`) without `xclip` or `pbcopy`, as in
//! Neovide, and the `FocusGained` and `FocusLost` events.

pub mod locate;
pub mod rpc;
pub mod screen;

use rmpv::Value;
use rpc::{Answer, Client, Incoming};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::Receiver;

pub use locate::{NeovideConfig, expand_home, find_program, neovide_config_file};
pub use rpc::Handler;
pub use screen::{
    Anchor, Cell, CursorShape, Grid, Layer, LayerKind, Mode, Placement, ROOT, Rgb, Screen, Scroll,
    Style, Underline, Viewport, parse_guifont,
};
use std::sync::{Arc, Mutex};

/// The clipboard of the computer, for the plugins of Neovim.
pub trait Clipboard: Send {
    /// Its text, if it has some.
    fn get(&mut self) -> Option<String>;
    /// Puts text in it.
    fn set(&mut self, text: &str);
}

/// A clipboard in memory: when the computer has none (and for tests).
#[derive(Debug, Clone, Default)]
pub struct MemoryClipboard(pub Arc<Mutex<String>>);

impl Clipboard for MemoryClipboard {
    fn get(&mut self) -> Option<String> {
        Some(self.0.lock().unwrap_or_else(|e| e.into_inner()).clone())
    }

    fn set(&mut self, text: &str) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = text.to_owned();
    }
}

/// How to start Neovim.
#[derive(Default)]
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
    /// `$NVIM_APPNAME`: another configuration (`~/.config/<name>`).
    pub appname: Option<String>,
    /// The clipboard given to the plugins; none: Neovim's own providers.
    pub clipboard: Option<Box<dyn Clipboard>>,
    /// A Neovim already running elsewhere, as `neovide --server`: an address
    /// `host:port`, or the path of a socket (`nvim --listen`).
    pub server: Option<String>,
    /// Runs Neovim inside WSL, as `neovide --wsl` (Windows).
    pub wsl: bool,
    /// The `config.toml` of Neovide, for `:NeovideConfig`.
    pub neovide_config: Option<PathBuf>,
    /// More environment variables for Neovim.
    pub env: Vec<(String, String)>,
}

impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Config")
            .field("program", &self.program)
            .field("args", &self.args)
            .field("cwd", &self.cwd)
            .field("files", &self.files)
            .field("neovide", &self.neovide)
            .field("size", &self.size)
            .field("appname", &self.appname)
            .field("clipboard", &self.clipboard.is_some())
            .field("server", &self.server)
            .field("wsl", &self.wsl)
            .field("neovide_config", &self.neovide_config)
            .field("env", &self.env)
            .finish()
    }
}

/// Why Neovim could not start.
#[derive(Debug)]
pub enum StartError {
    /// No Neovim was found.
    NotFound,
    /// The program could not be run.
    Spawn(PathBuf, std::io::Error),
    /// No Neovim answers at this address.
    Connect(String, std::io::Error),
}

impl std::fmt::Display for StartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StartError::NotFound => f.write_str("nvim was not found"),
            StartError::Spawn(p, e) => write!(f, "{}: {e}", p.display()),
            StartError::Connect(a, e) => write!(f, "{a}: {e}"),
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
  autocmd BufEnter,BufReadPost,BufNewFile,BufFilePost * call VyronFiles()
  " The buffer is still there while these run.
  autocmd BufUnload,BufDelete,BufWipeout * call timer_start(0, 'VyronFiles')
augroup END
function! VyronFiles(...) abort
  let l:files = filter(getbufinfo({'bufloaded': 1}),
    \ {_, b -> b.name !=# '' && getbufvar(b.bufnr, '&buftype') ==# ''})
  call rpcnotify(0, 'vyron_files', map(l:files, {_, b -> fnamemodify(b.name, ':p')}))
endfunction
call VyronFiles()
]]
if vim.api.nvim_exec2 then vim.api.nvim_exec2(src, {}) else vim.api.nvim_exec(src, false) end
"#;

/// The clipboard of the computer for `"+` and `"*`, through VYRON, unless
/// the configuration chooses another one (it is read after this).
const CLIPBOARD: &str = r#"
local chan = ...
local function copy(reg)
  return function(lines, regtype) vim.rpcrequest(chan, 'vyron_clipboard_set', reg, lines, regtype) end
end
local function paste(reg)
  return function() return vim.rpcrequest(chan, 'vyron_clipboard_get', reg) end
end
vim.g.clipboard = {
  name = 'VYRON',
  copy = { ['+'] = copy('+'), ['*'] = copy('*') },
  paste = { ['+'] = paste('+'), ['*'] = paste('*') },
  cache_enabled = 0,
}
"#;

/// The text of a register (`:help setreg()`): lines, and their kind.
/// Neovim ends the lines of a whole-line copy with an empty one.
pub fn register_text(lines: &[String], regtype: &str) -> String {
    if regtype.starts_with('V') {
        let lines = match lines.split_last() {
            Some((last, rest)) if last.is_empty() => rest,
            _ => lines,
        };
        let mut text = lines.join("\n");
        text.push('\n');
        text
    } else {
        lines.join("\n")
    }
}

/// Text as a register: lines, and `V` when it ends with a line break.
pub fn text_register(text: &str) -> (Vec<String>, &'static str) {
    let text = text.replace("\r\n", "\n");
    match text.strip_suffix('\n') {
        Some(body) => (body.split('\n').map(String::from).collect(), "V"),
        None => (text.split('\n').map(String::from).collect(), "v"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registers_and_the_clipboard() {
        let lines = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(register_text(&lines(&["a", "b", ""]), "V"), "a\nb\n");
        assert_eq!(register_text(&lines(&["a", "b"]), "V"), "a\nb\n");
        assert_eq!(register_text(&lines(&["a", "b"]), "v"), "a\nb");
        assert_eq!(text_register("a\r\nb\n"), (lines(&["a", "b"]), "V"));
        assert_eq!(text_register("word"), (lines(&["word"]), "v"));
        assert_eq!(text_register(""), (lines(&[""]), "v"));
    }

    #[test]
    fn windows_paths_inside_wsl() {
        assert_eq!(
            wsl_path(Path::new(r"C:\Users\me\a.rs")),
            "/mnt/c/Users/me/a.rs"
        );
        assert_eq!(wsl_path(Path::new("/home/me/a.rs")), "/home/me/a.rs");
        // And back.
        for (inside, outside) in [
            ("/mnt/c/Users/me/a.rs", r"C:\Users\me\a.rs"),
            ("/home/me/a.rs", "/home/me/a.rs"),
            ("/mnt/wsl/a.rs", "/mnt/wsl/a.rs"),
        ] {
            assert_eq!(from_wsl(inside), PathBuf::from(outside));
        }
    }
}

fn handler(mut clipboard: Option<Box<dyn Clipboard>>) -> Handler {
    Box::new(move |method, args| match method {
        "vyron_clipboard_set" => {
            let lines: Vec<String> = args
                .get(1)
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .map(|l| l.as_str().unwrap_or_default().to_owned())
                        .collect()
                })
                .unwrap_or_default();
            let regtype = args.get(2).and_then(Value::as_str).unwrap_or("v");
            if let Some(c) = &mut clipboard {
                c.set(&register_text(&lines, regtype));
            }
            Ok(Value::Nil)
        }
        "vyron_clipboard_get" => {
            let text = clipboard.as_mut().and_then(|c| c.get()).unwrap_or_default();
            let (lines, regtype) = text_register(&text);
            Ok(Value::Array(vec![
                Value::Array(lines.into_iter().map(Value::from).collect()),
                regtype.into(),
            ]))
        }
        other => Err(Value::from(format!("VYRON has no method {other}"))),
    })
}

/// The `PATH` of the login shell: a program started from the Dock does not
/// get the one of the terminal, and the plugins need it (git, language
/// servers…). macOS only, as Neovide does; at most two seconds.
fn login_path() -> Option<std::ffi::OsString> {
    if !cfg!(target_os = "macos") || std::env::var_os("TERM").is_some() {
        return None;
    }
    let shell = std::env::var("SHELL").ok().filter(|s| !s.is_empty())?;
    let mut child = Command::new(shell)
        .args(["-l", "-c", "printf %s \"$PATH\""])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let start = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if start.elapsed() < std::time::Duration::from_secs(2) => {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let mut out = String::new();
    std::io::Read::read_to_string(&mut child.stdout.take()?, &mut out).ok()?;
    let out = out.trim();
    (!out.is_empty()).then(|| out.into())
}

/// What the configuration asks of the window, through the API of Neovide
/// (`rpcnotify(g:neovide_channel_id, 'neovide.quit')`…).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowRequest {
    /// `neovide.quit`: close the window.
    Quit,
    /// `neovide.focus_window`, `:NeovideFocus`: bring the window to the front.
    Focus,
}

/// Leaves a folder that is about to go.
const LEAVE: &str = r#"
local folder, to = ...
local real = (vim.uv or vim.loop).fs_realpath
local plain = function(path) return (path:gsub('\\', '/')) end
folder = plain(real(folder) or folder)
local cwd = vim.fn.getcwd()
cwd = plain(real(cwd) or cwd)
if cwd == folder or cwd:sub(1, #folder + 1) == folder .. '/' then
  vim.cmd('cd ' .. vim.fn.fnameescape(to))
end
"#;

/// Leaves the buffers of a file when nothing was typed in them, and says
/// whether one with changes stays. One with a text goes too if `read`: it only
/// has what the disk has. Its folder is compared as the disk has it: Neovim may
/// have come by a link, such as the temporary folder of macOS.
const LEAVE_BUFFERS: &str = r#"
local file, read = ...
local real = (vim.uv or vim.loop).fs_realpath
local place = function(path)
  local dir = vim.fn.fnamemodify(path, ':p:h')
  local at = (real(dir) or dir) .. '/' .. vim.fn.fnamemodify(path, ':t')
  return (at:gsub('\\', '/'))
end
local stays, there = false, place(file)
for _, b in ipairs(vim.api.nvim_list_bufs()) do
  local name = vim.api.nvim_buf_get_name(b)
  if name ~= '' and place(name) == there then
    local lines = vim.api.nvim_buf_get_lines(b, 0, 2, false)
    local empty = #lines < 2 and (lines[1] or '') == ''
    if vim.api.nvim_buf_get_option(b, 'modified') or not (read or empty) then
      stays = true
    else
      pcall(vim.api.nvim_buf_delete, b, {})
    end
  end
end
vim.rpcnotify(0, 'vyron_left', file, stays)
"#;

/// Commands of Neovide, for configurations that use them.
const NEOVIDE_COMMANDS: &str = r#"
local chan, config = ...
vim.api.nvim_create_user_command('NeovideFocus', function()
  vim.rpcnotify(chan, 'neovide.focus_window')
end, { desc = 'Bring the window to the front' })
if config ~= '' then
  vim.api.nvim_create_user_command('NeovideConfig', function()
    vim.cmd.edit(vim.fn.fnameescape(config))
  end, { desc = "Edit Neovide's config.toml" })
end
"#;

/// The names of the changed buffers whose file is under a folder, each path
/// as the disk has it: a link may lead there.
const UNSAVED: &str = r#"
local folder, write = ...
local real = (vim.uv or vim.loop).fs_realpath
local plain = function(path) return (path:gsub('\\', '/')) end
folder = plain(real(folder) or folder)
local left = {}
for _, b in ipairs(vim.api.nvim_list_bufs()) do
  local name = vim.api.nvim_buf_get_name(b)
  local file = vim.api.nvim_buf_get_option(b, 'buftype') == ''
  if name ~= '' and file and vim.api.nvim_buf_get_option(b, 'modified') then
    local dir = vim.fn.fnamemodify(name, ':p:h')
    dir = plain(real(dir) or dir)
    if dir == folder or dir:sub(1, #folder + 1) == folder .. '/' then
      if write then
        pcall(vim.api.nvim_buf_call, b, function() vim.cmd('silent write') end)
      end
      if vim.api.nvim_buf_get_option(b, 'modified') then
        left[#left + 1] = vim.fn.fnamemodify(name, ':t')
      end
    end
  end
end
return left
"#;

/// The answer of [`Neovim::unsaved`], once it comes.
pub struct Unsaved(Receiver<Answer>);

impl Unsaved {
    /// Waits for it; none when Neovim did not answer in time.
    pub fn wait(self, within: std::time::Duration) -> Option<Vec<String>> {
        let answer = self.0.recv_timeout(within).ok()?.ok()?;
        let names = answer.as_array().map(Vec::as_slice).unwrap_or_default();
        Some(
            names
                .iter()
                .filter_map(|n| n.as_str().map(str::to_owned))
                .collect(),
        )
    }
}

/// A path of Windows as WSL sees it: `C:\a\b` → `/mnt/c/a/b`.
pub fn wsl_path(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (Some(drive), Some(':')) if drive.is_ascii_alphabetic() => {
            format!("/mnt/{}{}", drive.to_ascii_lowercase(), chars.as_str())
        }
        _ => text,
    }
}

/// The other way: `/mnt/c/a/b` → `C:\a\b`. What is of Linux stays so.
fn from_wsl(path: &str) -> PathBuf {
    let inside = path.strip_prefix("/mnt/").and_then(|rest| {
        let mut chars = rest.chars();
        let drive = chars.next().filter(char::is_ascii_alphabetic)?;
        let rest = chars.as_str();
        (rest.is_empty() || rest.starts_with('/')).then_some((drive, rest))
    });
    match inside {
        Some((drive, rest)) => {
            let rest = rest.replace('/', "\\");
            format!("{}:{rest}", drive.to_ascii_uppercase()).into()
        }
        None => PathBuf::from(path),
    }
}

type Pipes = (
    Box<dyn std::io::Read + Send>,
    Box<dyn std::io::Write + Send>,
);

/// Connects to a Neovim started with `--listen`: a socket path (Linux,
/// macOS) or `host:port`.
fn connect(address: &str) -> std::io::Result<Pipes> {
    #[cfg(unix)]
    {
        if address.starts_with(['/', '~', '.']) {
            let stream = std::os::unix::net::UnixStream::connect(expand_home(address))?;
            return Ok((Box::new(stream.try_clone()?), Box::new(stream)));
        }
    }
    let stream = std::net::TcpStream::connect(address)?;
    stream.set_nodelay(true)?;
    Ok((Box::new(stream.try_clone()?), Box::new(stream)))
}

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
    /// No button: the pointer moves (`'mousemoveevent'`).
    Move,
}

/// A running Neovim.
pub struct Neovim {
    /// None when connected to a Neovim running elsewhere.
    child: Option<Child>,
    wsl: bool,
    requests: Vec<WindowRequest>,
    ime: Option<bool>,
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
    /// The files of all its buffers, the hidden ones included.
    files: Vec<PathBuf>,
    /// Those it was asked to leave, and left, or not.
    left: Vec<(PathBuf, bool)>,
    exited: bool,
    /// Asked to quit, and it did not say that it stays.
    leaving: bool,
    size: (usize, usize),
    focused: Option<bool>,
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
    pub fn start(
        mut config: Config,
        wake: impl Fn() + Send + 'static,
    ) -> Result<Neovim, StartError> {
        let server = config
            .server
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);
        let (child, reader, writer): (Option<Child>, _, _) = match server {
            Some(address) => {
                let (r, w) =
                    connect(&address).map_err(|e| StartError::Connect(address.clone(), e))?;
                (None, r, w)
            }
            None => {
                let (child, (r, w)) = Self::spawn(&config)?;
                (Some(child), r, w)
            }
        };
        let has_clipboard = config.clipboard.is_some();
        let (client, incoming) =
            Client::connect(reader, writer, wake, handler(config.clipboard.take()));
        Self::attach(config, child, client, incoming, has_clipboard)
    }

    fn spawn(config: &Config) -> Result<(Child, Pipes), StartError> {
        let wsl = config.wsl && cfg!(windows);
        let mut command = if wsl {
            // Inside WSL, with the login shell (its PATH, its plugins' tools).
            let mut c = Command::new("wsl");
            c.args(["--shell-type", "login", "--"]).arg(&config.program);
            c
        } else {
            Command::new(&config.program)
        };
        let files: Vec<std::ffi::OsString> = config
            .files
            .iter()
            .map(|f| {
                if wsl {
                    wsl_path(f).into()
                } else {
                    f.clone().into_os_string()
                }
            })
            .collect();
        command
            .arg("--embed")
            .args(&config.args)
            .args(&files)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        if let Some(cwd) = &config.cwd {
            command.current_dir(cwd);
        }
        if let Some(name) = config.appname.as_deref().filter(|n| !n.trim().is_empty()) {
            command.env("NVIM_APPNAME", name.trim());
        }
        if let Some(path) = login_path() {
            command.env("PATH", path);
        }
        command.envs(config.env.iter().map(|(k, v)| (k, v)));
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
                config.program.clone(),
                std::io::Error::other("no pipes"),
            ));
        };
        Ok((child, (Box::new(stdout), Box::new(stdin))))
    }

    fn attach(
        config: Config,
        child: Option<Child>,
        client: Client,
        incoming: Receiver<Incoming>,
        has_clipboard: bool,
    ) -> Result<Neovim, StartError> {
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
        for event in [
            "vyron_var",
            "vyron_vars",
            "vyron_buf",
            "vyron_files",
            "vyron_left",
            "vyron_stays",
        ] {
            client.notify("nvim_subscribe", vec![event.into()]);
        }
        client.notify("nvim_exec_lua", vec![WATCH.into(), Value::Array(vec![])]);
        // The number of this connection, for `rpcrequest()`.
        let channel = client
            .request("nvim_get_api_info", vec![])
            .recv_timeout(std::time::Duration::from_secs(10))
            .ok()
            .and_then(Result::ok)
            .and_then(|info| info.as_array()?.first()?.as_u64());
        if let Some(channel) = channel {
            if has_clipboard {
                client.notify(
                    "nvim_exec_lua",
                    vec![CLIPBOARD.into(), Value::Array(vec![channel.into()])],
                );
            }
            if config.neovide {
                client.notify(
                    "nvim_set_var",
                    vec!["neovide_channel_id".into(), channel.into()],
                );
                let file = config
                    .neovide_config
                    .as_ref()
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_default();
                client.notify(
                    "nvim_exec_lua",
                    vec![
                        NEOVIDE_COMMANDS.into(),
                        Value::Array(vec![channel.into(), file.into()]),
                    ],
                );
            }
        }
        let (cols, rows) = (config.size.0.max(10), config.size.1.max(3));
        let attached = client.request(
            "nvim_ui_attach",
            vec![
                (cols as u64).into(),
                (rows as u64).into(),
                Value::Map(vec![
                    ("rgb".into(), true.into()),
                    ("ext_linegrid".into(), true.into()),
                    ("ext_multigrid".into(), true.into()),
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
            wsl: config.wsl && cfg!(windows),
            requests: Vec::new(),
            ime: None,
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
            files: Vec::new(),
            left: Vec::new(),
            exited: false,
            leaving: false,
            size: (cols, rows),
            focused: None,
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
                    } else if method == "vyron_files" {
                        let names = args.first().and_then(Value::as_array);
                        let files: Vec<PathBuf> = names
                            .into_iter()
                            .flatten()
                            .filter_map(Value::as_str)
                            .map(|name| match self.wsl {
                                true => from_wsl(name),
                                false => PathBuf::from(name),
                            })
                            .collect();
                        changed |= files != self.files;
                        self.files = files;
                    } else if method == "vyron_left"
                        && let Some(file) = args.first().and_then(Value::as_str)
                    {
                        let file = match self.wsl {
                            true => from_wsl(file),
                            false => PathBuf::from(file),
                        };
                        let stays = args.get(1).and_then(Value::as_bool);
                        self.left.push((file, stays.unwrap_or_default()));
                        changed = true;
                    } else if method == "vyron_stays" {
                        self.leaving = false;
                        changed = true;
                    } else if method == "neovide.quit" {
                        self.requests.push(WindowRequest::Quit);
                    } else if method == "neovide.focus_window" {
                        self.requests.push(WindowRequest::Focus);
                    } else if method == "neovide.set_ime" {
                        self.ime = args.first().and_then(Value::as_bool);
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

    /// Takes the windows that scrolled since the last call.
    pub fn take_scrolls(&mut self) -> Vec<Scroll> {
        self.screen.take_scrolls()
    }

    /// Tells Neovim whether its window has the focus: `FocusGained` and
    /// `FocusLost` (plugins reload files, save, refresh Git…).
    pub fn set_focus(&mut self, focused: bool) {
        if self.focused != Some(focused) {
            self.focused = Some(focused);
            self.client
                .notify("nvim_ui_set_focus", vec![focused.into()]);
        }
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
        if !self.exited
            && let Some(child) = &mut self.child
            && matches!(child.try_wait(), Ok(Some(_)))
        {
            self.poll();
            self.exited = true;
        }
        self.exited
    }

    /// What the configuration asked of the window since the last call.
    pub fn take_requests(&mut self) -> Vec<WindowRequest> {
        std::mem::take(&mut self.requests)
    }

    /// Whether the input method may compose text (`g:neovide_input_ime`,
    /// `neovide.set_ime`).
    pub fn ime_allowed(&self) -> bool {
        self.ime
            .or_else(|| self.var_bool("neovide_input_ime"))
            .unwrap_or(true)
    }

    /// Whether this is a Neovim running elsewhere (`--server`).
    pub fn remote(&self) -> bool {
        self.child.is_none()
    }

    /// Runs an Ex command, as `:set background=dark`.
    pub fn command(&self, command: &str) {
        self.client.notify("nvim_command", vec![command.into()]);
    }

    fn path_arg(&self, path: &Path) -> Value {
        if self.wsl {
            wsl_path(path).into()
        } else {
            path.to_string_lossy().as_ref().into()
        }
    }

    /// The file of the current buffer, if it is a file.
    pub fn current_file(&self) -> Option<&Path> {
        self.current.as_deref()
    }

    /// The files Neovim has in memory, the one shown and the hidden ones:
    /// any of them can have text that is not saved.
    pub fn files(&self) -> &[PathBuf] {
        &self.files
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

    /// A mouse event on a cell of a grid (see [`Screen::grid_at`]):
    /// `action` is `press`, `drag` or `release` for a button, `up`, `down`,
    /// `left` or `right` for the wheel; `modifiers` is like `"C"`, `"S"`,
    /// `"A"` or `"CS"`.
    pub fn mouse(
        &self,
        button: MouseButton,
        action: &str,
        modifiers: &str,
        (grid, row, col): (u64, usize, usize),
    ) {
        let button = match button {
            MouseButton::Left => "left",
            MouseButton::Right => "right",
            MouseButton::Middle => "middle",
            MouseButton::Wheel => "wheel",
            MouseButton::Move => "move",
        };
        self.client.notify(
            "nvim_input_mouse",
            vec![
                button.into(),
                action.into(),
                modifiers.into(),
                grid.into(),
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
            vec![lua.into(), Value::Array(vec![self.path_arg(path)])],
        );
    }

    /// Changes the working folder, as `:cd` does.
    pub fn cd(&self, dir: &Path) {
        let lua = "vim.cmd.cd(vim.fn.fnameescape(...))";
        self.client.notify(
            "nvim_exec_lua",
            vec![lua.into(), Value::Array(vec![self.path_arg(dir)])],
        );
    }

    /// Goes to `to` when the working folder is `folder`, or in it: it is
    /// about to go. Elsewhere, Neovim stays where the person put it.
    pub fn leave(&self, folder: &Path, to: &Path) {
        let args = vec![self.path_arg(folder), self.path_arg(to)];
        self.client
            .notify("nvim_exec_lua", vec![LEAVE.into(), Value::Array(args)]);
    }

    /// Leaves the empty buffer of a file that is not on the disk: written, it
    /// would make one. [`Neovim::take_left`] says when it is done.
    pub fn leave_empty(&self, file: &Path) {
        self.leave_buffers(file, false);
    }

    /// The same for a file whose text is of no use to the person. The buffer
    /// goes if it is as it was read.
    pub fn leave_unchanged(&self, file: &Path) {
        self.leave_buffers(file, true);
    }

    fn leave_buffers(&self, file: &Path, read: bool) {
        let args = Value::Array(vec![self.path_arg(file), read.into()]);
        self.client
            .notify("nvim_exec_lua", vec![LEAVE_BUFFERS.into(), args]);
    }

    /// The files left since the last call, by [`Neovim::leave_empty`] or
    /// [`Neovim::leave_unchanged`], and
    /// whether a buffer stays because something was typed in it.
    pub fn take_left(&mut self) -> Vec<(PathBuf, bool)> {
        std::mem::take(&mut self.left)
    }

    /// The files under `folder` with changes that are not on the disk; with
    /// `write`, those that remain once Neovim wrote what it could. Neovim
    /// may be waiting for a key: a task reads the answer, never the window.
    pub fn unsaved(&self, folder: &Path, write: bool) -> Unsaved {
        let args = vec![self.path_arg(folder), write.into()];
        Unsaved(
            self.client
                .request("nvim_exec_lua", vec![UNSAVED.into(), Value::Array(args)]),
        )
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
    /// Connected to a Neovim running elsewhere, VYRON lets go of it, as
    /// Neovide does: it keeps running.
    ///
    /// Until it is answered, [`Neovim::leaving`] is true, and asking again
    /// does nothing: the keys would answer the question on screen.
    pub fn quit(&mut self) {
        if self.child.is_none() {
            self.client.notify("nvim_ui_detach", vec![]);
            self.exited = true;
        } else if !self.leaving {
            self.leaving = true;
            // What follows the question runs only if the person cancels:
            // nothing else tells that Neovim stays.
            self.input(
                "<C-\\><C-n><Cmd>lua pcall(vim.cmd, 'confirm qa') \
                 vim.rpcnotify(0, 'vyron_stays')<CR>",
            );
        }
    }

    /// Whether Neovim was asked to quit, and did not say yet that it stays:
    /// its question may be on screen.
    pub fn leaving(&self) -> bool {
        self.leaving
    }
}

impl Drop for Neovim {
    fn drop(&mut self) {
        let Some(child) = &mut self.child else {
            if !self.exited {
                self.client.notify("nvim_ui_detach", vec![]);
            }
            return;
        };
        if matches!(child.try_wait(), Ok(None)) {
            self.client.notify("nvim_command", vec!["qa!".into()]);
            std::thread::sleep(std::time::Duration::from_millis(50));
            let _ = child.kill();
        }
        let _ = child.wait();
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
