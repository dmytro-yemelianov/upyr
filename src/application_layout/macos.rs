#![allow(unsafe_code)]

mod focus;

use super::{ApplicationLayoutRule, FocusTracker, Reading, Reread, preferred_layout};
use anyhow::{Context, Result};
use block2::RcBlock;
use objc2::{MainThreadMarker, rc::Retained, runtime::AnyObject};
use objc2_app_kit::{
    NSRunningApplication, NSWorkspace, NSWorkspaceDidActivateApplicationNotification,
    NSWorkspaceDidLaunchApplicationNotification, NSWorkspaceDidTerminateApplicationNotification,
};
use objc2_foundation::{NSNotification, NSNotificationCenter, NSOperationQueue};
use std::{cell::RefCell, collections::HashMap, ptr::NonNull, rc::Rc};

struct State {
    rules: Vec<ApplicationLayoutRule>,
    focus: FocusTracker,
    /// Reads keyboard focus again after a notification; see `SETTLE_DELAYS`.
    timer: Option<focus::Timer>,
}

/// Why keyboard focus is being read.
#[derive(Clone, Copy)]
enum Cause {
    /// An application was activated, launched or terminated.
    Workspace,
    /// A focus notification from an observed application; `ruled`: it has a
    /// rule, so the notification may be its panel opening or closing.
    Application {
        ruled: bool,
    },
    Timer,
}

impl State {
    fn observe(&mut self, pid: Option<i32>, cause: Cause) {
        let layout = pid
            .and_then(NSRunningApplication::runningApplicationWithProcessIdentifier)
            .and_then(|app| layout_for(&self.rules, &app));
        let Reading { entered, reread } = match cause {
            Cause::Workspace => self.focus.notified(pid, layout.is_some(), true),
            Cause::Application { ruled } => self.focus.notified(pid, layout.is_some(), ruled),
            Cause::Timer => self.focus.reread(pid, layout.is_some()),
        };
        if let Some(timer) = &self.timer {
            match reread {
                Reread::Keep => {}
                Reread::Cancel => timer.cancel(),
                Reread::After(delay) => timer.fire_in(delay),
            }
        }
        if !entered {
            return;
        }
        let on_timer = matches!(cause, Cause::Timer);
        tracing::debug!(
            ?pid,
            ruled = layout.is_some(),
            on_timer,
            "keyboard focus entered an application"
        );
        let Some(layout) = layout else {
            return;
        };
        match crate::system_layout::switch_to(layout) {
            Ok(crate::system_layout::SwitchOutcome::TargetUnavailable) => {
                tracing::warn!(?layout, "application layout is not installed");
            }
            Err(error) => tracing::error!(%error, "could not apply the application layout"),
            Ok(outcome) => tracing::debug!(?pid, ?layout, ?outcome, "applied application layout"),
        }
    }
}

type Observers = Rc<RefCell<HashMap<i32, focus::Observer>>>;

pub(crate) struct Monitor {
    state: Rc<RefCell<State>>,
    _focus: Observers,
    center: Retained<NSNotificationCenter>,
    tokens: Vec<Retained<AnyObject>>,
}

impl Monitor {
    pub(crate) fn matches(&self, rules: &[ApplicationLayoutRule]) -> bool {
        self.state.borrow().rules == rules
    }

    pub(crate) fn start(rules: Vec<ApplicationLayoutRule>) -> Result<Self> {
        MainThreadMarker::new().context("application layout rules require the main thread")?;
        let state = Rc::new(RefCell::new(State {
            rules,
            focus: FocusTracker::default(),
            timer: None,
        }));
        let weak = Rc::downgrade(&state);
        let timer = focus::Timer::new(move || {
            if let Some(state) = weak.upgrade() {
                observe_current(&state, Cause::Timer);
            }
        });
        if timer.is_none() {
            tracing::warn!("application layout rules run without the focus timer");
        }
        state.borrow_mut().timer = timer;
        let observers = Rc::new(RefCell::new(HashMap::new()));
        let callback_state = Rc::clone(&state);
        let callback_observers = Rc::clone(&observers);
        let block = RcBlock::new(move |_: NonNull<NSNotification>| {
            if MainThreadMarker::new().is_none() {
                return;
            }
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                refresh_observers(&callback_state, &callback_observers);
                observe_current(&callback_state, Cause::Workspace);
            }));
            if result.is_err() {
                tracing::error!("application layout observer recovered from a panic");
            }
        });
        let center = NSWorkspace::sharedWorkspace().notificationCenter();
        let mut tokens = Vec::new();
        for name in unsafe {
            [
                NSWorkspaceDidActivateApplicationNotification,
                NSWorkspaceDidLaunchApplicationNotification,
                NSWorkspaceDidTerminateApplicationNotification,
            ]
        } {
            // SAFETY: the main queue confines capture access to the main thread;
            // Drop removes every token before releasing this state.
            let token = unsafe {
                center.addObserverForName_object_queue_usingBlock(
                    Some(name),
                    None,
                    Some(&NSOperationQueue::mainQueue()),
                    &block,
                )
            };
            tokens.push(unsafe { Retained::cast_unchecked(token) });
        }
        refresh_observers(&state, &observers);
        observe_current(&state, Cause::Workspace);
        Ok(Self {
            state,
            _focus: observers,
            center,
            tokens,
        })
    }
}

fn layout_for(
    rules: &[ApplicationLayoutRule],
    app: &NSRunningApplication,
) -> Option<upyr_core::InputLayout> {
    let id = app.bundleIdentifier()?.to_string();
    let name = app
        .localizedName()
        .map(|s| s.to_string())
        .unwrap_or_default();
    preferred_layout(rules, &id, &name)
}

fn observe_current(state: &RefCell<State>, cause: Cause) {
    // AX owns the actual keyboard focus, including nonactivating panels. Never
    // treat a notification's original app as current: delivery may be queued.
    // The frontmost application stands in for a missing answer only after a
    // workspace notification: under a panel it is the application underneath.
    let pid = focus::focused_pid().or_else(|| {
        matches!(cause, Cause::Workspace)
            .then(|| NSWorkspace::sharedWorkspace().frontmostApplication())
            .flatten()
            .map(|app| app.processIdentifier())
    });
    if let Ok(mut state) = state.try_borrow_mut() {
        state.observe(pid, cause);
    }
}

fn refresh_observers(
    state: &Rc<RefCell<State>>,
    observers: &RefCell<HashMap<i32, focus::Observer>>,
) {
    let workspace = NSWorkspace::sharedWorkspace();
    let foreground = workspace
        .frontmostApplication()
        .map(|app| app.processIdentifier());
    let wanted: Vec<_> = workspace
        .runningApplications()
        .iter()
        .filter_map(|app| {
            let pid = app.processIdentifier();
            let ruled = layout_for(&state.borrow().rules, &app).is_some();
            (Some(pid) == foreground || ruled).then_some((pid, ruled))
        })
        .collect();
    let mut observers = observers.borrow_mut();
    observers.retain(|pid, _| wanted.iter().any(|(wanted, _)| wanted == pid));
    if !crate::accessibility::is_trusted() {
        return;
    }
    for (pid, ruled) in wanted {
        if let std::collections::hash_map::Entry::Vacant(entry) = observers.entry(pid) {
            // Watching the underlying front app detects panel dismissal even
            // when NSWorkspace's foreground app never changes.
            let weak = Rc::downgrade(state);
            if let Some(observer) = focus::Observer::new(pid, move || {
                if let Some(state) = weak.upgrade() {
                    observe_current(&state, Cause::Application { ruled });
                }
            }) {
                entry.insert(observer);
            }
        }
    }
}

impl Drop for Monitor {
    fn drop(&mut self) {
        for token in &self.tokens {
            unsafe {
                self.center.removeObserver(token);
            }
        }
    }
}
