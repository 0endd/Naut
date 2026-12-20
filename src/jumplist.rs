//! Windows taskbar Jump List tasks ("New window" and "New Incognito window").
use crate::Result;
use windows::{
    Win32::{
        Foundation::PROPERTYKEY,
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            CoUninitialize, StructuredStorage::PROPVARIANT,
        },
        UI::Shell::{
            Common::{IObjectArray, IObjectCollection},
            DestinationList, EnumerableObjectCollection, ICustomDestinationList, IShellLinkW,
            PropertiesSystem::IPropertyStore,
            ShellLink,
        },
    },
    core::{GUID, HSTRING, Interface},
};

// System.Title ({F29F85E0-4FF9-1068-AB91-08002B27B3D9}, 2)
const PKEY_TITLE: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0xF29F85E0_4FF9_1068_AB91_08002B27B3D9),
    pid: 2,
};

fn build_task(exe: &HSTRING, args: &str, title: &str, description: &str) -> Result<IShellLinkW> {
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(exe)?;
        link.SetArguments(&HSTRING::from(args))?;
        link.SetDescription(&HSTRING::from(description))?;
        link.SetIconLocation(exe, 0)?;
        let store: IPropertyStore = link.cast()?;
        let prop = PROPVARIANT::from(title);
        store.SetValue(&PKEY_TITLE, &prop)?;
        store.Commit()?;
        Ok(link)
    }
}

pub fn register_sync() -> Result<()> {
    let exe_path = std::env::current_exe()?;
    let exe_str = exe_path.to_str().ok_or("Unsupported application path")?;
    let exe = HSTRING::from(exe_str);
    unsafe {
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let needs_uninit = hr.is_ok();
        let result = (|| -> Result<()> {
            let list: ICustomDestinationList =
                CoCreateInstance(&DestinationList, None, CLSCTX_INPROC_SERVER)?;
            let _ = list.SetAppID(&HSTRING::from(crate::default_browser::APP_USER_MODEL_ID));
            let mut min_slots = 0u32;
            let _removed: IObjectArray = list.BeginList(&mut min_slots)?;
            let tasks: IObjectCollection =
                CoCreateInstance(&EnumerableObjectCollection, None, CLSCTX_INPROC_SERVER)?;
            for (args, title, desc) in [
                ("--new-window", "New window", "Open a new Naut window"),
                (
                    "--incognito",
                    "New Incognito window",
                    "Open a private Naut window",
                ),
            ] {
                let link = build_task(&exe, args, title, desc)?;
                tasks.AddObject(&link)?;
            }
            let array: IObjectArray = tasks.cast()?;
            list.AddUserTasks(&array)?;
            list.CommitList()?;
            Ok(())
        })();
        if needs_uninit {
            CoUninitialize();
        }
        result
    }
}

pub fn install() {
    std::thread::spawn(|| {
        let _ = register_sync();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_shell_link_tasks_for_jump_list() {
        unsafe {
            let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let needs_uninit = hr.is_ok();
            let exe = HSTRING::from(r"C:\Windows\System32\notepad.exe");
            let tasks: IObjectCollection =
                CoCreateInstance(&EnumerableObjectCollection, None, CLSCTX_INPROC_SERVER).unwrap();
            for (args, title, desc) in [
                ("--new-window", "New window", "Open a new Naut window"),
                (
                    "--incognito",
                    "New Incognito window",
                    "Open a private Naut window",
                ),
            ] {
                let link = build_task(&exe, args, title, desc).unwrap();
                tasks.AddObject(&link).unwrap();
            }
            let array: IObjectArray = tasks.cast().unwrap();
            assert_eq!(array.GetCount().unwrap(), 2);
            if needs_uninit {
                CoUninitialize();
            }
        }
    }
}
