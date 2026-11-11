//! Coordinate the two controlled ordinary spawns with the transient Darwin
//! TCP descriptor between socket() and its successful CLOEXEC installation.
//! Worker and Reader spawns already select POSIX_SPAWN_CLOEXEC_DEFAULT.

#[cfg(target_os = "macos")]
mod darwin {
    use std::{cell::UnsafeCell, marker::PhantomData, rc::Rc};

    struct Gate(UnsafeCell<libc::os_unfair_lock>);

    // SAFETY: only Darwin's lock APIs access this statically initialized,
    // pinned lock. A Guard cannot move to another thread before unlock.
    unsafe impl Sync for Gate {}

    static GATE: Gate = Gate(UnsafeCell::new(libc::OS_UNFAIR_LOCK_INIT));

    pub(crate) struct Guard(PhantomData<Rc<()>>);

    impl Guard {
        pub(crate) fn try_acquire() -> Option<Self> {
            // SAFETY: this shared lock is permanently at its static address.
            // Construct the consuming guard only on success.
            unsafe { libc::os_unfair_lock_trylock(GATE.0.get()) }.then(|| Self(PhantomData))
        }

        pub(super) fn acquire() -> Self {
            // SAFETY: the same static lock is unlocked only by its owning
            // thread. The actual callers never reenter while holding it.
            unsafe { libc::os_unfair_lock_lock(GATE.0.get()) };
            Self(PhantomData)
        }
    }

    impl Drop for Guard {
        fn drop(&mut self) {
            // SAFETY: the Guard is constructed only after acquiring the lock.
            unsafe { libc::os_unfair_lock_unlock(GATE.0.get()) };
        }
    }
}

#[cfg(target_os = "macos")]
pub(crate) use darwin::Guard;

/// Start an existing app-owned command without inheriting a socket while
/// its descriptor-local CLOEXEC flag is being installed. The returned Child
/// is waited for outside this guard.
#[doc(hidden)]
pub fn spawn_host_command(
    command: &mut std::process::Command,
) -> std::io::Result<std::process::Child> {
    #[cfg(target_os = "macos")]
    let _guard = Guard::acquire();
    command.spawn()
}
