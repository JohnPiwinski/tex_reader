//! Android-only bits that need the Java side: file-access permission.
//! Calls go through JNI from Rust; there is still no Java of our own.

use std::path::PathBuf;
use std::sync::OnceLock;

use jni::objects::{JObject, JValue};
use jni::{JNIEnv, JavaVM};

static APP: OnceLock<slint::android::AndroidApp> = OnceLock::new();

pub fn init(app: &slint::android::AndroidApp) {
    let _ = APP.set(app.clone());
}

pub fn internal_data_path() -> Option<PathBuf> {
    APP.get()?.internal_data_path()
}

fn with_activity<R>(f: impl FnOnce(&mut JNIEnv, &JObject) -> jni::errors::Result<R>) -> Option<R> {
    let app = APP.get()?;
    // SAFETY: both pointers come from the running activity and stay valid
    // while it lives; neither wrapper frees them.
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) }.ok()?;
    let mut env = vm.attach_current_thread_permanently().ok()?;
    let activity = unsafe { JObject::from_raw(app.activity_as_ptr().cast()) };
    let r = f(&mut env, &activity);
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_describe();
        let _ = env.exception_clear();
    }
    match r {
        Ok(v) => Some(v),
        Err(e) => {
            log::warn!("JNI call failed: {e}");
            None
        }
    }
}

fn sdk_int(env: &mut JNIEnv) -> jni::errors::Result<i32> {
    env.get_static_field("android/os/Build$VERSION", "SDK_INT", "I")?.i()
}

const READ_STORAGE: &str = "android.permission.READ_EXTERNAL_STORAGE";

/// Whether the app may read Markdown files in shared storage. On Android 11
/// and later that's "All files access" (Markdown isn't a media type, so the
/// ordinary storage permission doesn't cover it).
pub fn has_file_access() -> bool {
    with_activity(|env, activity| {
        if sdk_int(env)? >= 30 {
            env.call_static_method("android/os/Environment", "isExternalStorageManager", "()Z", &[])?
                .z()
        } else {
            let p = env.new_string(READ_STORAGE)?;
            let r = env
                .call_method(activity, "checkSelfPermission", "(Ljava/lang/String;)I", &[JValue::Object(&p)])?
                .i()?;
            Ok(r == 0)
        }
    })
    .unwrap_or(false)
}

/// Ask for file access: opens the system's "All files access" page for
/// this app (Android 11+), or shows the permission dialog (older).
pub fn request_file_access() {
    let done = with_activity(|env, activity| {
        if sdk_int(env)? >= 30 {
            let pkg = env.call_method(activity, "getPackageName", "()Ljava/lang/String;", &[])?.l()?;
            let pkg: String = env.get_string(&pkg.into())?.into();
            let uri_s = env.new_string(format!("package:{pkg}"))?;
            let uri = env
                .call_static_method(
                    "android/net/Uri",
                    "parse",
                    "(Ljava/lang/String;)Landroid/net/Uri;",
                    &[JValue::Object(&uri_s)],
                )?
                .l()?;
            let action = env.new_string("android.settings.MANAGE_APP_ALL_FILES_ACCESS_PERMISSION")?;
            let intent = env.new_object(
                "android/content/Intent",
                "(Ljava/lang/String;Landroid/net/Uri;)V",
                &[JValue::Object(&action), JValue::Object(&uri)],
            )?;
            env.call_method(activity, "startActivity", "(Landroid/content/Intent;)V", &[JValue::Object(&intent)])?;
        } else {
            let p = env.new_string(READ_STORAGE)?;
            let arr = env.new_object_array(1, "java/lang/String", &p)?;
            env.call_method(
                activity,
                "requestPermissions",
                "([Ljava/lang/String;I)V",
                &[JValue::Object(&arr), JValue::Int(1)],
            )?;
        }
        Ok(())
    });
    if done.is_none() {
        // Some devices lack the per-app page: open the general list instead.
        with_activity(|env, activity| {
            let action = env.new_string("android.settings.MANAGE_ALL_FILES_ACCESS_PERMISSION")?;
            let intent = env.new_object("android/content/Intent", "(Ljava/lang/String;)V", &[JValue::Object(&action)])?;
            env.call_method(activity, "startActivity", "(Landroid/content/Intent;)V", &[JValue::Object(&intent)])?;
            Ok(())
        });
    }
}
