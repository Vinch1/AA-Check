//! `app`'s public API in Rust.
//!
//! Hand-wired: `app wire` refuses the harness facade because its unit id is not one of the
//! analyzer's original Android packages. Wave 0 (`core/` + `data/`) reaches this front door
//! through `client-rs`; Wave 1 (`ui/theme/`) through `theme-rs`; Wave 2 (`ui/` ViewModels)
//! through `ui-rs`. Composable rendering, `util/` and the top-level entry stay in Kotlin.

pub use client_rs::{call_json, port};

/// JSON dispatcher used by the generated JNI wrapper and by future Kotlin callers.
pub fn call(name: &str, args: &str) -> String {
    match name {
        // Wave 1: `ui/theme/` facade, recorded as `runTheme` (`theme-rs`).
        "runTheme" => theme_rs::call_json(name, args),
        // Wave 2: `ui/` ViewModel facade, recorded as `runUi` (`ui-rs`).
        "runUi" => ui_rs::call_json(name, args),
        _ => call_json(name, args),
    }
}

/// Direct entry point for the Wave 0 port.
pub fn run_client(scenario: &str) -> Result<String, String> {
    port::run_client(scenario.to_string())
}

/// Direct entry point for the Wave 1 port.
pub fn run_theme(scenario: &str) -> Result<String, String> {
    theme_rs::port::run_theme(scenario.to_string())
}

/// Direct entry point for the Wave 2 port.
pub fn run_ui(scenario: &str) -> Result<String, String> {
    ui_rs::port::run_ui(scenario.to_string())
}

/// `static native String call(String name, String args)` of `rustanything.AppNative`.
/// SAFETY: the JNI symbol name of that method; nothing else defines it.
#[unsafe(no_mangle)]
pub extern "system" fn Java_rustanything_AppNative_call<'local>(
    mut env: jni::JNIEnv<'local>,
    _class: jni::objects::JClass<'local>,
    name: jni::objects::JString<'local>,
    args: jni::objects::JString<'local>,
) -> jni::sys::jstring {
    let read = |env: &mut jni::JNIEnv<'local>, s: &jni::objects::JString<'local>| -> String {
        env.get_string(s).map(Into::into).unwrap_or_default()
    };
    let name = read(&mut env, &name);
    let args = read(&mut env, &args);
    env.new_string(call(&name, &args))
        .map_or(std::ptr::null_mut(), jni::objects::JString::into_raw)
}
