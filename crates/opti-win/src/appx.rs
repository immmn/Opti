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

pub enum Scope {
    User,
    All,
    Provisioned,
}

/// Перевіряємо й кроки ітератора, бо звичайний цикл приховує помилки WinRT.
pub fn packages(scope: Scope) -> Result<Vec<Package>, i32> {
    list(scope).map_err(|e| e.code().0)
}

fn list(scope: Scope) -> windows::core::Result<Vec<Package>> {
    let manager = PackageManager::new()?;
    let iter = match scope {
        Scope::User => manager.FindPackagesByUserSecurityId(&HSTRING::new())?.First()?,
        Scope::All => manager.FindPackages()?.First()?,
        Scope::Provisioned => manager.FindProvisionedPackages()?.First()?,
    };
    let mut packages = Vec::new();
    while iter.HasCurrent()? {
        let p = iter.Current()?;
        if !p.IsFramework()? && !p.IsResourcePackage()? {
            let id = p.Id()?;
            packages.push(Package {
                name: id.Name()?.to_string(),
                family: id.FamilyName()?.to_string(),
                full: id.FullName()?.to_string(),
            });
        }
        iter.MoveNext()?;
    }
    Ok(packages)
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
        let list = packages(Scope::User).expect("пакети користувача");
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
