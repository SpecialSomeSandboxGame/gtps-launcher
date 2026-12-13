use std::env;
use std::ffi::c_void;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, HMODULE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::Debug::{ReadProcessMemory, WriteProcessMemory};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows_sys::Win32::System::Memory::{
    VirtualAllocEx, VirtualFreeEx, MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE,
};
use windows_sys::Win32::System::Console::{
    GetConsoleMode, GetStdHandle, SetConsoleCtrlHandler, SetConsoleMode, SetConsoleOutputCP,
    SetConsoleTextAttribute, ENABLE_VIRTUAL_TERMINAL_PROCESSING, FOREGROUND_BLUE, FOREGROUND_GREEN,
    FOREGROUND_INTENSITY, FOREGROUND_RED, STD_OUTPUT_HANDLE,
};
use windows_sys::Win32::System::ProcessStatus::{
    EnumProcessModulesEx, GetModuleBaseNameW, LIST_MODULES_ALL,
};
use windows_sys::Win32::System::Threading::{
    CreateRemoteThread, OpenProcess, WaitForSingleObject, CREATE_NEW_PROCESS_GROUP, DETACHED_PROCESS,
    INFINITE, PROCESS_CREATE_THREAD, PROCESS_QUERY_INFORMATION, PROCESS_VM_OPERATION,
    PROCESS_VM_READ, PROCESS_VM_WRITE,
};

const HOOK_DLL: &[u8] = include_bytes!(env!("TLS_HOOK_DLL"));
const GAME_NAME: &str = "Growtopia.exe";
const TARGET_RVA: usize = 0x1973930;
const DISCORD_URL: &str = "https://discord.specialgrowtopia.web.id/";

static STOP: AtomicBool = AtomicBool::new(false);

type LpThreadStartRoutine = unsafe extern "system" fn(*mut c_void) -> u32;

unsafe extern "system" fn console_handler(_control_type: u32) -> i32 {
    STOP.store(true, Ordering::Relaxed);
    1
}

const ASCII_ART: &str = r"
                                .-+*#+*- :.
                           .=**#*----=. :+=:
                        -+*#+*-+=*=-:
                     :++*#--#-
                   :+***#*:    :=*#+#*#+
                  =*****#++*#++-=-:+:--*+
                 -****=----=.+-=+==.+-:*=
                 =***--=+++=-.  :**:=-*+
                  .-=-:         +*+##*.
                              =**##*.
                           -+*##+.
                       :+*##*:
                   :=**+=.
               -++=:
          .==.
";

// ---------------------------------------------------------------------------
// Tampilan konsol: warna + status langkah yang mudah dipahami pengguna awam.
// ---------------------------------------------------------------------------

const CLR_RESET: u16 = 7;
const CLR_GREEN: u16 = FOREGROUND_GREEN | FOREGROUND_INTENSITY;
const CLR_RED: u16 = FOREGROUND_RED | FOREGROUND_INTENSITY;
const CLR_YELLOW: u16 = FOREGROUND_RED | FOREGROUND_GREEN | FOREGROUND_INTENSITY;
const CLR_CYAN: u16 = FOREGROUND_GREEN | FOREGROUND_BLUE | FOREGROUND_INTENSITY;
const CLR_GRAY: u16 = FOREGROUND_INTENSITY;

fn set_console_color(color: u16) {
    unsafe {
        let handle = GetStdHandle(STD_OUTPUT_HANDLE);
        if handle != INVALID_HANDLE_VALUE {
            SetConsoleTextAttribute(handle, color);
        }
    }
    let _ = std::io::stdout().flush();
}

fn print_highlight(text: &str) {
    set_console_color(FOREGROUND_BLUE | FOREGROUND_INTENSITY);
    print!("{}", text);
    let _ = std::io::stdout().flush();
    set_console_color(CLR_RESET);
}

/// Aktifkan pemrosesan escape terminal agar hyperlink (OSC 8) bisa diklik.
fn enable_vt() {
    unsafe {
        let handle = GetStdHandle(STD_OUTPUT_HANDLE);
        if handle != INVALID_HANDLE_VALUE {
            let mut mode = 0u32;
            if GetConsoleMode(handle, &mut mode) != 0 {
                SetConsoleMode(handle, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING);
            }
        }
    }
}

/// Teks berwarna yang bisa diklik (hyperlink OSC 8). Terminal yang tidak
/// mendukung tetap menampilkan teksnya dengan normal.
fn print_link(text: &str, url: &str) {
    set_console_color(CLR_CYAN);
    print!("\x1b]8;;{}\x1b\\{}\x1b]8;;\x1b\\", url, text);
    let _ = std::io::stdout().flush();
    set_console_color(CLR_RESET);
}

/// Baris status dengan simbol berwarna di depan, lalu pesan dengan warna normal.
fn status(symbol: &str, color: u16, msg: &str) {
    set_console_color(color);
    print!("  {}  ", symbol);
    let _ = std::io::stdout().flush();
    set_console_color(CLR_RESET);
    println!("{}", msg);
}

/// Langkah berhasil.
fn ok(msg: &str) {
    status("✓", CLR_GREEN, msg);
}

/// Langkah sedang berjalan / informasi proses.
fn work(msg: &str) {
    status("»", CLR_CYAN, msg);
}

/// Langkah gagal.
fn fail(msg: &str) {
    status("✗", CLR_RED, msg);
}

/// Peringatan ringan.
fn warn(msg: &str) {
    status("!", CLR_YELLOW, msg);
}

/// Detail teknis (abu-abu, tidak menonjol) untuk yang penasaran / debugging.
fn detail(msg: &str) {
    set_console_color(CLR_GRAY);
    println!("       {}", msg);
    set_console_color(CLR_RESET);
}

/// Saran langkah yang bisa dilakukan pengguna.
fn hint(msg: &str) {
    set_console_color(CLR_GRAY);
    println!("       → {}", msg);
    set_console_color(CLR_RESET);
}

/// Satu baris berbingkai (warna tertentu), lebar isi mengikuti `width`.
fn box_line(text: &str, width: usize, color: u16) {
    set_console_color(color);
    println!("  │ {:<width$} │", text, width = width);
    set_console_color(CLR_RESET);
}

/// Kotak besar hijau yang memberi tahu pengguna semuanya sudah siap.
fn ready_box() {
    let lines = [
        "SIAP DIGUNAKAN",
        "",
        "Silakan buka dan mainkan Growtopia seperti biasa.",
        "Biarkan jendela ini tetap terbuka selama kamu bermain.",
        "Tekan Ctrl+C jika ingin berhenti.",
    ];
    let width = lines.iter().map(|line| line.chars().count()).max().unwrap_or(0);
    set_console_color(CLR_GREEN);
    println!();
    println!("  ┌{}┐", "─".repeat(width + 2));
    set_console_color(CLR_RESET);
    for line in lines {
        box_line(line, width, CLR_GREEN);
    }
    set_console_color(CLR_GREEN);
    println!("  └{}┘", "─".repeat(width + 2));
    println!();
    set_console_color(CLR_RESET);
}

fn print_banner() {
    let art: Vec<&str> = ASCII_ART.lines().filter(|line| !line.trim().is_empty()).collect();
    let width = art
        .iter()
        .map(|line| line.trim_end().chars().count())
        .max()
        .unwrap_or(0);
    let gradient: [u16; 15] = [
        FOREGROUND_BLUE,
        FOREGROUND_BLUE,
        FOREGROUND_BLUE | FOREGROUND_INTENSITY,
        FOREGROUND_BLUE | FOREGROUND_INTENSITY,
        FOREGROUND_GREEN | FOREGROUND_BLUE,
        FOREGROUND_GREEN | FOREGROUND_BLUE,
        FOREGROUND_GREEN | FOREGROUND_BLUE | FOREGROUND_INTENSITY,
        FOREGROUND_GREEN | FOREGROUND_BLUE | FOREGROUND_INTENSITY,
        FOREGROUND_GREEN | FOREGROUND_BLUE,
        FOREGROUND_GREEN | FOREGROUND_BLUE,
        FOREGROUND_BLUE | FOREGROUND_INTENSITY,
        FOREGROUND_BLUE | FOREGROUND_INTENSITY,
        FOREGROUND_BLUE,
        FOREGROUND_BLUE,
        FOREGROUND_BLUE | FOREGROUND_INTENSITY,
    ];
    for (index, line) in art.iter().enumerate() {
        set_console_color(gradient.get(index).copied().unwrap_or(FOREGROUND_BLUE));
        print!("{:<width$}    ", line.trim_end(), width = width);
        let _ = std::io::stdout().flush();
        set_console_color(CLR_RESET);
        match index {
            0 => {
                print!("Dibuat oleh ");
                print_highlight("Special Growtopia");
            }
            1 => print!("Versi: v0.1.0"),
            2 => print_link("[[ Join Discord Community ]]", DISCORD_URL),
            3 => print!("=================================="),
            _ => {}
        }
        println!();
    }
    set_console_color(CLR_GRAY);
    println!("  Menyiapkan Growtopia agar bisa terhubung ke server pribadi.");
    set_console_color(CLR_RESET);
    println!();
}

fn temp_dir() -> PathBuf {
    match env::var_os("TLS_BYPASS_TEMP") {
        Some(value) if !value.is_empty() => PathBuf::from(value),
        _ => env::temp_dir(),
    }
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

fn game_running() -> bool {
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return false;
    }
    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut ok = unsafe { Process32FirstW(snapshot, &mut entry) };
    while ok != 0 {
        let name = String::from_utf16_lossy(&entry.szExeFile);
        if name.trim_end_matches('\0').eq_ignore_ascii_case(GAME_NAME) {
            unsafe { CloseHandle(snapshot) };
            return true;
        }
        ok = unsafe { Process32NextW(snapshot, &mut entry) };
    }
    unsafe { CloseHandle(snapshot) };
    false
}

fn game_candidates() -> Vec<PathBuf> {
    let mut result = Vec::new();
    let mut add = |path: PathBuf| {
        if !result.contains(&path) {
            result.push(path);
        }
    };
    if let Some(root) = env::var_os("LOCALAPPDATA") {
        let root = PathBuf::from(root);
        add(root.join("Growtopia").join(GAME_NAME));
        add(root.join("Programs").join("Growtopia").join(GAME_NAME));
    }
    for key in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(root) = env::var_os(key) {
            let root = PathBuf::from(root);
            add(root.join("Growtopia").join(GAME_NAME));
            add(root.join("Programs").join("Growtopia").join(GAME_NAME));
        }
    }
    if let Some(profile) = env::var_os("USERPROFILE") {
        let profile = PathBuf::from(profile);
        let relative: PathBuf = profile.components().skip(2).collect();
        for letter in b'C'..=b'H' {
            let root = PathBuf::from(format!("{}:\\", letter as char));
            if root.exists() {
                let local = root.join(&relative).join("AppData").join("Local");
                add(local.join("Growtopia").join(GAME_NAME));
                add(local.join("Programs").join("Growtopia").join(GAME_NAME));
            }
        }
    }
    result
}

fn resolve_exe(argument: Option<&String>) -> Result<PathBuf, String> {
    let mut path = argument.map(PathBuf::from);
    if path.is_none() {
        path = env::var_os("GROWTOPIA_EXE").map(PathBuf::from);
    }
    if path.is_none() {
        path = game_candidates().into_iter().find(|candidate| candidate.is_file());
    }
    let mut path = path.ok_or_else(|| {
        format!(
            "{} not found; pass --exe (candidates: {:?})",
            GAME_NAME,
            game_candidates()
        )
    })?;
    if path.is_dir() {
        path = path.join(GAME_NAME);
    }
    if !path.is_file() {
        return Err(format!("executable not found: {}", path.display()));
    }
    Ok(path)
}

fn module_base(handle: HANDLE) -> Option<usize> {
    let mut modules: Vec<HMODULE> = vec![std::ptr::null_mut(); 256];
    let mut needed = 0u32;
    let ok = unsafe {
        EnumProcessModulesEx(
            handle,
            modules.as_mut_ptr(),
            (modules.len() * std::mem::size_of::<HMODULE>()) as u32,
            &mut needed,
            LIST_MODULES_ALL,
        )
    };
    if ok == 0 {
        return None;
    }
    let count = (needed as usize / std::mem::size_of::<HMODULE>()).min(modules.len());
    for module in &modules[..count] {
        let mut name = [0u16; 260];
        let length = unsafe { GetModuleBaseNameW(handle, *module, name.as_mut_ptr(), name.len() as u32) };
        if length == 0 {
            continue;
        }
        let name = String::from_utf16_lossy(&name[..length as usize]);
        if name.eq_ignore_ascii_case(GAME_NAME) {
            return Some(*module as usize);
        }
    }
    None
}

fn read_byte(handle: HANDLE, address: usize) -> u8 {
    let mut value = 0u8;
    let mut read = 0usize;
    unsafe {
        ReadProcessMemory(
            handle,
            address as *const c_void,
            &mut value as *mut u8 as *mut c_void,
            1,
            &mut read,
        )
    };
    value
}

fn write_byte(handle: HANDLE, address: usize, value: u8) -> bool {
    let mut written = 0usize;
    let ok = unsafe {
        WriteProcessMemory(
            handle,
            address as *const c_void,
            &value as *const u8 as *const c_void,
            1,
            &mut written,
        )
    };
    ok != 0
}

fn inject(handle: HANDLE, dll_path: &Path) -> Result<(), String> {
    let mut path_bytes = dll_path.to_string_lossy().as_bytes().to_vec();
    path_bytes.push(0);
    let remote = unsafe {
        VirtualAllocEx(
            handle,
            std::ptr::null(),
            path_bytes.len(),
            MEM_COMMIT | MEM_RESERVE,
            PAGE_READWRITE,
        )
    };
    if remote.is_null() {
        return Err("VirtualAllocEx failed".into());
    }
    let mut written = 0usize;
    let ok = unsafe {
        WriteProcessMemory(
            handle,
            remote,
            path_bytes.as_ptr() as *const c_void,
            path_bytes.len(),
            &mut written,
        )
    };
    if ok == 0 {
        return Err("WriteProcessMemory for DLL path failed".into());
    }
    let kernel = unsafe { GetModuleHandleW(wide("kernel32.dll").as_ptr()) };
    let load_library = unsafe { GetProcAddress(kernel, b"LoadLibraryA\0".as_ptr()) };
    let address = match load_library {
        Some(function) => function as usize,
        None => return Err("LoadLibraryA not found".into()),
    };
    let start: LpThreadStartRoutine = unsafe { std::mem::transmute(address) };
    let thread = unsafe {
        CreateRemoteThread(
            handle,
            std::ptr::null(),
            0,
            Some(start),
            remote as *mut c_void,
            0,
            std::ptr::null_mut(),
        )
    };
    if thread.is_null() {
        unsafe { VirtualFreeEx(handle, remote, 0, MEM_RELEASE) };
        return Err("CreateRemoteThread failed".into());
    }
    unsafe {
        WaitForSingleObject(thread, INFINITE);
        CloseHandle(thread);
        VirtualFreeEx(handle, remote, 0, MEM_RELEASE);
    }
    Ok(())
}

fn tail_log(path: &Path, processed: &mut usize, hits: &mut usize) -> usize {
    let content = fs::read_to_string(path).unwrap_or_default();
    if content.len() <= *processed {
        return 0;
    }
    let new = &content[*processed..];
    *processed = content.len();
    let mut count = 0;
    for line in new.lines() {
        if line.starts_with("hit ") {
            *hits += 1;
            count += 1;
            ok(&format!("Koneksi aman #{} berhasil diproses", *hits));
        } else if line != "ready" {
            // Baris log teknis lain ditampilkan samar saja.
            detail(line);
        }
    }
    count
}

fn alive(process: &mut Child) -> bool {
    matches!(process.try_wait(), Ok(None))
}

struct Args {
    exe: Option<String>,
    cwd: Option<String>,
    wait: f32,
    once: bool,
    quiet_timeout: f32,
}

fn parse_args() -> Result<Args, String> {
    let mut args = Args {
        exe: None,
        cwd: None,
        wait: 0.0,
        once: false,
        quiet_timeout: 0.0,
    };
    let mut iter = env::args().skip(1);
    while let Some(argument) = iter.next() {
        match argument.as_str() {
            "--exe" => args.exe = Some(iter.next().ok_or("--exe needs a value")?),
            "--cwd" => args.cwd = Some(iter.next().ok_or("--cwd needs a value")?),
            "--wait" => {
                let value = iter.next().ok_or("--wait needs a value")?;
                args.wait = value.parse().map_err(|_| "invalid --wait value")?;
            }
            "--quiet-timeout" => {
                let value = iter.next().ok_or("--quiet-timeout needs a value")?;
                args.quiet_timeout = value.parse().map_err(|_| "invalid --quiet-timeout value")?;
            }
            "--once" => args.once = true,
            "--help" => {
                println!("usage: tls_bypass [--exe PATH] [--cwd PATH] [--wait SECONDS] [--once] [--quiet-timeout SECONDS]");
                return Err(String::new());
            }
            other => return Err(format!("unknown argument: {}", other)),
        }
    }
    Ok(args)
}

fn run() -> i32 {
    unsafe { SetConsoleOutputCP(65001) };
    enable_vt();
    print_banner();
    let args = match parse_args() {
        Ok(args) => args,
        Err(message) => {
            if !message.is_empty() {
                eprintln!("{}", message);
            }
            return 2;
        }
    };
    unsafe { SetConsoleCtrlHandler(Some(console_handler), 1) };
    if game_running() {
        fail("Growtopia sedang terbuka.");
        hint("Tutup dulu gamenya sepenuhnya, lalu jalankan alat ini lagi.");
        return 2;
    }
    let exe = match resolve_exe(args.exe.as_ref()) {
        Ok(path) => path,
        Err(_) => {
            fail("Tidak menemukan Growtopia di komputer ini.");
            hint("Pastikan game sudah terpasang, atau seret file Growtopia.exe ke alat ini.");
            return 2;
        }
    };
    let cwd = args.cwd.as_ref().map(PathBuf::from).unwrap_or_else(|| exe.parent().unwrap().to_path_buf());
    let temp = temp_dir();
    if let Err(error) = fs::create_dir_all(&temp) {
        fail("Gagal menyiapkan folder sementara.");
        detail(&format!("{}: {}", temp.display(), error));
        return 1;
    }
    ok("Growtopia ditemukan.");
    detail(&format!("Lokasi: {}", exe.display()));

    let dll_path = temp.join("tls_bypass_hook.dll");
    if let Err(error) = OpenOptions::new().write(true).create(true).truncate(true).open(&dll_path).and_then(|mut file| file.write_all(HOOK_DLL)) {
        fail("Gagal menyiapkan modul keamanan.");
        detail(&format!("{}", error));
        return 1;
    }

    work("Menjalankan Growtopia...");
    let mut process = match Command::new(&exe)
        .current_dir(&cwd)
        .creation_flags(CREATE_NEW_PROCESS_GROUP | DETACHED_PROCESS)
        .env("TLS_BYPASS_TEMP", &temp)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(process) => process,
        Err(error) => {
            fail("Gagal menjalankan Growtopia.");
            detail(&format!("{}", error));
            return 1;
        }
    };
    let pid = process.id();
    ok("Growtopia berhasil dijalankan.");
    thread::sleep(Duration::from_millis(1000));
    let handle = unsafe {
        OpenProcess(
            PROCESS_QUERY_INFORMATION | PROCESS_VM_READ | PROCESS_VM_WRITE | PROCESS_VM_OPERATION | PROCESS_CREATE_THREAD,
            0,
            pid,
        )
    };
    if handle.is_null() {
        fail("Gagal mengakses game.");
        hint("Coba jalankan alat ini sebagai Administrator (klik kanan > Run as administrator).");
        return 1;
    }
    let base = match module_base(handle) {
        Some(base) => base,
        None => {
            fail("Gagal membaca Growtopia.");
            hint("Tutup game, lalu coba jalankan lagi.");
            return 1;
        }
    };
    let target = base + TARGET_RVA;
    detail(&format!("base=0x{:x} target=0x{:x}", base, target));

    work("Memasang modul keamanan...");
    if let Err(message) = inject(handle, &dll_path) {
        fail("Gagal memasang modul keamanan.");
        detail(&message);
        return 1;
    }
    let _ = fs::remove_file(&dll_path);
    ok("Modul keamanan terpasang.");

    work("Menunggu game siap...");
    let log_path = temp.join(format!("tls_bypass_{}.log", pid));
    let ready_deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < ready_deadline {
        if fs::read_to_string(&log_path).unwrap_or_default().contains("ready") {
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }
    thread::sleep(Duration::from_secs(2));
    if !alive(&mut process) {
        fail("Growtopia tertutup sebelum siap.");
        hint("Coba jalankan lagi; jika terus terjadi, pastikan game bisa dibuka normal dulu.");
        return 2;
    }
    let decrypt_deadline = Instant::now() + Duration::from_secs(10);
    let mut original_byte = 0u8;
    while Instant::now() < decrypt_deadline {
        original_byte = read_byte(handle, target);
        if original_byte != 0 {
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }
    if original_byte == 0 {
        fail("Game belum siap tepat waktu.");
        hint("Tutup game, lalu jalankan alat ini sekali lagi.");
        return 1;
    }
    detail(&format!("original byte=0x{:02x}", original_byte));
    if !write_byte(handle, target, 0xCC) {
        fail("Gagal mengaktifkan perlindungan.");
        return 1;
    }
    ok("Perlindungan SSL aktif.");

    let mut processed = 0usize;
    let mut hits = 0usize;
    let started = Instant::now();
    let mut quiet = Instant::now();

    if args.once {
        work("Menunggu koneksi pertama...");
        let first_deadline = Instant::now() + Duration::from_secs(30);
        while Instant::now() < first_deadline && hits == 0 && alive(&mut process) {
            tail_log(&log_path, &mut processed, &mut hits);
            thread::sleep(Duration::from_millis(50));
        }
        if hits > 0 {
            while Instant::now() < first_deadline && alive(&mut process) {
                let previous = hits;
                tail_log(&log_path, &mut processed, &mut hits);
                if hits != previous {
                    quiet = Instant::now();
                }
                if quiet.elapsed() >= Duration::from_secs(5) {
                    break;
                }
                thread::sleep(Duration::from_millis(50));
            }
        }
        write_byte(handle, target, original_byte);
    } else {
        ready_box();
        loop {
            if STOP.load(Ordering::Relaxed) {
                warn("Dihentikan oleh pengguna.");
                break;
            }
            if !alive(&mut process) {
                break;
            }
            if args.wait > 0.0 && started.elapsed() >= Duration::from_secs_f32(args.wait) {
                warn("Batas waktu tercapai.");
                break;
            }
            let previous = hits;
            tail_log(&log_path, &mut processed, &mut hits);
            if hits != previous {
                quiet = Instant::now();
            }
            let current = read_byte(handle, target);
            if current == 0 {
                warn("Growtopia sudah ditutup.");
                break;
            }
            if current != 0xCC {
                write_byte(handle, target, 0xCC);
            }
            if args.quiet_timeout > 0.0
                && hits > 0
                && quiet.elapsed() >= Duration::from_secs_f32(args.quiet_timeout)
            {
                warn("Tidak ada aktivitas baru, berhenti otomatis.");
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
        if alive(&mut process) {
            write_byte(handle, target, original_byte);
        }
    }
    tail_log(&log_path, &mut processed, &mut hits);
    let _ = fs::remove_file(&log_path);
    let _ = fs::remove_file(&dll_path);
    unsafe { CloseHandle(handle) };

    println!();
    if hits > 0 {
        ok(&format!("Selesai. Total {} koneksi aman diproses.", hits));
        0
    } else {
        warn("Selesai, tapi belum ada koneksi yang diproses.");
        hint("Pastikan kamu benar-benar masuk/login di dalam game saat alat ini berjalan.");
        2
    }
}

fn main() {
    std::process::exit(run())
}
