//! Names and probes for the single-instance guards.

/// The guard's name for the current user. Linux guards are abstract sockets,
/// one namespace for the whole machine, so the name carries the user ID;
/// Windows mutexes are already separate for each session.
#[cfg(not(target_os = "macos"))]
pub(crate) fn per_user_key(name: &str) -> String {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::MetadataExt;
        // `/proc/self` belongs to the user running the process.
        if let Ok(process) = std::fs::metadata("/proc/self") {
            return format!("{name}.{}", process.uid());
        }
    }
    name.to_owned()
}

/// Whether another process, or another guard in this one, holds `key`.
#[cfg(not(target_os = "linux"))]
pub(crate) fn is_held(key: &str) -> bool {
    single_instance::SingleInstance::new(key).is_ok_and(|instance| !instance.is_single())
}

/// `SingleInstance::new` leaks its socket when the name is taken, and this runs
/// for every key while Settings is open. A listener closes its socket itself.
#[cfg(target_os = "linux")]
pub(crate) fn is_held(key: &str) -> bool {
    use std::os::{linux::net::SocketAddrExt, unix::net};
    net::SocketAddr::from_abstract_name(key)
        .and_then(|address| net::UnixListener::bind_addr(&address))
        .is_err_and(|error| error.kind() == std::io::ErrorKind::AddrInUse)
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn a_guard_is_named_for_its_user() {
        let key = per_user_key("upyr.test");
        let user = key.strip_prefix("upyr.test.").unwrap();
        assert!(user.parse::<u32>().is_ok(), "{key}");
    }

    #[test]
    fn probing_a_held_guard_leaks_no_descriptors() {
        let key = format!("upyr.test.leak.{}", std::process::id());
        let guard = single_instance::SingleInstance::new(&key).unwrap();
        assert!(guard.is_single());
        let open = || std::fs::read_dir("/proc/self/fd").unwrap().count();
        let before = open();
        for _ in 0..500 {
            assert!(is_held(&key));
        }
        // Other tests may open a few files meanwhile, not hundreds.
        assert!(open() < before + 250);
    }
}
