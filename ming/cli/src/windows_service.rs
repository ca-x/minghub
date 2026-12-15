use super::program;
use anyhow::{Result, bail, ensure};
use std::{ffi::OsString, path::Path, time::Duration};
use windows_service::{
    define_windows_service,
    service::{
        ServiceAccess, ServiceControl, ServiceControlAccept, ServiceDependency,
        ServiceErrorControl, ServiceExitCode, ServiceInfo, ServiceStartType, ServiceState,
        ServiceStatus, ServiceType,
    },
    service_control_handler::{self, ServiceControlHandlerResult},
    service_dispatcher,
    service_manager::{ServiceManager, ServiceManagerAccess},
};

const NAME: &str = "MingHubClient";

pub fn restrict(state: &Path) -> Result<()> {
    // Restrict credentials to SYSTEM and built-in Administrators, independent of locale.
    let result = std::process::Command::new(r"C:\Windows\System32\icacls.exe")
        .arg(state)
        .args([
            "/inheritance:r",
            "/grant:r",
            "*S-1-5-18:(OI)(CI)F",
            "*S-1-5-32-544:(OI)(CI)F",
        ])
        .output()?;
    ensure!(result.status.success(), "cannot restrict service directory");
    Ok(())
}
fn manager() -> Result<ServiceManager> {
    Ok(ServiceManager::local_computer(
        None::<&str>,
        ServiceManagerAccess::CONNECT,
    )?)
}
pub fn install() -> Result<()> {
    let manager = ServiceManager::local_computer(
        None::<&str>,
        ServiceManagerAccess::CONNECT | ServiceManagerAccess::CREATE_SERVICE,
    )?;
    let info = ServiceInfo {
        name: NAME.into(),
        display_name: "ming VPN".into(),
        service_type: ServiceType::OWN_PROCESS,
        start_type: ServiceStartType::AutoStart,
        error_control: ServiceErrorControl::Normal,
        executable_path: program(),
        launch_arguments: vec!["--system-service".into()],
        dependencies: vec![
            ServiceDependency::Service("Tcpip".into()),
            ServiceDependency::Service("Dnscache".into()),
        ],
        account_name: None,
        account_password: None,
    };
    let service =
        manager.create_service(&info, ServiceAccess::CHANGE_CONFIG | ServiceAccess::DELETE)?;
    if let Err(e) = service.set_delayed_auto_start(true) {
        service.delete()?;
        return Err(e.into());
    }
    Ok(())
}
pub fn status() -> Result<service_manager::ServiceStatus> {
    use service_manager::ServiceStatus as Status;
    let service = match manager()?.open_service(NAME, ServiceAccess::QUERY_STATUS) {
        Ok(s) => s,
        Err(windows_service::Error::Winapi(e)) if e.raw_os_error() == Some(1060) => {
            return Ok(Status::NotInstalled);
        }
        Err(e) => return Err(e.into()),
    };
    Ok(
        if service.query_status()?.current_state == ServiceState::Stopped {
            Status::Stopped(None)
        } else {
            Status::Running
        },
    )
}
pub fn control(action: &str) -> Result<()> {
    let service = manager()?.open_service(
        NAME,
        ServiceAccess::QUERY_STATUS
            | match action {
                "start" => ServiceAccess::START,
                "stop" => ServiceAccess::STOP,
                "uninstall" => ServiceAccess::STOP | ServiceAccess::DELETE,
                _ => bail!("invalid action"),
            },
    )?;
    if action == "start" {
        service.start::<&str>(&[])?;
        return Ok(());
    }
    if service.query_status()?.current_state != ServiceState::Stopped {
        service.stop()?;
        for _ in 0..150 {
            if service.query_status()?.current_state == ServiceState::Stopped {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        ensure!(
            service.query_status()?.current_state == ServiceState::Stopped,
            "shutdown not confirmed"
        );
    }
    if action == "uninstall" {
        service.delete()?;
    }
    Ok(())
}
define_windows_service!(service_main, entry);
pub fn dispatch() -> Result<()> {
    service_dispatcher::start(NAME, service_main)?;
    Ok(())
}
fn entry(_: Vec<OsString>) {
    let _ = worker();
}
fn worker() -> Result<()> {
    let handler = service_control_handler::register(NAME, move |event| match event {
        ServiceControl::Stop | ServiceControl::Shutdown => {
            super::STOP.store(true, std::sync::atomic::Ordering::Release);
            ServiceControlHandlerResult::NoError
        }
        ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
        _ => ServiceControlHandlerResult::NotImplemented,
    })?;
    let mut status = ServiceStatus {
        service_type: ServiceType::OWN_PROCESS,
        current_state: ServiceState::Running,
        controls_accepted: ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN,
        exit_code: ServiceExitCode::Win32(0),
        checkpoint: 0,
        wait_hint: Duration::ZERO,
        process_id: None,
    };
    handler.set_service_status(status.clone())?;
    let result = tokio::runtime::Runtime::new()?.block_on(super::serve());
    status.current_state = ServiceState::Stopped;
    status.controls_accepted = ServiceControlAccept::empty();
    if result.is_err() {
        status.exit_code = ServiceExitCode::Win32(1)
    }
    handler.set_service_status(status)?;
    result
}
