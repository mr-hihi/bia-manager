use std::io;
use std::path::Path;

const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE_NAME: &str = "BiaManager";
const LAUNCH_AGENT_LABEL: &str = "vn.quanlybia";

pub fn reg_add_args(exe: &Path) -> Vec<String> {
    [
        "add",
        RUN_KEY,
        "/v",
        RUN_VALUE_NAME,
        "/t",
        "REG_SZ",
        "/d",
        &format!("\"{}\"", exe.display()),
        "/f",
    ]
    .map(str::to_owned)
    .to_vec()
}

pub fn reg_delete_args() -> Vec<String> {
    ["delete", RUN_KEY, "/v", RUN_VALUE_NAME, "/f"]
        .map(str::to_owned)
        .to_vec()
}

pub fn reg_query_args() -> Vec<String> {
    ["query", RUN_KEY, "/v", RUN_VALUE_NAME]
        .map(str::to_owned)
        .to_vec()
}

pub fn launch_agent_plist(exe: &Path) -> String {
    let program = exe
        .display()
        .to_string()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n\
         <dict>\n\
         \t<key>Label</key>\n\
         \t<string>{LAUNCH_AGENT_LABEL}</string>\n\
         \t<key>ProgramArguments</key>\n\
         \t<array>\n\
         \t\t<string>{program}</string>\n\
         \t</array>\n\
         \t<key>RunAtLoad</key>\n\
         \t<true/>\n\
         </dict>\n\
         </plist>\n"
    )
}

#[cfg(windows)]
mod platform {
    use std::io;
    use std::os::windows::process::CommandExt;
    use std::path::Path;
    use std::process::{Command, Output};

    use super::{reg_add_args, reg_delete_args, reg_query_args};

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    fn run_reg(args: &[String]) -> io::Result<Output> {
        Command::new("reg.exe")
            .args(args)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
    }

    fn run_reg_checked(args: &[String]) -> io::Result<()> {
        let output = run_reg(args)?;
        if output.status.success() {
            return Ok(());
        }
        Err(io::Error::other(format!(
            "reg.exe exited with {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        )))
    }

    pub fn enable(exe: &Path) -> io::Result<()> {
        run_reg_checked(&reg_add_args(exe))
    }

    pub fn disable() -> io::Result<()> {
        if !is_enabled()? {
            return Ok(());
        }
        run_reg_checked(&reg_delete_args())
    }

    pub fn is_enabled() -> io::Result<bool> {
        Ok(run_reg(&reg_query_args())?.status.success())
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use std::fs;
    use std::io;
    use std::path::{Path, PathBuf};

    use super::{LAUNCH_AGENT_LABEL, launch_agent_plist};

    const LAUNCH_AGENTS_DIR: &str = "Library/LaunchAgents";

    fn launch_agent_path() -> io::Result<PathBuf> {
        let home = std::env::var_os("HOME")
            .ok_or_else(|| io::Error::other("The HOME variable is not set"))?;
        Ok(PathBuf::from(home)
            .join(LAUNCH_AGENTS_DIR)
            .join(format!("{LAUNCH_AGENT_LABEL}.plist")))
    }

    pub fn write_launch_agent(plist_path: &Path, exe: &Path) -> io::Result<()> {
        if let Some(dir) = plist_path.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::write(plist_path, launch_agent_plist(exe))
    }

    pub fn remove_launch_agent(plist_path: &Path) -> io::Result<()> {
        match fs::remove_file(plist_path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    pub fn enable(exe: &Path) -> io::Result<()> {
        write_launch_agent(&launch_agent_path()?, exe)
    }

    pub fn disable() -> io::Result<()> {
        remove_launch_agent(&launch_agent_path()?)
    }

    pub fn is_enabled() -> io::Result<bool> {
        Ok(launch_agent_path()?.is_file())
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod platform {
    use std::io;
    use std::path::Path;

    fn unsupported() -> io::Error {
        io::Error::from(io::ErrorKind::Unsupported)
    }

    pub fn enable(_exe: &Path) -> io::Result<()> {
        Err(unsupported())
    }

    pub fn disable() -> io::Result<()> {
        Err(unsupported())
    }

    pub fn is_enabled() -> io::Result<bool> {
        Err(unsupported())
    }
}

pub fn enable(exe: &Path) -> io::Result<()> {
    platform::enable(exe)
}

pub fn disable() -> io::Result<()> {
    platform::disable()
}

pub fn is_enabled() -> io::Result<bool> {
    platform::is_enabled()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    #[test]
    fn the_run_entry_is_added_under_its_name_as_a_quoted_string_and_forced() {
        assert_eq!(
            reg_add_args(Path::new(r"C:\Program Files\Bia\bia-manager.exe")),
            [
                "add",
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
                "/v",
                "BiaManager",
                "/t",
                "REG_SZ",
                "/d",
                r#""C:\Program Files\Bia\bia-manager.exe""#,
                "/f",
            ]
        );
    }

    #[test]
    fn the_run_entry_is_deleted_and_queried_by_its_name() {
        assert_eq!(
            (reg_delete_args(), reg_query_args()),
            (
                vec![
                    String::from("delete"),
                    String::from(r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run"),
                    String::from("/v"),
                    String::from("BiaManager"),
                    String::from("/f"),
                ],
                vec![
                    String::from("query"),
                    String::from(r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run"),
                    String::from("/v"),
                    String::from("BiaManager"),
                ]
            )
        );
    }

    #[test]
    fn the_launch_agent_runs_the_program_at_login() {
        let plist = launch_agent_plist(&PathBuf::from("/Apps/Bia & Co/bia-manager"));
        assert_eq!(
            (
                plist.contains("<key>RunAtLoad</key>\n\t<true/>"),
                plist.contains("<string>vn.quanlybia</string>"),
                plist.contains("<string>/Apps/Bia &amp; Co/bia-manager</string>"),
            ),
            (true, true, true)
        );
    }

    #[cfg(target_os = "macos")]
    mod macos {
        use super::super::platform::{remove_launch_agent, write_launch_agent};
        use super::*;

        #[test]
        fn the_launch_agent_file_is_written_in_a_new_folder_and_removed_again() {
            let dir = tempfile::tempdir().unwrap();
            let plist = dir.path().join("LaunchAgents/vn.quanlybia.plist");
            write_launch_agent(&plist, Path::new("/Apps/bia-manager")).unwrap();
            let written = std::fs::read_to_string(&plist).unwrap();
            remove_launch_agent(&plist).unwrap();
            assert_eq!(
                (written, plist.exists()),
                (launch_agent_plist(Path::new("/Apps/bia-manager")), false)
            );
        }

        #[test]
        fn removing_a_launch_agent_that_is_not_there_succeeds() {
            let dir = tempfile::tempdir().unwrap();
            assert!(remove_launch_agent(&dir.path().join("none.plist")).is_ok());
        }
    }
}
