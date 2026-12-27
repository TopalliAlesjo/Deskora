//! Addresses typed by the user.

pub fn parse_address(input: &str, default: u16) -> Result<(String, u16), String> {
    let a = input.trim().strip_prefix("vnc://").unwrap_or(input.trim());
    if a.is_empty() {
        return Err("Inserisci l’indirizzo del computer.".into());
    }
    let parse_port = |s: &str| -> Result<u16, String> {
        s.parse::<u16>()
            .ok()
            .filter(|n| *n != 0)
            .ok_or_else(|| "La porta deve essere un numero tra 1 e 65535.".into())
    };
    let (host, port) = if a.starts_with('[') {
        let end = a.find(']').ok_or("Indirizzo IPv6 incompleto.")?;
        let tail = &a[end + 1..];
        let p = if tail.is_empty() {
            default
        } else {
            parse_port(
                tail.strip_prefix("::")
                    .or_else(|| tail.strip_prefix(':'))
                    .ok_or("Porta non valida.")?,
            )?
        };
        (a[1..end].to_string(), p)
    } else if a.parse::<std::net::Ipv6Addr>().is_ok() {
        (a.into(), default)
    } else if let Some((h, p)) = a.rsplit_once("::") {
        (h.into(), parse_port(p)?)
    } else if a.matches(':').count() == 1 {
        let (h, p) = a.split_once(':').unwrap();
        let n = if p == "0" { 0 } else { parse_port(p)? };
        // A small number is a display: it is added to the configured base port.
        // Reject a result outside the TCP port range.
        let port = if n < 100 {
            default
                .checked_add(n)
                .filter(|port| *port != 0)
                .ok_or("La porta risultante deve essere tra 1 e 65535.")?
        } else {
            n
        };
        (h.into(), port)
    } else {
        (a.into(), default)
    };
    if host.is_empty()
        || host
            .chars()
            .any(|c| c.is_whitespace() || c == '/' || c == '\\')
    {
        return Err("Usa un nome o un indirizzo IP, ad esempio 192.168.1.10.".into());
    }
    Ok((host, port))
}
