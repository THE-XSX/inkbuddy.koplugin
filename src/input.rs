#[cfg(unix)]
mod imp {
    use std::fs::{File, OpenOptions};
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;
    use std::os::unix::io::AsRawFd;
    use std::time::Instant;

    use super::InputMsg;
    use crate::device;
    use crate::render::{HEIGHT, WIDTH};

    const EV_KEY: u16 = 0x01;
    const EV_ABS: u16 = 0x03;
    const KEY_POWER: u16 = 116;
    const BTN_TOUCH: u16 = 0x14A;

    const ABS_X: u16 = 0x00;
    const ABS_Y: u16 = 0x01;
    const ABS_MT_POSITION_X: u16 = 0x35;
    const ABS_MT_POSITION_Y: u16 = 0x36;
    const ABS_MT_TRACKING_ID: u16 = 0x39;

    #[repr(C)]
    #[derive(Copy, Clone)]
    struct InputEvent {
        tv_sec: libc::c_long,
        tv_usec: libc::c_long,
        etype: u16,
        code: u16,
        value: i32,
    }

    #[repr(C)]
    #[derive(Default)]
    struct InputAbsInfo {
        value: i32,
        minimum: i32,
        maximum: i32,
        fuzz: i32,
        flat: i32,
        resolution: i32,
    }

    const EVIOCGRAB: libc::c_ulong = 0x4004_4590;

    fn set_evdev_grab(file: &File, grab: bool) {
        let arg: libc::c_ulong = if grab { 1 } else { 0 };
        unsafe {
            libc::ioctl(file.as_raw_fd(), EVIOCGRAB as _, arg);
        }
    }

    fn get_abs_max(fd: i32, axis: u16) -> i32 {
        let mut info = InputAbsInfo::default();
        let req: libc::c_ulong = 0x8018_4540 + (axis as libc::c_ulong);
        let rc = unsafe { libc::ioctl(fd, req as _, &mut info as *mut InputAbsInfo) };
        if rc == 0 {
            info.maximum
        } else {
            0
        }
    }

    fn raw_to_screen(rx: i32, ry: i32, max_x: i32, max_y: i32) -> (u32, u32) {
        let info = device::info();
        let nx = ((rx as f32) / (max_x.max(1) as f32)).clamp(0.0, 1.0);
        let ny = ((ry as f32) / (max_y.max(1) as f32)).clamp(0.0, 1.0);
        let (sx_norm, sy_norm) = if info.touch_swap_axes {
            let x = if info.touch_mirror_x { 1.0 - ny } else { ny };
            let y = if info.touch_mirror_y { 1.0 - nx } else { nx };
            (x, y)
        } else {
            let x = if info.touch_mirror_x { 1.0 - nx } else { nx };
            let y = if info.touch_mirror_y { 1.0 - ny } else { ny };
            (x, y)
        };
        let sx = (sx_norm * (WIDTH as f32)) as i32;
        let sy = (sy_norm * (HEIGHT as f32)) as i32;
        (
            sx.clamp(0, (WIDTH as i32) - 1) as u32,
            sy.clamp(0, (HEIGHT as i32) - 1) as u32,
        )
    }

    fn drain_events(file: &mut File, out: &mut Vec<InputEvent>) {
        let ev_size = std::mem::size_of::<InputEvent>();
        // Align buffer to 32 events so 64-bit hosts never truncate a trailing InputEvent
        let mut buf = [0u8; 32 * std::mem::size_of::<InputEvent>()];
        loop {
            match file.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    let count = n / ev_size;
                    for i in 0..count {
                        let ev = unsafe {
                            std::ptr::read_unaligned(
                                buf.as_ptr().add(i * ev_size) as *const InputEvent,
                            )
                        };
                        out.push(ev);
                    }
                    if n < buf.len() {
                        break;
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(_) => break,
            }
        }
    }

    /// Callback return value:
    /// - `None`: exit the event loop
    /// - `Some(-1)`: no scheduled work, sleep indefinitely until touch or power key
    /// - `Some(ms)`: wake up at most `ms` milliseconds later with `InputMsg::Tick`
    pub fn run_event_loop<F>(mut on_msg: F)
    where
        F: FnMut(InputMsg) -> Option<i32>,
    {
        let dinfo = device::info().clone();
        let Ok(mut f_touch) = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(&dinfo.touch_path)
        else {
            return;
        };

        let mut f_keys = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(&dinfo.keys_path)
            .ok();

        // Grab evdev exclusively so background KOReader/Nickel does not queue InkBuddy taps
        set_evdev_grab(&f_touch, true);
        if let Some(ref fk) = f_keys {
            set_evdev_grab(fk, true);
        }

        let mut max_x = get_abs_max(f_touch.as_raw_fd(), ABS_MT_POSITION_X);
        if max_x <= 0 {
            max_x = get_abs_max(f_touch.as_raw_fd(), ABS_X);
        }
        if max_x <= 0 {
            max_x = 1024;
        }

        let mut max_y = get_abs_max(f_touch.as_raw_fd(), ABS_MT_POSITION_Y);
        if max_y <= 0 {
            max_y = get_abs_max(f_touch.as_raw_fd(), ABS_Y);
        }
        if max_y <= 0 {
            max_y = 758;
        }

        let mut rx = 0i32;
        let mut ry = 0i32;
        let mut touch_down = false;
        let mut last_tap = Instant::now() - std::time::Duration::from_secs(2);
        let mut events = Vec::with_capacity(64);

        let mut next_tick_at: Option<Instant> = None;
        let update_deadline = |next_tick_at: &mut Option<Instant>, ms: i32| {
            *next_tick_at = if ms < 0 {
                None
            } else {
                Some(Instant::now() + std::time::Duration::from_millis(ms as u64))
            };
        };

        loop {
            let timeout_ms: i32 = match next_tick_at {
                None => -1,
                Some(deadline) => {
                    let now = Instant::now();
                    if now >= deadline {
                        0
                    } else {
                        deadline.duration_since(now).as_millis().min(i32::MAX as u128) as i32
                    }
                }
            };

            let mut pfds = [
                libc::pollfd {
                    fd: f_touch.as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                },
                libc::pollfd {
                    fd: f_keys.as_ref().map(|f| f.as_raw_fd()).unwrap_or(-1),
                    events: libc::POLLIN,
                    revents: 0,
                },
            ];
            let nfds = if f_keys.is_some() { 2 } else { 1 };
            let rc = unsafe { libc::poll(pfds.as_mut_ptr(), nfds, timeout_ms) };
            if rc < 0 {
                let err = std::io::Error::last_os_error();
                if err.raw_os_error() == Some(libc::EINTR) {
                    continue;
                }
                break;
            }
            if rc == 0 {
                match on_msg(InputMsg::Tick) {
                    Some(ms) => update_deadline(&mut next_tick_at, ms),
                    None => return,
                }
                continue;
            }

            if let Some(ref mut fk) = f_keys {
                if (pfds[1].revents & libc::POLLIN) != 0 {
                    events.clear();
                    drain_events(fk, &mut events);
                    for ev in &events {
                        if ev.etype == EV_KEY && ev.code == KEY_POWER && ev.value == 0 {
                            let _ = on_msg(InputMsg::PowerKey);
                            return;
                        }
                    }
                }
            }

            if (pfds[0].revents & libc::POLLIN) != 0 {
                events.clear();
                drain_events(&mut f_touch, &mut events);
                for ev in &events {
                    let mut released = false;
                    if ev.etype == EV_ABS {
                        match ev.code {
                            ABS_MT_POSITION_X | ABS_X => rx = ev.value,
                            ABS_MT_POSITION_Y | ABS_Y => ry = ev.value,
                            ABS_MT_TRACKING_ID => {
                                if ev.value >= 0 {
                                    touch_down = true;
                                } else if touch_down {
                                    touch_down = false;
                                    released = true;
                                }
                            }
                            _ => {}
                        }
                    } else if ev.etype == EV_KEY && ev.code == BTN_TOUCH {
                        if ev.value == 1 {
                            touch_down = true;
                        } else if ev.value == 0 && touch_down {
                            touch_down = false;
                            released = true;
                        }
                    }

                    if released {
                        if last_tap.elapsed().as_millis() < 120 {
                            continue;
                        }
                        last_tap = Instant::now();
                        let (sx, sy) = raw_to_screen(rx, ry, max_x, max_y);
                        let t0 = Instant::now();
                        match on_msg(InputMsg::Tap(sx, sy)) {
                            Some(ms) => update_deadline(&mut next_tick_at, ms),
                            None => {
                                // Drain trailing finger-lift events before releasing grab to KOReader
                                std::thread::sleep(std::time::Duration::from_millis(80));
                                let mut discard = Vec::new();
                                drain_events(&mut f_touch, &mut discard);
                                set_evdev_grab(&f_touch, false);
                                if let Some(ref fk) = f_keys {
                                    set_evdev_grab(fk, false);
                                }
                                return;
                            }
                        }
                        // Discard queued touches accumulated during slow ops (network/full flash)
                        if t0.elapsed().as_millis() >= 220 {
                            let mut discard = Vec::new();
                            drain_events(&mut f_touch, &mut discard);
                            touch_down = false;
                            break;
                        }
                    }
                }
            }

            // Fire Tick promptly even under continuous touch input so animations/reminders don't starve
            if let Some(deadline) = next_tick_at {
                if Instant::now() >= deadline {
                    match on_msg(InputMsg::Tick) {
                        Some(ms) => update_deadline(&mut next_tick_at, ms),
                        None => return,
                    }
                }
            }
        }
    }
}

#[cfg(not(unix))]
mod imp {
    use super::InputMsg;
    pub fn run_event_loop<F>(_on_msg: F)
    where
        F: FnMut(InputMsg) -> Option<i32>,
    {
    }
}

#[cfg_attr(not(unix), allow(dead_code))]
pub enum InputMsg {
    Tap(u32, u32),
    PowerKey,
    Tick,
}

pub use imp::run_event_loop;
