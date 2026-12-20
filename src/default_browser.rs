use crate::Result;
use windows::{
    Win32::UI::{Shell::*, WindowsAndMessaging::SW_SHOWNORMAL},
    core::{HSTRING, w},
};
use winreg::{RegKey, enums::HKEY_CURRENT_USER};

pub const APP_USER_MODEL_ID: &str = "Naut.Browser";
const FILE_TYPES: [&str; 5] = [".htm", ".html", ".shtml", ".xht", ".xhtml"];

pub fn set_app_id() {
    unsafe {
        let _ = SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(APP_USER_MODEL_ID));
    }
}

pub fn register() -> Result<()> {
    let exe = std::env::current_exe()?;
    let exe = exe.to_str().ok_or("Unsupported application path")?;
    let icon = format!(r#""{exe}",0"#);
    let root = RegKey::predef(HKEY_CURRENT_USER);
    let client = r"Software\Clients\StartMenuInternet\Naut";
    let client_key = root.create_subkey(client)?.0;
    client_key.set_value("", &"Naut")?;
    client_key
        .create_subkey("DefaultIcon")?
        .0
        .set_value("", &icon)?;
    client_key
        .create_subkey(r"shell\open\command")?
        .0
        .set_value("", &format!(r#""{exe}""#))?;

    let path = format!(r"{client}\Capabilities");
    let caps = root.create_subkey(&path)?.0;
    caps.set_value("ApplicationName", &"Naut")?;
    caps.set_value("ApplicationDescription", &"Browse the web with Naut")?;
    caps.set_value("ApplicationIcon", &icon)?;
    caps.create_subkey("Startmenu")?
        .0
        .set_value("StartMenuInternet", &"Naut")?;
    let urls = caps.create_subkey("URLAssociations")?.0;
    for scheme in ["http", "https"] {
        urls.set_value(scheme, &"NautURL")?;
    }
    let files = caps.create_subkey("FileAssociations")?.0;
    for ext in FILE_TYPES {
        files.set_value(ext, &"NautURL")?;
    }

    let progid = root.create_subkey(r"Software\Classes\NautURL")?.0;
    progid.set_value("", &"Naut HTML Document")?;
    progid.set_value("AppUserModelId", &APP_USER_MODEL_ID)?;
    let _ = progid.delete_value("URL Protocol");
    let app = progid.create_subkey("Application")?.0;
    app.set_value("AppUserModelId", &APP_USER_MODEL_ID)?;
    app.set_value("ApplicationName", &"Naut")?;
    app.set_value("ApplicationDescription", &"Browse the web with Naut")?;
    app.set_value("ApplicationIcon", &icon)?;
    progid.create_subkey("DefaultIcon")?.0.set_value("", &icon)?;
    progid
        .create_subkey(r"shell\open\command")?
        .0
        .set_value("", &format!(r#""{exe}" "%1""#))?;

    let app_key = root.create_subkey(r"Software\Classes\Applications\Naut.exe")?.0;
    app_key.set_value("FriendlyAppName", &"Naut")?;
    app_key.create_subkey("DefaultIcon")?.0.set_value("", &icon)?;
    app_key
        .create_subkey(r"shell\open\command")?
        .0
        .set_value("", &format!(r#""{exe}" "%1""#))?;
    let supported = app_key.create_subkey("SupportedTypes")?.0;
    for ext in FILE_TYPES {
        supported.set_value(ext, &"")?;
    }

    root.create_subkey(r"Software\RegisteredApplications")?
        .0
        .set_value("Naut", &path)?;
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    Ok(())
}

pub fn sync_if_registered() {
    let root = RegKey::predef(HKEY_CURRENT_USER);
    if let Ok(key) = root.open_subkey(r"Software\RegisteredApplications")
        && key.get_value::<String, _>("Naut").is_ok()
    {
        let _ = register();
    }
}

pub fn settings() -> Result<()> {
    register()?;
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            w!("ms-settings:defaultapps?registeredAppUser=Naut"),
            None,
            None,
            SW_SHOWNORMAL,
        )
    };
    if result.0 as usize <= 32 {
        return Err("Open Windows Settings > Apps > Default apps > Naut.".into());
    }
    Ok(())
}
