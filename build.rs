use std::env;
use std::fs;
use std::path::{Path, PathBuf};

const ICON_PATH: &str = "assets/icon.ico";
const RT_ICON: u32 = 3;
const RT_GROUP_ICON: u32 = 14;
const LANG_EN_US: u32 = 0x0409;

struct IconEntry {
    width: u8,
    height: u8,
    color_count: u8,
    reserved: u8,
    planes: u16,
    bit_count: u16,
    data: Vec<u8>,
}

struct DataEntrySpec {
    id: u32,
    payload: Vec<u8>,
}

fn main() {
    println!("cargo:rerun-if-changed={ICON_PATH}");

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "windows" {
        return;
    }

    let target_arch = env::var("CARGO_CFG_TARGET_ARCH")
        .expect("CARGO_CFG_TARGET_ARCH must be set by Cargo");
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR must be set by Cargo"));
    let ico_path = Path::new(ICON_PATH);

    let ico_bytes = fs::read(ico_path).unwrap_or_else(|err| {
        panic!("Failed to read icon file '{}': {err}", ico_path.display());
    });
    let entries = parse_ico(&ico_bytes).unwrap_or_else(|err| {
        panic!("Failed to parse icon file '{}': {err}", ico_path.display());
    });

    let rsrc_object = build_icon_coff_object(&entries, &target_arch).unwrap_or_else(|err| {
        panic!("Failed to build Windows resource object for arch '{target_arch}': {err}");
    });

    let obj_path = out_dir.join("vocab_srs_icon.res.o");
    fs::write(&obj_path, &rsrc_object).unwrap_or_else(|err| {
        panic!(
            "Failed to write Windows resource object '{}': {err}",
            obj_path.display()
        );
    });

    println!("cargo:rustc-link-arg-bins={}", obj_path.display());
}

fn read_u16_le(bytes: &[u8], offset: usize) -> Result<u16, String> {
    let slice = bytes
        .get(offset..offset + 2)
        .ok_or_else(|| format!("Unexpected EOF reading u16 at offset {offset}"))?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_u32_le(bytes: &[u8], offset: usize) -> Result<u32, String> {
    let slice = bytes
        .get(offset..offset + 4)
        .ok_or_else(|| format!("Unexpected EOF reading u32 at offset {offset}"))?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn parse_ico(bytes: &[u8]) -> Result<Vec<IconEntry>, String> {
    if bytes.len() < 6 {
        return Err("ICO file is smaller than 6-byte header".to_string());
    }
    let reserved = read_u16_le(bytes, 0)?;
    let ico_type = read_u16_le(bytes, 2)?;
    let count = usize::from(read_u16_le(bytes, 4)?);
    if reserved != 0 || ico_type != 1 || count == 0 {
        return Err(format!(
            "Invalid ICO header (reserved={reserved}, type={ico_type}, count={count})"
        ));
    }

    let mut entries = Vec::with_capacity(count);
    for idx in 0..count {
        let dir_off = 6 + idx * 16;
        if dir_off + 16 > bytes.len() {
            return Err(format!("Truncated ICO directory entry {idx}"));
        }
        let size = usize::try_from(read_u32_le(bytes, dir_off + 8)?)
            .map_err(|_| format!("ICO entry {idx} size exceeds usize"))?;
        let offset = usize::try_from(read_u32_le(bytes, dir_off + 12)?)
            .map_err(|_| format!("ICO entry {idx} offset exceeds usize"))?;
        let end = offset
            .checked_add(size)
            .ok_or_else(|| format!("ICO entry {idx} offset+size overflow"))?;
        let payload = bytes
            .get(offset..end)
            .ok_or_else(|| format!("ICO entry {idx} payload out of bounds ({offset}..{end})"))?;

        entries.push(IconEntry {
            width: bytes[dir_off],
            height: bytes[dir_off + 1],
            color_count: bytes[dir_off + 2],
            reserved: bytes[dir_off + 3],
            planes: read_u16_le(bytes, dir_off + 4)?,
            bit_count: read_u16_le(bytes, dir_off + 6)?,
            data: payload.to_vec(),
        });
    }
    Ok(entries)
}

fn build_group_icon_payload(entries: &[IconEntry]) -> Result<Vec<u8>, String> {
    let count = u16::try_from(entries.len())
        .map_err(|_| "Too many icon entries for GRPICONDIR".to_string())?;
    let mut out = Vec::with_capacity(6 + entries.len() * 14);
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());

    for (idx, entry) in entries.iter().enumerate() {
        let icon_id = u16::try_from(idx + 1)
            .map_err(|_| "Icon index exceeds u16 resource ID".to_string())?;
        let data_len = u32::try_from(entry.data.len())
            .map_err(|_| "Icon payload size exceeds u32".to_string())?;
        out.push(entry.width);
        out.push(entry.height);
        out.push(entry.color_count);
        out.push(entry.reserved);
        out.extend_from_slice(&entry.planes.to_le_bytes());
        out.extend_from_slice(&entry.bit_count.to_le_bytes());
        out.extend_from_slice(&data_len.to_le_bytes());
        out.extend_from_slice(&icon_id.to_le_bytes());
    }
    Ok(out)
}

fn write_resource_dir_header(buf: &mut Vec<u8>, id_count: u16) {
    buf.extend_from_slice(&0u32.to_le_bytes()); // Characteristics
    buf.extend_from_slice(&0u32.to_le_bytes()); // TimeDateStamp
    buf.extend_from_slice(&0u16.to_le_bytes()); // MajorVersion
    buf.extend_from_slice(&0u16.to_le_bytes()); // MinorVersion
    buf.extend_from_slice(&0u16.to_le_bytes()); // NumberOfNamedEntries
    buf.extend_from_slice(&id_count.to_le_bytes());
}

fn write_dir_entry(buf: &mut Vec<u8>, id: u32, offset_or_subdir: u32) {
    buf.extend_from_slice(&id.to_le_bytes());
    buf.extend_from_slice(&offset_or_subdir.to_le_bytes());
}

fn pad_to_4(buf: &mut Vec<u8>) {
    while buf.len() % 4 != 0 {
        buf.push(0);
    }
}

/// Builds a 3-level `.rsrc` section containing `RT_ICON` (3) and `RT_GROUP_ICON` (14)
/// along with section-relative offsets that need COFF ADDR32NB relocations.
fn build_rsrc_section(entries: &[IconEntry]) -> Result<(Vec<u8>, Vec<u32>), String> {
    let mut icon_specs = Vec::with_capacity(entries.len());
    for (idx, entry) in entries.iter().enumerate() {
        icon_specs.push(DataEntrySpec {
            id: u32::try_from(idx + 1).map_err(|_| "Icon ID overflow".to_string())?,
            payload: entry.data.clone(),
        });
    }
    let group_specs = vec![DataEntrySpec {
        id: 1,
        payload: build_group_icon_payload(entries)?,
    }];

    // Layout:
    // - Root dir (16 + 2*8 = 32 bytes)
    // - Type RT_ICON dir (16 + N*8)
    // - Type RT_GROUP_ICON dir (16 + 1*8)
    // - Language dirs (N + 1) * (16 + 1*8)
    // - IMAGE_RESOURCE_DATA_ENTRY array (N + 1) * 16
    // - Aligned resource payloads
    let total_items = icon_specs.len() + group_specs.len();
    let root_off = 0usize;
    let type_icon_off = root_off + 16 + 2 * 8;
    let type_group_off = type_icon_off + 16 + icon_specs.len() * 8;
    let lang_dirs_off = type_group_off + 16 + group_specs.len() * 8;
    let data_entries_off = lang_dirs_off + total_items * (16 + 8);
    let payloads_start = data_entries_off + total_items * 16;

    let mut rsrc = Vec::with_capacity(payloads_start + 1024);

    // Root directory (IDs sorted ascending: RT_ICON=3 < RT_GROUP_ICON=14).
    write_resource_dir_header(&mut rsrc, 2);
    write_dir_entry(&mut rsrc, RT_ICON, 0x8000_0000 | (type_icon_off as u32));
    write_dir_entry(
        &mut rsrc,
        RT_GROUP_ICON,
        0x8000_0000 | (type_group_off as u32),
    );

    // Level 2: RT_ICON IDs.
    write_resource_dir_header(&mut rsrc, icon_specs.len() as u16);
    for (idx, spec) in icon_specs.iter().enumerate() {
        let lang_off = lang_dirs_off + idx * 24;
        write_dir_entry(&mut rsrc, spec.id, 0x8000_0000 | (lang_off as u32));
    }

    // Level 2: RT_GROUP_ICON IDs.
    write_resource_dir_header(&mut rsrc, group_specs.len() as u16);
    for (idx, spec) in group_specs.iter().enumerate() {
        let lang_off = lang_dirs_off + (icon_specs.len() + idx) * 24;
        write_dir_entry(&mut rsrc, spec.id, 0x8000_0000 | (lang_off as u32));
    }

    // Level 3: Language directories.
    for item_idx in 0..total_items {
        let data_entry_off = data_entries_off + item_idx * 16;
        write_resource_dir_header(&mut rsrc, 1);
        write_dir_entry(&mut rsrc, LANG_EN_US, data_entry_off as u32);
    }

    // Reserve IMAGE_RESOURCE_DATA_ENTRY slots.
    rsrc.resize(payloads_start, 0);

    // Append payloads and patch each IMAGE_RESOURCE_DATA_ENTRY.
    let mut reloc_offsets = Vec::with_capacity(total_items);
    let all_specs = icon_specs.into_iter().chain(group_specs.into_iter());
    for (item_idx, spec) in all_specs.enumerate() {
        pad_to_4(&mut rsrc);
        let payload_off = u32::try_from(rsrc.len())
            .map_err(|_| "Resource section exceeds u32".to_string())?;
        let payload_size = u32::try_from(spec.payload.len())
            .map_err(|_| "Resource payload exceeds u32".to_string())?;
        rsrc.extend_from_slice(&spec.payload);

        let entry_off = data_entries_off + item_idx * 16;
        rsrc[entry_off..entry_off + 4].copy_from_slice(&payload_off.to_le_bytes());
        rsrc[entry_off + 4..entry_off + 8].copy_from_slice(&payload_size.to_le_bytes());
        // CodePage = 0, Reserved = 0 already zeroed.
        reloc_offsets.push(entry_off as u32);
    }

    pad_to_4(&mut rsrc);
    Ok((rsrc, reloc_offsets))
}

fn coff_machine_and_reloc(target_arch: &str) -> Result<(u16, u16), String> {
    match target_arch {
        "x86_64" => Ok((0x8664, 0x0003)), // IMAGE_FILE_MACHINE_AMD64, IMAGE_REL_AMD64_ADDR32NB
        "x86" => Ok((0x014c, 0x0007)),    // IMAGE_FILE_MACHINE_I386, IMAGE_REL_I386_DIR32NB
        "aarch64" => Ok((0xAA64, 0x0002)), // IMAGE_FILE_MACHINE_ARM64, IMAGE_REL_ARM64_ADDR32NB
        other => Err(format!("Unsupported Windows target_arch '{other}'")),
    }
}

fn build_icon_coff_object(entries: &[IconEntry], target_arch: &str) -> Result<Vec<u8>, String> {
    let (machine, reloc_type) = coff_machine_and_reloc(target_arch)?;
    let (rsrc_data, reloc_offsets) = build_rsrc_section(entries)?;

    let rsrc_size = u32::try_from(rsrc_data.len())
        .map_err(|_| ".rsrc section size exceeds u32".to_string())?;
    let reloc_count = u16::try_from(reloc_offsets.len())
        .map_err(|_| "Too many relocations for COFF section header".to_string())?;

    let raw_data_ptr: u32 = 20 + 40;
    let relocs_ptr: u32 = raw_data_ptr + rsrc_size;
    let symtab_ptr: u32 = relocs_ptr + u32::from(reloc_count) * 10;

    let mut obj = Vec::with_capacity(symtab_ptr as usize + 18 + 4);

    // IMAGE_FILE_HEADER (20 bytes).
    obj.extend_from_slice(&machine.to_le_bytes());
    obj.extend_from_slice(&1u16.to_le_bytes()); // NumberOfSections
    obj.extend_from_slice(&0u32.to_le_bytes()); // TimeDateStamp
    obj.extend_from_slice(&symtab_ptr.to_le_bytes()); // PointerToSymbolTable
    obj.extend_from_slice(&1u32.to_le_bytes()); // NumberOfSymbols
    obj.extend_from_slice(&0u16.to_le_bytes()); // SizeOfOptionalHeader
    obj.extend_from_slice(&0x0004u16.to_le_bytes()); // Characteristics: LINE_NUMS_STRIPPED

    // IMAGE_SECTION_HEADER ".rsrc" (40 bytes).
    obj.extend_from_slice(b".rsrc\0\0\0");
    obj.extend_from_slice(&0u32.to_le_bytes()); // VirtualSize
    obj.extend_from_slice(&0u32.to_le_bytes()); // VirtualAddress
    obj.extend_from_slice(&rsrc_size.to_le_bytes());
    obj.extend_from_slice(&raw_data_ptr.to_le_bytes());
    obj.extend_from_slice(&relocs_ptr.to_le_bytes());
    obj.extend_from_slice(&0u32.to_le_bytes()); // PointerToLinenumbers
    obj.extend_from_slice(&reloc_count.to_le_bytes());
    obj.extend_from_slice(&0u16.to_le_bytes()); // NumberOfLinenumbers
    obj.extend_from_slice(&0x4000_0040u32.to_le_bytes()); // CNT_INITIALIZED_DATA | MEM_READ

    // Section raw data.
    obj.extend_from_slice(&rsrc_data);

    // Relocations pointing to symbol 0 (".rsrc").
    for rva_off in reloc_offsets {
        obj.extend_from_slice(&rva_off.to_le_bytes()); // VirtualAddress within .rsrc
        obj.extend_from_slice(&0u32.to_le_bytes()); // SymbolTableIndex = 0 (.rsrc)
        obj.extend_from_slice(&reloc_type.to_le_bytes());
    }

    // Symbol table: 1 symbol for ".rsrc" (18 bytes).
    obj.extend_from_slice(b".rsrc\0\0\0");
    obj.extend_from_slice(&0u32.to_le_bytes()); // Value = 0
    obj.extend_from_slice(&1i16.to_le_bytes()); // SectionNumber = 1 (1-based)
    obj.extend_from_slice(&0u16.to_le_bytes()); // Type = 0
    obj.push(3); // StorageClass = IMAGE_SYM_CLASS_STATIC
    obj.push(0); // NumberOfAuxSymbols = 0

    // Empty COFF string table (4-byte size = 4).
    obj.extend_from_slice(&4u32.to_le_bytes());

    Ok(obj)
}
