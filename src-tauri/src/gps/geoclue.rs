//! Optional Linux GeoClue Network NMEA input. The system administrator must
//! explicitly provision a private directory and select the socket in GeoClue.
//! Veloce never edits /etc, starts a privileged process or restarts services.
use super::{nmea, Point};
use std::{
    fs,
    io::{self, Write},
    os::unix::{
        fs::{MetadataExt, PermissionsExt},
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
};
use time::OffsetDateTime;

pub(super) struct Source {
    socket: PathBuf,
    id: (u64, u64),
    listener: UnixListener,
    reader: Option<UnixStream>,
}
fn identity(p: &Path) -> io::Result<(u64, u64)> {
    let meta = fs::symlink_metadata(p)?;
    Ok((meta.dev(), meta.ino()))
}
impl Source {
    pub fn configured() -> io::Result<Option<Self>> {
        // SAFETY: geteuid has no pointer arguments or preconditions.
        let uid = unsafe { libc::geteuid() };
        let base = PathBuf::from(format!("/run/veloce-gps-{uid}"));
        if !base.try_exists()? {
            return Ok(None);
        }
        Self::bind(&base, uid).map(Some)
    }
    fn bind(base: &Path, uid: u32) -> io::Result<Self> {
        let metadata = fs::symlink_metadata(base)?;
        // Dedicated user-owned directory with setgid inheritance for the
        // GeoClue service group. Reject symlinks or other writable directories.
        if !metadata.is_dir() || metadata.uid() != uid || metadata.mode() & 0o2777 != 0o2750 {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let socket = base.join("nmea.sock");
        // Do not unlink an existing socket, even if it appears stale.
        let listener = UnixListener::bind(&socket)?;
        let id = identity(&socket)?;
        let source = Self {
            socket,
            id,
            listener,
            reader: None,
        };
        source.listener.set_nonblocking(true)?;
        fs::set_permissions(&source.socket, fs::Permissions::from_mode(0o660))?;
        Ok(source)
    }
    pub fn reading(&self) -> bool {
        self.reader.is_some()
    }
    pub fn publish(&mut self, point: Point) -> io::Result<()> {
        if self.reader.is_none() {
            match self.listener.accept() {
                Ok((s, _)) => {
                    s.set_nonblocking(true)?;
                    self.reader = Some(s);
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(()),
                Err(e) => return Err(e),
            }
        }
        write_fix(&mut self.reader, point);
        Ok(())
    }
}
fn write_fix(reader: &mut Option<UnixStream>, point: Point) {
    if let Some(s) = reader {
        if s.write_all(nmea::sentences(point, OffsetDateTime::now_utc()).as_bytes())
            .is_err()
        {
            *reader = None;
        }
    }
}
impl Drop for Source {
    fn drop(&mut self) {
        if identity(&self.socket).ok() == Some(self.id) {
            let _ = fs::remove_file(&self.socket);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    #[test]
    fn simulated_position_reaches_a_unix_reader() {
        let (out, input) = UnixStream::pair().unwrap();
        let mut reader = Some(out);
        let point = Point::new(-33.875, 151.2).unwrap();
        write_fix(&mut reader, point);
        let mut lines = BufReader::new(input).lines();
        assert!(lines
            .next()
            .unwrap()
            .unwrap()
            .contains("3352.50000,S,15112.00000,E,8,"));
        assert!(lines.next().unwrap().unwrap().starts_with("$GPRMC,"));
        drop(lines);
        write_fix(&mut reader, point);
        assert!(reader.is_none());
    }
    #[test]
    fn rejects_unprovisioned_directory_and_preserves_existing_files() {
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("nmea.sock");
        fs::write(&marker, b"existing").unwrap();
        let uid = fs::metadata(dir.path()).unwrap().uid();
        assert!(Source::bind(dir.path(), uid).is_err());
        assert_eq!(fs::read(marker).unwrap(), b"existing");
    }
    #[test]
    #[ignore = "requires permission to bind a filesystem Unix socket"]
    fn socket_lifetime() {
        let dir = tempfile::tempdir().unwrap();
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o2750)).unwrap();
        let uid = fs::metadata(dir.path()).unwrap().uid();
        let mut source = Source::bind(dir.path(), uid).unwrap();
        let path = source.socket.clone();
        let mut reader = BufReader::new(UnixStream::connect(&path).unwrap());
        source.publish(Point::new(1.0, 2.0).unwrap()).unwrap();
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        assert!(line.starts_with("$GPGGA,"));
        drop(source);
        assert!(!path.exists());
    }
}
