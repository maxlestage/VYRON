//! The log: to the Output panel, to a file, and to the terminal.

use std::fmt::Write as _;
use std::sync::Mutex;
use tracing::field::{Field, Visit};
use tracing::{Event, Metadata, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::{Context, SubscriberExt};
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{EnvFilter, filter};
use vyron_core::log::{Level, LogBuffer};
use vyron_settings::Paths;

/// Sends the log to the Output panel.
struct OutputLayer(LogBuffer);

#[derive(Default)]
struct Message(String);

impl Visit for Message {
    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name().starts_with("log.") {
            return; // Where a line of the `log` crate came from: noise here.
        }
        if field.name() == "message" {
            self.0.push_str(value);
        } else {
            let _ = write!(self.0, " {}={value}", field.name());
        }
    }

    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if field.name().starts_with("log.") {
            return;
        }
        if field.name() == "message" {
            let _ = write!(self.0, "{value:?}");
        } else {
            let _ = write!(self.0, " {}={value:?}", field.name());
        }
    }
}

impl<S: Subscriber> Layer<S> for OutputLayer {
    fn on_event(&self, event: &Event<'_>, _: Context<'_, S>) {
        let mut message = Message::default();
        event.record(&mut message);
        let level = match *event.metadata().level() {
            tracing::Level::ERROR => Level::Error,
            tracing::Level::WARN => Level::Warn,
            tracing::Level::INFO => Level::Info,
            _ => Level::Debug,
        };
        self.0.push(level, event.metadata().target(), message.0);
    }
}

/// The names under which VYRON logs besides those of its crates, which all
/// start with `vyron`.
const OWN: [&str; 2] = ["agent", "updates"];

/// What is kept when nothing is asked: the lines of VYRON from this level
/// on, and the warnings of everything else.
fn by_default(level: &str) -> EnvFilter {
    let own = OWN.map(|name| format!(",{name}={level}")).concat();
    EnvFilter::new(format!("warn,vyron={level}{own}"))
}

/// Whether the Output panel shows a line. It speaks to people: VYRON's
/// messages, and only the errors of the libraries (their warnings go to the
/// file).
fn for_the_panel(line: &Metadata<'_>) -> bool {
    let target = line.target();
    if target.starts_with("vyron") || OWN.contains(&target) {
        *line.level() <= tracing::Level::INFO
    } else if target.starts_with("egui_winit::clipboard") {
        // A paste of a picture is tried as text first: the clipboard
        // answers that it holds no text, which is no fault.
        false
    } else {
        *line.level() <= tracing::Level::ERROR
    }
}

/// Starts the log. `VYRON_LOG` chooses what reaches the terminal and the
/// file (`info` by default); the Output panel shows VYRON's own lines, and
/// the errors of everything else.
pub fn init(buffer: &LogBuffer, paths: Option<&Paths>) {
    let filter = |level| EnvFilter::try_from_env("VYRON_LOG").unwrap_or_else(|_| by_default(level));
    let output = OutputLayer(buffer.clone()).with_filter(filter::filter_fn(for_the_panel));
    let file = paths.and_then(|p| {
        std::fs::create_dir_all(&p.logs).ok()?;
        std::fs::File::create(p.logs.join("vyron.log")).ok()
    });
    let file_layer = file.map(|f| {
        tracing_subscriber::fmt::layer()
            .with_ansi(false)
            .with_writer(Mutex::new(f))
            .with_filter(filter("debug"))
    });
    let terminal = tracing_subscriber::fmt::layer()
        .with_writer(std::io::stderr)
        .with_filter(filter("info"));
    let _ = tracing_subscriber::registry()
        .with(output)
        .with(file_layer)
        .with(terminal)
        .try_init();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The lines that go through a filter, of those a VYRON at work writes.
    fn kept<F>(filter: F) -> Vec<String>
    where
        F: tracing_subscriber::layer::Filter<tracing_subscriber::Registry> + Send + Sync + 'static,
    {
        let buffer = LogBuffer::default();
        let layer = OutputLayer(buffer.clone()).with_filter(filter);
        tracing::subscriber::with_default(tracing_subscriber::registry().with(layer), || {
            tracing::info!(target: "vyron_ui::files", "opened");
            tracing::debug!(target: "vyron_ui::files", "looked at");
            tracing::info!(target: "agent", "external agent started");
            tracing::debug!(target: "agent", "asked");
            tracing::info!(target: "updates", "VYRON is up to date");
            tracing::info!(target: "wgpu_core", "a device");
            tracing::warn!(target: "wgpu_core", "a slow device");
            tracing::error!(target: "wgpu_core", "no device");
        });
        let lines = buffer.lines();
        lines.iter().map(|l| l.message.clone()).collect()
    }

    #[test]
    fn what_vyron_says_is_kept_whatever_its_name() {
        let own = ["opened", "external agent started", "VYRON is up to date"];
        assert_eq!(
            kept(filter::filter_fn(for_the_panel)),
            [own.as_slice(), &["no device"]].concat()
        );
        let libraries = ["a slow device", "no device"];
        assert_eq!(
            kept(by_default("info")),
            [own.as_slice(), &libraries].concat()
        );
        let all = kept(by_default("debug"));
        assert!(all.iter().any(|l| l == "asked"), "{all:?}");
        assert!(!all.iter().any(|l| l == "a device"), "{all:?}");
    }
}
