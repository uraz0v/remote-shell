// === START: [2026-12-14] Прямой Win32 ConPTY (dwFlags = 0) без INHERIT_CURSOR/WIN32_INPUT_MODE ===
use std::ffi::{c_void, OsStr};
use std::fs::File;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{FromRawHandle, RawHandle};
use std::path::Path;
use std::ptr;

type HANDLE = *mut c_void;
type HPCON = *mut c_void;
type DWORD = u32;
type BOOL = i32;
type HRESULT = i32;

const INVALID_HANDLE_VALUE: HANDLE = (-1isize) as HANDLE;
const EXTENDED_STARTUPINFO_PRESENT: DWORD = 0x0008_0000;
const PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE: usize = 0x0002_0016;

#[repr(C)]
#[derive(Copy, Clone)]
struct COORD {
    x: i16,
    y: i16,
}

#[repr(C)]
struct STARTUPINFOW {
    cb: DWORD,
    lp_reserved: *mut u16,
    lp_desktop: *mut u16,
    lp_title: *mut u16,
    dw_x: DWORD,
    dw_y: DWORD,
    dw_x_size: DWORD,
    dw_y_size: DWORD,
    dw_x_count_chars: DWORD,
    dw_y_count_chars: DWORD,
    dw_fill_attribute: DWORD,
    dw_flags: DWORD,
    w_show_window: u16,
    cb_reserved2: u16,
    lp_reserved2: *mut u8,
    h_std_input: HANDLE,
    h_std_output: HANDLE,
    h_std_error: HANDLE,
}

#[repr(C)]
struct STARTUPINFOEXW {
    startup_info: STARTUPINFOW,
    lp_attribute_list: *mut c_void,
}

#[repr(C)]
struct PROCESS_INFORMATION {
    h_process: HANDLE,
    h_thread: HANDLE,
    dw_process_id: DWORD,
    dw_thread_id: DWORD,
}

#[link(name = "kernel32")]
extern "system" {
    fn CreatePipe(
        h_read_pipe: *mut HANDLE,
        h_write_pipe: *mut HANDLE,
        lp_pipe_attributes: *mut c_void,
        n_size: DWORD,
    ) -> BOOL;
    fn CloseHandle(h_object: HANDLE) -> BOOL;
    fn CreatePseudoConsole(
        size: COORD,
        h_input: HANDLE,
        h_output: HANDLE,
        dw_flags: DWORD,
        ph_pc: *mut HPCON,
    ) -> HRESULT;
    fn ResizePseudoConsole(h_pc: HPCON, size: COORD) -> HRESULT;
    fn ClosePseudoConsole(h_pc: HPCON);
    fn InitializeProcThreadAttributeList(
        lp_attribute_list: *mut c_void,
        dw_attribute_count: DWORD,
        dw_flags: DWORD,
        lp_size: *mut usize,
    ) -> BOOL;
    fn UpdateProcThreadAttribute(
        lp_attribute_list: *mut c_void,
        dw_flags: DWORD,
        attribute: usize,
        lp_value: *mut c_void,
        cb_size: usize,
        lp_previous_value: *mut c_void,
        lp_return_size: *mut usize,
    ) -> BOOL;
    fn DeleteProcThreadAttributeList(lp_attribute_list: *mut c_void);
    fn CreateProcessW(
        lp_application_name: *const u16,
        lp_command_line: *mut u16,
        lp_process_attributes: *mut c_void,
        lp_thread_attributes: *mut c_void,
        b_inherit_handles: BOOL,
        dw_creation_flags: DWORD,
        lp_environment: *mut c_void,
        lp_current_directory: *const u16,
        lp_startup_info: *mut STARTUPINFOW,
        lp_process_information: *mut PROCESS_INFORMATION,
    ) -> BOOL;
    fn TerminateProcess(h_process: HANDLE, u_exit_code: u32) -> BOOL;
    fn WaitForSingleObject(h_handle: HANDLE, dw_milliseconds: DWORD) -> DWORD;
}

const INFINITE: DWORD = 0xFFFF_FFFF;

fn to_wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

struct WinConPtyHandles {
    h_pc: Option<HPCON>,
    h_process: Option<HANDLE>,
}

unsafe impl Send for WinConPtyHandles {}

pub struct WinConPty {
    inner: std::sync::Arc<std::sync::Mutex<WinConPtyHandles>>,
}

unsafe impl Send for WinConPty {}

impl WinConPtyHandles {
    fn close_pseudo_console_only(&mut self) {
        if let Some(h_pc) = self.h_pc.take() {
            unsafe {
                ClosePseudoConsole(h_pc);
            }
        }
    }

    fn terminate_and_close(&mut self) {
        if let Some(h_proc) = self.h_process {
            unsafe {
                let _ = TerminateProcess(h_proc, 0);
            }
        }
        self.close_pseudo_console_only();
    }
}

impl WinConPty {
    pub fn spawn(
        exe: &str,
        args: &[&str],
        cwd: &Path,
        cols: u16,
        rows: u16,
    ) -> io::Result<(Self, File, File)> {
        let mut in_read: HANDLE = INVALID_HANDLE_VALUE;
        let mut in_write: HANDLE = INVALID_HANDLE_VALUE;
        let mut out_read: HANDLE = INVALID_HANDLE_VALUE;
        let mut out_write: HANDLE = INVALID_HANDLE_VALUE;

        unsafe {
            if CreatePipe(&mut in_read, &mut in_write, ptr::null_mut(), 0) == 0 {
                return Err(io::Error::last_os_error());
            }
            if CreatePipe(&mut out_read, &mut out_write, ptr::null_mut(), 0) == 0 {
                let err = io::Error::last_os_error();
                CloseHandle(in_read);
                CloseHandle(in_write);
                return Err(err);
            }

            let mut h_pc: HPCON = ptr::null_mut();
            let hr = CreatePseudoConsole(
                COORD {
                    x: cols.max(2) as i16,
                    y: rows.max(2) as i16,
                },
                in_read,
                out_write,
                0, // Важно: dwFlags = 0 (без INHERIT_CURSOR и WIN32_INPUT_MODE)
                &mut h_pc,
            );
            if hr != 0 || h_pc.is_null() {
                CloseHandle(in_read);
                CloseHandle(in_write);
                CloseHandle(out_read);
                CloseHandle(out_write);
                return Err(io::Error::other(format!(
                    "CreatePseudoConsole failed: HRESULT 0x{hr:08X}"
                )));
            }

            let mut attr_size: usize = 0;
            InitializeProcThreadAttributeList(ptr::null_mut(), 1, 0, &mut attr_size);
            let mut attr_buf = vec![0u8; attr_size.max(64)];
            let attr_list = attr_buf.as_mut_ptr().cast::<c_void>();
            if InitializeProcThreadAttributeList(attr_list, 1, 0, &mut attr_size) == 0 {
                let err = io::Error::last_os_error();
                ClosePseudoConsole(h_pc);
                CloseHandle(in_read);
                CloseHandle(in_write);
                CloseHandle(out_read);
                CloseHandle(out_write);
                return Err(err);
            }

            if UpdateProcThreadAttribute(
                attr_list,
                0,
                PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE,
                h_pc,
                std::mem::size_of::<HPCON>(),
                ptr::null_mut(),
                ptr::null_mut(),
            ) == 0
            {
                let err = io::Error::last_os_error();
                DeleteProcThreadAttributeList(attr_list);
                ClosePseudoConsole(h_pc);
                CloseHandle(in_read);
                CloseHandle(in_write);
                CloseHandle(out_read);
                CloseHandle(out_write);
                return Err(err);
            }

            let mut si: STARTUPINFOEXW = std::mem::zeroed();
            si.startup_info.cb = std::mem::size_of::<STARTUPINFOEXW>() as DWORD;
            si.lp_attribute_list = attr_list;

            let mut cmdline = if exe.contains(' ') {
                format!("\"{exe}\"")
            } else {
                exe.to_string()
            };
            for a in args {
                cmdline.push(' ');
                cmdline.push_str(a);
            }
            let mut cmd_w = to_wide_null(&cmdline);
            let cwd_w = to_wide_null(&cwd.to_string_lossy());

            let mut pi: PROCESS_INFORMATION = std::mem::zeroed();
            let ok = CreateProcessW(
                ptr::null(),
                cmd_w.as_mut_ptr(),
                ptr::null_mut(),
                ptr::null_mut(),
                0,
                EXTENDED_STARTUPINFO_PRESENT,
                ptr::null_mut(),
                cwd_w.as_ptr(),
                &mut si.startup_info,
                &mut pi,
            );

            DeleteProcThreadAttributeList(attr_list);
            CloseHandle(in_read);
            CloseHandle(out_write);

            if ok == 0 {
                let err = io::Error::last_os_error();
                ClosePseudoConsole(h_pc);
                CloseHandle(in_write);
                CloseHandle(out_read);
                return Err(err);
            }

            CloseHandle(pi.h_thread);
            let reader = File::from_raw_handle(out_read as RawHandle);
            let writer = File::from_raw_handle(in_write as RawHandle);
            let inner = std::sync::Arc::new(std::sync::Mutex::new(WinConPtyHandles {
                h_pc: Some(h_pc),
                h_process: Some(pi.h_process),
            }));
            let watch_inner = std::sync::Arc::clone(&inner);
            let raw_proc = pi.h_process as usize;
            std::thread::spawn(move || unsafe {
                let _ = WaitForSingleObject(raw_proc as HANDLE, INFINITE);
                if let Ok(mut guard) = watch_inner.lock() {
                    guard.close_pseudo_console_only();
                    if let Some(h_proc) = guard.h_process.take() {
                        CloseHandle(h_proc);
                    }
                }
            });

            Ok((Self { inner }, reader, writer))
        }
    }

    pub fn resize(&self, cols: u16, rows: u16) {
        if let Ok(guard) = self.inner.lock() {
            if let Some(h_pc) = guard.h_pc {
                unsafe {
                    let _ = ResizePseudoConsole(
                        h_pc,
                        COORD {
                            x: cols.max(2) as i16,
                            y: rows.max(2) as i16,
                        },
                    );
                }
            }
        }
    }
}

impl Drop for WinConPty {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.terminate_and_close();
        }
    }
}
// === END: [2026-12-14] Прямой Win32 ConPTY (dwFlags = 0) без INHERIT_CURSOR/WIN32_INPUT_MODE ===
