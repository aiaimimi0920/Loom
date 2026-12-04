//! Owns a thread-local top-down BGRA DIB and synchronizes GDI with CPU pixel access.

use std::ffi::c_void;
use std::mem::{size_of, MaybeUninit};
use std::ptr::{null_mut, NonNull};

type Handle = *mut c_void;
type WinBool = i32;

const BI_RGB: u32 = 0;
const DIB_RGB_COLORS: u32 = 0;
const PW_RENDERFULLCONTENT: u32 = 2;
const SRCCOPY: u32 = 0x00CC_0020;

#[repr(C)]
struct BitmapInfoHeader {
    size: u32,
    width: i32,
    height: i32,
    planes: u16,
    bit_count: u16,
    compression: u32,
    image_size: u32,
    x_pels_per_meter: i32,
    y_pels_per_meter: i32,
    colors_used: u32,
    colors_important: u32,
}

#[repr(C)]
struct BitmapInfo {
    header: BitmapInfoHeader,
    colors: [u32; 1],
}

#[link(name = "user32")]
extern "system" {
    fn GetDC(hwnd: Handle) -> Handle;
    fn ReleaseDC(hwnd: Handle, hdc: Handle) -> i32;
    fn PrintWindow(hwnd: Handle, hdc: Handle, flags: u32) -> WinBool;
}

#[link(name = "gdi32")]
extern "system" {
    fn CreateCompatibleDC(hdc: Handle) -> Handle;
    fn DeleteDC(hdc: Handle) -> WinBool;
    fn CreateDIBSection(
        hdc: Handle,
        info: *const BitmapInfo,
        usage: u32,
        bits: *mut Handle,
        section: Handle,
        offset: u32,
    ) -> Handle;
    fn SelectObject(hdc: Handle, object: Handle) -> Handle;
    fn DeleteObject(object: Handle) -> WinBool;
    fn GdiFlush() -> WinBool;
    fn BitBlt(
        dst: Handle,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        src: Handle,
        src_x: i32,
        src_y: i32,
        rop: u32,
    ) -> WinBool;
}

struct ScreenDc(NonNull<c_void>);
impl Drop for ScreenDc {
    fn drop(&mut self) {
        unsafe { ReleaseDC(null_mut(), self.0.as_ptr()) };
    }
}

struct MemoryDc(NonNull<c_void>);
impl Drop for MemoryDc {
    fn drop(&mut self) {
        unsafe { DeleteDC(self.0.as_ptr()) };
    }
}

struct Bitmap(NonNull<c_void>);
impl Drop for Bitmap {
    fn drop(&mut self) {
        unsafe { DeleteObject(self.0.as_ptr()) };
    }
}

pub(super) struct DibCapture {
    // If restoring the previous object fails, deleting the DC still deselects the DIB.
    memory: MemoryDc,
    _bitmap: Bitmap,
    screen: ScreenDc,
    previous: NonNull<c_void>,
    bits: NonNull<[MaybeUninit<u8>]>,
    width: i32,
    height: i32,
}

impl DibCapture {
    pub(super) fn new(width: u32, height: u32) -> Option<Self> {
        let width = i32::try_from(width).ok().filter(|&n| n > 0)?;
        let height = i32::try_from(height).ok().filter(|&n| n > 0)?;
        // 32-bit BI_RGB rows are DWORD aligned with no padding. Bound the allocation
        // before constructing a Rust slice or asking GDI for the backing storage.
        let len = u32::try_from(i64::from(width) * i64::from(height)).ok()?;
        let len = usize::try_from(len.checked_mul(4)?).ok()?;
        if len > isize::MAX as usize {
            return None;
        }
        let info = BitmapInfo {
            header: BitmapInfoHeader {
                size: size_of::<BitmapInfoHeader>() as u32,
                width,
                height: -height,
                planes: 1,
                bit_count: 32,
                compression: BI_RGB,
                image_size: 0,
                x_pels_per_meter: 0,
                y_pels_per_meter: 0,
                colors_used: 0,
                colors_important: 0,
            },
            colors: [0],
        };

        unsafe {
            let screen = ScreenDc(NonNull::new(GetDC(null_mut()))?);
            let memory = MemoryDc(NonNull::new(CreateCompatibleDC(screen.0.as_ptr()))?);
            let mut bits = null_mut();
            let bitmap = Bitmap(NonNull::new(CreateDIBSection(
                screen.0.as_ptr(),
                &info,
                DIB_RGB_COLORS,
                &mut bits,
                null_mut(),
                0,
            ))?);
            let bits = NonNull::slice_from_raw_parts(NonNull::new(bits.cast())?, len);
            // Fresh, system-owned DIB storage is writable and not shared with another DC.
            // Initialize it in case the renderer leaves any pixels (including alpha) untouched.
            let mut bits: NonNull<[MaybeUninit<u8>]> = bits;
            bits.as_mut().fill(MaybeUninit::new(0));
            let previous = NonNull::new(SelectObject(memory.0.as_ptr(), bitmap.0.as_ptr()))?;
            Some(Self {
                memory,
                _bitmap: bitmap,
                screen,
                previous,
                bits,
                width,
                height,
            })
        }
    }

    pub(super) fn print_window(&mut self, hwnd: Handle) -> bool {
        unsafe { PrintWindow(hwnd, self.memory.0.as_ptr(), PW_RENDERFULLCONTENT) != 0 }
    }

    pub(super) fn copy_screen(&mut self, left: i32, top: i32) -> bool {
        // SAFETY: this instance owns the destination and its DC for the whole blit.
        unsafe {
            if GdiFlush() == 0 {
                return false;
            }
            self.bits.as_mut().fill(MaybeUninit::new(0));
            BitBlt(
                self.memory.0.as_ptr(),
                0,
                0,
                self.width,
                self.height,
                self.screen.0.as_ptr(),
                left,
                top,
                SRCCOPY,
            ) != 0
        }
    }

    pub(super) fn pixels(&self) -> Option<&[u8]> {
        // SAFETY: the bitmap owns initialized storage. Flush pending GDI writes
        // before borrowing it; new drawing requires an exclusive borrow.
        unsafe {
            if GdiFlush() == 0 {
                return None;
            }
            Some(NonNull::slice_from_raw_parts(self.bits.cast::<u8>(), self.bits.len()).as_ref())
        }
    }
}

impl Drop for DibCapture {
    fn drop(&mut self) {
        unsafe {
            let _ = GdiFlush();
            let _ = SelectObject(self.memory.0.as_ptr(), self.previous.as_ptr());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[link(name = "gdi32")]
    extern "system" {
        fn PatBlt(hdc: Handle, x: i32, y: i32, w: i32, h: i32, rop: u32) -> WinBool;
    }

    #[test]
    fn rejects_empty_and_overflowing_dib_sizes() {
        assert!(DibCapture::new(0, 1).is_none());
        assert!(DibCapture::new(1, 0).is_none());
        assert!(DibCapture::new(u32::MAX, 1).is_none());
        assert!(DibCapture::new(65_536, 65_536).is_none());
    }

    #[test]
    fn reads_initialized_pixels_and_flushes_real_gdi_drawing() {
        let dib = DibCapture::new(3, 2).expect("allocate a 3x2 DIB");
        assert_eq!(dib.pixels().unwrap(), &[0; 24]);
        let hdc = dib.memory.0.as_ptr();
        assert_ne!(unsafe { PatBlt(hdc, 0, 0, 3, 1, 0x00FF_0062) }, 0); // WHITENESS
        let pixels = dib.pixels().unwrap();
        for (index, pixel) in pixels.chunks_exact(4).enumerate() {
            assert_eq!(&pixel[..3], if index < 3 { &[255; 3] } else { &[0; 3] });
        }
    }
}
