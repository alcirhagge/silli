use std::ffi::{c_char, c_void, CStr};
use std::ptr::NonNull;

unsafe extern "C" {
    fn silli_audio_capture_create(
        output: *mut *mut c_void,
        error: *mut c_char,
        length: usize,
    ) -> i32;
    fn silli_audio_capture_silent(
        context: *mut c_void,
        silent: i32,
        error: *mut c_char,
        length: usize,
    ) -> i32;
    fn silli_audio_capture_muted(
        context: *mut c_void,
        muted: *mut i32,
        error: *mut c_char,
        length: usize,
    ) -> i32;
    fn silli_audio_capture_read(
        context: *mut c_void,
        data: *mut *const f32,
        frames: *mut u32,
        error: *mut c_char,
        length: usize,
    ) -> i32;
    fn silli_audio_capture_default(
        context: *mut c_void,
        same: *mut i32,
        error: *mut c_char,
        length: usize,
    ) -> i32;
    fn silli_audio_capture_destroy(context: *mut c_void);
    fn silli_audio_render_create(
        output: *mut *mut c_void,
        error: *mut c_char,
        length: usize,
    ) -> i32;
    fn silli_audio_render_available(
        context: *mut c_void,
        frames: *mut u32,
        error: *mut c_char,
        length: usize,
    ) -> i32;
    fn silli_audio_render_write(
        context: *mut c_void,
        data: *const f32,
        frames: u32,
        accepted: *mut u32,
        error: *mut c_char,
        length: usize,
    ) -> i32;
    fn silli_audio_render_default(
        context: *mut c_void,
        same: *mut i32,
        error: *mut c_char,
        length: usize,
    ) -> i32;
    fn silli_audio_render_destroy(context: *mut c_void);
}

fn checked(action: impl FnOnce(*mut c_char, usize) -> i32) -> Result<(), String> {
    let mut error = [0i8; 512];
    if action(error.as_mut_ptr(), error.len()) == 0 {
        return Ok(());
    }
    let text = unsafe { CStr::from_ptr(error.as_ptr()) }.to_string_lossy();
    Err(format!("WASAPI: {text}"))
}

pub struct Capture(NonNull<c_void>);

impl Capture {
    pub fn new() -> Result<Self, String> {
        let mut raw = std::ptr::null_mut();
        checked(|err, n| unsafe { silli_audio_capture_create(&mut raw, err, n) })?;
        NonNull::new(raw)
            .map(Self)
            .ok_or_else(|| "WASAPI: captura vazia".into())
    }
    pub fn silent(&mut self, enabled: bool) -> Result<(), String> {
        checked(|err, n| unsafe {
            silli_audio_capture_silent(self.0.as_ptr(), i32::from(enabled), err, n)
        })
    }
    pub fn muted(&self) -> Result<bool, String> {
        let mut value = 0;
        checked(|err, n| unsafe {
            silli_audio_capture_muted(self.0.as_ptr(), &mut value, err, n)
        })?;
        Ok(value != 0)
    }
    pub fn read(&mut self) -> Result<&[f32], String> {
        let mut data = std::ptr::null();
        let mut frames = 0;
        checked(|err, n| unsafe {
            silli_audio_capture_read(self.0.as_ptr(), &mut data, &mut frames, err, n)
        })?;
        if frames == 0 {
            return Ok(&[]);
        }
        if data.is_null() || frames > 48_000 * 4 {
            return Err("WASAPI: buffer de captura inválido".into());
        }
        Ok(unsafe { std::slice::from_raw_parts(data, frames as usize * 2) })
    }
    pub fn is_default(&self) -> Result<bool, String> {
        let mut same = 0;
        checked(|err, n| unsafe {
            silli_audio_capture_default(self.0.as_ptr(), &mut same, err, n)
        })?;
        Ok(same != 0)
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        unsafe { silli_audio_capture_destroy(self.0.as_ptr()) }
    }
}

pub struct Render(NonNull<c_void>);

impl Render {
    pub fn new() -> Result<Self, String> {
        let mut raw = std::ptr::null_mut();
        checked(|err, n| unsafe { silli_audio_render_create(&mut raw, err, n) })?;
        NonNull::new(raw)
            .map(Self)
            .ok_or_else(|| "WASAPI: reprodução vazia".into())
    }
    pub fn available(&self) -> Result<usize, String> {
        let mut frames = 0;
        checked(|err, n| unsafe {
            silli_audio_render_available(self.0.as_ptr(), &mut frames, err, n)
        })?;
        Ok(frames as usize)
    }
    pub fn write(&mut self, samples: &[f32]) -> Result<usize, String> {
        let mut accepted = 0;
        checked(|err, n| unsafe {
            silli_audio_render_write(
                self.0.as_ptr(),
                samples.as_ptr(),
                (samples.len() / 2) as u32,
                &mut accepted,
                err,
                n,
            )
        })?;
        Ok(accepted as usize * 2)
    }
    pub fn is_default(&self) -> Result<bool, String> {
        let mut same = 0;
        checked(|err, n| unsafe {
            silli_audio_render_default(self.0.as_ptr(), &mut same, err, n)
        })?;
        Ok(same != 0)
    }
}

impl Drop for Render {
    fn drop(&mut self) {
        unsafe { silli_audio_render_destroy(self.0.as_ptr()) }
    }
}
