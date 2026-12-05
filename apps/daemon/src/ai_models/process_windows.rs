use std::ffi::OsStr;
use std::io;
use std::mem::{size_of, zeroed};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{HANDLE, WAIT_TIMEOUT};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, MIB_TCPROW_OWNER_PID, TCP_TABLE_OWNER_PID_LISTENER,
};
use windows_sys::Win32::System::JobObjects::{
    CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
use windows_sys::Win32::System::Threading::{
    CreateProcessW, DeleteProcThreadAttributeList, InitializeProcThreadAttributeList,
    UpdateProcThreadAttribute, WaitForSingleObject, CREATE_NO_WINDOW, CREATE_UNICODE_ENVIRONMENT,
    EXTENDED_STARTUPINFO_PRESENT, PROCESS_INFORMATION, PROC_THREAD_ATTRIBUTE_JOB_LIST,
    STARTUPINFOEXW,
};

pub(super) struct RuntimeProcess {
    // Drop the job first: the kernel terminates its entire process tree even after a daemon crash.
    _job: OwnedHandle,
    child: OwnedHandle,
    pid: u32,
}

struct JobAttributes {
    storage: Vec<usize>,
}

impl JobAttributes {
    fn new(job: &HANDLE) -> io::Result<Self> {
        let mut bytes = 0;
        // SAFETY: the first call obtains the allocation size; the second initializes aligned storage.
        unsafe { InitializeProcThreadAttributeList(null_mut(), 1, 0, &mut bytes) };
        if bytes == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut storage = vec![0; bytes.div_ceil(size_of::<usize>())];
        if unsafe {
            InitializeProcThreadAttributeList(storage.as_mut_ptr().cast(), 1, 0, &mut bytes)
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        let mut attributes = Self { storage };
        // The job handle remains alive until after CreateProcessW.
        if unsafe {
            UpdateProcThreadAttribute(
                attributes.ptr(),
                0,
                PROC_THREAD_ATTRIBUTE_JOB_LIST as usize,
                (job as *const HANDLE).cast(),
                size_of::<HANDLE>(),
                null_mut(),
                null_mut(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(attributes)
    }

    fn ptr(&mut self) -> *mut std::ffi::c_void {
        self.storage.as_mut_ptr().cast()
    }
}

impl Drop for JobAttributes {
    fn drop(&mut self) {
        // SAFETY: only successfully initialized attribute lists are stored.
        unsafe { DeleteProcThreadAttributeList(self.ptr()) };
    }
}

impl RuntimeProcess {
    pub(super) fn spawn(executable: &Path, args: &[&str]) -> io::Result<Self> {
        fn wide(value: &OsStr) -> Vec<u16> {
            value.encode_wide().chain([0]).collect()
        }
        let application = wide(executable.as_os_str());
        let working_dir = wide(executable.parent().unwrap().as_os_str());
        let mut command_line = Vec::new();
        quote(&mut command_line, executable.as_os_str());
        for arg in args {
            command_line.push(u16::from(b' '));
            quote(&mut command_line, OsStr::new(arg));
        }
        command_line.push(0);
        // Do not inherit provider credentials, proxy settings or LLAMA_* overrides.
        let mut environment = Vec::new();
        for variable in ["SystemRoot", "TEMP", "TMP", "WINDIR"] {
            if let Some(value) = std::env::var_os(variable) {
                environment.extend(OsStr::new(variable).encode_wide());
                environment.push(u16::from(b'='));
                environment.extend(wide(&value));
            }
        }
        if environment.is_empty() {
            environment.push(0);
        }
        environment.push(0);
        // SAFETY: handle ownership is adopted immediately, pointers are to initialized
        // buffers, and CreateProcessW attaches the child to the job before execution.
        unsafe {
            let raw = CreateJobObjectW(null(), null());
            if raw.is_null() {
                return Err(io::Error::last_os_error());
            }
            let job = OwnedHandle::from_raw_handle(raw);
            let mut limit: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = zeroed();
            limit.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if SetInformationJobObject(
                raw,
                JobObjectExtendedLimitInformation,
                (&limit as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }
            let mut attributes = JobAttributes::new(&raw)?;
            let mut startup: STARTUPINFOEXW = zeroed();
            startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
            startup.lpAttributeList = attributes.ptr();
            let mut info: PROCESS_INFORMATION = zeroed();
            if CreateProcessW(
                application.as_ptr(),
                command_line.as_mut_ptr(),
                null(),
                null(),
                0,
                EXTENDED_STARTUPINFO_PRESENT | CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT,
                environment.as_ptr().cast(),
                working_dir.as_ptr(),
                &startup.StartupInfo,
                &mut info,
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }
            drop(OwnedHandle::from_raw_handle(info.hThread));
            Ok(Self {
                _job: job,
                child: OwnedHandle::from_raw_handle(info.hProcess),
                pid: info.dwProcessId,
            })
        }
    }

    pub(super) fn alive(&mut self) -> bool {
        // SAFETY: the owned process handle remains open.
        unsafe { WaitForSingleObject(self.child.as_raw_handle(), 0) == WAIT_TIMEOUT }
    }

    pub(super) fn owns_port(&self, port: u16) -> bool {
        const AF_INET: u32 = 2;
        let mut bytes = 0;
        // SAFETY: the API returns the needed length and then writes within the supplied buffer.
        unsafe {
            GetExtendedTcpTable(
                null_mut(),
                &mut bytes,
                0,
                AF_INET,
                TCP_TABLE_OWNER_PID_LISTENER,
                0,
            );
            if !(4..=4 * 1024 * 1024).contains(&bytes) {
                return false;
            }
            let mut buffer = vec![0u32; (bytes as usize).div_ceil(4)];
            if GetExtendedTcpTable(
                buffer.as_mut_ptr().cast(),
                &mut bytes,
                0,
                AF_INET,
                TCP_TABLE_OWNER_PID_LISTENER,
                0,
            ) != 0
            {
                return false;
            }
            let count = buffer[0] as usize;
            if count > (bytes as usize).saturating_sub(4) / size_of::<MIB_TCPROW_OWNER_PID>() {
                return false;
            }
            let rows = std::slice::from_raw_parts(
                buffer.as_ptr().add(1).cast::<MIB_TCPROW_OWNER_PID>(),
                count,
            );
            let mut listeners = rows.iter().filter(|row| {
                row.dwLocalPort as u16 == port.to_be()
                    && matches!(row.dwLocalAddr.to_ne_bytes(), [127, 0, 0, 1] | [0, 0, 0, 0])
            });
            matches!(listeners.next(), Some(row) if row.dwOwningPid == self.pid
                && row.dwLocalAddr.to_ne_bytes() == [127, 0, 0, 1])
                && listeners.next().is_none()
        }
    }
}

fn quote(line: &mut Vec<u16>, value: &OsStr) {
    const BACKSLASH: u16 = b'\\' as u16;
    const QUOTE: u16 = b'"' as u16;
    line.push(QUOTE);
    let mut slashes = 0;
    for c in value.encode_wide() {
        match c {
            BACKSLASH => slashes += 1,
            QUOTE => {
                line.extend(std::iter::repeat_n(BACKSLASH, 2 * slashes + 1));
                line.push(c);
                slashes = 0;
            }
            _ => {
                line.extend(std::iter::repeat_n(BACKSLASH, slashes));
                line.push(c);
                slashes = 0;
            }
        }
    }
    line.extend(std::iter::repeat_n(BACKSLASH, 2 * slashes));
    line.push(QUOTE);
}
