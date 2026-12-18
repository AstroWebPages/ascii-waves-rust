use std::io::{self, Read, Write};
use std::sync::mpsc::Sender;
use std::thread::{self, JoinHandle};

pub fn size() -> (usize, usize) {
    #[cfg(unix)]
    if let Ok(output) = std::process::Command::new("stty").arg("size").output() {
        if output.status.success() {
            if let Ok(text) = String::from_utf8(output.stdout) {
                let mut values = text
                    .split_whitespace()
                    .filter_map(|value| value.parse().ok());
                if let (Some(height), Some(width)) = (values.next(), values.next()) {
                    return (width.max(8), height.max(4));
                }
            }
        }
    }

    #[cfg(windows)]
    if let Some((width, height)) = windows::console_size() {
        return (width.max(8), height.max(4));
    }

    let width = std::env::var("COLUMNS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(80);
    let height = std::env::var("LINES")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(24);
    (width.max(8), height.max(4))
}

pub struct TerminalSession {
    interactive: bool,
    active: bool,
    #[cfg(unix)]
    saved_mode: Option<String>,
    #[cfg(windows)]
    saved_modes: Option<windows::ConsoleModes>,
}

impl TerminalSession {
    pub fn enter(interactive: bool) -> io::Result<Self> {
        let mut session = Self {
            interactive,
            active: true,
            #[cfg(unix)]
            saved_mode: None,
            #[cfg(windows)]
            saved_modes: None,
        };
        if interactive {
            #[cfg(unix)]
            {
                session.saved_mode = Some(posix::enable_raw_mode()?);
            }
            #[cfg(windows)]
            {
                session.saved_modes = Some(windows::enable_raw_mode()?);
            }
            let mut stdout = io::stdout().lock();
            stdout.write_all(b"\x1b[?1049h\x1b[?25l")?;
            stdout.flush()?;
        }
        Ok(session)
    }

    pub fn finish(&mut self, stdout: &mut impl io::Write) -> io::Result<()> {
        if !self.active {
            return Ok(());
        }
        let mut first_error = None;
        if self.interactive {
            if let Err(error) = stdout
                .write_all(b"\x1b[0m\x1b[?25h\x1b[?1049l")
                .and_then(|()| stdout.flush())
            {
                first_error = Some(error);
            }
            #[cfg(unix)]
            if let Some(saved) = self.saved_mode.take() {
                if let Err(error) = posix::restore_mode(&saved) {
                    first_error.get_or_insert(error);
                }
            }
            #[cfg(windows)]
            if let Some(saved) = self.saved_modes.take() {
                if let Err(error) = windows::restore_mode(saved) {
                    first_error.get_or_insert(error);
                }
            }
        } else {
            if let Err(error) = stdout.write_all(b"\x1b[0m\n").and_then(|()| stdout.flush()) {
                first_error = Some(error);
            }
        }
        self.active = false;
        if let Some(error) = first_error {
            Err(error)
        } else {
            Ok(())
        }
    }
}

impl Drop for TerminalSession {
    fn drop(&mut self) {
        if self.active {
            let mut stdout = io::stdout().lock();
            let _ = self.finish(&mut stdout);
        }
    }
}

pub fn spawn_input_thread(sender: Sender<char>) -> JoinHandle<()> {
    thread::spawn(move || {
        let mut input = io::stdin().lock();
        let mut byte = [0u8; 1];
        loop {
            match input.read(&mut byte) {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    if sender.send(char::from(byte[0])).is_err() {
                        break;
                    }
                }
            }
        }
    })
}

#[cfg(unix)]
mod posix {
    use std::io;
    use std::process::{Command, Stdio};

    pub fn enable_raw_mode() -> io::Result<String> {
        let saved = Command::new("stty")
            .arg("-g")
            .stdin(Stdio::inherit())
            .output()?;
        if !saved.status.success() {
            return Err(io::Error::other(
                "could not read terminal settings with stty",
            ));
        }
        let saved = String::from_utf8(saved.stdout)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?
            .trim()
            .to_owned();
        let status = Command::new("stty")
            .args(["-icanon", "-echo", "-isig", "min", "1", "time", "0"])
            .stdin(Stdio::inherit())
            .status()?;
        if !status.success() {
            return Err(io::Error::other(
                "could not enable terminal raw mode with stty",
            ));
        }
        Ok(saved)
    }

    pub fn restore_mode(saved: &str) -> io::Result<()> {
        let status = Command::new("stty")
            .arg(saved)
            .stdin(Stdio::inherit())
            .status()?;
        if status.success() {
            Ok(())
        } else {
            Err(io::Error::other(
                "could not restore terminal settings with stty",
            ))
        }
    }
}

#[cfg(windows)]
mod windows {
    use std::ffi::c_void;
    use std::io;

    type Handle = *mut c_void;

    const STD_INPUT_HANDLE: i32 = -10;
    const STD_OUTPUT_HANDLE: i32 = -11;
    const ENABLE_PROCESSED_INPUT: u32 = 0x0001;
    const ENABLE_LINE_INPUT: u32 = 0x0002;
    const ENABLE_ECHO_INPUT: u32 = 0x0004;
    const ENABLE_VIRTUAL_TERMINAL_PROCESSING: u32 = 0x0004;

    #[repr(C)]
    struct Coord {
        x: i16,
        y: i16,
    }

    #[repr(C)]
    struct SmallRect {
        left: i16,
        top: i16,
        right: i16,
        bottom: i16,
    }

    #[repr(C)]
    struct ConsoleScreenBufferInfo {
        size: Coord,
        cursor_position: Coord,
        attributes: u16,
        window: SmallRect,
        maximum_window_size: Coord,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetStdHandle(which: i32) -> Handle;
        fn GetConsoleMode(handle: Handle, mode: *mut u32) -> i32;
        fn SetConsoleMode(handle: Handle, mode: u32) -> i32;
        fn GetConsoleScreenBufferInfo(handle: Handle, info: *mut ConsoleScreenBufferInfo) -> i32;
    }

    pub struct ConsoleModes {
        input_handle: Handle,
        input_mode: u32,
        output_handle: Handle,
        output_mode: u32,
    }

    pub fn enable_raw_mode() -> io::Result<ConsoleModes> {
        // SAFETY: These handles are obtained from the current process's standard streams.
        let input_handle = unsafe { GetStdHandle(STD_INPUT_HANDLE) };
        // SAFETY: These handles are obtained from the current process's standard streams.
        let output_handle = unsafe { GetStdHandle(STD_OUTPUT_HANDLE) };
        let mut input_mode = 0;
        let mut output_mode = 0;
        // SAFETY: Both handles are valid standard handles and the pointers refer to writable u32s.
        if unsafe { GetConsoleMode(input_handle, &mut input_mode) } == 0
            || unsafe { GetConsoleMode(output_handle, &mut output_mode) } == 0
        {
            return Err(io::Error::last_os_error());
        }
        let raw_input =
            input_mode & !(ENABLE_PROCESSED_INPUT | ENABLE_LINE_INPUT | ENABLE_ECHO_INPUT);
        // SAFETY: The handles and modes were retrieved from this console above.
        if unsafe { SetConsoleMode(input_handle, raw_input) } == 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: The handles and modes were retrieved from this console above.
        if unsafe {
            SetConsoleMode(
                output_handle,
                output_mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING,
            )
        } == 0
        {
            // SAFETY: Restore the input mode changed above before returning the error.
            unsafe {
                SetConsoleMode(input_handle, input_mode);
            }
            return Err(io::Error::last_os_error());
        }
        Ok(ConsoleModes {
            input_handle,
            input_mode,
            output_handle,
            output_mode,
        })
    }

    pub fn restore_mode(modes: ConsoleModes) -> io::Result<()> {
        // SAFETY: Handles and original modes were captured from this process's console.
        if unsafe { SetConsoleMode(modes.input_handle, modes.input_mode) } == 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: Handles and original modes were captured from this process's console.
        if unsafe { SetConsoleMode(modes.output_handle, modes.output_mode) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    pub fn console_size() -> Option<(usize, usize)> {
        // SAFETY: GetStdHandle returns this process's stdout handle.
        let handle = unsafe { GetStdHandle(STD_OUTPUT_HANDLE) };
        let mut info = ConsoleScreenBufferInfo {
            size: Coord { x: 0, y: 0 },
            cursor_position: Coord { x: 0, y: 0 },
            attributes: 0,
            window: SmallRect {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            },
            maximum_window_size: Coord { x: 0, y: 0 },
        };
        // SAFETY: The handle is the current stdout handle and info is writable.
        if unsafe { GetConsoleScreenBufferInfo(handle, &mut info) } == 0 {
            return None;
        }
        Some((
            (info.window.right - info.window.left + 1) as usize,
            (info.window.bottom - info.window.top + 1) as usize,
        ))
    }
}
