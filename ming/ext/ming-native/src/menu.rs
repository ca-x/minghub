use anyhow::{Result, ensure};
use std::path::Path;

#[cfg(windows)]
pub fn set(enabled: Option<bool>, zh: bool) -> Result<bool> {
    use winreg::{RegKey, enums::HKEY_CURRENT_USER};
    let user = RegKey::predef(HKEY_CURRENT_USER);
    let name = r"Software\Classes\*\shell\app.minghub.ming.send";
    let exe = std::env::current_exe()?;
    let cmd = format!("\"{}\" --send \"%1\"", exe.display());
    if let Ok(key) = user.open_subkey(name) {
        ensure!(key.get_value::<String, _>("Owner")? == "app.minghub.ming");
        if enabled == Some(false) {
            user.delete_subkey_all(name)?;
        }
    }
    if enabled == Some(true) {
        let (key, _) = user.create_subkey(name)?;
        key.set_value("Owner", &"app.minghub.ming")?;
        key.set_value(
            "",
            &if zh {
                "通过鸣台发送"
            } else {
                "Send with ming"
            },
        )?;
        key.set_value("Icon", &format!("\"{}\",0", exe.display()))?;
        key.set_value("MultiSelectModel", &"Single")?;
        key.create_subkey("command")?.0.set_value("", &cmd)?;
    }
    Ok(user
        .open_subkey(name)
        .and_then(|k| k.open_subkey("command"))
        .and_then(|k| k.get_value::<String, _>(""))
        .is_ok_and(|v| v == cmd))
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn install(file: &Path, body: &str, enabled: Option<bool>) -> Result<bool> {
    use std::{fs, io::Write, os::unix::fs::PermissionsExt};
    let exists = file.try_exists()?;
    if exists {
        ensure!(
            file.symlink_metadata()?.is_file()
                && fs::read_to_string(file)?.contains("app.minghub.ming.send")
        );
        if enabled.is_some() {
            fs::remove_file(file)?;
        }
    }
    if enabled == Some(true) {
        fs::create_dir_all(file.parent().unwrap())?;
        fs::File::create_new(file)?.write_all(body.as_bytes())?;
        fs::set_permissions(file, fs::Permissions::from_mode(0o700))?;
    }
    Ok(file.try_exists()?
        && fs::read_to_string(file)? == body
        && file.metadata()?.permissions().mode() & 0o100 != 0)
}

#[cfg(target_os = "linux")]
pub fn set(enabled: Option<bool>, zh: bool) -> Result<bool> {
    let exe = std::env::current_exe()?;
    let path = exe.to_str().ok_or_else(|| anyhow::anyhow!("invalid"))?;
    ensure!(!path.contains(['\n', '\r']));
    let root = dirs::data_dir().ok_or_else(|| anyhow::anyhow!("missing home"))?;
    let script = format!(
        "#!/bin/sh\n# app.minghub.ming.send\n[ \"$#\" -eq 1 ] || exit 1\ncase \"$1\" in /*) file=$1;; *) file=$PWD/$1;; esac\nexec '{}' --send \"$file\"\n",
        path.replace('\'', "'\"'\"'")
    );
    let mut installed = false;
    for (name, cn) in [("通过鸣台发送", true), ("Send with ming", false)] {
        installed |= install(
            &root.join("nautilus/scripts").join(name),
            &script,
            enabled.map(|on| on && cn == zh),
        )?;
    }
    let escaped = path
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('$', "\\$")
        .replace('`', "\\`")
        .replace('%', "%%")
        .replace('\\', "\\\\");
    let service = format!(
        "[Desktop Entry]\n# app.minghub.ming.send\nType=Service\nMimeType=application/octet-stream;\nActions=mingSend;\nX-KDE-RequiredNumberOfUrls=1\n\n[Desktop Action mingSend]\nName=Send with ming\nName[zh_CN]=通过鸣台发送\nExec=\"{escaped}\" --send %f\n"
    );
    let kde = install(
        &root.join("kio/servicemenus/app.minghub.ming.send.desktop"),
        &service,
        enabled,
    )?;
    Ok(installed || kde)
}
#[cfg(target_os = "macos")]
pub fn set(enabled: Option<bool>, _zh: bool) -> Result<bool> {
    let root = dirs::home_dir()
        .unwrap()
        .join("Library/Services/Send with ming.workflow/Contents");
    let exe = std::env::current_exe()?
        .display()
        .to_string()
        .replace('\'', "'\"'\"'")
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let info = r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>app.minghub.ming.send</string><key>NSServices</key><array><dict><key>NSMenuItem</key><dict><key>default</key><string>Send with ming</string></dict><key>NSMessage</key><string>runWorkflowAsService</string><key>NSSendFileTypes</key><array><string>public.data</string></array></dict></array></dict></plist>"#;
    let action = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>actions</key><array><dict><key>action</key><dict><key>ActionBundlePath</key><string>/System/Library/Automator/Run Shell Script.action</string><key>BundleIdentifier</key><string>com.apple.RunShellScript</string><key>ActionParameters</key><dict><key>COMMAND_STRING</key><string># app.minghub.ming.send
[ "$#" -eq 1 ] &amp;&amp; '{exe}' --send "$1" &gt;/dev/null 2&gt;&amp;1 &amp;</string><key>shell</key><string>/bin/sh</string><key>inputMethod</key><integer>1</integer></dict></dict></dict></array><key>workflowMetaData</key><dict><key>workflowTypeIdentifier</key><string>com.apple.Automator.servicesMenu</string><key>serviceInputTypeIdentifier</key><string>com.apple.Automator.fileSystemObject</string></dict></dict></plist>"#
    );
    let a = install(&root.join("document.wflow"), &action, enabled)?;
    let b = install(&root.join("Info.plist"), info, enabled)?;
    if enabled == Some(false) {
        let _ = std::fs::remove_dir(&root);
        let _ = std::fs::remove_dir(root.parent().unwrap());
    }
    Ok(a && b)
}
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
pub fn set(_: Option<bool>, _: bool) -> Result<bool> {
    Ok(false)
}
