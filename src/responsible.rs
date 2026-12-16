//! macOS decides which Info.plist explains a privacy request (speech recognition,
//! microphone) by the "responsible" process: the app that launched us. Started from
//! Craft Anything or a terminal, that app's Info.plist lacks our usage notes and macOS
//! kills the process on the first request. So at start-up we relaunch ourselves with
//! responsibility disclaimed: the child becomes responsible for itself and macOS reads
//! the Info.plist embedded in this program (see build.rs). The parent only waits and
//! passes the child's exit code on.

#[cfg(target_os = "macos")]
pub fn become_responsible_for_self() {
    use std::ffi::{c_char, c_int, c_void, CString};
    use std::os::unix::ffi::OsStrExt;

    const MARK: &str = "ADVA_FLOW_SELF_RESPONSIBLE";
    if std::env::var_os(MARK).is_some() {
        return;
    }
    type Disclaim = unsafe extern "C" fn(*mut libc::posix_spawnattr_t, c_int) -> c_int;
    unsafe {
        let name = CString::new("responsibility_spawnattrs_setdisclaim").unwrap();
        let sym = libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr());
        if sym.is_null() {
            return; // older system without it: carry on as we are
        }
        let disclaim: Disclaim = std::mem::transmute::<*mut c_void, Disclaim>(sym);
        let Ok(exe) = std::env::current_exe() else { return };
        let Ok(exe_c) = CString::new(exe.as_os_str().as_bytes()) else { return };
        let args: Vec<CString> = std::env::args_os().filter_map(|a| CString::new(a.as_bytes()).ok()).collect();
        let mut argv: Vec<*mut c_char> = args.iter().map(|a| a.as_ptr() as *mut c_char).collect();
        argv.push(std::ptr::null_mut());
        let mut env: Vec<CString> = std::env::vars_os()
            .filter_map(|(k, v)| {
                let mut kv = k.as_bytes().to_vec();
                kv.push(b'=');
                kv.extend_from_slice(v.as_bytes());
                CString::new(kv).ok()
            })
            .collect();
        env.push(CString::new(format!("{MARK}=1")).unwrap());
        let mut envp: Vec<*mut c_char> = env.iter().map(|e| e.as_ptr() as *mut c_char).collect();
        envp.push(std::ptr::null_mut());

        let mut attr: libc::posix_spawnattr_t = std::ptr::null_mut();
        if libc::posix_spawnattr_init(&mut attr) != 0 {
            return;
        }
        if disclaim(&mut attr, 1) != 0 {
            libc::posix_spawnattr_destroy(&mut attr);
            return;
        }
        let mut pid: libc::pid_t = 0;
        let rc = libc::posix_spawn(&mut pid, exe_c.as_ptr(), std::ptr::null(), &attr, argv.as_ptr(), envp.as_ptr());
        libc::posix_spawnattr_destroy(&mut attr);
        if rc != 0 {
            return; // couldn't relaunch: run in this process instead
        }
        // Pass Ctrl+C / quit requests on to the child.
        CHILD.store(pid, std::sync::atomic::Ordering::SeqCst);
        for sig in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
            libc::signal(sig, forward as extern "C" fn(c_int) as libc::sighandler_t);
        }
        let mut status: c_int = 0;
        loop {
            let r = libc::waitpid(pid, &mut status, 0);
            if r == -1 && *libc::__error() == libc::EINTR {
                continue;
            }
            break;
        }
        let code = if libc::WIFEXITED(status) { libc::WEXITSTATUS(status) } else { 1 };
        std::process::exit(code);
    }
}

#[cfg(target_os = "macos")]
static CHILD: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);

#[cfg(target_os = "macos")]
extern "C" fn forward(sig: std::ffi::c_int) {
    let pid = CHILD.load(std::sync::atomic::Ordering::SeqCst);
    if pid > 0 {
        unsafe { libc::kill(pid, sig) };
    }
}

#[cfg(not(target_os = "macos"))]
pub fn become_responsible_for_self() {}

/// Runs a program as its own "responsible" app (so macOS checks *its* permission,
/// not Adva-Flow's) and waits for it. Returns its exit code.
#[cfg(target_os = "macos")]
pub fn run_disclaimed(exe: &std::path::Path, args: &[&str]) -> Option<i32> {
    use std::ffi::{c_char, c_int, c_void, CString};
    use std::os::unix::ffi::OsStrExt;
    type Disclaim = unsafe extern "C" fn(*mut libc::posix_spawnattr_t, c_int) -> c_int;
    unsafe {
        let exe_c = CString::new(exe.as_os_str().as_bytes()).ok()?;
        let mut owned = vec![exe_c.clone()];
        for a in args {
            owned.push(CString::new(*a).ok()?);
        }
        let mut argv: Vec<*mut c_char> = owned.iter().map(|a| a.as_ptr() as *mut c_char).collect();
        argv.push(std::ptr::null_mut());
        let env: Vec<CString> = std::env::vars_os()
            .filter_map(|(k, v)| {
                let mut kv = k.as_bytes().to_vec();
                kv.push(b'=');
                kv.extend_from_slice(v.as_bytes());
                CString::new(kv).ok()
            })
            .collect();
        let mut envp: Vec<*mut c_char> = env.iter().map(|e| e.as_ptr() as *mut c_char).collect();
        envp.push(std::ptr::null_mut());
        let mut attr: libc::posix_spawnattr_t = std::ptr::null_mut();
        if libc::posix_spawnattr_init(&mut attr) != 0 {
            return None;
        }
        let name = CString::new("responsibility_spawnattrs_setdisclaim").unwrap();
        let sym = libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr());
        if !sym.is_null() {
            let disclaim: Disclaim = std::mem::transmute::<*mut c_void, Disclaim>(sym);
            disclaim(&mut attr, 1);
        }
        let mut pid: libc::pid_t = 0;
        let rc = libc::posix_spawn(&mut pid, exe_c.as_ptr(), std::ptr::null(), &attr, argv.as_ptr(), envp.as_ptr());
        libc::posix_spawnattr_destroy(&mut attr);
        if rc != 0 {
            return None;
        }
        let mut status: c_int = 0;
        loop {
            let r = libc::waitpid(pid, &mut status, 0);
            if r == -1 && *libc::__error() == libc::EINTR {
                continue;
            }
            break;
        }
        Some(if libc::WIFEXITED(status) { libc::WEXITSTATUS(status) } else { -1 })
    }
}
