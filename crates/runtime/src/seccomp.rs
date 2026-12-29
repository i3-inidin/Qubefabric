//! The kernel functions a Cube may call.
//!
//! The list names what is allowed, everything else fails. It leaves out what
//! ordinary programs do not need and attackers like to use: loading kernel
//! modules, mounting, new namespaces, tracing other processes, eBPF, kernel
//! keys, `io_uring` and `userfaultfd`.

use serde_json::{Value, json};

/// Flags of `clone` that create new namespaces.
const NAMESPACE_FLAGS: u64 = 0x7E02_0000;
/// "Not permitted" and "does not exist" as error numbers.
const EPERM: u32 = 1;
const ENOSYS: u32 = 38;
/// Unix sockets, IPv4, IPv6 and the kernel's own address queries.
const SOCKET_FAMILIES: [u64; 4] = [1, 2, 10, 16];

const ALLOWED: &str = "\
accept accept4 access alarm arch_prctl bind brk cachestat capget capset chdir chmod chown \
clock_getres clock_gettime clock_nanosleep close close_range connect copy_file_range creat \
dup dup2 dup3 epoll_create epoll_create1 epoll_ctl epoll_pwait epoll_pwait2 epoll_wait eventfd \
eventfd2 execve execveat exit exit_group faccessat faccessat2 fadvise64 fallocate fchdir fchmod \
fchmodat fchmodat2 fchown fchownat fcntl fdatasync fgetxattr flistxattr flock fork fremovexattr \
fsetxattr fstat fstatfs fsync ftruncate futex futex_requeue futex_wait futex_waitv futex_wake \
futimesat get_robust_list get_thread_area getcpu getcwd getdents getdents64 getegid geteuid \
getgid getgroups getitimer getpeername getpgid getpgrp getpid getppid getpriority getrandom \
getresgid getresuid getrlimit getrusage getsid getsockname getsockopt gettid gettimeofday getuid \
getxattr inotify_add_watch inotify_init inotify_init1 inotify_rm_watch io_cancel io_destroy \
io_getevents io_pgetevents io_setup io_submit ioctl ioprio_get ioprio_set kill \
landlock_add_rule landlock_create_ruleset landlock_restrict_self lchown lgetxattr link linkat \
listen listxattr llistxattr lremovexattr lseek lsetxattr lstat madvise membarrier memfd_create \
memfd_secret mincore mkdir mkdirat mknod mknodat mlock mlock2 mlockall mmap mprotect \
mq_getsetattr mq_notify mq_open mq_timedreceive mq_timedsend mq_unlink mremap mseal msgctl \
msgget msgrcv msgsnd msync munlock munlockall munmap nanosleep newfstatat open openat openat2 \
pause pidfd_open pidfd_send_signal pipe pipe2 pkey_alloc pkey_free pkey_mprotect poll ppoll \
prctl pread64 preadv preadv2 prlimit64 pselect6 pwrite64 pwritev pwritev2 read readahead \
readlink readlinkat readv recvfrom recvmmsg recvmsg remap_file_pages removexattr rename renameat \
renameat2 restart_syscall rmdir rseq rt_sigaction rt_sigpending rt_sigprocmask rt_sigqueueinfo \
rt_sigreturn rt_sigsuspend rt_sigtimedwait rt_tgsigqueueinfo sched_get_priority_max \
sched_get_priority_min sched_getaffinity sched_getattr sched_getparam sched_getscheduler \
sched_rr_get_interval sched_setaffinity sched_setattr sched_setparam sched_setscheduler \
sched_yield seccomp select semctl semget semop semtimedop sendfile sendmmsg sendmsg sendto \
set_robust_list set_thread_area set_tid_address setfsgid setfsuid setgid setgroups setitimer \
setpgid setpriority setregid setresgid setresuid setreuid setrlimit setsid setsockopt setuid \
setxattr shmat shmctl shmdt shmget shutdown sigaltstack signalfd signalfd4 socketpair splice \
stat statfs statx symlink symlinkat sync sync_file_range syncfs sysinfo tee tgkill time \
timer_create timer_delete timer_getoverrun timer_gettime timer_settime timerfd_create \
timerfd_gettime timerfd_settime times tkill truncate umask uname unlink unlinkat utime utimensat \
utimes vfork vmsplice wait4 waitid waitpid write writev";

/// The filter in the form the container runtime expects.
pub(crate) fn filter() -> Value {
    let names: Vec<&str> = ALLOWED.split_whitespace().collect();
    let mut rules = vec![
        json!({ "names": names, "action": "SCMP_ACT_ALLOW" }),
        // New processes and threads, but no new namespaces.
        json!({
            "names": ["clone"],
            "action": "SCMP_ACT_ALLOW",
            "args": [{
                "index": 0,
                "value": NAMESPACE_FLAGS,
                "valueTwo": 0,
                "op": "SCMP_CMP_MASKED_EQ"
            }]
        }),
        // Its flags cannot be inspected. "Does not exist" makes programs use
        // clone instead, "not permitted" would make them fail.
        json!({ "names": ["clone3"], "action": "SCMP_ACT_ERRNO", "errnoRet": ENOSYS }),
    ];
    rules.extend(SOCKET_FAMILIES.map(|family| {
        json!({
            "names": ["socket"],
            "action": "SCMP_ACT_ALLOW",
            "args": [{ "index": 0, "value": family, "op": "SCMP_CMP_EQ" }]
        })
    }));
    let architecture = if cfg!(target_arch = "aarch64") {
        "SCMP_ARCH_AARCH64"
    } else {
        "SCMP_ARCH_X86_64"
    };
    json!({
        "defaultAction": "SCMP_ACT_ERRNO",
        "defaultErrnoRet": EPERM,
        "architectures": [architecture],
        "syscalls": rules
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dangerous_functions_are_not_on_the_list() {
        for name in [
            "add_key",
            "bpf",
            "clone",
            "clone3",
            "finit_module",
            "init_module",
            "io_uring_setup",
            "kexec_load",
            "keyctl",
            "mount",
            "open_by_handle_at",
            "perf_event_open",
            "pivot_root",
            "process_vm_readv",
            "ptrace",
            "reboot",
            "setns",
            "socket",
            "unshare",
            "userfaultfd",
        ] {
            assert!(
                !ALLOWED.split_whitespace().any(|entry| entry == name),
                "{name}"
            );
        }
    }
}
