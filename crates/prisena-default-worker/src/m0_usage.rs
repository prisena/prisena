/// One process's CPU time and memory from `proc_pid_rusage`, and its
/// thread count from `proc_pidinfo`.
#[derive(Clone, Copy)]
pub struct Usage {
    /// User plus system time, in Mach absolute time units.
    pub cpu_units: u64,
    pub footprint: u64,
    pub resident: u64,
    /// The process's largest footprint since it started: it only grows, so
    /// it never belongs to one workload.
    pub lifetime_max_footprint: u64,
    pub threads: i32,
}

pub fn usage(pid: libc::pid_t) -> Option<Usage> {
    let mut info = std::mem::MaybeUninit::<libc::rusage_info_v4>::zeroed();
    // SAFETY: the V4 flavor fills a `rusage_info_v4`.
    let status =
        unsafe { libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V4, info.as_mut_ptr().cast()) };
    if status != 0 {
        return None;
    }
    // SAFETY: filled above.
    let info = unsafe { info.assume_init() };
    let mut task = std::mem::MaybeUninit::<libc::proc_taskinfo>::zeroed();
    let size = std::mem::size_of::<libc::proc_taskinfo>() as libc::c_int;
    // SAFETY: the task-info flavor fills a `proc_taskinfo` of `size` bytes.
    let filled = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDTASKINFO,
            0,
            task.as_mut_ptr().cast(),
            size,
        )
    };
    (filled == size).then(|| Usage {
        cpu_units: info.ri_user_time + info.ri_system_time,
        footprint: info.ri_phys_footprint,
        resident: info.ri_resident_size,
        lifetime_max_footprint: info.ri_lifetime_max_phys_footprint,
        // SAFETY: filled above.
        threads: unsafe { task.assume_init() }.pti_threadnum,
    })
}
