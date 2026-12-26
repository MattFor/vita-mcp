//! One tool call: its time, its progress, and what may end it early.

use std::sync::{Arc, Mutex, PoisonError, TryLockError};
use std::thread;
use std::time::{Duration, Instant};

use rmcp::RoleServer;
use rmcp::model::{CallToolResult, ProgressNotificationParam};
use rmcp::service::RequestContext;
use vita_link::{Error, Progress, Vita};

use crate::backend::Backend;
use crate::errors::{self, Stop};
use crate::text;

/// How long a tool call may take. MCP clients often give up after 60 s, and a client that gives up does not stop the
/// call: so every call ends sooner, with an error that says why.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
	/// A call stops this long after it came in, unless it moves files: that runs while it reports progress.
	pub budget: Duration,
	/// How long a stopped call waits for the console to answer its last request before the call ends without it.
	pub grace: Duration,
	/// How long a call waits for the one before it (calls run one at a time).
	pub queue: Duration,
	/// The time between two progress notifications.
	pub beat: Duration,
}

impl Default for Limits {
	fn default() -> Limits {
		Limits {
			budget: Duration::from_secs(45),
			grace: Duration::from_secs(3),
			queue: Duration::from_secs(8),
			beat: Duration::from_secs(1),
		}
	}
}

/// How often a waiting call looks whether it may go on or must stop.
const POLL: Duration = Duration::from_millis(20);

pub(crate) struct Call {
	backend: Arc<dyn Backend>,
	limits: Limits,
	started: Instant,
	cancelled: Box<dyn Fn() -> bool + Send + Sync>,
	/// Set once files move: from then on only a cancel stops the call.
	progress: Mutex<Option<(String, Progress)>>,
}

impl Call {
	/// Why the call must stop now.
	pub fn stop(&self) -> Option<Stop> {
		if (self.cancelled)() {
			Some(Stop::Cancelled)
		} else if self.started.elapsed() >= self.limits.budget && self.progress().is_none() {
			Some(Stop::TooLong(self.limits.budget))
		} else {
			None
		}
	}

	fn progress(&self) -> Option<(String, Progress)> {
		self.progress.lock().unwrap_or_else(PoisonError::into_inner).clone()
	}

	/// Tell how far the files are.
	pub fn report(&self, name: &str, progress: Progress) {
		*self.progress.lock().unwrap_or_else(PoisonError::into_inner) = Some((name.to_owned(), progress));
	}

	/// Open the console for this call.
	pub fn console(self: &Arc<Self>, target: Option<&str>) -> Result<Box<dyn Vita>, String> {
		target.map_or(Ok(()), errors::target)?;
		let mut vita = self.backend.connect(target).map_err(|e| self.fail(e))?;
		let call = Arc::clone(self);
		vita.set_cancel(Some(Arc::new(move || call.stop().is_some())));
		Ok(vita)
	}

	/// An error of the console, or the stop that caused it.
	pub fn fail(&self, e: Error) -> String {
		match (e, self.stop()) {
			(Error::Cancelled, Some(s)) => errors::stopped(s),
			(e, _) => errors::link(e),
		}
	}

	/// Pause; a stop ends it.
	pub fn wait(&self, time: Duration) -> Result<(), String> {
		let end = Instant::now() + time;
		loop {
			if let Some(s) = self.stop() {
				return Err(errors::stopped(s));
			}
			let left = end.saturating_duration_since(Instant::now());
			if left.is_zero() {
				return Ok(());
			}
			thread::sleep(left.min(POLL));
		}
	}
}

/// Runs the calls, one at a time.
#[derive(Clone)]
pub(crate) struct Runner {
	backend: Arc<dyn Backend>,
	turn: Arc<Mutex<()>>,
	pub limits: Limits,
}

impl Runner {
	pub fn new(backend: impl Backend) -> Runner {
		Runner {
			backend: Arc::new(backend),
			turn: Arc::default(),
			limits: Limits::default(),
		}
	}

	/// Run `work` on a blocking thread once the call before it ended. A client that asked for progress
	/// (`_meta.progressToken`) gets it in bytes from the time files move until the result, also while the console works
	/// in silence.
	pub async fn run(
		&self,
		ctx: &RequestContext<RoleServer>,
		work: impl FnOnce(&Arc<Call>) -> Result<CallToolResult, String> + Send + 'static,
	) -> Result<CallToolResult, String> {
		let ct = ctx.ct.clone();
		let call = Arc::new(Call {
			backend: Arc::clone(&self.backend),
			limits: self.limits,
			started: Instant::now(),
			cancelled: Box::new(move || ct.is_cancelled()),
			progress: Mutex::default(),
		});
		let (turn, worker) = (Arc::clone(&self.turn), Arc::clone(&call));
		let mut task = tokio::task::spawn_blocking(move || {
			let _turn = loop {
				match turn.try_lock() {
					Ok(guard) => break guard,
					Err(TryLockError::Poisoned(p)) => break p.into_inner(),
					Err(TryLockError::WouldBlock) => {}
				}
				if let Some(s) = worker.stop() {
					return Err(errors::stopped(s));
				}
				if worker.started.elapsed() >= worker.limits.queue {
					return Err(errors::queued(worker.limits.queue));
				}
				thread::sleep(POLL);
			};
			work(&worker)
		});

		let token = ctx.meta.get_progress_token();
		let mut beat = tokio::time::interval(self.limits.beat);
		let mut stopped = None;
		let mut sent = 0.0;
		loop {
			tokio::select! {
				biased;
				done = &mut task => {
					return done
						.unwrap_or_else(|e| Err(format!("internal error: {e}")))
						.map_err(|e| text::clean(&e));
				}
				_ = beat.tick() => {}
			}
			if let Some(s) = call.stop()
				&& stopped.get_or_insert_with(Instant::now).elapsed() >= self.limits.grace
			{
				return Err(errors::left(s));
			}
			if let Some(token) = &token
				&& let Some((name, p)) = call.progress()
			{
				// The protocol wants a larger number each time, also while the console is silent.
				sent = (p.done as f64).max(sent + 0.001);
				let note = ProgressNotificationParam::new(token.clone(), sent)
					.with_total(p.total as f64)
					.with_message(text::clean(&name));
				let _ = ctx.peer.notify_progress(note).await;
			}
		}
	}
}
