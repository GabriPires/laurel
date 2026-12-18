//! The Windows Recycle Bin's own files, read without Windows. Each item in a drive's
//! `$Recycle.Bin\<user SID>` folder is a pair: `$R<id><ext>`, the file (or folder)
//! as it was, and `$I<id><ext>`, where it came from. The self-test reads them to
//! find the files it sent there and takes them out at its end.

/// Where a recycled item came from, read from its `$I` file: 8 bytes of version,
/// 8 of size and 8 of deletion time, then, in format 2 (Windows 10 on), the path's
/// length in UTF-16 units and the path, or, in format 1 (Windows Vista to 8.1), the
/// path in a field of 260 units. None for a file cut short, another version or an
/// empty path.
pub fn original_path(info: &[u8]) -> Option<String> {
    const HEADER: usize = 24;
    let version = i64::from_le_bytes(info.get(..8)?.try_into().ok()?);
    let field = match version {
        1 => info.get(HEADER..HEADER + 2 * 260)?,
        2 => {
            let units = u32::from_le_bytes(info.get(HEADER..HEADER + 4)?.try_into().ok()?) as usize;
            info.get(HEADER + 4..HEADER + 4 + units.checked_mul(2)?)?
        }
        _ => return None,
    };
    let units: Vec<u16> = field.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).take_while(|&u| u != 0).collect();
    let path = String::from_utf16(&units).ok()?;
    (!path.is_empty()).then_some(path)
}

/// The name of the `$R` file that holds the item an `$I` file describes, or None
/// when `info_name` is not an `$I` file's name.
pub fn data_name(info_name: &str) -> Option<String> {
    let id = info_name.strip_prefix("$I").filter(|id| !id.is_empty())?;
    Some(format!("$R{id}"))
}
