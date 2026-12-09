// SPDX-License-Identifier: GPL-3.0-only

//! What earlier versions of the agent left in the guest, which `install`
//! and `uninstall` remove. Nothing is there on a guest that never had them.
//!
//! - Before 0.6, the agent was `ameleo-display-agent`: its service, its
//!   Print Support App package (`Ameleo.DisplayAgent.Printers`, with the
//!   virtual printers it made) and its registry key, whose saved display
//!   effects move to the new key.
//! - Before 0.5, the agent made the client cameras itself: the registration
//!   of their media source, `vcam_source.dll` (HKLM CLSIDs, as `regsvr32`
//!   made them), and the AppContainer profile of their decoder.

use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::ERROR_SERVICE_DOES_NOT_EXIST;
use windows_sys::Win32::Security::Isolation::DeleteAppContainerProfile;
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_DWORD, RegCloseKey, RegDeleteTreeW,
    RegGetValueW, RegOpenKeyExW,
};
use windows_sys::Win32::System::Services::{
    CloseServiceHandle, ControlService, DeleteService, OpenSCManagerW, OpenServiceW,
    QueryServiceStatus, SC_MANAGER_ALL_ACCESS, SERVICE_ALL_ACCESS, SERVICE_CONTROL_STOP,
    SERVICE_STATUS, SERVICE_STOPPED,
};

use crate::win::wide;

/// The agent's service before 0.6.
const OLD_SERVICE: &str = "ameleo-display-agent";
/// Its registry key, where the display effects to restore are saved.
const OLD_REGISTRY_KEY: &str = r"SOFTWARE\ameleo-display-agent";
/// Its Print Support App package.
pub const OLD_PACKAGE_FAMILY_NAME: &str = "Ameleo.DisplayAgent.Printers_8ndmhckkynd76";
/// How long the old service gets to remove its printers and stop.
const STOP_TIMEOUT: Duration = Duration::from_secs(20);

/// Removes what earlier versions left; says what it removed.
pub fn remove() {
    remove_old_service();
    move_display_settings();
    match crate::printer::app_package::uninstall_family(OLD_PACKAGE_FAMILY_NAME) {
        Ok(true) => println!("printer app of a previous version removed for all users"),
        Ok(false) => {}
        Err(e) => println!("printer app of a previous version not removed: {e:#}"),
    }
    remove_camera_leftovers();
}

/// Stops and deletes the `ameleo-display-agent` service. It holds the
/// agent's port while it runs.
fn remove_old_service() {
    unsafe {
        let scm = OpenSCManagerW(std::ptr::null(), std::ptr::null(), SC_MANAGER_ALL_ACCESS);
        if scm.is_null() {
            return;
        }
        let svc = OpenServiceW(scm, wide(OLD_SERVICE).as_ptr(), SERVICE_ALL_ACCESS);
        if svc.is_null() {
            let e = std::io::Error::last_os_error();
            if e.raw_os_error() != Some(ERROR_SERVICE_DOES_NOT_EXIST as i32) {
                println!("service {OLD_SERVICE} of a previous version not removed: {e}");
            }
            CloseServiceHandle(scm);
            return;
        }
        let mut status: SERVICE_STATUS = std::mem::zeroed();
        ControlService(svc, SERVICE_CONTROL_STOP, &mut status);
        let start = Instant::now();
        while QueryServiceStatus(svc, &mut status) != 0
            && status.dwCurrentState != SERVICE_STOPPED
            && start.elapsed() < STOP_TIMEOUT
        {
            std::thread::sleep(Duration::from_millis(250));
        }
        if DeleteService(svc) != 0 {
            println!("service {OLD_SERVICE} of a previous version stopped and removed");
        } else {
            println!(
                "service {OLD_SERVICE} of a previous version not removed: {}",
                std::io::Error::last_os_error()
            );
        }
        CloseServiceHandle(svc);
        CloseServiceHandle(scm);
    }
}

/// The display effects saved under the old key go to the new one, so that
/// the agent still restores them; then the old key goes.
fn move_display_settings() {
    unsafe {
        let mut key: HKEY = std::ptr::null_mut();
        if RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            wide(OLD_REGISTRY_KEY).as_ptr(),
            0,
            KEY_READ,
            &mut key,
        ) != 0
        {
            return;
        }
        let mut mask = 0u32;
        let mut size = std::mem::size_of::<u32>() as u32;
        let found = RegGetValueW(
            key,
            std::ptr::null(),
            wide(crate::desktop::display_settings::MASK_VALUE).as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&mut mask as *mut u32).cast(),
            &mut size,
        ) == 0;
        RegCloseKey(key);
        let current = crate::desktop::display_settings::load();
        if found && current.is_none() {
            crate::desktop::display_settings::save(
                crate::desktop::display_settings::Effects::from_mask(mask),
            );
        }
        RegDeleteTreeW(HKEY_LOCAL_MACHINE, wide(OLD_REGISTRY_KEY).as_ptr());
    }
}

/// The media source of the client cameras and its decoder's profile.
fn remove_camera_leftovers() {
    const CLSIDS: [&str; 4] = [
        "{6C6D2A4E-8F3B-4D1A-9E57-3B1F0A7C5D01}",
        "{6C6D2A4E-8F3B-4D1A-9E57-3B1F0A7C5D02}",
        "{6C6D2A4E-8F3B-4D1A-9E57-3B1F0A7C5D03}",
        "{6C6D2A4E-8F3B-4D1A-9E57-3B1F0A7C5D04}",
    ];
    let mut removed = false;
    for clsid in CLSIDS {
        let key = wide(format!(r"Software\Classes\CLSID\{clsid}"));
        removed |= unsafe { RegDeleteTreeW(HKEY_LOCAL_MACHINE, key.as_ptr()) } == 0;
    }
    unsafe { DeleteAppContainerProfile(wide("ameleo.display.agent.camera-decoder").as_ptr()) };
    if removed {
        println!("virtual camera source of a previous version unregistered");
    }
}
