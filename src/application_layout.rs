//! Per-application input-source preferences. A rule applies on keyboard focus,
//! never on ordinary typing or on an input-source change.
use serde::{Deserialize, Serialize};
use upyr_core::InputLayout;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApplicationLayoutRule {
    /// macOS bundle identifier (preferred) or exact application display name.
    pub application: String,
    pub layout: InputLayout,
}

impl ApplicationLayoutRule {
    pub fn raycast() -> Self {
        Self {
            application: "com.raycast.macos".into(),
            layout: InputLayout::English,
        }
    }
}

#[cfg(any(target_os = "macos", test))]
fn preferred_layout(rules: &[ApplicationLayoutRule], id: &str, name: &str) -> Option<InputLayout> {
    // A stable bundle-ID rule wins over a display-name rule.
    rules
        .iter()
        .find(|r| r.application.eq_ignore_ascii_case(id))
        .or_else(|| {
            rules
                .iter()
                .find(|r| r.application.eq_ignore_ascii_case(name))
        })
        .map(|r| r.layout)
}

/// Duplicate AX/window notifications must not undo a manual layout choice.
/// An unruled app still ends the previous app's focus session.
#[cfg(any(target_os = "macos", test))]
#[derive(Default)]
struct FocusSession(Option<i32>);

#[cfg(any(target_os = "macos", test))]
impl FocusSession {
    fn changed(&mut self, pid: Option<i32>) -> bool {
        // A timeout or inaccessible field does not prove that focus left.
        // Preserving the session avoids undoing a manual layout on recovery.
        if pid.is_none() {
            return false;
        }
        let changed = self.0 != pid;
        self.0 = pid;
        changed
    }
}

/// Waits between further readings of keyboard focus after a notification:
/// 60, 180 and 420 ms after it. While a nonactivating panel appears,
/// Accessibility can still name the app underneath or give no answer, and no
/// later notification follows once the panel holds the focus.
#[cfg(any(target_os = "macos", test))]
const SETTLE_DELAYS: [std::time::Duration; 3] = [
    std::time::Duration::from_millis(60),
    std::time::Duration::from_millis(120),
    std::time::Duration::from_millis(240),
];

/// What to do with the timer that reads keyboard focus again.
#[cfg(any(target_os = "macos", test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reread {
    Keep,
    Cancel,
    After(std::time::Duration),
}

#[cfg(any(target_os = "macos", test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Reading {
    /// Keyboard focus entered an application: apply its rule, if it has one.
    entered: bool,
    reread: Reread,
}

/// Follows keyboard focus through readings that may be late or missing.
/// Every reading goes through the same [`FocusSession`], so a further reading
/// can find a missed panel but cannot apply a rule twice in one session.
#[cfg(any(target_os = "macos", test))]
#[derive(Default)]
struct FocusTracker {
    session: FocusSession,
    /// Index in [`SETTLE_DELAYS`] of the wait in progress.
    waiting: Option<usize>,
}

#[cfg(any(target_os = "macos", test))]
impl FocusTracker {
    /// A notification arrived and keyboard focus read as `pid`. `ruled`: that
    /// application has a rule. `transition`: the notification came from the
    /// workspace or from an application with a rule, so focus may be moving
    /// to or from one. Ordinary focus changes inside an application without a
    /// rule cost no further readings.
    fn notified(&mut self, pid: Option<i32>, ruled: bool, transition: bool) -> Reading {
        let entered = self.session.changed(pid);
        // Only entering an application with a rule settles the search. A reading
        // that repeats one can be stale: a panel may be opening over it.
        let reread = if entered && ruled {
            self.waiting = None;
            Reread::Cancel
        } else if pid.is_none() || transition {
            self.waiting = Some(0);
            Reread::After(SETTLE_DELAYS[0])
        } else {
            Reread::Keep
        };
        Reading { entered, reread }
    }

    /// The timer fired and keyboard focus read as `pid`.
    fn reread(&mut self, pid: Option<i32>, ruled: bool) -> Reading {
        let entered = self.session.changed(pid);
        let next = self.waiting.take().map(|index| index + 1);
        let reread = match next.and_then(|index| Some((index, *SETTLE_DELAYS.get(index)?))) {
            Some((index, delay)) if !(entered && ruled) => {
                self.waiting = Some(index);
                Reread::After(delay)
            }
            _ => Reread::Cancel,
        };
        Reading { entered, reread }
    }
}

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub(crate) use macos::Monitor;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panel_reopening_applies_again_but_internal_focus_preserves_manual_layout() {
        let mut focus = FocusSession::default();
        assert!(focus.changed(Some(10))); // underlying, unruled app
        assert!(focus.changed(Some(20))); // nonactivating launcher
        assert!(!focus.changed(Some(20))); // field/window change or duplicate event
        assert!(focus.changed(Some(10))); // launcher dismissed, workspace unchanged
        assert!(focus.changed(Some(20))); // same launcher process opens again
        assert!(!focus.changed(None)); // timeout must not erase a manual override
        assert!(!focus.changed(None));
        assert!(!focus.changed(Some(20)));
        assert!(focus.changed(Some(30))); // another unruled app ends the session
        assert!(focus.changed(Some(20)));
    }

    const UNDERNEATH: Option<i32> = Some(10);
    const LAUNCHER: Option<i32> = Some(20);

    fn after(index: usize) -> Reread {
        Reread::After(SETTLE_DELAYS[index])
    }

    /// Logged on 2026-11-15 from the launcher's own notifications, over the
    /// same foreground app. First opening: the app underneath, no answer, the
    /// launcher. Second opening: the app underneath, no answer, no answer,
    /// and nothing more, although the launcher held the focus afterwards.
    #[test]
    fn a_panel_missed_by_its_own_notifications_is_found_by_a_further_reading() {
        let mut focus = FocusTracker::default();
        assert!(focus.notified(UNDERNEATH, false, true).entered); // start-up

        // First opening: found by the third notification.
        assert_eq!(
            focus.notified(UNDERNEATH, false, true),
            Reading {
                entered: false,
                reread: after(0)
            }
        );
        assert_eq!(
            focus.notified(None, false, true),
            Reading {
                entered: false,
                reread: after(0)
            }
        );
        assert_eq!(
            focus.notified(LAUNCHER, true, true),
            Reading {
                entered: true,
                reread: Reread::Cancel
            }
        );
        // Dismissed: three notifications name the app underneath.
        assert_eq!(
            focus.notified(UNDERNEATH, false, true),
            Reading {
                entered: true,
                reread: after(0)
            }
        );
        for _ in 0..2 {
            assert!(!focus.notified(UNDERNEATH, false, true).entered);
        }

        // Second opening: no notification names the launcher.
        assert!(!focus.notified(UNDERNEATH, false, true).entered);
        for _ in 0..2 {
            assert_eq!(
                focus.notified(None, false, true),
                Reading {
                    entered: false,
                    reread: after(0)
                }
            );
        }
        assert_eq!(
            focus.reread(LAUNCHER, true),
            Reading {
                entered: true,
                reread: Reread::Cancel
            }
        );
    }

    #[test]
    fn further_readings_are_bounded_and_never_apply_a_rule_twice() {
        let mut focus = FocusTracker::default();
        focus.notified(UNDERNEATH, false, true);
        // A stale answer keeps the wait going; three readings, then none.
        assert_eq!(focus.reread(UNDERNEATH, false).reread, after(1));
        assert_eq!(focus.reread(None, false).reread, after(2));
        assert_eq!(
            focus.reread(UNDERNEATH, false),
            Reading {
                entered: false,
                reread: Reread::Cancel
            }
        );
        // A late timer with nothing pending changes nothing.
        assert_eq!(focus.reread(UNDERNEATH, false).reread, Reread::Cancel);

        // The launcher is found late; a manual layout choice then survives
        // its internal focus changes and any reading that repeats its name.
        focus.notified(None, false, true);
        assert_eq!(focus.reread(None, false).reread, after(1));
        assert!(focus.reread(LAUNCHER, true).entered);
        for reading in [
            focus.notified(LAUNCHER, true, true),
            focus.reread(LAUNCHER, true),
            focus.notified(None, false, true),
            focus.reread(LAUNCHER, true),
        ] {
            assert!(!reading.entered);
        }
    }

    /// The app underneath has a rule of its own, so a stale reading names an
    /// application with a rule both when the panel opens and when it closes.
    #[test]
    fn a_stale_reading_of_an_app_with_a_rule_does_not_end_the_search() {
        let mut focus = FocusTracker::default();
        assert_eq!(
            focus.notified(UNDERNEATH, true, true),
            Reading {
                entered: true,
                reread: Reread::Cancel
            }
        );
        for (stale, next) in [(UNDERNEATH, LAUNCHER), (LAUNCHER, UNDERNEATH)] {
            assert_eq!(
                focus.notified(stale, true, true),
                Reading {
                    entered: false,
                    reread: after(0)
                }
            );
            assert_eq!(focus.reread(stale, true).reread, after(1));
            assert_eq!(
                focus.reread(next, true),
                Reading {
                    entered: true,
                    reread: Reread::Cancel
                }
            );
        }
        // Still bounded when focus did not move at all.
        focus.notified(UNDERNEATH, true, true);
        assert_eq!(focus.reread(UNDERNEATH, true).reread, after(1));
        assert_eq!(focus.reread(UNDERNEATH, true).reread, after(2));
        assert_eq!(focus.reread(UNDERNEATH, true).reread, Reread::Cancel);
    }

    #[test]
    fn focus_changes_inside_an_app_without_a_rule_cost_no_further_readings() {
        let mut focus = FocusTracker::default();
        assert_eq!(
            focus.notified(UNDERNEATH, false, false),
            Reading {
                entered: true,
                reread: Reread::Keep
            }
        );
        // No answer is never settled, wherever the notification came from.
        assert_eq!(focus.notified(None, false, false).reread, after(0));
        // An answer from the app underneath does not cut that wait short.
        assert_eq!(
            focus.notified(UNDERNEATH, false, false).reread,
            Reread::Keep
        );
        assert_eq!(focus.reread(LAUNCHER, true).reread, Reread::Cancel);
    }

    #[test]
    fn rules_round_trip_and_survive_unrelated_concurrent_settings_saves() {
        use crate::config::Config;
        let base = Config::default();
        assert!(
            !toml::to_string(&base)
                .unwrap()
                .contains("application_layout_rules")
        );
        let mut edited = base.clone();
        edited
            .application_layout_rules
            .push(ApplicationLayoutRule::raycast());
        let mut current = base.clone();
        current.auto_correct = true;
        let merged = Config::merge_edits(&base, &edited, &current).unwrap();
        merged.validate().unwrap();
        assert!(merged.auto_correct);
        let decoded: Config = toml::from_str(&toml::to_string(&merged).unwrap()).unwrap();
        assert_eq!(decoded, merged);
        let unchanged_rules = Config::merge_edits(&base, &current, &edited).unwrap();
        assert_eq!(
            unchanged_rules.application_layout_rules,
            edited.application_layout_rules
        );
        let removed = Config::merge_edits(&edited, &base, &edited).unwrap();
        assert!(removed.application_layout_rules.is_empty());
    }

    #[test]
    fn rejects_ambiguous_or_invalid_application_rules() {
        use crate::config::Config;
        for application in ["", " Raycast", "Raycast\n", "\t", "Raycast\0"] {
            let config = Config {
                application_layout_rules: vec![ApplicationLayoutRule {
                    application: application.into(),
                    layout: InputLayout::English,
                }],
                ..Config::default()
            };
            assert!(config.validate().is_err(), "{application:?}");
        }
        let mut config = Config {
            application_layout_rules: vec![ApplicationLayoutRule::raycast()],
            ..Config::default()
        };
        config.application_layout_rules.push(ApplicationLayoutRule {
            application: "COM.RAYCAST.MACOS".into(),
            layout: InputLayout::Ukrainian,
        });
        assert!(config.validate().is_err());
    }

    #[test]
    fn matches_only_the_requested_app_and_prefers_its_stable_id() {
        let rules = vec![
            ApplicationLayoutRule {
                application: "Raycast".into(),
                layout: InputLayout::Ukrainian,
            },
            ApplicationLayoutRule::raycast(),
        ];
        assert_eq!(
            preferred_layout(&rules, "com.raycast.macos", "Raycast"),
            Some(InputLayout::English)
        );
        assert_eq!(
            preferred_layout(&rules, "COM.RAYCAST.MACOS", "Renamed"),
            Some(InputLayout::English)
        );
        assert_eq!(
            preferred_layout(&rules, "other", "Raycast"),
            Some(InputLayout::Ukrainian)
        );
        assert_eq!(
            preferred_layout(&rules, "com.raycast.macos.helper", "Raycast Helper"),
            None
        );
        assert_eq!(preferred_layout(&[], "com.raycast.macos", "Raycast"), None);
    }
}
