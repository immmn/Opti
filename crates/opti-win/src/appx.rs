//! Built-in Windows programs (Appx packages) through `Windows.Management.Deployment.PackageManager`,
//! without `powershell.exe`. Calls block until Windows is done, so run them off the window thread.

use windows::core::HSTRING;
use windows::Management::Deployment::{DeploymentProgress, DeploymentResult, PackageManager, RemovalOptions};
use windows_future::{AsyncStatus, IAsyncOperationWithProgress};

/// An installed or provisioned package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    /// `Package.Id.Name`, for example `Microsoft.BingNews`.
    pub name: String,
    pub family: String,
    pub full: String,
}

fn pm() -> Option<PackageManager> {
    PackageManager::new().ok()
}

fn of(p: &windows::ApplicationModel::Package) -> Option<Package> {
    if p.IsFramework().unwrap_or(true) || p.IsResourcePackage().unwrap_or(false) {
        return None;
    }
    let id = p.Id().ok()?;
    Some(Package {
        name: id.Name().ok()?.to_string(),
        family: id.FamilyName().ok()?.to_string(),
        full: id.FullName().ok()?.to_string(),
    })
}

/// Packages of the current user (no frameworks or resource packages).
pub fn user_packages() -> Vec<Package> {
    let Some(pm) = pm() else { return Vec::new() };
    match pm.FindPackagesByUserSecurityId(&HSTRING::new()) {
        Ok(list) => list.into_iter().filter_map(|p| of(&p)).collect(),
        Err(_) => Vec::new(),
    }
}

/// Packages of every user; needs administrator rights.
pub fn all_packages() -> Vec<Package> {
    let Some(pm) = pm() else { return Vec::new() };
    match pm.FindPackages() {
        Ok(list) => list.into_iter().filter_map(|p| of(&p)).collect(),
        Err(_) => Vec::new(),
    }
}

/// Packages provisioned in the system image (installed for every new user). Empty when Windows
/// is older than 10 2004 or refuses.
pub fn provisioned() -> Vec<Package> {
    let Some(pm) = pm() else { return Vec::new() };
    match pm.FindProvisionedPackages() {
        Ok(list) => list.into_iter().filter_map(|p| of(&p)).collect(),
        Err(_) => Vec::new(),
    }
}

/// Waits for a deployment operation: `Ok` or the Windows error code.
fn wait(
    op: windows::core::Result<IAsyncOperationWithProgress<DeploymentResult, DeploymentProgress>>,
) -> Result<(), i32> {
    let op = op.map_err(|e| e.code().0)?;
    let result = op.join().map_err(|e| e.code().0);
    match op.Status() {
        Ok(AsyncStatus::Completed) => Ok(()),
        _ => {
            let extended = result.ok().and_then(|r| r.ExtendedErrorCode().ok()).map(|c| c.0);
            Err(extended.filter(|&c| c != 0).unwrap_or(-1))
        }
    }
}

/// Removes a package (full name) for the current user.
pub fn remove_for_user(full: &str) -> Result<(), i32> {
    let pm = pm().ok_or(-1)?;
    wait(pm.RemovePackageAsync(&HSTRING::from(full)))
}

/// Removes a package (full name) for every user; needs administrator rights.
pub fn remove_for_all(full: &str) -> Result<(), i32> {
    let pm = pm().ok_or(-1)?;
    wait(pm.RemovePackageWithOptionsAsync(&HSTRING::from(full), RemovalOptions::RemoveForAllUsers))
}

/// Takes a package family out of the system image, so new users and big updates do not bring it
/// back; needs administrator rights.
pub fn deprovision(family: &str) -> Result<(), i32> {
    let pm = pm().ok_or(-1)?;
    wait(pm.DeprovisionPackageForAllUsersAsync(&HSTRING::from(family)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_user_has_packages_with_names() {
        let list = user_packages();
        assert!(!list.is_empty());
        assert!(list
            .iter()
            .all(|p| !p.name.is_empty() && p.family.starts_with(&p.name) && p.full.starts_with(&p.name)));
        // The Store's installer is there on every supported Windows and is never a framework.
        assert!(list.iter().any(|p| p.name == "Microsoft.DesktopAppInstaller"), "{list:?}");
    }

    #[test]
    fn removing_a_package_that_is_not_there_fails_cleanly() {
        assert!(remove_for_user("Opti.Test.NotThere_1.0.0.0_x64__0000000000000").is_err());
    }
}
