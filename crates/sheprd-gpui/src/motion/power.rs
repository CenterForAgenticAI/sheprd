//! Motion held still to save power. GPUI's one switch,
//! [`gpui::App::set_reduce_motion`], is on while the system asks to reduce
//! motion or `[power] still_motion` applies to the machine's power: on
//! battery or in Low Power Mode by default. A working spinner or pulse then
//! draws once and asks for no more frames, each of which redrew the window.

use crate::config::StillMotion;
use gpui::{App, Global};
#[cfg(target_os = "macos")]
use std::time::Duration;

/// How often the power source is read. Unplugging stills motion within this.
#[cfg(target_os = "macos")]
const POLL: Duration = Duration::from_secs(20);

/// What the switch follows.
#[derive(Default)]
struct Motion {
    /// The system's Reduce Motion.
    system: bool,
    policy: StillMotion,
    power: Power,
}

impl Global for Motion {}

/// The machine's power, as last read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Power {
    pub(crate) on_battery: bool,
    pub(crate) low_power: bool,
}

impl Motion {
    fn still(&self) -> bool {
        self.system
            || self
                .policy
                .applies(self.power.on_battery, self.power.low_power)
    }
}

/// Sets the system's Reduce Motion, as `system` reads it.
#[cfg(any(target_os = "macos", test))]
pub(super) fn set_system(reduced: bool, cx: &mut App) {
    update(cx, |motion| motion.system = reduced);
}

/// Sets `[power] still_motion`, at start and on each config reload.
pub(crate) fn set_policy(policy: StillMotion, cx: &mut App) {
    update(cx, |motion| motion.policy = policy);
}

#[cfg(any(target_os = "macos", test))]
fn set_power(power: Power, cx: &mut App) {
    update(cx, |motion| motion.power = power);
}

fn update(cx: &mut App, change: impl FnOnce(&mut Motion)) {
    let motion = cx.default_global::<Motion>();
    change(motion);
    let still = motion.still();
    if cx.reduce_motion() != still {
        cx.set_reduce_motion(still);
    }
}

/// Reads the power now and every [`POLL`] for as long as the app runs.
/// Only macOS is read so far; elsewhere `Power::default()` (plugged in) stays
/// in effect, so `auto` never stills motion there.
#[cfg(target_os = "macos")]
pub(super) fn follow(cx: &mut App) {
    let initial = macos::read();
    set_power(initial, cx);
    cx.spawn(async move |cx| {
        let mut last = initial;
        loop {
            cx.background_executor().timer(POLL).await;
            let power = cx
                .background_executor()
                .spawn(async { macos::read() })
                .await;
            if last != power {
                last = power;
                cx.update(|cx| set_power(power, cx));
            }
        }
    })
    .detach();
}

#[cfg(target_os = "macos")]
mod macos {
    // The power source is read through IOKit's C API.
    #![allow(unsafe_code)]

    use super::Power;
    use objc2_foundation::{NSProcessInfo, NSString};
    use std::ffi::c_void;

    #[link(name = "IOKit", kind = "framework")]
    unsafe extern "C" {
        fn IOPSCopyPowerSourcesInfo() -> *const c_void;
        fn IOPSGetProvidingPowerSourceType(snapshot: *const c_void) -> *const c_void;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRelease(object: *const c_void);
    }

    /// `kIOPMBatteryPowerKey`, what the providing source is while unplugged.
    const BATTERY: &str = "Battery Power";

    pub(super) fn read() -> Power {
        Power {
            on_battery: on_battery(),
            low_power: NSProcessInfo::processInfo().isLowPowerModeEnabled(),
        }
    }

    fn on_battery() -> bool {
        // SAFETY: the snapshot is a CF object this call owns, released
        // below; the type string belongs to it and is read before then. A
        // CFString is toll-free bridged to NSString.
        unsafe {
            let snapshot = IOPSCopyPowerSourcesInfo();
            if snapshot.is_null() {
                return false;
            }
            let kind = IOPSGetProvidingPowerSourceType(snapshot);
            let battery = !kind.is_null() && (*kind.cast::<NSString>()).to_string() == BATTERY;
            CFRelease(snapshot);
            battery
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui::test]
    fn motion_stands_still_for_the_system_or_the_power(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            set_policy(StillMotion::Auto, cx);
            set_system(false, cx);
            set_power(Power::default(), cx);
            assert!(!cx.reduce_motion(), "plugged in");
            set_power(
                Power {
                    on_battery: true,
                    low_power: false,
                },
                cx,
            );
            assert!(cx.reduce_motion(), "on battery");
            set_policy(StillMotion::Never, cx);
            assert!(!cx.reduce_motion(), "never for power");
            set_system(true, cx);
            assert!(cx.reduce_motion(), "the system still asks");
            set_system(false, cx);
            set_policy(StillMotion::Always, cx);
            set_power(Power::default(), cx);
            assert!(cx.reduce_motion(), "always");
        });
    }

    /// Reading the power answers on any machine, battery or none.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_power_reads() {
        let _ = macos::read();
    }
}
