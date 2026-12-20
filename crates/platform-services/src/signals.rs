//! The signals of the session that end a program in order (Phase 7; docs/phase-7-plan.md,
//! section 4.3): what the engine process listens for, in the one crate where the systems
//! differ.
//!
//! On Windows: an interruption or a break from a console, where the program has one, and the
//! close, the logoff and the shutdown of the session. On Linux and macOS: an interruption, a
//! termination and a hangup. A signal that cannot be listened for is one that never comes; the
//! program then ends as a forced end ends it, which the engine's records are safe against.

/// Completes when a signal of the session says the program is to end.
pub async fn session_ends() {
    system::session_ends().await;
}

#[cfg(windows)]
mod system {
    use tokio::signal::windows;

    /// The one way to wait for each kind of signal, which Tokio gives as a type of its own.
    trait Signal {
        async fn wait(&mut self);
    }

    macro_rules! signal {
        ($kind:ty) => {
            impl Signal for $kind {
                async fn wait(&mut self) {
                    let _ = self.recv().await;
                }
            }
        };
    }
    signal!(windows::CtrlC);
    signal!(windows::CtrlBreak);
    signal!(windows::CtrlClose);
    signal!(windows::CtrlLogoff);
    signal!(windows::CtrlShutdown);

    async fn wait_for<S: Signal>(signal: &mut Option<S>) {
        match signal {
            Some(signal) => signal.wait().await,
            None => std::future::pending().await,
        }
    }

    pub(super) async fn session_ends() {
        let mut ctrl_c = windows::ctrl_c().ok();
        let mut ctrl_break = windows::ctrl_break().ok();
        let mut ctrl_close = windows::ctrl_close().ok();
        let mut ctrl_logoff = windows::ctrl_logoff().ok();
        let mut ctrl_shutdown = windows::ctrl_shutdown().ok();
        tokio::select! {
            () = wait_for(&mut ctrl_c) => {}
            () = wait_for(&mut ctrl_break) => {}
            () = wait_for(&mut ctrl_close) => {}
            () = wait_for(&mut ctrl_logoff) => {}
            () = wait_for(&mut ctrl_shutdown) => {}
        }
    }
}

#[cfg(unix)]
mod system {
    use tokio::signal::unix::{Signal, SignalKind, signal};

    async fn wait_for(signal: &mut Option<Signal>) {
        match signal {
            Some(signal) => {
                let _ = signal.recv().await;
            }
            None => std::future::pending().await,
        }
    }

    pub(super) async fn session_ends() {
        let mut interrupt = signal(SignalKind::interrupt()).ok();
        let mut terminate = signal(SignalKind::terminate()).ok();
        let mut hangup = signal(SignalKind::hangup()).ok();
        tokio::select! {
            () = wait_for(&mut interrupt) => {}
            () = wait_for(&mut terminate) => {}
            () = wait_for(&mut hangup) => {}
        }
    }
}
