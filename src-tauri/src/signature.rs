//! Who signed a program, asked from Windows. Works offline: nothing about the file leaves the PC.
use serde::Serialize;
use std::fs::File;
use std::os::windows::io::AsRawHandle;
use windows::Win32::Foundation::{HANDLE, HWND};
use windows::Win32::Security::Cryptography::Catalog::{
    CATALOG_INFO, CryptCATAdminAcquireContext2, CryptCATAdminCalcHashFromFileHandle2, CryptCATAdminEnumCatalogFromHash,
    CryptCATAdminReleaseCatalogContext, CryptCATAdminReleaseContext, CryptCATCatalogInfoFromContext,
};
use windows::Win32::Security::Cryptography::CertGetNameStringW;
use windows::Win32::Security::WinTrust::{
    WINTRUST_CATALOG_INFO, WINTRUST_DATA, WINTRUST_DATA_0, WINTRUST_FILE_INFO, WTD_CACHE_ONLY_URL_RETRIEVAL, WTD_CHOICE_CATALOG,
    WTD_CHOICE_FILE, WTD_REVOKE_NONE, WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY, WTD_UI_NONE, WTHelperGetProvSignerFromChain,
    WTHelperProvDataFromStateData, WinVerifyTrust,
};
use windows::core::{GUID, HSTRING, PCWSTR, w};

/// WINTRUST_ACTION_GENERIC_VERIFY_V2
const VERIFY: GUID = GUID::from_u128(0x00aac56b_cd44_11d0_8cc2_00c04fc295ee);
const NO_SIGNATURE: [u32; 3] = [0x800B_0100, 0x800B_0003, 0x800B_0001];
const CHANGED: u32 = 0x8009_6010;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Signed,
    Unsigned,
    /// The file is not what its maker signed.
    Changed,
    /// Signed, but Windows does not accept the certificate, for example because it is out of date.
    Untrusted,
    /// Not checked yet, or Windows would not open the file.
    #[default]
    Unknown,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Signature {
    pub state: State,
    pub publisher: Option<String>,
}

pub fn check(path: &str) -> Signature {
    let Ok(file) = File::open(path) else { return Signature::default() };
    let wide = HSTRING::from(path);
    let handle = HANDLE(file.as_raw_handle());
    let mut info = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: PCWSTR(wide.as_ptr()),
        hFile: handle,
        ..Default::default()
    };
    let mut data = WINTRUST_DATA { dwUnionChoice: WTD_CHOICE_FILE, ..Default::default() };
    data.Anonymous = WINTRUST_DATA_0 { pFile: &mut info };
    let own = verify(&mut data);
    // Many of Windows' own files are signed through a separate list instead of inside the file.
    if own.state == State::Unsigned { in_catalog(handle, &wide).unwrap_or(own) } else { own }
}

fn verify(data: &mut WINTRUST_DATA) -> Signature {
    data.cbStruct = size_of::<WINTRUST_DATA>() as u32;
    data.dwUIChoice = WTD_UI_NONE;
    data.fdwRevocationChecks = WTD_REVOKE_NONE;
    data.dwProvFlags = WTD_CACHE_ONLY_URL_RETRIEVAL;
    data.dwStateAction = WTD_STATEACTION_VERIFY;
    // No window exists for Windows to ask questions in.
    let nobody = HWND(-1isize as *mut _);
    let mut action = VERIFY;
    unsafe {
        let code = WinVerifyTrust(nobody, &mut action, data as *mut _ as *mut _) as u32;
        let publisher = publisher(data.hWVTStateData);
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(nobody, &mut action, data as *mut _ as *mut _);
        let state = match code {
            0 => State::Signed,
            CHANGED => State::Changed,
            c if NO_SIGNATURE.contains(&c) => State::Unsigned,
            _ => State::Untrusted,
        };
        Signature { state, publisher: publisher.filter(|_| state != State::Unsigned) }
    }
}

unsafe fn publisher(state: HANDLE) -> Option<String> {
    unsafe {
        let provider = WTHelperProvDataFromStateData(state);
        if provider.is_null() {
            return None;
        }
        let signer = WTHelperGetProvSignerFromChain(provider, 0, false, 0);
        if signer.is_null() || (*signer).csCertChain == 0 || (*signer).pasCertChain.is_null() {
            return None;
        }
        const SIMPLE_NAME: u32 = 4;
        let mut name = [0u16; 256];
        let len = CertGetNameStringW((*(*signer).pasCertChain).pCert, SIMPLE_NAME, 0, None, Some(&mut name));
        (len > 1).then(|| String::from_utf16_lossy(&name[..len as usize - 1]))
    }
}

fn in_catalog(file: HANDLE, path: &HSTRING) -> Option<Signature> {
    unsafe {
        let mut admin = 0isize;
        CryptCATAdminAcquireContext2(&mut admin, None, w!("SHA256"), None, None).ok()?;
        let found = (|| {
            let mut hash = [0u8; 64];
            let mut len = hash.len() as u32;
            CryptCATAdminCalcHashFromFileHandle2(admin, file, &mut len, Some(hash.as_mut_ptr()), None).ok()?;
            let hash = &mut hash[..len as usize];
            let context = CryptCATAdminEnumCatalogFromHash(admin, hash, None, None);
            if context == 0 {
                return None;
            }
            let mut catalog = CATALOG_INFO { cbStruct: size_of::<CATALOG_INFO>() as u32, ..Default::default() };
            let named = CryptCATCatalogInfoFromContext(context, &mut catalog, 0);
            let _ = CryptCATAdminReleaseCatalogContext(admin, context, 0);
            named.ok()?;
            let tag = HSTRING::from(hash.iter().map(|b| format!("{b:02X}")).collect::<String>());
            let mut info = WINTRUST_CATALOG_INFO {
                cbStruct: size_of::<WINTRUST_CATALOG_INFO>() as u32,
                pcwszCatalogFilePath: PCWSTR(catalog.wszCatalogFile.as_ptr()),
                pcwszMemberTag: PCWSTR(tag.as_ptr()),
                pcwszMemberFilePath: PCWSTR(path.as_ptr()),
                hMemberFile: file,
                pbCalculatedFileHash: hash.as_mut_ptr(),
                cbCalculatedFileHash: hash.len() as u32,
                hCatAdmin: admin,
                ..Default::default()
            };
            let mut data = WINTRUST_DATA { dwUnionChoice: WTD_CHOICE_CATALOG, ..Default::default() };
            data.Anonymous = WINTRUST_DATA_0 { pCatalog: &mut info };
            Some(verify(&mut data))
        })();
        let _ = CryptCATAdminReleaseContext(admin, 0);
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_signed_unsigned_changed_and_missing_apart() {
        let windows = std::env::var("SystemRoot").unwrap();
        // Signed inside the file, and signed through Windows' list.
        for name in [r"explorer.exe", r"System32\cmd.exe", r"System32\notepad.exe"] {
            let s = check(&format!(r"{windows}\{name}"));
            assert_eq!(s.state, State::Signed, "{name}");
            assert!(s.publisher.as_deref().is_some_and(|p| p.contains("Microsoft")), "{name}: {s:?}");
        }
        let me = std::env::current_exe().unwrap();
        assert_eq!(check(me.to_str().unwrap()), Signature { state: State::Unsigned, publisher: None });
        assert_eq!(check(r"C:\not\there.exe").state, State::Unknown);

        // One changed byte in a signed file.
        let mut bytes = std::fs::read(format!(r"{windows}\explorer.exe")).unwrap();
        let at = bytes.len() / 2;
        bytes[at] ^= 1;
        let copy = std::env::temp_dir().join(format!("kanski-changed-{}.exe", std::process::id()));
        std::fs::write(&copy, bytes).unwrap();
        let state = check(copy.to_str().unwrap()).state;
        std::fs::remove_file(copy).unwrap();
        assert_eq!(state, State::Changed);
    }
}
