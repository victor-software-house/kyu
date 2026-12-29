//! Isolated C calls to the bundled Go `c-archive`.

use crate::GoExtractError;

#[cfg(not(kyu_go_stub))]
mod native {
    use core::{
        ffi::{CStr, c_char, c_int},
        ptr,
    };

    use crate::GoExtractError;

    #[expect(unsafe_code, reason = "extern C ABI declarations for the Go c-archive")]
    unsafe extern "C" {
        #[cfg(kyu_go_musl_init)]
        fn __kyu_go_rt0_lib(argc: c_int, argv: *const *const c_char, envp: *const *const c_char);
        fn kyu_extract(req: *const c_char, len: c_int) -> *mut c_char;
        #[cfg(feature = "vet")]
        fn kyu_vet(req: *const c_char, len: c_int) -> *mut c_char;
        fn kyu_free(ptr: *mut c_char);
    }

    #[cfg(kyu_go_musl_init)]
    fn ensure_go_runtime_init() {
        use std::sync::Once;

        #[repr(transparent)]
        struct StaticArgv([*const c_char; 6]);

        #[expect(
            unsafe_code,
            reason = "StaticArgv holds immutable static NUL-terminated bytes and null pointers"
        )]
        // Safety: every pointer inside `StaticArgv` either targets `'static`
        // read-only bytes (`PROG`) or is null, and the array is never mutated.
        unsafe impl Sync for StaticArgv {}

        static INIT: Once = Once::new();
        static PROG: &[u8] = b"kyu\0";
        static ARGV: StaticArgv = StaticArgv([
            PROG.as_ptr().cast::<c_char>(),
            ptr::null(),
            ptr::null(),
            ptr::null(),
            ptr::null(),
            ptr::null(),
        ]);

        INIT.call_once(|| {
            let argv_ptr = ARGV.0.as_ptr();
            let envp_ptr = ARGV.0[2..].as_ptr();
            #[expect(
                unsafe_code,
                reason = "initialize Go runtime once on musl with valid static argc/argv/envp"
            )]
            // Safety: `ARGV` is a `'static` array `[PROG, NULL, NULL, NULL,
            // NULL, NULL]` (argc=1, empty envp at index 2, empty auxv so Go
            // reads `/proc/self/auxv`), and `Once` guarantees single init.
            unsafe {
                __kyu_go_rt0_lib(1, argv_ptr, envp_ptr);
            }
        });
    }

    #[cfg(not(kyu_go_musl_init))]
    const fn ensure_go_runtime_init() {}

    struct GoBuffer(*mut c_char);

    impl GoBuffer {
        fn into_bytes(self) -> Result<Vec<u8>, GoExtractError> {
            if self.0.is_null() {
                return Err(GoExtractError::Bridge {
                    message: String::from("Go bridge returned a null buffer"),
                });
            }
            #[expect(
                unsafe_code,
                reason = "Go C.CString returns a valid NUL-terminated buffer freed on Drop"
            )]
            // Safety: `self.0` is non-null. Go `C.CString` allocated it with a
            // trailing zero byte, and `Drop` frees it after this read.
            let cstr = unsafe { CStr::from_ptr(self.0) };
            Ok(cstr.to_bytes().to_vec())
        }
    }

    impl Drop for GoBuffer {
        fn drop(&mut self) {
            if !self.0.is_null() {
                #[expect(
                    unsafe_code,
                    reason = "release C.CString buffer allocated by Go bridge"
                )]
                // Safety: Go `C.CString` allocated `self.0`, and this frees it once.
                unsafe {
                    kyu_free(self.0);
                }
                self.0 = ptr::null_mut();
            }
        }
    }

    pub(super) fn call_extract(req_json: &[u8]) -> Result<Vec<u8>, GoExtractError> {
        ensure_go_runtime_init();
        let len = c_int::try_from(req_json.len()).map_err(|err| GoExtractError::Bridge {
            message: format!("request JSON length exceeds C int range: {err}"),
        })?;
        #[expect(
            unsafe_code,
            reason = "invoke Go c-archive kyu_extract over bounded byte slice"
        )]
        // Safety: `req_json` stays valid for `len` bytes during this call.
        // Go copies the slice right away via `C.GoBytes`.
        let ptr = unsafe { kyu_extract(req_json.as_ptr().cast::<c_char>(), len) };
        GoBuffer(ptr).into_bytes()
    }

    #[cfg(feature = "vet")]
    pub(super) fn call_vet(req_json: &[u8]) -> Result<Vec<u8>, GoExtractError> {
        ensure_go_runtime_init();
        let len = c_int::try_from(req_json.len()).map_err(|err| GoExtractError::Bridge {
            message: format!("vet request JSON length exceeds C int range: {err}"),
        })?;
        #[expect(
            unsafe_code,
            reason = "invoke Go c-archive kyu_vet over bounded byte slice"
        )]
        // Safety: `req_json` stays valid for `len` bytes during this call.
        // Go copies the slice right away via `C.GoBytes`.
        let ptr = unsafe { kyu_vet(req_json.as_ptr().cast::<c_char>(), len) };
        GoBuffer(ptr).into_bytes()
    }
}

/// Calls `kyu_extract` in the Go archive, or fails in stub mode.
pub(crate) fn call_extract(req_json: &[u8]) -> Result<Vec<u8>, GoExtractError> {
    #[cfg(not(kyu_go_stub))]
    {
        native::call_extract(req_json)
    }
    #[cfg(kyu_go_stub)]
    {
        let _ = req_json;
        Err(GoExtractError::Unavailable {
            reason: "built with `kyu_go_stub` (docs.rs or `KYU_GO_STUB=1`)",
        })
    }
}

/// Calls `kyu_vet` in the Go archive, or fails in stub mode.
#[cfg(feature = "vet")]
pub(crate) fn call_vet(req_json: &[u8]) -> Result<Vec<u8>, GoExtractError> {
    #[cfg(not(kyu_go_stub))]
    {
        native::call_vet(req_json)
    }
    #[cfg(kyu_go_stub)]
    {
        let _ = req_json;
        Err(GoExtractError::Unavailable {
            reason: "built with `kyu_go_stub` (docs.rs or `KYU_GO_STUB=1`)",
        })
    }
}
