use super::connect::check;
use super::{deadline::HeaderReader, limits::TIMEOUT};
use std::io;
use std::io::ErrorKind;
use std::io::Read;
use std::io::Write;
use std::net::IpAddr;
use std::net::TcpStream;
use zeroize::Zeroizing;

pub(super) fn socks_connect(
    mut socket: &TcpStream,
    credentials: Option<&(String, String)>,
    host: &str,
    port: u16,
) -> io::Result<()> {
    let mut reader = HeaderReader::new(socket, TIMEOUT);
    socket.write_all(if credentials.is_some() {
        &[5, 2, 0, 2]
    } else {
        &[5, 1, 0]
    })?;
    let mut reply = [0; 2];
    reader.read_exact(&mut reply)?;
    match (reply, credentials) {
        ([5, 0], _) => {}
        ([5, 2], Some((user, pass))) => {
            check((1..=255).contains(&user.len()) && (1..=255).contains(&pass.len()))?;
            let mut auth = Zeroizing::new(Vec::with_capacity(user.len() + pass.len() + 3));
            auth.extend_from_slice(&[1, user.len() as u8]);
            auth.extend_from_slice(user.as_bytes());
            auth.push(pass.len() as u8);
            auth.extend_from_slice(pass.as_bytes());
            socket.write_all(&auth)?;
            reader.read_exact(&mut reply)?;
            if reply != [1, 0] {
                return Err(ErrorKind::PermissionDenied.into());
            }
        }
        _ => return Err(ErrorKind::PermissionDenied.into()),
    }

    let mut request = vec![5, 1, 0];
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => {
            request.push(1);
            request.extend(ip.octets());
        }
        Ok(IpAddr::V6(ip)) => {
            request.push(4);
            request.extend(ip.octets());
        }
        Err(_) => {
            check((1..=255).contains(&host.len()))?;
            request.extend([3, host.len() as u8]);
            request.extend_from_slice(host.as_bytes());
        }
    }
    request.extend(port.to_be_bytes());
    socket.write_all(&request)?;
    read_reply(&mut reader)?;
    reader.finish(TIMEOUT)
}

pub(super) fn read_reply(socket: &mut impl Read) -> io::Result<()> {
    let mut head = [0; 4];
    socket.read_exact(&mut head)?;
    check(head[..3] == [5, 0, 0])?;
    let len = match head[3] {
        1 => 4,
        4 => 16,
        3 => {
            let mut size = [0];
            socket.read_exact(&mut size)?;
            check(size[0] != 0)?;
            size[0] as usize
        }
        _ => return Err(ErrorKind::InvalidData.into()),
    };
    socket.read_exact(&mut [0; 257][..len + 2])
}
