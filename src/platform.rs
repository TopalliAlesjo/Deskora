//! Windows services: password encryption (DPAPI), clipboard changes and motion preference.

/// Encrypts `password` for the current Windows user. The address is mixed in, so the result
/// cannot be moved to another computer's entry.
pub fn protect(password: &str, host: &str, port: u16) -> Option<String> {
    let bytes = crypt(password.as_bytes(), &entropy(host, port), true)?;
    Some(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// Returns `None` when the data is damaged or belongs to another user, computer or address.
pub fn unprotect(secret: &str, host: &str, port: u16) -> Option<String> {
    if !secret.is_ascii() || !secret.len().is_multiple_of(2) {
        return None;
    }
    let bytes = (0..secret.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&secret[i..i + 2], 16).ok())
        .collect::<Option<Vec<_>>>()?;
    String::from_utf8(crypt(&bytes, &entropy(host, port), false)?).ok()
}

fn entropy(host: &str, port: u16) -> Vec<u8> {
    format!("Deskora:{host}:{port}").into_bytes()
}

#[cfg(windows)]
fn crypt(input: &[u8], entropy: &[u8], encrypt: bool) -> Option<Vec<u8>> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{
            CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
        },
    };
    let blob = |data: &[u8]| {
        Some(CRYPT_INTEGER_BLOB {
            cbData: u32::try_from(data.len()).ok()?,
            pbData: data.as_ptr().cast_mut(),
        })
    };
    let (input, entropy) = (blob(input)?, blob(entropy)?);
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };
    // SAFETY: the input blobs outlive the call and are only read by Windows. On success the
    // output points to `cbData` bytes that we copy, wipe and release with LocalFree.
    unsafe {
        let ok = if encrypt {
            CryptProtectData(
                &input,
                null(),
                &entropy,
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                &entropy,
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 || output.pbData.is_null() {
            return None;
        }
        let data = std::slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
        let result = data.to_vec();
        data.fill(0);
        LocalFree(output.pbData.cast());
        Some(result)
    }
}

#[cfg(not(windows))]
fn crypt(_: &[u8], _: &[u8], _: bool) -> Option<Vec<u8>> {
    None
}

/// Changes whenever the clipboard does; reading it never waits for other programs.
pub fn clipboard_sequence() -> Option<u32> {
    #[cfg(windows)]
    {
        // SAFETY: no arguments and no preconditions. Zero means "not available".
        let n = unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() };
        (n != 0).then_some(n)
    }
    #[cfg(not(windows))]
    None
}

/// Password managers mark what they copy, to keep it out of histories and of other computers.
pub fn clipboard_is_private() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::DataExchange::{
            IsClipboardFormatAvailable, RegisterClipboardFormatW,
        };
        [
            "ExcludeClipboardContentFromMonitorProcessing",
            "CanIncludeInClipboardHistory",
            "Clipboard Viewer Ignore",
        ]
        .iter()
        .any(|name| {
            let name = wide(name);
            // SAFETY: `name` ends with a zero and outlives the call.
            unsafe {
                let format = RegisterClipboardFormatW(name.as_ptr());
                format != 0 && IsClipboardFormatAvailable(format) != 0
            }
        })
    }
    #[cfg(not(windows))]
    false
}

/// A message box that works even when the interface has failed.
pub fn show_error(message: &str) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
        let (message, title) = (wide(message), wide("Deskora"));
        // SAFETY: both texts end with a zero and outlive the call; no owner window is needed.
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                message.as_ptr(),
                title.as_ptr(),
                MB_OK | MB_ICONERROR,
            );
        }
    }
    #[cfg(not(windows))]
    eprintln!("{message}");
}

#[cfg(windows)]
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// False when the user turned off "Animation effects" in Windows.
pub fn animations_enabled() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
        };
        let mut enabled: i32 = 1;
        // SAFETY: this action writes one BOOL to the pointer, which is valid for the call.
        let ok = unsafe {
            SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut enabled).cast(), 0)
        };
        ok == 0 || enabled != 0
    }
    #[cfg(not(windows))]
    true
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn password_is_encrypted_and_bound_to_its_address() {
        let secret = protect("pàss-prova", "10.0.0.2", 5900).unwrap();
        let plain: String = "pàss-prova".bytes().map(|b| format!("{b:02x}")).collect();
        assert!(!secret.contains(&plain));
        assert_eq!(
            unprotect(&secret, "10.0.0.2", 5900).as_deref(),
            Some("pàss-prova")
        );
        assert_eq!(unprotect(&secret, "10.0.0.3", 5900), None);
        assert_eq!(unprotect(&secret, "10.0.0.2", 5901), None);
        for damaged in ["", "0", "zz", "è", "00ff"] {
            assert_eq!(unprotect(damaged, "10.0.0.2", 5900), None);
        }
    }
}
