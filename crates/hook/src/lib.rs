use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use windows_sys::Win32::Foundation::EXCEPTION_BREAKPOINT;
use windows_sys::Win32::System::Diagnostics::Debug::{
    AddVectoredExceptionHandler, EXCEPTION_CONTINUE_EXECUTION, EXCEPTION_POINTERS,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;

const TARGET_RVA: usize = 0x1973930;
const RET_GADGET_RVA: usize = 0x197357E;
const SSL_VERIFY_MODE: usize = 0x618;
const SSL_CTX: usize = 0x658;
const SSL_CTX_VERIFY_MODE: usize = 0x158;
const DLL_PROCESS_ATTACH: u32 = 1;

static BASE: AtomicUsize = AtomicUsize::new(0);

fn log_path() -> PathBuf {
    let dir = match std::env::var_os("TLS_BYPASS_TEMP") {
        Some(value) if !value.is_empty() => PathBuf::from(value),
        _ => std::env::temp_dir(),
    };
    dir.join(format!("tls_bypass_{}.log", std::process::id()))
}

fn log_line(line: &str) {
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(log_path()) {
        let _ = writeln!(file, "{}", line);
    }
}

unsafe fn patch(ssl: usize) -> (u32, u32, usize, u32, u32) {
    let mode_ptr = (ssl + SSL_VERIFY_MODE) as *mut u32;
    let old_mode = *mode_ptr;
    *mode_ptr = 0;
    let new_mode = *mode_ptr;

    let ctx = *((ssl + SSL_CTX) as *const usize);
    let (ctx_address, old_ctx_mode, new_ctx_mode) = if ctx == 0 {
        (0, 0, 0)
    } else {
        let ctx_mode_ptr = (ctx + SSL_CTX_VERIFY_MODE) as *mut u32;
        let old = *ctx_mode_ptr;
        *ctx_mode_ptr = 0;
        (ctx, old, *ctx_mode_ptr)
    };
    (old_mode, new_mode, ctx_address, old_ctx_mode, new_ctx_mode)
}

unsafe extern "system" fn veh_handler(info: *mut EXCEPTION_POINTERS) -> i32 {
    if info.is_null() {
        return 0;
    }
    let record = &*(*info).ExceptionRecord;
    if record.ExceptionCode != EXCEPTION_BREAKPOINT {
        return 0;
    }
    let base = BASE.load(Ordering::Relaxed);
    if base == 0 || record.ExceptionAddress as usize != base + TARGET_RVA {
        return 0;
    }
    let context = &mut *(*info).ContextRecord;
    let ssl = context.Rcx as usize;
    let (old_mode, new_mode, ctx, ctx_mode, ctx_new_mode) = patch(ssl);
    log_line(&format!(
        "hit ssl={:#x} oldMode={} newMode={} ctx={:#x} ctxMode={} ctxNewMode={}",
        ssl, old_mode, new_mode, ctx, ctx_mode, ctx_new_mode
    ));
    context.Rax = 1;
    context.Rip = (base + RET_GADGET_RVA) as u64;
    EXCEPTION_CONTINUE_EXECUTION as i32
}

#[no_mangle]
pub extern "system" fn DllMain(_module: isize, reason: u32, _reserved: *mut core::ffi::c_void) -> i32 {
    if reason == DLL_PROCESS_ATTACH {
        let name: Vec<u16> = "Growtopia.exe\0".encode_utf16().collect();
        let base = unsafe { GetModuleHandleW(name.as_ptr()) } as usize;
        BASE.store(base, Ordering::Relaxed);
        unsafe {
            AddVectoredExceptionHandler(1, Some(veh_handler));
        }
        log_line("ready");
    }
    1
}
