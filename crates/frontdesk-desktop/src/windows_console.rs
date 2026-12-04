pub(crate) fn write_stdout(message: &str) {
    write_cli(true, message);
}

pub(crate) fn write_stderr(message: &str) {
    write_cli(false, message);
}

fn write_cli(stdout: bool, message: &str) {
    enable_cli_streams();
    use std::io::Write;
    let result = if stdout {
        std::io::stdout().lock().write_all(message.as_bytes())
    } else {
        std::io::stderr().lock().write_all(message.as_bytes())
    };
    if let Err(error) = result {
        log::error!("Could not write command line output: {error}");
    }
}

#[cfg(target_os = "windows")]
fn enable_cli_streams() {
    use std::ffi::c_void;

    type Handle = *mut c_void;
    const STD_OUTPUT_HANDLE: u32 = (-11_i32) as u32;
    const STD_ERROR_HANDLE: u32 = (-12_i32) as u32;
    const ATTACH_PARENT_PROCESS: u32 = u32::MAX;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn AttachConsole(process_id: u32) -> i32;
        fn GetStdHandle(kind: u32) -> Handle;
        fn SetStdHandle(kind: u32, handle: Handle) -> i32;
    }

    // Release builds use the Windows GUI subsystem, so attach the CLI parent
    // when one exists while preserving redirected handles used by packagers.
    unsafe {
        let stdout = GetStdHandle(STD_OUTPUT_HANDLE);
        let stderr = GetStdHandle(STD_ERROR_HANDLE);
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        if !stdout.is_null() {
            let _ = SetStdHandle(STD_OUTPUT_HANDLE, stdout);
        }
        if !stderr.is_null() {
            let _ = SetStdHandle(STD_ERROR_HANDLE, stderr);
        }
    }
}

#[cfg(not(target_os = "windows"))]
fn enable_cli_streams() {}
