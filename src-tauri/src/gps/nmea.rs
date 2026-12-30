//! Read-only simulated NMEA 0183 receiver for local desktop GPS clients.
use super::Point;
use std::{
    io::{self, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
};
use time::OffsetDateTime;

const MAX_CLIENTS: usize = 8;
pub(super) struct Feed {
    listener: TcpListener,
    clients: Vec<TcpStream>,
    pub port: u16,
}

impl Feed {
    pub fn bind() -> io::Result<Self> {
        // Prefer the conventional NMEA port. Never take over an existing receiver.
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 10110))
            .or_else(|_| TcpListener::bind((Ipv4Addr::LOCALHOST, 0)))?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        Ok(Self {
            listener,
            port,
            clients: Vec::new(),
        })
    }
    pub fn clients(&self) -> usize {
        self.clients.len()
    }

    pub fn publish(&mut self, p: Point) -> io::Result<()> {
        // Bound work per tick and the number of readers. No client input is
        // interpreted. A stalled reader cannot block teardown.
        for _ in 0..MAX_CLIENTS {
            match self.listener.accept() {
                Ok((s, _)) => {
                    if self.clients.len() < MAX_CLIENTS && s.set_nonblocking(true).is_ok() {
                        self.clients.push(s);
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) => return Err(e),
            }
        }
        if !self.clients.is_empty() {
            let frame = sentences(p, OffsetDateTime::now_utc());
            self.clients
                .retain_mut(|s| s.write_all(frame.as_bytes()).is_ok());
        }
        Ok(())
    }
}

fn angle(value: f64, width: usize, positive: char, negative: char) -> String {
    // Round before splitting to carry 59.999999 minutes into the next degree.
    let units = (value.abs() * 6_000_000.).round() as u32;
    let degrees = units / 6_000_000;
    let minutes = units / 100_000 % 60;
    let fraction = units % 100_000;
    let hemisphere = if value < 0. { negative } else { positive };
    format!("{degrees:0width$}{minutes:02}.{fraction:05},{hemisphere}")
}
fn sentence(body: &str) -> String {
    let checksum = body.bytes().fold(0u8, |a, b| a ^ b);
    format!("{}{}*{checksum:02X}\r\n", '$', body)
}
pub(super) fn sentences(p: Point, now: OffsetDateTime) -> String {
    let utc = format!(
        "{:02}{:02}{:02}.{:02}",
        now.hour(),
        now.minute(),
        now.second(),
        now.millisecond() / 10
    );
    let date = format!(
        "{:02}{:02}{:02}",
        now.day(),
        now.month() as u8,
        now.year() % 100
    );
    let pos = format!(
        "{},{}",
        angle(p.latitude, 2, 'N', 'S'),
        angle(p.longitude, 3, 'E', 'W')
    );
    // Quality 8 and mode S mark simulation. A high dilution value avoids
    // readers treating an empty field as perfect precision. Leave height,
    // course and satellite counts empty. There are no physical measurements.
    sentence(&format!("GPGGA,{utc},{pos},8,,99.9,,,,,,"))
        + &sentence(&format!("GPRMC,{utc},A,{pos},0.0,,{date},,,S"))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn known_checksum_and_utc_boundaries() {
        assert_eq!(
            sentence("GPGGA,123519,4807.038,N,01131.000,E,1,08,0.9,545.4,M,46.9,M,,"),
            "$GPGGA,123519,4807.038,N,01131.000,E,1,08,0.9,545.4,M,46.9,M,,*47\r\n"
        );
        let output = sentences(
            Point::new(-33.875, 151.2).unwrap(),
            OffsetDateTime::UNIX_EPOCH,
        );
        let lines: Vec<_> = output.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].starts_with("$GPGGA,000000.00,3352.50000,S,15112.00000,E,8,"));
        assert_eq!(lines[0].split(',').count(), 15);
        assert!(
            lines[1].starts_with("$GPRMC,000000.00,A,3352.50000,S,15112.00000,E,0.0,,010170,,,S*")
        );
        assert!(lines.iter().all(|l| l.len() + 2 <= 82));
        assert_eq!(angle(-179.999999999, 3, 'E', 'W'), "18000.00000,W");
        assert_eq!(angle(0., 2, 'N', 'S'), "0000.00000,N");
    }
}
