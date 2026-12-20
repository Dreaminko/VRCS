use std::ffi::{c_int, c_void};
use std::path::Path;
use std::sync::Arc;

type Create = unsafe extern "C" fn(c_int, c_int, *mut c_int) -> *mut c_void;
type Decode = unsafe extern "C" fn(*mut c_void, *const u8, c_int, *mut f32, c_int, c_int) -> c_int;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
type Ctl = unsafe extern "C" fn(*mut c_void, c_int, ...) -> c_int;
type Destroy = unsafe extern "C" fn(*mut c_void);

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
const OPUS_RESET_STATE: c_int = 4028;

pub(super) struct Opus {
    _library: libloading::Library,
    create: Create,
    decode: Decode,
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    ctl: Option<Ctl>,
    destroy: Destroy,
}

impl Opus {
    #[cfg(all(test, any(windows, target_os = "linux", target_os = "macos")))]
    pub(super) fn test_tone(&self, frequency: f32, frames: usize) -> Vec<Vec<u8>> {
        type EncoderCreate = unsafe extern "C" fn(c_int, c_int, c_int, *mut c_int) -> *mut c_void;
        type Encode = unsafe extern "C" fn(*mut c_void, *const f32, c_int, *mut u8, c_int) -> c_int;
        unsafe {
            let create = self
                ._library
                .get::<EncoderCreate>(c"opus_encoder_create")
                .unwrap();
            let encode = self._library.get::<Encode>(c"opus_encode_float").unwrap();
            let destroy = self
                ._library
                .get::<Destroy>(c"opus_encoder_destroy")
                .unwrap();
            let mut error = 0;
            let encoder = create(48_000, 2, 2049, &mut error);
            assert!(!encoder.is_null() && error == 0);
            let result = (0..frames)
                .map(|frame| {
                    let samples: Vec<_> = (0..960)
                        .flat_map(|i| {
                            let value =
                                (std::f32::consts::TAU * frequency * (frame * 960 + i) as f32
                                    / 48_000.0)
                                    .sin()
                                    * 0.2;
                            [value, value]
                        })
                        .collect();
                    let mut bytes = vec![0; 1275];
                    let count = encode(encoder, samples.as_ptr(), 960, bytes.as_mut_ptr(), 1275);
                    assert!(count > 0);
                    bytes.truncate(count as usize);
                    bytes
                })
                .collect();
            destroy(encoder);
            result
        }
    }

    pub(super) fn load(path: &Path) -> Result<Arc<Self>, String> {
        #[cfg(windows)]
        if !path.is_absolute() || !path.is_file() {
            return Err("Select an existing absolute path to opus.dll".into());
        }
        #[cfg(target_os = "linux")]
        let candidates: Vec<&Path> = if path.is_absolute() && path.is_file() {
            vec![path]
        } else {
            // Imported Windows paths are ignored; the distro provides libopus.
            vec![Path::new("libopus.so.0"), Path::new("libopus.so")]
        };
        #[cfg(target_os = "macos")]
        let candidates: Vec<&Path> = if path.is_absolute() && path.is_file() {
            vec![
                path,
                Path::new("/opt/homebrew/lib/libopus.0.dylib"),
                Path::new("/usr/local/lib/libopus.0.dylib"),
                Path::new("libopus.0.dylib"),
            ]
        } else {
            vec![
                Path::new("/opt/homebrew/lib/libopus.0.dylib"),
                Path::new("/usr/local/lib/libopus.0.dylib"),
                Path::new("libopus.0.dylib"),
            ]
        };
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        let candidates = [path];
        // The manually selected absolute path avoids DLL search-path loading on Windows.
        unsafe {
            let mut last_error = None;
            let mut loaded = None;
            for candidate in candidates {
                match libloading::Library::new(candidate) {
                    Ok(library) => {
                        loaded = Some(library);
                        break;
                    }
                    Err(error) => last_error = Some(error),
                }
            }
            let library = loaded.ok_or_else(|| {
                format!(
                    "Cannot load Opus: {}",
                    last_error.expect("at least one Opus library candidate")
                )
            })?;
            let create = *library
                .get::<Create>(c"opus_decoder_create")
                .map_err(|e| e.to_string())?;
            let decode = *library
                .get::<Decode>(c"opus_decode_float")
                .map_err(|e| e.to_string())?;
            #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
            let ctl = library
                .get::<Ctl>(c"opus_decoder_ctl")
                .ok()
                .map(|symbol| *symbol);
            let destroy = *library
                .get::<Destroy>(c"opus_decoder_destroy")
                .map_err(|e| e.to_string())?;
            Ok(Arc::new(Self {
                _library: library,
                create,
                decode,
                #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
                ctl,
                destroy,
            }))
        }
    }

    pub(super) fn decoder(self: &Arc<Self>) -> Result<Decoder, String> {
        let mut error = 0;
        // libopus performs the supported 48 kHz -> 16 kHz conversion and downmix.
        let handle = unsafe { (self.create)(16_000, 1, &mut error) };
        if handle.is_null() || error != 0 {
            return Err(format!("Opus decoder initialization failed ({error})"));
        }
        Ok(Decoder {
            opus: Arc::clone(self),
            handle,
            scratch: Box::new([0.0; 1920]),
        })
    }
}

pub(super) struct Decoder {
    opus: Arc<Opus>,
    handle: *mut c_void,
    scratch: Box<[f32; 1920]>,
}
// Each decoder has one owner, always used sequentially by its audio worker.
unsafe impl Send for Decoder {}

impl Decoder {
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    pub(super) fn reset(&mut self) -> bool {
        self.opus
            .ctl
            .is_some_and(|ctl| unsafe { ctl(self.handle, OPUS_RESET_STATE) } == 0)
    }

    pub(super) fn decode(&mut self, packet: &[u8]) -> Result<[f32; 320], String> {
        if packet.is_empty() || packet.len() > 1275 {
            return Err("Invalid Opus packet length".into());
        }
        let count = unsafe {
            (self.opus.decode)(
                self.handle,
                packet.as_ptr(),
                packet.len() as i32,
                self.scratch.as_mut_ptr(),
                self.scratch.len() as i32,
                0,
            )
        };
        if count != 320 {
            return Err(format!(
                "Expected a 20 ms USpeak frame, Opus returned {count}"
            ));
        }
        let frame = &self.scratch[..320];
        if frame.iter().any(|v| !v.is_finite()) {
            return Err("Invalid Opus audio samples".into());
        }
        Ok(frame.try_into().expect("320 samples"))
    }
}
impl Drop for Decoder {
    fn drop(&mut self) {
        unsafe { (self.opus.destroy)(self.handle) };
    }
}
