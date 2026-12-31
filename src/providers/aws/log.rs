use std::{
    env,
    fs::{self, OpenOptions},
    io::{self, Write},
    path::Path,
};

pub(super) fn source(variable: &str, fallback: &str) -> String {
    let Some(path) = env::var_os(variable) else {
        return fallback.into();
    };
    let path = Path::new(&path);
    let short = env::home_dir().and_then(|home| path.strip_prefix(home).ok());
    let display = short.map_or_else(|| path.to_path_buf(), |p| Path::new("~").join(p));
    format!("{variable}:{}", display.display())
}

fn append(dir: &Path, line: &str) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let mut options = OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
        #[cfg(target_os = "macos")]
        options.custom_flags(libc::O_NOFOLLOW);
    }
    options
        .open(dir.join("aws.log"))?
        .write_all(line.as_bytes())
}

pub(super) fn event(message: String) {
    let line = format!("{} aws.{message}\n", jiff::Timestamp::now());
    let dir = if cfg!(test) {
        None
    } else {
        env::home_dir().map(|home| home.join("Library/Logs/Opsman"))
    };
    if dir.is_none_or(|dir| append(&dir, &line).is_err()) {
        let _ = io::stderr().write_all(line.as_bytes());
    } else {
        crate::debug::log(format_args!("aws.{message}"));
    }
}

#[test]
fn log_appends_and_handles_invalid_directory() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("aws.log");
    append(dir.path(), "start\n").unwrap();
    append(dir.path(), "done\n").unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), "start\ndone\n");
    assert!(append(&file, "invalid").is_err());
}
