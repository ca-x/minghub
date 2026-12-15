//! VPN consent stays with Android. Only the system-created descriptor is handed to EasyTier.
use anyhow::{Result, ensure};
use easytier::instance::factory::NativeInstanceManager;
use nsh::{
    activity,
    jni::{
        JNIEnv,
        objects::{JClass, JObject, JValue},
    },
};
use std::{
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
    time::Duration,
};

fn context() -> JObject<'static> {
    // SAFETY: NSH initializes ndk-context with a process-lifetime global application reference.
    unsafe { JObject::from_raw(ndk_context::android_context().context().cast()) }
}

fn service<'a>(env: &mut JNIEnv<'a>) -> nsh::jni::errors::Result<JClass<'a>> {
    let loader = env
        .call_method(
            context(),
            "getClassLoader",
            "()Ljava/lang/ClassLoader;",
            &[],
        )?
        .l()?;
    let name = env.new_string("app.minghub.ming.MingVpn")?;
    Ok(env
        .call_method(
            loader,
            "loadClass",
            "(Ljava/lang/String;)Ljava/lang/Class;",
            &[JValue::Object(&name)],
        )?
        .l()?
        .into())
}

pub async fn consent() -> Result<()> {
    // Erase the opaque future's captured JNI lifetimes before leaving with_env.
    // NSH returns a Send + 'static receiver for the activity result.
    type Consent = std::pin::Pin<
        Box<
            dyn Future<
                    Output = std::result::Result<activity::ActivityResult, activity::ActivityError>,
                > + Send
                + 'static,
        >,
    >;
    let request = nsh::with_env(|env| {
        let intent = env
            .call_static_method(
                "android/net/VpnService",
                "prepare",
                "(Landroid/content/Context;)Landroid/content/Intent;",
                &[JValue::Object(&context())],
            )?
            .l()?;
        if intent.is_null() {
            return Ok(None);
        }
        let pending: Consent = Box::pin(activity::start_for_result(env, &intent));
        Ok(Some(pending))
    })?;
    if let Some(request) = request {
        ensure!(
            request.await.is_ok_and(|v| v.code == activity::RESULT_OK),
            "denied"
        );
    }
    Ok(())
}

pub fn stop() -> Result<()> {
    nsh::with_env(|env| {
        let class = service(env)?;
        env.call_static_method(
            class,
            "stop",
            "(Landroid/content/Context;)V",
            &[JValue::Object(&context())],
        )?;
        Ok(())
    })?;
    Ok(())
}

pub async fn start() -> Result<()> {
    nsh::with_env(|env| {
        let class = service(env)?;
        env.call_static_method(
            class,
            "start",
            "(Landroid/content/Context;)V",
            &[JValue::Object(&context())],
        )?;
        Ok(())
    })?;
    for _ in 0..50 {
        if available()? {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    stop()?;
    anyhow::bail!("vpn")
}

pub fn available() -> Result<bool> {
    Ok(nsh::with_env(|env| {
        let class = service(env)?;
        env.call_static_method(class, "available", "()Z", &[])?.z()
    })?)
}

pub async fn attach(
    manager: &NativeInstanceManager,
    config: &easytier::instance::factory::MobileTunConfig,
) -> Result<OwnedFd> {
    let raw = nsh::with_env(|env| {
        let class = service(env)?;
        let ip = env.new_string(config.addresses.join(","))?;
        let routes = env.new_string(config.routes.join(","))?;
        let dns = env.new_string(config.dns.as_deref().unwrap_or_default())?;
        env.call_static_method(
            class,
            "open",
            "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)I",
            &[
                JValue::Object(&ip),
                JValue::Object(&routes),
                JValue::Object(&dns),
            ],
        )?
        .i()
    })?;
    ensure!(raw >= 0, "vpn");
    // SAFETY: MingVpn.open detached this fd, transferring exclusive ownership to us.
    let fd = unsafe { OwnedFd::from_raw_fd(raw) };
    easytier::instance::factory::attach_mobile_tun_fd(
        manager,
        fd.as_raw_fd(),
        Some(&config.instance_ids),
    )
    .await?;
    Ok(fd)
}

pub fn read() -> Result<Option<String>> {
    Ok(nsh::with_env(|env| {
        let class = service(env)?;
        let value = env
            .call_static_method(
                class,
                "load",
                "(Landroid/content/Context;)Ljava/lang/String;",
                &[JValue::Object(&context())],
            )?
            .l()?;
        if value.is_null() {
            return Ok(None);
        }
        let value = nsh::jni::objects::JString::from(value);
        let s: String = env.get_string(&value)?.into();
        Ok(Some(s))
    })?)
}

pub fn write(value: Option<&str>) -> Result<()> {
    nsh::with_env(|env| {
        let class = service(env)?;
        let data = env.new_string(value.unwrap_or_default())?;
        env.call_static_method(
            class,
            "save",
            "(Landroid/content/Context;Ljava/lang/String;)V",
            &[JValue::Object(&context()), JValue::Object(&data)],
        )?;
        Ok(())
    })?;
    Ok(())
}
