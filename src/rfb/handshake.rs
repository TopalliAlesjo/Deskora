//! Version, security and screen negotiation.
use super::{Options, messages::set_encodings, wire::*};
use des::{
    Des,
    cipher::{BlockEncrypt, KeyInit, generic_array::GenericArray},
};
use std::io::{self, Read, Write};

/// A computer that calls us is not identified: it must not receive any password.
const LISTEN_PASSWORD: &str = "Il computer che si è collegato chiede una password. Per sicurezza Deskora non la invia in ascolto: disattivala per le connessioni in uscita del server, oppure collegati tu.";

/// Recognized by its kind: the interface then asks for the password again.
fn rejected(reason: &str) -> io::Error {
    let reason = match shown(reason, 300) {
        reason if reason.is_empty() => "Password non corretta o accesso rifiutato.".into(),
        reason => reason,
    };
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        format!("Accesso rifiutato. {reason}"),
    )
}

/// The server closes before asking for a password, for example after too many attempts.
fn refused(reason: &str) -> io::Error {
    match shown(reason, 300) {
        reason if reason.is_empty() => err("Il computer ha rifiutato la connessione."),
        reason => err(&reason),
    }
}

pub fn vnc_response(password: &str, mut challenge: [u8; 16]) -> [u8; 16] {
    let mut key = [0; 8];
    for (k, b) in key.iter_mut().zip(password.as_bytes()) {
        *k = b.reverse_bits();
    }
    let cipher = Des::new(GenericArray::from_slice(&key));
    for part in challenge.as_chunks_mut::<8>().0 {
        cipher.encrypt_block(GenericArray::from_mut_slice(part));
    }
    key.fill(0);
    challenge
}

pub(crate) fn handshake(
    r: &mut impl Read,
    w: &mut impl Write,
    o: &Options,
) -> io::Result<(usize, usize, String)> {
    let banner = bytes(r, 12)?;
    // "RFB xxx.yyy\n": strict syntax; versions after 3.8 are answered as 3.8.
    if &banner[..4] != b"RFB "
        || !banner[4..7].iter().all(u8::is_ascii_digit)
        || banner[7] != b'.'
        || !banner[8..11].iter().all(u8::is_ascii_digit)
        || banner[11] != b'\n'
    {
        return Err(err("Questo computer non parla il protocollo VNC."));
    }
    let major = std::str::from_utf8(&banner[4..7])
        .ok()
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(0);
    let minor = std::str::from_utf8(&banner[8..11])
        .ok()
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(0);
    if major < 3 || (major == 3 && minor < 3) {
        return Err(err("Versione VNC non supportata"));
    }
    let v = if major > 3 || minor >= 8 {
        8
    } else if minor >= 7 {
        7
    } else {
        3
    };
    w.write_all(format!("RFB 003.{v:03}\n").as_bytes())?;
    let mut security = if v == 3 {
        u32r(r)?
    } else {
        let n = u8r(r)? as usize;
        if n == 0 {
            return Err(refused(&text(r).unwrap_or_default()));
        }
        let types = bytes(r, n)?;
        let selected = if types.contains(&2) && !o.listen {
            2
        } else if types.contains(&1) {
            1
        } else if types.contains(&16) {
            16
        } else if types.contains(&2) {
            return Err(err(LISTEN_PASSWORD));
        } else {
            return Err(err(
                "Il server richiede un tipo di protezione non supportato. Usa il servizio VNC classico tramite rete fidata o VPN.",
            ));
        };
        w.write_all(&[selected])?;
        selected as u32
    };
    if security == 0 {
        return Err(refused(&text(r).unwrap_or_default()));
    }
    let tight = security == 16;
    if tight {
        let n = u32r(r)? as usize;
        if n > 256 {
            return Err(err("Troppe opzioni tunnel"));
        }
        let caps = bytes(r, n * 16)?;
        if n > 0 {
            if !caps
                .as_chunks::<16>()
                .0
                .iter()
                .any(|c| c[..4] == [0, 0, 0, 0])
            {
                return Err(err("Tunnel Tight non supportato"));
            }
            w.write_all(&0u32.to_be_bytes())?;
        }
        let n = u32r(r)? as usize;
        if n > 256 {
            return Err(err("Troppe opzioni di autenticazione"));
        }
        let caps = bytes(r, n * 16)?;
        if n == 0 {
            security = 1
        } else {
            security = if caps
                .as_chunks::<16>()
                .0
                .iter()
                .any(|c| c[..4] == 2u32.to_be_bytes())
            {
                2
            } else if caps
                .as_chunks::<16>()
                .0
                .iter()
                .any(|c| c[..4] == 1u32.to_be_bytes())
            {
                1
            } else {
                return Err(err("Autenticazione Tight non supportata"));
            };
            w.write_all(&security.to_be_bytes())?;
        }
    }
    if security == 2 {
        if o.listen {
            return Err(err(LISTEN_PASSWORD));
        }
        let challenge: [u8; 16] = bytes(r, 16)?.try_into().unwrap();
        w.write_all(&vnc_response(&o.password, challenge))?;
    } else if security != 1 {
        return Err(err("Tipo di autenticazione VNC non supportato"));
    }
    if security == 2 || v >= 8 {
        let status = u32r(r).map_err(|e| {
            // Some servers just hang up on a wrong password.
            if security == 2 && e.kind() == io::ErrorKind::UnexpectedEof {
                rejected("")
            } else {
                e
            }
        })?;
        if status != 0 {
            let reason = if v >= 8 {
                text(r).unwrap_or_default()
            } else {
                String::new()
            };
            return Err(rejected(&reason));
        }
    }
    w.write_all(&[u8::from(o.shared)])?;
    let width = u16r(r)? as usize;
    let height = u16r(r)? as usize;
    let _format = bytes(r, 16)?;
    let name = shown(&text(r)?, 120);
    check_screen(width, height, o.max_side)?;
    if tight {
        let server = u16r(r)? as usize;
        let client = u16r(r)? as usize;
        let enc = u16r(r)? as usize;
        bytes(r, 2)?;
        bytes(r, (server + client + enc) * 16)?;
    }
    // Little-endian, 32 bits per pixel / 24-bit RGB, shifts R=16 G=8 B=0.
    let mut setup = vec![
        0, 0, 0, 0, 32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 16, 8, 0, 0, 0, 0,
    ];
    setup.extend(set_encodings(o.quality));
    w.write_all(&setup)?;
    w.flush()?;
    Ok((width, height, name))
}
