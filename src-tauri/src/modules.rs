//! The memory modules, from the table the board's firmware leaves for Windows (SMBIOS, structure 17).
//! Many boards write "Unknown" as the maker there, but the maker's official number from the module itself is often right beside it.
use windows::Win32::System::SystemInformation::{FIRMWARE_TABLE_PROVIDER, GetSystemFirmwareTable};

/// One line per module, such as "16 GB DDR4 Lexar LD4BU016G-3600WG at 3600 MT/s".
pub fn read() -> Vec<String> {
    let provider = FIRMWARE_TABLE_PROVIDER(u32::from_be_bytes(*b"RSMB"));
    let size = unsafe { GetSystemFirmwareTable(provider, 0, None) } as usize;
    let mut data = vec![0; size];
    let got = unsafe { GetSystemFirmwareTable(provider, 0, Some(&mut data)) } as usize;
    // Windows puts 8 bytes of its own before the table.
    data.get(8..got.min(size)).map(parse).unwrap_or_default()
}

fn parse(mut table: &[u8]) -> Vec<String> {
    let mut found = vec![];
    while let [kind, len, ..] = *table {
        let len = len as usize;
        if len < 4 || len > table.len() {
            break;
        }
        let (fields, rest) = table.split_at(len);
        // The texts follow, each ended by a zero, and one more zero ends the list.
        let end = rest.windows(2).position(|w| w == [0, 0]).map_or(rest.len(), |at| at + 2);
        if kind == 17 {
            found.extend(module(fields, &rest[..end]));
        }
        if kind == 127 {
            break;
        }
        table = &rest[end..];
    }
    found
}

fn module(f: &[u8], texts: &[u8]) -> Option<String> {
    let word = |at: usize| f.get(at..at + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
    let long = |at: usize| f.get(at..at + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()));
    let text = |at: usize| {
        let n = *f.get(at)? as usize;
        let t = String::from_utf8_lossy(texts.split(|&b| b == 0).nth(n.checked_sub(1)?)?).trim().to_string();
        told(&t).then_some(t)
    };
    let mb = match word(0x0C)? {
        0 => return None, // an empty slot
        0xFFFF => None,
        0x7FFF => long(0x1C).map(|mb| mb & 0x7FFF_FFFF),
        kb if kb & 0x8000 != 0 => Some((kb & 0x7FFF) as u32 / 1024),
        mb => Some(mb as u32),
    };
    let kind = match f.get(0x12) {
        Some(0x18) => Some("DDR3"),
        Some(0x1A) => Some("DDR4"),
        Some(0x1D) => Some("LPDDR3"),
        Some(0x1E) => Some("LPDDR4"),
        Some(0x22) => Some("DDR5"),
        Some(0x23) => Some("LPDDR5"),
        _ => None,
    };
    let part = text(0x1A);
    let id = word(0x2C).map(u16::to_le_bytes);
    let maker = id
        .and_then(|[bank, id]| maker(bank, id))
        .map(String::from)
        .or_else(|| text(0x17).and_then(|t| written(&t)))
        .or_else(|| part.as_deref().and_then(from_part).map(String::from));
    // 0xFFFF means the speed didn't fit and is in a later field.
    let speed = [0x20, 0x15].into_iter().find_map(|at| match word(at)? {
        0 => None,
        0xFFFF => long(if at == 0x20 { 0x58 } else { 0x54 }).filter(|&s| s > 0),
        s => Some(s as u32),
    });
    let size = mb.map(|mb| if mb >= 1024 { format!("{} GB", mb / 1024) } else { format!("{mb} MB") });
    let words = [size, kind.map(String::from), maker, part, speed.map(|s| format!("at {s} MT/s"))];
    Some(words.into_iter().flatten().collect::<Vec<_>>().join(" ")).filter(|s| !s.is_empty())
}

/// Whether a text says anything. Boards fill gaps with words like these.
fn told(t: &str) -> bool {
    let t = t.to_lowercase();
    !["unknown", "undefined", "not specified", "not available", "to be filled", "none", "n/a", "no dimm", "default string"].iter().any(|w| t.starts_with(w))
        && t.chars().any(|c| c.is_alphanumeric() && !matches!(c, '0' | 'x' | 'f'))
}

/// The maker as the board wrote it: a name, or its number in one of the ways boards write that.
fn written(t: &str) -> Option<String> {
    let hex = t.strip_prefix("0x").unwrap_or(t);
    if hex.len() < 4 || !hex.len().is_multiple_of(2) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Some(t.into());
    }
    let bytes: Vec<u8> = (0..hex.len()).step_by(2).filter_map(|i| u8::from_str_radix(&hex[i..i + 2], 16).ok()).collect();
    // The older way writes 7F once for each list of makers to skip.
    let skip = bytes.iter().take_while(|&&b| b == 0x7F).count();
    let found = if skip > 0 || bytes.len() > 2 { maker(skip as u8, *bytes.get(skip)?) } else { maker(bytes[0], bytes[1]).or_else(|| maker(bytes[1], bytes[0])) };
    found.map(String::from)
}

/// JEDEC's list of makers (JEP106): which part of the list, then the number in it. The top bit of both only guards against errors.
fn maker(bank: u8, id: u8) -> Option<&'static str> {
    Some(match (bank & 0x7F, id & 0x7F) {
        (0, 0x2C) => "Micron",
        (0, 0x2D) => "SK hynix",
        (0, 0x4E) => "Samsung",
        (1, 0x14) => "Smart Modular",
        (1, 0x18) => "Kingston",
        (1, 0x32) | (3, 0x14) => "Mushkin",
        (1, 0x3A) => "PNY",
        (1, 0x4F) | (7, 0x6A) => "Transcend",
        (1, 0x7A) => "Apacer",
        (2, 0x1E) => "Corsair",
        (2, 0x7E) => "Elpida",
        (3, 0x0B) => "Nanya",
        (3, 0x13) => "GeIL",
        (3, 0x25) => "Kingmax",
        (4, 0x43) => "Ramaxel",
        (4, 0x4B) => "ADATA",
        (4, 0x4D) => "G.Skill",
        (4, 0x6F) => "Team Group",
        (5, 0x02) => "Patriot",
        (5, 0x1B) => "Crucial",
        (6, 0x53) => "Silicon Power",
        (6, 0x5E) | (10, 0x76) => "Lexar",
        (6, 0x6D) => "V-Color",
        (6, 0x71) => "Innodisk",
        (7, 0x46) | (8, 0x13) => "Gloway",
        (7, 0x5D) => "Goodram",
        (8, 0x18) | (16, 0x0F) => "Essencore",
        (8, 0x71) => "Asgard",
        (9, 0x4D) | (10, 0x56) => "Longsys",
        (9, 0x72) => "Gigabyte",
        (9, 0x77) => "Netac",
        (10, 0x11) => "CXMT",
        (10, 0x31) | (12, 0x2B) => "Biwin",
        (10, 0x42) => "Thermaltake",
        (10, 0x6B) => "Acer",
        (11, 0x12) => "KingBank",
        _ => return None,
    })
}

/// The last resort: how the makers begin their model numbers.
fn from_part(part: &str) -> Option<&'static str> {
    const STARTS: [(&str, &[&str]); 11] = [
        ("G.Skill", &["F3-", "F4-", "F5-"]),
        ("Corsair", &["CMK", "CMW", "CMT", "CMH", "CMD", "CMR", "CMZ", "CMP", "CMSX", "CMSO"]),
        ("Kingston", &["KF4", "KF5", "KF3", "KHX", "HX3", "HX4", "HX5", "KVR"]),
        ("Crucial", &["BL8G", "BL16G", "BL32G", "BLS", "BLT", "BLM", "CT4G", "CT8G", "CT16G", "CT32G", "CT48G", "CP8G", "CP16G", "CP32G", "CP48G"]),
        ("Samsung", &["M378", "M471", "M425", "M323"]),
        ("SK hynix", &["HMA", "HMC", "HMT"]),
        ("Micron", &["MTA", "MTC"]),
        ("Team Group", &["TEAMGROUP"]),
        ("Patriot", &["PSD", "PVS", "PVB", "PVV"]),
        ("Lexar", &["LD4", "LD5"]),
        ("ADATA", &["AX4U", "AX5U", "AD4U", "AD5U"]),
    ];
    let part = part.to_uppercase();
    STARTS.iter().find(|(_, starts)| starts.iter().any(|s| part.starts_with(s))).map(|(name, _)| *name)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A module as a board describes it. `id` is the maker's number, in the order it is stored.
    fn stick(mb: u16, kind: u8, id: [u8; 2], maker: &str, part: &str) -> Vec<u8> {
        let mut f = vec![0u8; 0x54];
        (f[0], f[1]) = (17, 0x54);
        f[0x0C..0x0E].copy_from_slice(&mb.to_le_bytes());
        f[0x12] = kind;
        (f[0x10], f[0x17], f[0x1A]) = (1, 2, 3);
        f[0x20..0x22].copy_from_slice(&3200u16.to_le_bytes());
        f[0x2C..0x2E].copy_from_slice(&id);
        f.extend(format!("DIMM 0\0{maker}\0{part}\0\0").bytes());
        f
    }

    #[test]
    fn the_maker_is_found_even_when_the_board_says_unknown() {
        let one = |id, maker, part| parse(&stick(16384, 0x1A, id, maker, part)).remove(0);
        assert_eq!(one([0x04, 0xCD], "Unknown", "F4-3200C16-16GVK  "), "16 GB DDR4 G.Skill F4-3200C16-16GVK at 3200 MT/s");
        assert_eq!(one([0, 0], "Unknown", "CMK32GX4M2B3200C16"), "16 GB DDR4 Corsair CMK32GX4M2B3200C16 at 3200 MT/s");
        assert_eq!(one([0, 0], "04CB", "XYZ"), "16 GB DDR4 ADATA XYZ at 3200 MT/s");
        assert_eq!(one([0, 0], "Kingston", "XYZ"), "16 GB DDR4 Kingston XYZ at 3200 MT/s");
        // Nothing is known, so nothing is claimed.
        assert_eq!(one([0, 0], "Unknown", "Undefined"), "16 GB DDR4 at 3200 MT/s");
        assert_eq!(one([0xFF, 0xFF], "0000", "0000000000"), "16 GB DDR4 at 3200 MT/s");
    }

    #[test]
    fn makers_written_as_numbers_are_understood() {
        for (text, name) in [("029E", "Corsair"), ("9E02", "Corsair"), ("0x80CE", "Samsung"), ("859B", "Crucial"), ("7F7F7F7FCD000000", "G.Skill"), ("80AD000080AD", "")] {
            assert_eq!(written(text).unwrap_or_default(), name, "{text}");
        }
    }

    #[test]
    fn sizes_and_empty_slots() {
        let mut big = stick(0x7FFF, 0x22, [0x80, 0xCE], "x", "M425R4GA3BB0");
        big[0x1C..0x20].copy_from_slice(&49152u32.to_le_bytes());
        let mut table = stick(0, 2, [0, 0], "Unknown", "Unknown");
        table.extend([1, 4, 0, 0, 0, 0]);
        table.extend(&big);
        table.extend([127, 4, 0, 0, 0, 0]);
        assert_eq!(parse(&table), ["48 GB DDR5 Samsung M425R4GA3BB0 at 3200 MT/s"]);
    }

    #[test]
    fn a_broken_table_is_no_trouble() {
        let whole = stick(8192, 0x1A, [0x80, 0x2C], "Micron", "MTA8ATF1G64AZ");
        (0..whole.len()).for_each(|n| drop(parse(&whole[..n])));
        assert!(parse(&[17, 0, 0, 0]).is_empty() && parse(&[17, 255, 0]).is_empty());
        let mut short = vec![17, 0x15];
        short.resize(0x15, 1);
        parse(&short);
    }

    #[test]
    #[ignore = "reads this PC's real memory modules"]
    fn live() {
        println!("{:#?}", read());
    }
}
