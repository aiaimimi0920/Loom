//! Register the desktop shell (not the daemon) for this Windows user only.
use std::{io, os::windows::ffi::OsStrExt, path::Path, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS},
    System::Registry::{
        RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ,
    },
};

const RUN: *const u16 = windows_sys::w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const NAME: *const u16 = windows_sys::w!("Loom");

fn command(path: &Path) -> io::Result<Vec<u16>> {
    let value: Vec<_> = [34]
        .into_iter()
        .chain(path.as_os_str().encode_wide())
        .chain([34, 0])
        .collect();
    if value.len() > 261 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Startup command exceeds the Windows Run limit",
        ));
    }
    Ok(value)
}

fn check(status: u32) -> io::Result<()> {
    if status == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(status as i32))
    }
}

fn matches_entry(key: *const u16, name: *const u16, expected: &[u16]) -> io::Result<bool> {
    let mut buffer = [0u16; 512];
    let mut bytes = std::mem::size_of_val(&buffer) as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            name,
            RRF_RT_REG_SZ,
            null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(false);
    }
    check(status)?;
    Ok(buffer.get(..bytes as usize / 2) == Some(expected))
}

fn write_entry(
    key: *const u16,
    name: *const u16,
    command: &[u16],
    enabled: bool,
) -> io::Result<()> {
    let status = unsafe {
        if enabled {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key,
                name,
                REG_SZ,
                command.as_ptr().cast(),
                std::mem::size_of_val(command) as u32,
            )
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, key, name)
        }
    };
    if !enabled && status == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    check(status)
}

pub(super) fn enabled() -> io::Result<bool> {
    matches_entry(RUN, NAME, &command(&std::env::current_exe()?)?)
}

pub(super) fn set_enabled(enabled: bool) -> io::Result<()> {
    write_entry(RUN, NAME, &command(&std::env::current_exe()?)?, enabled)
}

#[test]
fn round_trip_non_startup_registry_value() {
    let key = windows_sys::w!("Software");
    let name: Vec<_> = format!("Loom-test-{}\0", std::process::id())
        .encode_utf16()
        .collect();
    let cmd = command(Path::new(r"C:\Program Files\桌面\Loom.exe")).unwrap();
    assert_eq!(
        String::from_utf16(&cmd).unwrap(),
        "\"C:\\Program Files\\桌面\\Loom.exe\"\0"
    );
    assert!(!matches_entry(key, name.as_ptr(), &cmd).unwrap());
    write_entry(key, name.as_ptr(), &cmd, true).unwrap();
    assert!(matches_entry(key, name.as_ptr(), &cmd).unwrap());
    write_entry(key, name.as_ptr(), &cmd, false).unwrap();
    assert!(!matches_entry(key, name.as_ptr(), &cmd).unwrap());
}
