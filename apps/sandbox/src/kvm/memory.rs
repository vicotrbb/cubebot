//! Devices copy through guest memory and never hold references into it, because the guest may change any byte at any time.
use nix::{
    errno::Errno,
    sys::mman::{MapFlags, ProtFlags, mmap_anonymous},
};
use std::{
    io,
    num::NonZeroUsize,
    ptr::NonNull,
    sync::atomic::{AtomicU16, Ordering},
};

/// Guest addresses from here up to 4 GiB hold the device windows, the IOAPIC and the local APIC, so RAM beyond
/// this much continues at [`HIGH`].
pub const HOLE: u64 = 0xd000_0000;
pub const HIGH: u64 = 1 << 32;

pub struct GuestMemory {
    base: NonNull<u8>,
    size: usize,
}

// The mapping is never unmapped, and every access goes through raw copies or atomics.
unsafe impl Send for GuestMemory {}
unsafe impl Sync for GuestMemory {}

impl GuestMemory {
    pub fn map(size: usize) -> io::Result<Self> {
        let base = unsafe {
            mmap_anonymous(
                None,
                NonZeroUsize::new(size).ok_or(Errno::EINVAL)?,
                ProtFlags::PROT_READ | ProtFlags::PROT_WRITE,
                MapFlags::MAP_PRIVATE | MapFlags::MAP_NORESERVE,
            )
        }
        .map_err(|error| io::Error::other(format!("mmap guest memory: {error}")))?;
        Ok(Self {
            base: base.cast(),
            size,
        })
    }

    pub fn host_address(&self) -> u64 {
        self.base.as_ptr() as u64
    }

    pub fn size(&self) -> usize {
        self.size
    }

    /// The bytes guest RAM holds below [`HOLE`]; the rest of the mapping is RAM from [`HIGH`].
    pub fn low(&self) -> usize {
        self.size.min(HOLE as usize)
    }

    /// For loading the guest image; exclusive access proves no vCPU or device shares it yet.
    pub fn as_mut_slice(&mut self) -> &mut [u8] {
        unsafe { std::slice::from_raw_parts_mut(self.base.as_ptr(), self.size) }
    }

    pub fn read(&self, address: u64, buffer: &mut [u8]) -> io::Result<()> {
        let start = self.offset(address, buffer.len())?;
        unsafe {
            std::ptr::copy_nonoverlapping(
                self.base.as_ptr().add(start),
                buffer.as_mut_ptr(),
                buffer.len(),
            );
        }
        Ok(())
    }

    pub fn write(&self, address: u64, bytes: &[u8]) -> io::Result<()> {
        let start = self.offset(address, bytes.len())?;
        unsafe {
            std::ptr::copy_nonoverlapping(
                bytes.as_ptr(),
                self.base.as_ptr().add(start),
                bytes.len(),
            );
        }
        Ok(())
    }

    /// Ring indices are read and published atomically so they order the ring entries around them.
    pub fn load_u16(&self, address: u64) -> io::Result<u16> {
        Ok(self.atomic_u16(address)?.load(Ordering::Acquire))
    }

    pub fn store_u16(&self, address: u64, value: u16) -> io::Result<()> {
        self.atomic_u16(address)?.store(value, Ordering::Release);
        Ok(())
    }

    fn atomic_u16(&self, address: u64) -> io::Result<&AtomicU16> {
        if !address.is_multiple_of(2) {
            return Err(invalid("misaligned virtqueue index"));
        }
        let start = self.offset(address, 2)?;
        Ok(unsafe { AtomicU16::from_ptr(self.base.as_ptr().add(start).cast()) })
    }

    /// Where a guest physical range sits in the mapping; it never spans the hole.
    fn offset(&self, address: u64, len: usize) -> io::Result<usize> {
        let low = self.low() as u64;
        let (start, end) = if address < low {
            (address, low)
        } else if address >= HIGH {
            ((address - HIGH).saturating_add(low), self.size as u64)
        } else {
            (u64::MAX, 0)
        };
        start
            .checked_add(len as u64)
            .filter(|&last| last <= end)
            .map(|_| start as usize)
            .ok_or_else(|| invalid("guest address outside guest memory"))
    }
}

pub fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_stay_inside_guest_memory() {
        let memory = GuestMemory::map(4096).unwrap();
        memory.write(4090, b"abcdef").unwrap();
        let mut bytes = [0; 6];
        memory.read(4090, &mut bytes).unwrap();
        assert_eq!(&bytes, b"abcdef");
        assert!(memory.write(4091, b"abcdef").is_err());
        assert!(memory.read(u64::MAX, &mut bytes).is_err());
        memory.store_u16(8, 0x1234).unwrap();
        assert_eq!(memory.load_u16(8).unwrap(), 0x1234);
        assert!(memory.load_u16(9).is_err());
        assert!(memory.load_u16(4096).is_err());
    }

    #[test]
    fn ram_past_the_hole_continues_at_four_gibibytes() {
        // MAP_NORESERVE: only the pages touched below are backed.
        let memory = GuestMemory::map(HOLE as usize + 8192).unwrap();
        assert_eq!(memory.low(), HOLE as usize);
        memory.write(HIGH, b"high").unwrap();
        let mut bytes = [0; 4];
        memory.read(HIGH, &mut bytes).unwrap();
        assert_eq!(&bytes, b"high");
        let mapped =
            unsafe { std::slice::from_raw_parts(memory.base.as_ptr().add(HOLE as usize), 4) };
        assert_eq!(mapped, b"high");
        assert!(memory.write(HOLE, b"x").is_err(), "the hole is not RAM");
        assert!(
            memory.write(HOLE - 2, b"abcd").is_err(),
            "a copy never spans the hole"
        );
        assert!(memory.write(HIGH + 8190, b"abcd").is_err());
        assert!(memory.write(HIGH + 8188, b"abcd").is_ok());
    }

    #[test]
    fn small_guests_have_no_ram_at_four_gibibytes() {
        let memory = GuestMemory::map(4096).unwrap();
        assert!(memory.write(HIGH, b"x").is_err());
    }
}
