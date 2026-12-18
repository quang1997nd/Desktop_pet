use std::env;
use std::fs;
use std::path::PathBuf;

fn push_dir(buf: &mut Vec<u8>, id_entries: u16) {
    buf.extend_from_slice(&0u32.to_le_bytes()); // Characteristics
    buf.extend_from_slice(&0u32.to_le_bytes()); // TimeDateStamp
    buf.extend_from_slice(&0u16.to_le_bytes()); // MajorVersion
    buf.extend_from_slice(&0u16.to_le_bytes()); // MinorVersion
    buf.extend_from_slice(&0u16.to_le_bytes()); // NumberOfNamedEntries
    buf.extend_from_slice(&id_entries.to_le_bytes()); // NumberOfIdEntries
}

fn push_dir_entry(buf: &mut Vec<u8>, id: u32, offset_or_subdir: u32) {
    buf.extend_from_slice(&id.to_le_bytes());
    buf.extend_from_slice(&offset_or_subdir.to_le_bytes());
}

fn push_data_entry(buf: &mut Vec<u8>, rva_placeholder: u32, size: u32) {
    buf.extend_from_slice(&rva_placeholder.to_le_bytes()); // OffsetToData (relocated)
    buf.extend_from_slice(&size.to_le_bytes()); // Size
    buf.extend_from_slice(&0u32.to_le_bytes()); // CodePage
    buf.extend_from_slice(&0u32.to_le_bytes()); // Reserved
}

fn pad4(buf: &mut Vec<u8>) {
    while buf.len() % 4 != 0 {
        buf.push(0);
    }
}

fn build_rsrc_coff(ico_bytes: &[u8]) -> Vec<u8> {
    assert!(ico_bytes.len() >= 6, "invalid ico file");
    let count = u16::from_le_bytes([ico_bytes[4], ico_bytes[5]]) as usize;
    assert!(count > 0 && ico_bytes.len() >= 6 + count * 16, "truncated ico");

    let mut icon_slices: Vec<&[u8]> = Vec::with_capacity(count);
    let mut grp_icon_dir = Vec::with_capacity(6 + count * 14);
    grp_icon_dir.extend_from_slice(&ico_bytes[0..6]);

    for i in 0..count {
        let off = 6 + i * 16;
        let entry = &ico_bytes[off..off + 16];
        let bytes_in_res = u32::from_le_bytes(entry[8..12].try_into().unwrap()) as usize;
        let img_offset = u32::from_le_bytes(entry[12..16].try_into().unwrap()) as usize;
        icon_slices.push(&ico_bytes[img_offset..img_offset + bytes_in_res]);

        grp_icon_dir.extend_from_slice(&entry[0..12]);
        grp_icon_dir.extend_from_slice(&((i + 1) as u16).to_le_bytes());
    }

    // Build .rsrc section layout
    let mut rsrc = Vec::new();
    let root_dir_off = 0usize;
    push_dir(&mut rsrc, 2); // RT_ICON (3) and RT_GROUP_ICON (14)
    let root_entries_off = rsrc.len();
    for _ in 0..2 {
        push_dir_entry(&mut rsrc, 0, 0);
    }

    // RT_ICON directory (IDs 1..=count)
    let rt_icon_dir_off = rsrc.len() as u32;
    push_dir(&mut rsrc, count as u16);
    let rt_icon_entries_off = rsrc.len();
    for _ in 0..count {
        push_dir_entry(&mut rsrc, 0, 0);
    }

    // RT_GROUP_ICON directory (ID 1)
    let rt_group_dir_off = rsrc.len() as u32;
    push_dir(&mut rsrc, 1);
    let rt_group_entry_off = rsrc.len();
    push_dir_entry(&mut rsrc, 1, 0);

    // Patch root entries
    let _ = root_dir_off;
    rsrc[root_entries_off..root_entries_off + 8]
        .copy_from_slice(&[3, 0, 0, 0, 0, 0, 0, 0]);
    rsrc[root_entries_off + 4..root_entries_off + 8]
        .copy_from_slice(&(0x8000_0000 | rt_icon_dir_off).to_le_bytes());
    rsrc[root_entries_off + 8..root_entries_off + 12].copy_from_slice(&14u32.to_le_bytes());
    rsrc[root_entries_off + 12..root_entries_off + 16]
        .copy_from_slice(&(0x8000_0000 | rt_group_dir_off).to_le_bytes());

    // Language dirs + data entries for icons 1..=count and group icon 1
    let mut data_entry_offsets: Vec<usize> = Vec::with_capacity(count + 1);
    for i in 0..count {
        let lang_dir_off = rsrc.len() as u32;
        push_dir(&mut rsrc, 1);
        let lang_entry_off = rsrc.len();
        push_dir_entry(&mut rsrc, 0x0409, 0);

        let e_off = rt_icon_entries_off + i * 8;
        rsrc[e_off..e_off + 4].copy_from_slice(&((i + 1) as u32).to_le_bytes());
        rsrc[e_off + 4..e_off + 8].copy_from_slice(&(0x8000_0000 | lang_dir_off).to_le_bytes());

        let data_entry_off = rsrc.len() as u32;
        push_data_entry(&mut rsrc, 0, icon_slices[i].len() as u32);
        rsrc[lang_entry_off + 4..lang_entry_off + 8]
            .copy_from_slice(&data_entry_off.to_le_bytes());
        data_entry_offsets.push(data_entry_off as usize);
    }

    // Group icon language dir + data entry
    let group_lang_dir_off = rsrc.len() as u32;
    push_dir(&mut rsrc, 1);
    let group_lang_entry_off = rsrc.len();
    push_dir_entry(&mut rsrc, 0x0409, 0);
    rsrc[rt_group_entry_off + 4..rt_group_entry_off + 8]
        .copy_from_slice(&(0x8000_0000 | group_lang_dir_off).to_le_bytes());
    let group_data_entry_off = rsrc.len() as u32;
    push_data_entry(&mut rsrc, 0, grp_icon_dir.len() as u32);
    rsrc[group_lang_entry_off + 4..group_lang_entry_off + 8]
        .copy_from_slice(&group_data_entry_off.to_le_bytes());
    data_entry_offsets.push(group_data_entry_off as usize);

    // Append payloads and patch OffsetToData placeholders
    for i in 0..count {
        pad4(&mut rsrc);
        let payload_off = rsrc.len() as u32;
        rsrc.extend_from_slice(icon_slices[i]);
        let de = data_entry_offsets[i];
        rsrc[de..de + 4].copy_from_slice(&payload_off.to_le_bytes());
    }
    pad4(&mut rsrc);
    let grp_payload_off = rsrc.len() as u32;
    rsrc.extend_from_slice(&grp_icon_dir);
    let gde = data_entry_offsets[count];
    rsrc[gde..gde + 4].copy_from_slice(&grp_payload_off.to_le_bytes());
    pad4(&mut rsrc);

    // Assemble COFF object
    let reloc_count = data_entry_offsets.len();
    let ptr_raw_data = 20u32 + 40;
    let ptr_relocs = ptr_raw_data + rsrc.len() as u32;
    let ptr_symtab = ptr_relocs + (reloc_count as u32) * 10;

    let mut coff = Vec::with_capacity(ptr_symtab as usize + 18 + 4);
    // IMAGE_FILE_HEADER (20 bytes)
    coff.extend_from_slice(&0x8664u16.to_le_bytes()); // AMD64
    coff.extend_from_slice(&1u16.to_le_bytes()); // NumberOfSections
    coff.extend_from_slice(&0u32.to_le_bytes()); // TimeDateStamp
    coff.extend_from_slice(&ptr_symtab.to_le_bytes());
    coff.extend_from_slice(&1u32.to_le_bytes()); // NumberOfSymbols
    coff.extend_from_slice(&0u16.to_le_bytes()); // SizeOfOptionalHeader
    coff.extend_from_slice(&0u16.to_le_bytes()); // Characteristics

    // IMAGE_SECTION_HEADER (40 bytes)
    coff.extend_from_slice(b".rsrc\0\0\0");
    coff.extend_from_slice(&0u32.to_le_bytes()); // VirtualSize
    coff.extend_from_slice(&0u32.to_le_bytes()); // VirtualAddress
    coff.extend_from_slice(&(rsrc.len() as u32).to_le_bytes());
    coff.extend_from_slice(&ptr_raw_data.to_le_bytes());
    coff.extend_from_slice(&ptr_relocs.to_le_bytes());
    coff.extend_from_slice(&0u32.to_le_bytes()); // PointerToLinenumbers
    coff.extend_from_slice(&(reloc_count as u16).to_le_bytes());
    coff.extend_from_slice(&0u16.to_le_bytes()); // NumberOfLinenumbers
    coff.extend_from_slice(&0x4000_0040u32.to_le_bytes()); // INITIALIZED_DATA | MEM_READ

    coff.extend_from_slice(&rsrc);

    // Relocations (IMAGE_REL_AMD64_ADDR32NB = 3)
    for &de_off in &data_entry_offsets {
        coff.extend_from_slice(&(de_off as u32).to_le_bytes());
        coff.extend_from_slice(&0u32.to_le_bytes()); // SymbolTableIndex 0 (.rsrc)
        coff.extend_from_slice(&3u16.to_le_bytes()); // ADDR32NB
    }

    // Symbol 0: .rsrc static symbol (18 bytes)
    coff.extend_from_slice(b".rsrc\0\0\0");
    coff.extend_from_slice(&0u32.to_le_bytes()); // Value
    coff.extend_from_slice(&1i16.to_le_bytes()); // SectionNumber 1
    coff.extend_from_slice(&0u16.to_le_bytes()); // Type
    coff.push(3); // IMAGE_SYM_CLASS_STATIC
    coff.push(0); // NumberOfAuxSymbols

    // Empty string table (4 bytes)
    coff.extend_from_slice(&4u32.to_le_bytes());
    coff
}

fn main() {
    let icon_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("assets")
        .join("icons")
        .join("corgi_classic.ico");
    println!("cargo:rerun-if-changed={}", icon_path.display());

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let Ok(ico_bytes) = fs::read(&icon_path) else {
        return;
    };
    let coff = build_rsrc_coff(&ico_bytes);
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let obj_path = out_dir.join("app_icon.o");
    fs::write(&obj_path, coff).expect("write app_icon.o");
    println!("cargo:rustc-link-arg={}", obj_path.display());
}
