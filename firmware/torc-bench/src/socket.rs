//! Linux SocketCAN. The interface has to be up at 1 Mbit/s already.

use crate::frames::Frame;
use crate::link::Bus;
use std::ffi::CString;
use std::io;
use std::mem::{size_of, zeroed};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::time::{Duration, Instant};

pub struct Socket {
    fd: OwnedFd,
    start: Instant,
}

impl Socket {
    pub fn open(interface: &str) -> io::Result<Self> {
        let name = CString::new(interface)?;
        // SAFETY: plain system calls. Every pointer is to a live value of the size given.
        unsafe {
            let index = libc::if_nametoindex(name.as_ptr());
            if index == 0 {
                return Err(io::Error::last_os_error());
            }
            let fd = libc::socket(libc::PF_CAN, libc::SOCK_RAW | libc::SOCK_CLOEXEC | libc::SOCK_NONBLOCK, libc::CAN_RAW);
            if fd < 0 {
                return Err(io::Error::last_os_error());
            }
            let fd = OwnedFd::from_raw_fd(fd);
            let mut address: libc::sockaddr_can = zeroed();
            address.can_family = libc::AF_CAN as _;
            address.can_ifindex = index as _;
            let size = size_of::<libc::sockaddr_can>() as libc::socklen_t;
            if libc::bind(fd.as_raw_fd(), (&raw const address).cast(), size) < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(Self { fd, start: Instant::now() })
        }
    }
}

impl Bus for Socket {
    fn send(&mut self, frame: Frame) -> io::Result<()> {
        // SAFETY: `can_frame` is plain data, and the size is its own.
        let sent = unsafe {
            let mut raw: libc::can_frame = zeroed();
            raw.can_id = frame.id as u32;
            raw.can_dlc = frame.length as u8;
            raw.data = frame.data;
            libc::write(self.fd.as_raw_fd(), (&raw const raw).cast(), size_of::<libc::can_frame>())
        };
        if sent == size_of::<libc::can_frame>() as isize { Ok(()) } else { Err(io::Error::last_os_error()) }
    }

    fn receive(&mut self, wait: Duration) -> io::Result<Option<Frame>> {
        let mut poll = libc::pollfd { fd: self.fd.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        // Rounded up: 0 ms would spin.
        let wait = wait.as_micros().div_ceil(1000).min(1000) as i32;
        // SAFETY: one `pollfd`, and a buffer of the size given.
        let (got, raw) = unsafe {
            match libc::poll(&mut poll, 1, wait) {
                0 => return Ok(None),
                n if n < 0 => {
                    let e = io::Error::last_os_error();
                    // A signal. The caller looks at its flag.
                    return if e.kind() == io::ErrorKind::Interrupted { Ok(None) } else { Err(e) };
                }
                _ => {}
            }
            let mut raw: libc::can_frame = zeroed();
            (libc::read(self.fd.as_raw_fd(), (&raw mut raw).cast(), size_of::<libc::can_frame>()), raw)
        };
        if got < 0 {
            let e = io::Error::last_os_error();
            return if e.kind() == io::ErrorKind::WouldBlock { Ok(None) } else { Err(e) };
        }
        // Extended, remote and error frames are not for this.
        let plain = raw.can_id & !libc::CAN_SFF_MASK == 0;
        let length = raw.can_dlc.min(8) as usize;
        Ok(plain.then(|| Frame { id: raw.can_id as u16, data: raw.data, length }))
    }

    fn now(&self) -> Duration {
        self.start.elapsed()
    }
}
