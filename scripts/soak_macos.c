// One process and its direct children. All memory and I/O sizes are bytes.
#include <errno.h>
#include <libproc.h>
#include <limits.h>
#include <mach/mach_time.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/resource.h>

// pbi_nfiles is the descriptor table's capacity. Count the kernel's live entries.
static int open_files(int pid) {
    int size = proc_pidinfo(pid, PROC_PIDLISTFDS, 0, NULL, 0);
    int margin = 16 * PROC_PIDLISTFD_SIZE;
    if (size <= 0 || size > INT_MAX - margin) return -1;
    size += margin;
    struct proc_fdinfo *files = malloc(size);
    if (!files) return -1;
    int used = proc_pidinfo(pid, PROC_PIDLISTFDS, 0, files, size);
    free(files);
    if (used <= 0 || used >= size || used % PROC_PIDLISTFD_SIZE) return -1;
    return used / PROC_PIDLISTFD_SIZE;
}

// The buffer size is in bytes, but the return value counts PIDs. A full
// buffer may be truncated. A child may also exit while we read its counters.
static int children(int pid, int *sampled, uint64_t *footprint) {
    enum { CAPACITY = 128 };
    pid_t pids[CAPACITY];
    errno = 0;
    int n = proc_listchildpids(pid, pids, sizeof pids);
    if (n < 0 || n >= CAPACITY || (!n && errno)) return -1;
    for (int i = 0; i < n; i++) {
        struct rusage_info_v4 r;
        struct proc_bsdinfo info;
        if (pids[i] <= 0 ||
            proc_pid_rusage(pids[i], RUSAGE_INFO_V4, (rusage_info_t *)&r) ||
            proc_pidinfo(pids[i], PROC_PIDTBSDINFO, 0, &info, sizeof info) != sizeof info ||
            info.pbi_ppid != (uint32_t)pid)
            continue;
        (*sampled)++;
        *footprint += r.ri_phys_footprint;
    }
    return n;
}

// Loaded once by the probe. Avoid launching another process at every sample.
int sample_process(int pid, char *out, size_t length) {
    if (pid <= 0) return 1;
    struct rusage_info_v4 r;
    struct proc_taskinfo task;
    mach_timebase_info_data_t t;
    int fds = open_files(pid);
    if (fds < 0 || mach_timebase_info(&t) ||
        proc_pid_rusage(pid, RUSAGE_INFO_V4, (rusage_info_t *)&r) ||
        proc_pidinfo(pid, PROC_PIDTASKINFO, 0, &task, sizeof task) != sizeof task)
        return 1;

    int sampled = 0;
    uint64_t footprint = 0;
    int count = children(pid, &sampled, &footprint);
    double ms_per_tick = (double)t.numer / t.denom / 1e6;
    int written = snprintf(out, length,
           "{\"cpu_ms\":%.3f,\"child_ms\":%.3f,\"interrupt\":%llu,\"idle_wakes\":%llu,"
           "\"rss\":%llu,\"footprint\":%llu,\"peak\":%llu,\"disk_read\":%llu,"
           "\"disk_write\":%llu,\"logical\":%llu,\"energy_raw\":%llu,"
           "\"threads\":%d,\"fd_count\":%d,\"child_count\":%d,\"child_sampled\":%d,"
           "\"child_footprint\":%llu}\n",
           (r.ri_user_time + r.ri_system_time) * ms_per_tick,
           (r.ri_child_user_time + r.ri_child_system_time) * ms_per_tick,
           r.ri_interrupt_wkups, r.ri_pkg_idle_wkups, r.ri_resident_size,
           r.ri_phys_footprint, r.ri_lifetime_max_phys_footprint, r.ri_diskio_bytesread,
           r.ri_diskio_byteswritten, r.ri_logical_writes, r.ri_billed_energy,
           task.pti_threadnum, fds, count, sampled, footprint);
    return written < 0 || (size_t)written >= length;
}
