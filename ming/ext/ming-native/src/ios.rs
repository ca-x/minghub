// The host and PacketTunnelProvider live in separate processes. The extension
// receives one ephemeral configuration and never needs the account vault.
#[cfg(feature = "gui")]
pub async fn command(args: serde_json::Value) -> anyhow::Result<serde_json::Value> {
    use std::ffi::{CStr, CString, c_char};
    unsafe extern "C" {
        fn ming_host(request: *const c_char) -> *mut c_char;
        fn ming_host_free(data: *mut c_char);
    }
    tokio::task::spawn_blocking(move || {
        let input = CString::new(args.to_string())?;
        // SAFETY: Host copies the input before returning and allocates a terminated response.
        unsafe {
            let ptr = ming_host(input.as_ptr());
            anyhow::ensure!(!ptr.is_null(), "vpn");
            let data = serde_json::from_slice(CStr::from_ptr(ptr).to_bytes());
            ming_host_free(ptr);
            Ok(data?)
        }
    })
    .await?
}
#[cfg(not(feature = "gui"))]
mod provider {
    use crate::engine::State;
    use serde_json::Value;
    use std::{
        ffi::{CStr, CString, c_char},
        sync::{LazyLock, Mutex},
    };
    static STATE: LazyLock<Mutex<State>> = LazyLock::new(Default::default);
    static RT: LazyLock<tokio::runtime::Runtime> = LazyLock::new(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap()
    });

    // SAFETY: These C symbols belong exclusively to the extension binary.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn ming_tunnel(input: *const c_char, fd: i32) -> *mut c_char {
        let run = || -> anyhow::Result<CString> {
            // SAFETY: Provider passes a live, null-terminated UTF8 string.
            let args: Value = serde_json::from_slice(unsafe { CStr::from_ptr(input) }.to_bytes())?;
            let mut state = STATE.lock().map_err(|_| anyhow::anyhow!("vpn"))?;
            let result = if fd >= 0 {
                RT.block_on(state.attach(fd))?;
                Value::Bool(true)
            } else {
                RT.block_on(state.run(
                    if args["input"].is_string() {
                        "connect"
                    } else if args["stop"] == true {
                        "disconnect"
                    } else {
                        "status"
                    },
                    &args,
                ))?
            };
            Ok(CString::new(result.to_string())?)
        };
        std::panic::catch_unwind(run)
            .ok()
            .and_then(Result::ok)
            .map(CString::into_raw)
            .unwrap_or(std::ptr::null_mut())
    }
    #[unsafe(no_mangle)]
    unsafe extern "C" fn ming_tunnel_free(ptr: *mut c_char) {
        // SAFETY: The caller returns each successful ming_tunnel allocation once.
        drop(unsafe { CString::from_raw(ptr) });
    }
    #[test]
    fn provider_bridge() {
        for input in [c"{}", c"{\"stop\":true}"] {
            // SAFETY: Live C strings and ownership as documented above.
            unsafe {
                let ptr = ming_tunnel(input.as_ptr(), -1);
                assert!(!ptr.is_null());
                let v: Value = serde_json::from_slice(CStr::from_ptr(ptr).to_bytes()).unwrap();
                ming_tunnel_free(ptr);
                assert_eq!(v["state"], "offline");
            }
        }
    }
}
