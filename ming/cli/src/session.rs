use super::*;

pub struct SessionFile {
    path: PathBuf,
    _lock: File,
}

impl SessionFile {
    pub fn open() -> Result<Self> {
        let dir = env::var_os("MING_CLI_HOME")
            .map(PathBuf::from)
            .or_else(|| dirs::config_dir().map(|path| path.join("ming")))
            .context("no configuration directory")?;
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.recursive(true).create(&dir)?;
        ensure!(
            !fs::symlink_metadata(&dir)?.file_type().is_symlink(),
            "untrusted configuration directory"
        );
        let mut options = fs::OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options
                .mode(0o600)
                .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        }
        let lock = options.open(dir.join("console-session.lock"))?;
        ensure!(lock.metadata()?.is_file(), "invalid session lock");
        lock.try_lock().context("console session is already open")?;
        Ok(Self {
            path: dir.join("console-session.json"),
            _lock: lock,
        })
    }

    pub fn read(&self) -> Result<Option<String>> {
        let mut options = fs::OpenOptions::new();
        options.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        }
        let file = match options.open(&self.path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        let metadata = file.metadata()?;
        ensure!(
            metadata.is_file() && metadata.len() <= 16 * 1024,
            "invalid console session"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            ensure!(
                metadata.permissions().mode() & 0o077 == 0,
                "console session is not private"
            );
        }
        let mut data = String::new();
        file.take(16 * 1024 + 1).read_to_string(&mut data)?;
        ensure!(data.len() <= 16 * 1024, "invalid console session");
        Ok(Some(data))
    }

    pub fn save(&self, data: Option<&str>) -> Result<()> {
        if let Some(data) = data {
            service::private_write(&self.path, data.as_bytes())
        } else {
            match fs::remove_file(&self.path) {
                Ok(()) => Ok(()),
                Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
                Err(error) => Err(error.into()),
            }
        }
    }
}
